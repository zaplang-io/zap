//! `zlib` module — lowering facet (tickets #106, #2100, D-0056/D-0060).
//!
//! Emits the backing `zap_zlib_*` runtime calls (implemented in `zlib.inc.c`
//! over the system zlib). `str`/`bytes` values are already `Ty::Ptr` (a
//! `ZapStr*`), so a data argument passes straight through; `compress` /
//! `decompress` and the streaming byte results are typed **`Ty::Bytes`** (#2101)
//! so inferred locals take the binary path (length in bytes, `int` indexing,
//! `bytes` slicing/comparison, `.hex()`/`.decode()`), not the `str` path.
//!
//! Fallible calls (a corrupt / truncated stream, a bad level or window, OOM)
//! are emitted with [`FnLower::throwing_call`] so an enclosing `try` catches the
//! `zlib.error` / `MemoryError` they raise (#2102). The streaming objects
//! (`compressobj` / `decompressobj`, #2104) delegate to the prelude free
//! functions `__zlib_compressobj` / `__zlib_decompressobj`, which build the
//! prelude `Compress` / `Decompress` structs around a GC-finalized handle.

use zapc_syntax::ast;

use super::support::empty_str;
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "zlib",
    lower,
};

/// Module constants (`zlib.NAME`, #2103). The integer constants are the fixed
/// zlib API values, lowered to compile-time immediates (the `os` precedent); the
/// two version strings are build/run-time dependent, so they lower to a runtime
/// call rather than a literal. Registered in `super::CONST_MODULES`; keep in step
/// with the sema twin's name set.
pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "zlib",
    lower: const_lower,
};

fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    let v: i64 = match name {
        "MAX_WBITS" => 15,
        "DEF_MEM_LEVEL" => 8,
        "DEF_BUF_SIZE" => 16384,
        "DEFLATED" => 8,
        "Z_NO_COMPRESSION" => 0,
        "Z_BEST_SPEED" => 1,
        "Z_BEST_COMPRESSION" => 9,
        "Z_DEFAULT_COMPRESSION" => -1,
        "Z_DEFAULT_STRATEGY" => 0,
        "Z_FILTERED" => 1,
        "Z_HUFFMAN_ONLY" => 2,
        "Z_RLE" => 3,
        "Z_FIXED" => 4,
        "Z_NO_FLUSH" => 0,
        "Z_PARTIAL_FLUSH" => 1,
        "Z_SYNC_FLUSH" => 2,
        "Z_FULL_FLUSH" => 3,
        "Z_FINISH" => 4,
        "Z_BLOCK" => 5,
        "Z_TREES" => 6,
        // Build/run-time version strings: emit a runtime read, not a literal.
        "ZLIB_VERSION" | "ZLIB_RUNTIME_VERSION" => {
            let func = if name == "ZLIB_VERSION" {
                "zap_zlib_version"
            } else {
                "zap_zlib_runtime_version"
            };
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: func.to_string(),
                args: vec![],
            });
            return Some((d, Ty::Ptr));
        }
        _ => return None,
    };
    Some((lowerer.iconst(Ty::I64, v), Ty::I64))
}

/// zlib's `Z_DEFAULT_COMPRESSION`: let the library pick its default level (6).
const DEFAULT_LEVEL: i64 = -1;
/// `MAX_WBITS` — the default window (a full zlib wrapper).
const DEFAULT_WBITS: i64 = 15;
/// `DEF_BUF_SIZE` — CPython's default initial output buffer for `decompress`.
const DEFAULT_BUFSIZE: i64 = 16384;

/// Lower an optional interior/trailing `i64` argument at `idx`, defaulting to
/// `default` when the caller omitted it (the seam binder fills interior holes;
/// trailing omissions are filled here).
fn int_or(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    idx: usize,
    default: i64,
) -> Result<Value, LowerError> {
    match args.get(idx) {
        Some(a) => {
            let (v, vt) = lowerer.expr(&a.value)?;
            Ok(lowerer.convert(v, vt, Ty::I64))
        }
        None => Ok(lowerer.iconst(Ty::I64, default)),
    }
}

/// Compression levels must remain in range even for unsigned 64-bit arguments.
pub(super) fn checked_int(
    lowerer: &mut FnLower,
    arg: &ast::Arg,
) -> Result<Value, LowerError> {
    let (value, ty) = lowerer.expr(&arg.value)?;
    if ty == Ty::U64 {
        let big = lowerer.coerce(value, ty, Ty::Bigint);
        Ok(lowerer.convert(big, Ty::Bigint, Ty::I64))
    } else {
        Ok(lowerer.convert(value, ty, Ty::I64))
    }
}

fn level_or_default(lowerer: &mut FnLower, arg: Option<&ast::Arg>) -> Result<Value, LowerError> {
    match arg {
        Some(arg) => checked_int(lowerer, arg),
        None => Ok(lowerer.iconst(Ty::I64, DEFAULT_LEVEL)),
    }
}

