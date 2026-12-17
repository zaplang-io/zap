//! `json` module — lowering facet (ticket #100/#131, D-0059).
//!
//! `json.loads(s)` / `json.dumps(v)` lower to the Zap prelude builders
//! `__json_loads` / `__json_dumps` (which construct/walk the `JsonValue` tree via
//! ordinary enum/list/dict ops, keeping layout knowledge out of the runtime).
//! The internal `json._lex_*` cursor primitives and the `dumps` helpers
//! (`_escape`/`_obj_keys`/`_join`, plus integer/float formatting) lower to the
//! `zap_json_*` C runtime in `zaprt.c`. `str`/`bytes`/cursor-handle/list values
//! are all pointers.

use zapc_syntax::ast;

use super::support::{call_ret, call_void, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "json",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // json.loads(s) -> JsonValue: call the prelude tree builder, whose result
    // type is the compiler-known `JsonValue` enum struct.
    if method == "loads" {
        let sid = lowerer
            .ctx
            .ids
            .get("JsonValue")
            .copied()
            .ok_or_else(|| err("JsonValue unavailable (built-in prelude missing)"))?;
        let s = lower_json_input(lowerer, &args[0].value)?;
        let d = lowerer.new_value(Ty::Struct(sid));
        // `json.loads(s)` → the default builder (fractions become lossy
        // `Float`); `json.loads(s, parse_float="decimal")` → the parse-hook
        // builder that threads the carrier tag so a fraction decodes to an exact
        // `Decimal` (#1806). The seam binder guarantees arg order; a 2-arg call
        // routes to `__json_loads_pf`.
        if args.len() == 2 {
            let (pf, _) = lowerer.expr(&args[1].value)?;
            lowerer.throwing_call(Some(d), "__json_loads_pf", vec![s, pf]);
        } else {
            lowerer.throwing_call(Some(d), "__json_loads", vec![s]);
        }
        return Ok(Some((d, Ty::Struct(sid))));
    }
    // json.scan(s) -> JsonScanner: a prelude struct holding the tokenizer cursor;
    // its __iter__/__next__ (D-0048) pull tokens. Construct it here.
    if method == "scan" {
        let s = lower_json_input(lowerer, &args[0].value)?;
        let sid = lowerer
            .ctx
            .ids
            .get("JsonScanner")
            .copied()
            .ok_or_else(|| err("JsonScanner unavailable (built-in prelude missing)"))?;
        // Reuse the shared `_lex_new` cursor-construction lowering so the
        // throwing contract (validate-or-raise) lives in exactly one place.
        let (cur, _) = call_ret(lowerer, "zap_json_lex_new", vec![s], Ty::Ptr, true);
        let d = lowerer.new_value(Ty::Struct(sid));
        lowerer.emit(Inst::StructNew { dest: d, sid });
        lowerer.emit(Inst::FieldSet {
            base: d,
            sid,
            idx: 0,
            val: cur,
        });
        return Ok(Some((d, Ty::Struct(sid))));
    }
    if method == "raw_decode" {
        let (s, _) = lowerer.expr(&args[0].value)?;
        let idx = if let Some(arg) = args.get(1) {
            let (v, ty) = lowerer.expr(&arg.value)?;
            lowerer.widen_int_to_i64(v, &ty)
        } else {
            lowerer.iconst(Ty::I64, 0)
        };
        let parse_float = lower_parse_float(lowerer, args.get(2))?;
        let sid = lowerer.sigs["__json_raw_decode"].1;
        return Ok(Some(call_ret(
            lowerer,
            "__json_raw_decode",
            vec![s, idx, parse_float],
            sid,
            true,
        )));
    }
    if method == "load" {
        let (fp, ty) = lowerer.expr(&args[0].value)?;
        let func = match ty {
            Ty::Bytes => "__json_load_reader",
            Ty::Struct(sid) if lowerer.ctx.ids.get("File") == Some(&sid) => "__json_load_file",
            Ty::Struct(sid) if lowerer.ctx.ids.get("TempFile") == Some(&sid) => "__json_load_temp",
            Ty::Struct(sid) if lowerer.ctx.ids.get("LineReader") == Some(&sid) => {
                "__json_load_lines"
            }
            // #2509: the in-memory streams are prelude structs, told apart by
            // their struct id like File.
            Ty::Struct(sid) if lowerer.ctx.ids.get("StringIO") == Some(&sid) => "__json_load_sio",
            Ty::Struct(sid) if lowerer.ctx.ids.get("BytesIO") == Some(&sid) => "__json_load_bio",
            _ => return Err(err("invalid json.load stream")),
        };
        let ret = lowerer.sigs[func].1;
        let parse_float = lower_parse_float(lowerer, args.get(1))?;
        return Ok(Some(call_ret(
            lowerer,
            func,
            vec![fp, parse_float],
            ret,
            true,
        )));
    }
    if method == "dump" {
        let value = lower_json_value(lowerer, &args[0].value)?;
        let (fp, ty) = lowerer.expr(&args[1].value)?;
        let func = match ty {
            Ty::Struct(sid) if lowerer.ctx.ids.get("File") == Some(&sid) => "__json_write_file",
            Ty::Struct(sid) if lowerer.ctx.ids.get("TempFile") == Some(&sid) => "__json_write_temp",
            Ty::Struct(sid) if lowerer.ctx.ids.get("Writer") == Some(&sid) => "__json_write_buffer",
            Ty::Struct(sid) if lowerer.ctx.ids.get("StringIO") == Some(&sid) => "__json_write_sio",
            _ => return Err(err("invalid json.dump stream")),
        };
        let (text, _) = lower_dump(lowerer, value, &args[2..])?;
        return Ok(Some(call_void(lowerer, func, vec![fp, text], true)));
    }
    if method == "dumps" {
        let value = lower_json_value(lowerer, &args[0].value)?;
        let result = lower_dump(lowerer, value, &args[1..])?;
        return Ok(Some(result));
    }
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // Tokenizer cursor primitives.
        // The lexer cursor handle is an opaque GC pointer sema types as `bytes`;
        // the IR agrees (`Ty::Bytes`) for sema/IR type consistency now that
        // `bytes`/`str` are distinct `Elem` kinds (#1074, D-0241).
        "_lex_new" => call_ret(lowerer, "zap_json_lex_new", a, Ty::Bytes, true),
        "_lex_prefix" => call_ret(lowerer, "zap_json_lex_prefix", a, Ty::Bytes, true),
        "_lex_end" => call_ret(lowerer, "zap_json_lex_end", a, Ty::I64, false),
        "_lex_next" => call_ret(lowerer, "zap_json_lex_next", a, Ty::I64, false),
        "_lex_int" => call_ret(lowerer, "zap_json_lex_int", a, Ty::I64, false),
        "_lex_float" => call_ret(lowerer, "zap_json_lex_float", a, Ty::F64, false),
        "_lex_str" => call_ret(lowerer, "zap_json_lex_str", a, Ty::Ptr, false),
        "_lex_num" => call_ret(lowerer, "zap_json_lex_num", a, Ty::Ptr, false),
        // dumps helpers.
        "_escape" => call_ret(lowerer, "zap_json_escape", a, Ty::Ptr, false),
        "_escape_fmt" => {
            let ascii = lowerer.coerce(a[1], Ty::I1, Ty::I64);
            call_ret(
                lowerer,
                "zap_json_escape_fmt",
                vec![a[0], ascii],
                Ty::Ptr,
                false,
            )
        }
        "_i64_str" => call_ret(lowerer, "zap_i64_to_str", a, Ty::Ptr, false),
        "_f64_str" => call_ret(lowerer, "zap_f64_to_str", a, Ty::Ptr, false),
        "_obj_keys" => call_ret(lowerer, "zap_dict_keys", a, Ty::List(Elem::Ptr), false),
        "_join" => call_ret(lowerer, "zap_json_join", a, Ty::Ptr, false),
        _ => return Ok(None),
    }))
}

