//! Shared lowering helpers for the #97 system/I/O/process modules.
//!
//! These modules all lower to a backing `zap_*` runtime call over `str`/`int64`
//! values. A fallible call (one whose C implementation may `zap_panic`) is
//! emitted with [`FnLower::throwing_call`] so it becomes an `Invoke` inside a
//! `try` (catchable) and a plain `Call` otherwise; an infallible one is a plain
//! `Call`.

use zapc_syntax::ast;

use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

/// Return an independently owned selection from a list.
pub(super) fn choose_list_element(
    lowerer: &mut FnLower,
    list: Value,
    elem: Elem,
    index: Value,
) -> (Value, Ty) {
    let (value, _) = call_ret(
        lowerer,
        &format!("zap_list_get_{}", elem.val_suffix()),
        vec![list, index],
        lowerer.elem_ty(elem),
        true,
    );
    let (value, ty) = lowerer.narrow_read_elem(value, elem);
    (lowerer.box_if_value(value, ty), ty)
}

/// Logical element type for a scalar array read through the runtime ABI.
pub(super) fn array_scalar_ty(dtype: Dtype) -> Ty {
    match dtype {
        Dtype::Bool => Ty::I1,
        Dtype::Uint8 => Ty::U8,
        Dtype::U16 => Ty::U16,
        Dtype::U32 => Ty::U32,
        Dtype::U64 => Ty::U64,
        Dtype::Complex => Ty::Complex,
        _ => dtype.storage_ty(),
    }
}

/// Select one field of a homogeneous fixed tuple, after checking the index.
pub(super) fn fixed_tuple_element(
    lowerer: &mut FnLower,
    tuple: Value,
    sid: u32,
    ty: Ty,
    index: Value,
    len: usize,
) -> Value {
    let dest = lowerer.entry_alloca(ty);
    let done = lowerer.new_block();
    tuple_probe(lowerer, tuple, sid, ty, index, 0..len, dest, done);
    lowerer.position(done);
    lowerer.load(dest, ty)
}

// A fixed tuple has no dynamic field instruction. Select a field directly from
// the original aggregate using a balanced decision tree.
#[allow(clippy::too_many_arguments)]
fn tuple_probe(
    lowerer: &mut FnLower,
    tuple: Value,
    sid: u32,
    ty: Ty,
    index: Value,
    fields: std::ops::Range<usize>,
    dest: Value,
    done: BlockId,
) {
    if fields.len() == 1 {
        let value = lowerer.field_get(tuple, sid, fields.start as u32, ty);
        lowerer.store(dest, value);
        lowerer.set_term(Term::Br(done));
        return;
    }
    let split = fields.start + fields.len() / 2;
    let midpoint = lowerer.iconst(Ty::I64, split as i64);
    let left = lowerer.new_value(Ty::I1);
    lowerer.emit(Inst::ICmp {
        dest: left,
        pred: CmpPred::Lt,
        lhs: index,
        rhs: midpoint,
    });
    let earlier = lowerer.new_block();
    let later = lowerer.new_block();
    lowerer.set_term(Term::BrIf {
        cond: left,
        then_bb: earlier,
        else_bb: later,
    });
    lowerer.position(earlier);
    tuple_probe(
        lowerer,
        tuple,
        sid,
        ty,
        index,
        fields.start..split,
        dest,
        done,
    );
    lowerer.position(later);
    tuple_probe(
        lowerer,
        tuple,
        sid,
        ty,
        index,
        split..fields.end,
        dest,
        done,
    );
}

/// Resolve the prelude `LineReader` struct id (injected by the parser's prelude
/// whenever the surface is used). Shared by `io.lines` / `fs.open_reader`.
fn line_reader_sid(lowerer: &FnLower) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get("LineReader")
        .copied()
        .ok_or_else(|| err("LineReader struct unavailable (built-in prelude missing)"))
}

/// Wrap a buffered reader handle `h` in a freshly-constructed prelude
/// `LineReader` (field 0 = `_h`) — the iterable returned by `io.lines(reader)`
/// and `fs.open_reader(path)` (#1031, D-0223). The handle is rooted by the new
/// struct, which then drives the D-0048 iterator protocol via `LineReader`'s
/// `__next__` (one `io.readline` per step).
pub(super) fn line_reader_wrap(lowerer: &mut FnLower, h: Value) -> Result<(Value, Ty), LowerError> {
    let sid = line_reader_sid(lowerer)?;
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: h,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// Resolve a prelude struct id by name (the user may have shadowed it, but the
/// prelude injects it whenever the triggering surface is referenced).
pub(super) fn prelude_sid(lowerer: &FnLower, name: &str) -> Result<u32, LowerError> {
    lowerer.ctx.ids.get(name).copied().ok_or_else(|| {
        err(format!(
            "{name} struct unavailable (built-in prelude missing)"
        ))
    })
}

/// Lower `io.writer(fd)` (#1071, D-0240): allocate a fresh buffered-writer handle
/// via `zap_io_writer_new(fd)` and wrap it in a freshly-constructed prelude
/// `Writer` (field 0 = `_h`). The constructor validates the descriptor (#1800:
/// a closed fd raises OSError, a read-only one io.UnsupportedOperation), so it
/// is a throwing call. The new struct roots the handle.
pub(super) fn writer_new_wrap(lowerer: &mut FnLower, fd: Value) -> Result<(Value, Ty), LowerError> {
    let handle = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(handle), "zap_io_writer_new", vec![fd]);
    let sid = prelude_sid(lowerer, "Writer")?;
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: handle,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// Lower each argument expression: integer arguments (fds, counts) are coerced
/// to `i64`; reference arguments (`str`, `list`) pass through as their pointer
/// value. The backing runtime symbols take `i64`/`ptr` words accordingly.
pub(super) fn lower_args(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
) -> Result<Vec<Value>, LowerError> {
    let mut out = Vec::with_capacity(args.len());
    for a in args {
        let (v, vt) = lowerer.expr(&a.value)?;
        let v = match vt {
            Ty::I1 | Ty::I8 | Ty::I16 | Ty::I32 | Ty::Char | Ty::I64 => {
                lowerer.coerce(v, vt, Ty::I64)
            }
            _ => v,
        };
        out.push(v);
    }
    Ok(out)
}

/// Build an empty `str` constant value, used to pad an omitted optional string
/// argument so a fixed-arity runtime symbol always receives its full word list
/// (e.g. the optional `capath`/`keyfile` of the `tls` context loaders, #560).
pub(super) fn empty_str(lowerer: &mut FnLower) -> Value {
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest: d,
        bytes: Vec::new(),
    });
    d
}