/// Lower an optional trailing `bytes`/`str` argument (e.g. a preset dictionary),
/// defaulting to an empty buffer when omitted.
fn data_or_empty(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
    idx: usize,
) -> Result<Value, LowerError> {
    match args.get(idx) {
        Some(a) => lower_zapstr_data(lowerer, a),
        None => Ok(empty_str(lowerer)),
    }
}

/// Lower `module.compress(data, level?)` -> `func(data, level)` for the `gzip`
/// two-argument signature. Returns a `bytes` pointer (#2101) via a throwing call
/// (#2102). `zlib.compress` has its own three-argument `wbits` form below.
pub(super) fn lower_compress(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    if args.is_empty() || args.len() > 2 {
        return Err(err("compress takes one or two arguments"));
    }
    let data = lower_zapstr_data(lowerer, &args[0])?;
    let level = level_or_default(lowerer, args.get(1))?;
    let d = lowerer.new_value(Ty::Bytes);
    lowerer.throwing_call(Some(d), func, vec![data, level]);
    Ok((d, Ty::Bytes))
}

/// Lower `module.decompress(data)` -> `func(data)` for the `gzip` single-argument
/// signature. Returns a `bytes` pointer (#2101) via a throwing call (#2102).
pub(super) fn lower_decompress(
    lowerer: &mut FnLower,
    func: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    if args.len() != 1 {
        return Err(err("decompress takes exactly one argument"));
    }
    let data = lower_zapstr_data(lowerer, &args[0])?;
    let d = lowerer.new_value(Ty::Bytes);
    lowerer.throwing_call(Some(d), func, vec![data]);
    Ok((d, Ty::Bytes))
}

/// Build a prelude struct (`Compress` / `Decompress`) by delegating to its
/// prelude factory free function (the `argparse.ArgumentParser` pattern). The
/// factory may raise (`zlib.error` on a bad init), so the call is throwing.
fn lower_obj_factory(
    lowerer: &mut FnLower,
    struct_name: &str,
    factory: &str,
    factory_args: Vec<Value>,
) -> Result<(Value, Ty), LowerError> {
    let sid = lowerer.ctx.ids.get(struct_name).copied().ok_or_else(|| {
        err(format!(
            "{struct_name} unavailable (built-in prelude missing)"
        ))
    })?;
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.throwing_call(Some(dest), factory, factory_args);
    Ok((dest, Ty::Struct(sid)))
}