/// What `json.dump` / `json.dumps` serializes: a `JsonValue` for the DOM
/// writer, or the `__JsonText` the monomorphizer built for a native value.
#[derive(Clone, Copy)]
enum DumpInput {
    Dom(Value),
    Text(Value),
}

/// Lower the value argument of `json.dump` / `json.dumps`. The monomorphizer
/// has already encoded every statically typed native value as `__JsonText`, so
/// the value must now be that or a `JsonValue`. A value whose type the
/// monomorphizer could not determine is rejected here rather than passed to
/// the writer as the wrong object.
fn lower_json_value(lowerer: &mut FnLower, expr: &ast::Expr) -> Result<DumpInput, LowerError> {
    let (value, ty) = lowerer.expr(expr)?;
    let json_value = lowerer.ctx.ids.get("JsonValue").copied();
    let json_text = lowerer.ctx.ids.get("__JsonText").copied();
    match ty {
        Ty::Struct(sid) if Some(sid) == json_value => Ok(DumpInput::Dom(value)),
        Ty::Struct(sid) if Some(sid) == json_text => Ok(DumpInput::Text(value)),
        _ => {
            let mut e = err(
                "json.dumps: cannot determine the static type of this value; assign it to a typed variable first",
            );
            e.span = Some(crate::lower::expr_span(expr));
            Err(e)
        }
    }
}