/// Emit a value-returning runtime call (`throwing` when it may raise).
pub(super) fn call_ret(
    lowerer: &mut FnLower,
    func: &str,
    args: Vec<Value>,
    ret: Ty,
    throwing: bool,
) -> (Value, Ty) {
    let d = lowerer.new_value(ret);
    if throwing {
        lowerer.throwing_call(Some(d), func, args);
    } else {
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: func.to_string(),
            args,
        });
    }
    (d, ret)
}

/// Emit an infallible runtime call returning a C `int64_t` boolean, normalized
/// to an `i1` (`word != 0`) — the same shape `in`/membership lowering uses.
pub(super) fn call_bool(lowerer: &mut FnLower, func: &str, args: Vec<Value>) -> (Value, Ty) {
    let word = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(word),
        func: func.to_string(),
        args,
    });
    bool_from_word(lowerer, word)
}

pub(super) fn call_bool_throwing(
    lowerer: &mut FnLower,
    func: &str,
    args: Vec<Value>,
) -> (Value, Ty) {
    let word = lowerer.new_value(Ty::I64);
    lowerer.throwing_call(Some(word), func, args);
    bool_from_word(lowerer, word)
}

fn bool_from_word(lowerer: &mut FnLower, word: Value) -> (Value, Ty) {
    let zero = lowerer.iconst(Ty::I64, 0);
    let d = lowerer.new_value(Ty::I1);
    lowerer.emit(Inst::ICmp {
        dest: d,
        pred: CmpPred::Ne,
        lhs: word,
        rhs: zero,
    });
    (d, Ty::I1)
}

/// Emit a statement-position runtime call (no result), yielding a throwaway
/// `i32 0` so the call expression still has a value.
pub(super) fn call_void(
    lowerer: &mut FnLower,
    func: &str,
    args: Vec<Value>,
    throwing: bool,
) -> (Value, Ty) {
    if throwing {
        lowerer.throwing_call(None, func, args);
    } else {
        lowerer.emit(Inst::Call {
            dest: None,
            func: func.to_string(),
            args,
        });
    }
    (lowerer.iconst(Ty::I32, 0), Ty::I32)
}

/// Present a binary buffer in the existing ZapStr ABI. A bytesview is a
/// (base, offset, length) aggregate and a bytearray owns a separate buffer.
pub(super) fn lower_zapstr_data(
    lowerer: &mut FnLower,
    arg: &ast::Arg,
) -> Result<Value, LowerError> {
    let (data, ty) = lowerer.expr(&arg.value)?;
    let (func, args) = match ty {
        Ty::Struct(sid) if lowerer.is_bytesview_sid(sid) => {
            let (base, off, len) = lowerer.view_fields(data, sid);
            ("zap_strview_to_str", vec![base, off, len])
        }
        Ty::ByteArray => ("zap_bytearray_to_bytes", vec![data]),
        Ty::Ptr | Ty::Bytes => return Ok(data),
        _ => return Err(err("invalid binary buffer representation")),
    };
    Ok(call_ret(lowerer, func, args, Ty::Bytes, false).0)
}

/// Assemble a two-field tuple value `(a: at, b: bt)`.
pub(super) fn build_pair(lowerer: &mut FnLower, a: Value, at: Ty, b: Value, bt: Ty) -> (Value, Ty) {
    let sid = lowerer.ctx.tuples.borrow_mut().intern(vec![at, bt]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: a,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: b,
    });
    (dest, Ty::Struct(sid))
}

/// Wrap an opaque handle `h` in a freshly constructed prelude struct `name`
/// whose field 0 is the handle (`StdStream`, `StringIO`, `BytesIO`, … — #1805,
/// #1809, #1811). The new struct roots the handle.
pub(super) fn wrap_handle(
    lowerer: &mut FnLower,
    name: &str,
    h: Value,
) -> Result<(Value, Ty), LowerError> {
    let sid = prelude_sid(lowerer, name)?;
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: h,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// The opaque handle behind a stream argument (#1805): a prelude stream struct
/// (`LineReader`, `StdStream`, …) carries it in field 0; a raw handle value is
/// already the handle.
pub(super) fn stream_handle(lowerer: &mut FnLower, v: Value, t: Ty) -> Value {
    if let Ty::Struct(sid) = t {
        let h = lowerer.new_value(Ty::Bytes);
        lowerer.emit(Inst::FieldGet {
            dest: h,
            base: v,
            sid,
            idx: 0,
        });
        h
    } else {
        v
    }
}