/// Emit a value-returning runtime call whose byte result is `Ty::Bytes`.
fn bytes_call(lowerer: &mut FnLower, func: &str, args: Vec<Value>, throwing: bool) -> (Value, Ty) {
    let d = lowerer.new_value(Ty::Bytes);
    if throwing {
        lowerer.throwing_call(Some(d), func, args);
    } else {
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: func.to_string(),
            args,
        });
    }
    (d, Ty::Bytes)
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    Ok(Some(match method {
        // zlib.compress(data, level?, wbits?) -> bytes.
        "compress" => {
            if args.is_empty() || args.len() > 3 {
                return Err(err("zlib.compress takes 1 to 3 arguments"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let level = level_or_default(lowerer, args.get(1))?;
            let wbits = int_or(lowerer, args, 2, DEFAULT_WBITS)?;
            bytes_call(lowerer, "zap_zlib_compress", vec![data, level, wbits], true)
        }
        // zlib.decompress(data, wbits?, bufsize?) -> bytes.
        "decompress" => {
            if args.is_empty() || args.len() > 3 {
                return Err(err("zlib.decompress takes 1 to 3 arguments"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let wbits = int_or(lowerer, args, 1, DEFAULT_WBITS)?;
            let bufsize = int_or(lowerer, args, 2, DEFAULT_BUFSIZE)?;
            bytes_call(
                lowerer,
                "zap_zlib_decompress",
                vec![data, wbits, bufsize],
                true,
            )
        }
        // crc32 / adler32(data, value?) -> i64 checksum (non-throwing).
        "crc32" | "adler32" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("zlib.crc32/adler32 takes 1 or 2 arguments"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let default = if method == "adler32" { 1 } else { 0 };
            let value = int_or(lowerer, args, 1, default)?;
            let func = if method == "crc32" {
                "zap_zlib_crc32"
            } else {
                "zap_zlib_adler32"
            };
            let d = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: func.to_string(),
                args: vec![data, value],
            });
            (d, Ty::I64)
        }
        // crc32_combine / adler32_combine(a, b, len2) -> i64 (non-throwing).
        "crc32_combine" | "adler32_combine" => {
            if args.len() != 3 {
                return Err(err("zlib.*_combine takes exactly 3 arguments"));
            }
            let a = int_or(lowerer, args, 0, 0)?;
            let b = int_or(lowerer, args, 1, 0)?;
            let len2 = int_or(lowerer, args, 2, 0)?;
            let func = if method == "crc32_combine" {
                "zap_zlib_crc32_combine"
            } else {
                "zap_zlib_adler32_combine"
            };
            let d = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(d),
                func: func.to_string(),
                args: vec![a, b, len2],
            });
            (d, Ty::I64)
        }
        // zlib.compressobj(level?, method?, wbits?, memLevel?, strategy?, zdict?)
        // -> Compress, via the prelude factory `__zlib_compressobj`.
        "compressobj" => {
            if args.len() > 6 {
                return Err(err("zlib.compressobj takes at most 6 arguments"));
            }
            let level = level_or_default(lowerer, args.first())?;
            let cmethod = int_or(lowerer, args, 1, 8 /* DEFLATED */)?;
            let wbits = int_or(lowerer, args, 2, DEFAULT_WBITS)?;
            let mem_level = int_or(lowerer, args, 3, 8 /* DEF_MEM_LEVEL */)?;
            let strategy = int_or(lowerer, args, 4, 0 /* Z_DEFAULT_STRATEGY */)?;
            let zdict = data_or_empty(lowerer, args, 5)?;
            lower_obj_factory(
                lowerer,
                "Compress",
                "__zlib_compressobj",
                vec![level, cmethod, wbits, mem_level, strategy, zdict],
            )?
        }
        // zlib.decompressobj(wbits?, zdict?) -> Decompress, via `__zlib_decompressobj`.
        "decompressobj" => {
            if args.len() > 2 {
                return Err(err("zlib.decompressobj takes at most 2 arguments"));
            }
            let wbits = int_or(lowerer, args, 0, DEFAULT_WBITS)?;
            let zdict = data_or_empty(lowerer, args, 1)?;
            lower_obj_factory(
                lowerer,
                "Decompress",
                "__zlib_decompressobj",
                vec![wbits, zdict],
            )?
        }
        // --- internal streaming seam helpers (positional; prelude-only) --------
        "_compressobj_new" => {
            if args.len() != 6 {
                return Err(err("zlib._compressobj_new takes 6 arguments"));
            }
            let level = level_or_default(lowerer, args.first())?;
            let cmethod = int_or(lowerer, args, 1, 8)?;
            let wbits = int_or(lowerer, args, 2, DEFAULT_WBITS)?;
            let mem_level = int_or(lowerer, args, 3, 8)?;
            let strategy = int_or(lowerer, args, 4, 0)?;
            let zdict = lower_zapstr_data(lowerer, &args[5])?;
            bytes_call(
                lowerer,
                "zap_zlib_compressobj_new",
                vec![level, cmethod, wbits, mem_level, strategy, zdict],
                true,
            )
        }
        "_decompressobj_new" => {
            if args.len() != 2 {
                return Err(err("zlib._decompressobj_new takes 2 arguments"));
            }
            let wbits = int_or(lowerer, args, 0, DEFAULT_WBITS)?;
            let zdict = lower_zapstr_data(lowerer, &args[1])?;
            bytes_call(
                lowerer,
                "zap_zlib_decompressobj_new",
                vec![wbits, zdict],
                true,
            )
        }
        "_compressobj_compress" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            let data = lower_zapstr_data(lowerer, &args[1])?;
            bytes_call(
                lowerer,
                "zap_zlib_compressobj_compress",
                vec![h, data],
                true,
            )
        }
        "_compressobj_flush" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            let mode = int_or(lowerer, args, 1, 4 /* Z_FINISH */)?;
            bytes_call(lowerer, "zap_zlib_compressobj_flush", vec![h, mode], true)
        }
        "_compressobj_copy" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            bytes_call(lowerer, "zap_zlib_compressobj_copy", vec![h], true)
        }
        "_decompressobj_decompress" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            let data = lower_zapstr_data(lowerer, &args[1])?;
            let max_length = int_or(lowerer, args, 2, 0)?;
            bytes_call(
                lowerer,
                "zap_zlib_decompressobj_decompress",
                vec![h, data, max_length],
                true,
            )
        }
        "_decompressobj_flush" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            let length = int_or(lowerer, args, 1, 0)?;
            bytes_call(
                lowerer,
                "zap_zlib_decompressobj_flush",
                vec![h, length],
                true,
            )
        }
        "_decompressobj_copy" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            bytes_call(lowerer, "zap_zlib_decompressobj_copy", vec![h], true)
        }
        "_decompressobj_unused_data" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            bytes_call(
                lowerer,
                "zap_zlib_decompressobj_unused_data",
                vec![h],
                false,
            )
        }
        "_decompressobj_unconsumed_tail" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            bytes_call(
                lowerer,
                "zap_zlib_decompressobj_unconsumed_tail",
                vec![h],
                false,
            )
        }
        "_decompressobj_eof" => {
            let (h, _) = lowerer.expr(&args[0].value)?;
            // C int64 boolean normalized to an i1 (word != 0).
            let word = lowerer.new_value(Ty::I64);
            lowerer.emit(Inst::Call {
                dest: Some(word),
                func: "zap_zlib_decompressobj_eof".to_string(),
                args: vec![h],
            });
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
        _ => return Ok(None),
    }))
}