fn lower_dump(
    lowerer: &mut FnLower,
    input: DumpInput,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let (value, writer) = match input {
        DumpInput::Dom(value) => (value, "__json_dumps_fmt"),
        DumpInput::Text(value) => (value, "__json_dumps_text"),
    };
    if args.is_empty() && matches!(input, DumpInput::Dom(_)) {
        return Ok(call_ret(
            lowerer,
            "__json_dumps",
            vec![value],
            Ty::Ptr,
            true,
        ));
    }
    let arg = |i| {
        args.get(i)
            .filter(|a: &&ast::Arg| !matches!(a.value, ast::Expr::None(_)))
    };
    let (pretty, indent) = match arg(0) {
        None => (false, lowerer.strconst("")),
        Some(indent) => {
            let (v, ty) = lowerer.expr(&indent.value)?;
            let text = if ty == Ty::Ptr {
                v
            } else {
                let width = lowerer.widen_int_to_i64(v, &ty);
                call_ret(lowerer, "__json_indent", vec![width], Ty::Ptr, true).0
            };
            (true, text)
        }
    };
    let (item, key) = match arg(1) {
        None => (
            lowerer.strconst(","),
            lowerer.strconst(if pretty { ": " } else { ":" }),
        ),
        Some(separators) => {
            let (base, Ty::Struct(sid)) = lowerer.expr(&separators.value)? else {
                return Err(err("json separators must be a pair of strings"));
            };
            let item = lowerer.new_value(Ty::Ptr);
            let key = lowerer.new_value(Ty::Ptr);
            for (idx, dest) in [(0, item), (1, key)] {
                lowerer.emit(Inst::FieldGet {
                    dest,
                    base,
                    sid,
                    idx,
                });
            }
            (item, key)
        }
    };
    let sort = match arg(2) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => lowerer.iconst(Ty::I1, 0),
    };
    let ascii = match arg(3) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => lowerer.iconst(Ty::I1, 0),
    };
    let pretty = lowerer.iconst(Ty::I1, i64::from(pretty));
    Ok(call_ret(
        lowerer,
        writer,
        vec![value, pretty, indent, item, key, sort, ascii],
        Ty::Ptr,
        true,
    ))
}

fn lower_parse_float(lowerer: &mut FnLower, arg: Option<&ast::Arg>) -> Result<Value, LowerError> {
    match arg {
        Some(arg) => Ok(lowerer.expr(&arg.value)?.0),
        None => Ok(lowerer.strconst("float")),
    }
}

fn lower_json_input(lowerer: &mut FnLower, expr: &ast::Expr) -> Result<Value, LowerError> {
    let (mut data, ty) = lowerer.expr(expr)?;
    if ty == Ty::ByteArray {
        data = call_ret(
            lowerer,
            "zap_bytearray_to_bytes",
            vec![data],
            Ty::Bytes,
            false,
        )
        .0;
    }
    if matches!(ty, Ty::Bytes | Ty::ByteArray) {
        data = call_ret(lowerer, "zap_json_byte_input", vec![data], Ty::Bytes, false).0;
    }
    Ok(data)
}
