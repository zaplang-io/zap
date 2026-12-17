//! `zlib` module — sema facet (tickets #106, #2100, D-0056/D-0060).
//!
//! DEFLATE compression. The default wrapper is zlib (RFC 1950, Adler-32); a
//! `wbits` argument selects raw DEFLATE, the gzip wrapper, header-window and
//! auto-detect (#2103). Backed by the system zlib (`-lz`). Surface (`import
//! zlib` accepted but not required, like `crypto`):
//!
//!   `zlib.compress(data: str|bytes, level?: int, wbits?: int) -> bytes`
//!   `zlib.decompress(data: str|bytes, wbits?: int, bufsize?: int) -> bytes`
//!   `zlib.crc32(data: str|bytes, value?: int) -> int`   (ISO CRC32)
//!   `zlib.adler32(data: str|bytes, value?: int) -> int` (Adler-32)
//!   `zlib.crc32_combine(crc1, crc2, len2) -> int`
//!   `zlib.adler32_combine(adler1, adler2, len2) -> int`
//!   `zlib.compressobj(...) -> Compress`   (streaming, #2104)
//!   `zlib.decompressobj(...) -> Decompress`
//!
//! plus the module constants (`MAX_WBITS`, `Z_*`, `DEFLATED`, `ZLIB_VERSION`,
//! …) via [`MODULE_CONST`]. Failing streams raise a catchable `zlib.error`
//! (#2102). `gzip` (the RFC 1952 / CRC32 framing) is the sibling module `gzip`.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::{ModuleCheck, ModuleConst};
use crate::{expr_span, Checker, Ty};
use zapc_sema_types::NativeHandleKind;

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "zlib",
    check,
};

/// Module-level constants, accessed as `zlib.NAME` (#2103). Integer constants
/// are the fixed zlib API values; `ZLIB_VERSION` / `ZLIB_RUNTIME_VERSION` are
/// the build-time / run-time library version strings. Registered in
/// `super::CONST_MODULES`; keep the name set in step with the lowering twin.
pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "zlib",
    const_ty,
};

fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "MAX_WBITS"
        | "DEF_MEM_LEVEL"
        | "DEF_BUF_SIZE"
        | "DEFLATED"
        | "Z_NO_COMPRESSION"
        | "Z_BEST_SPEED"
        | "Z_BEST_COMPRESSION"
        | "Z_DEFAULT_COMPRESSION"
        | "Z_DEFAULT_STRATEGY"
        | "Z_FILTERED"
        | "Z_HUFFMAN_ONLY"
        | "Z_RLE"
        | "Z_FIXED"
        | "Z_NO_FLUSH"
        | "Z_PARTIAL_FLUSH"
        | "Z_SYNC_FLUSH"
        | "Z_FULL_FLUSH"
        | "Z_FINISH"
        | "Z_BLOCK"
        | "Z_TREES" => Some(Ty::Int64),
        "ZLIB_VERSION" | "ZLIB_RUNTIME_VERSION" => Some(Ty::Str),
        _ => None,
    }
}

/// Type-check compression buffers and the UTF-8 str extension.
pub(super) fn expect_data(checker: &mut Checker, module: &str, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if matches!(arg.value, Expr::None(_))
        || !matches!(
            t,
            Ty::Str | Ty::Bytes | Ty::ByteArray | Ty::BytesView | Ty::Unknown
        )
    {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "{module}.{func}() expects bytes, bytearray, bytesview or str, found {}",
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

/// An integer-valued argument (`level`, `wbits`, `bufsize`, checksum `value`,
/// flush mode, …). Infers it so a wrong type is still reported.
pub(super) fn expect_int(checker: &mut Checker, module: &str, func: &str, what: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if matches!(arg.value, Expr::None(_)) || (!t.is_int() && !matches!(t, Ty::Unknown)) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "{module}.{func}() {what} must be an int, found {}",
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

/// Type-check a `module.decompress(data)` call (the single-argument form kept
/// for `gzip`). Shared by `gzip`; `zlib.decompress` has its own `wbits`/`bufsize`
/// form.
pub(super) fn check_decompress(checker: &mut Checker, module: &str, args: &[Arg], span: Span) {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "{module}.decompress(data) takes 1 argument, found {}",
                args.len()
            ),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return;
    }
    expect_data(checker, module, "decompress", &args[0]);
}

/// Arity gate shared by the internal streaming seam helpers (positional, called
/// only from the prelude objects): report a plain `ZAP4025` and still infer.
fn exact_arity(checker: &mut Checker, func: &str, args: &[Arg], n: usize, span: Span) -> bool {
    if args.len() != n {
        checker.error(
            ErrorCode::ZAP4025,
            format!("zlib.{func} takes {n} arguments, found {}", args.len()),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return false;
    }
    true
}

/// The deflate / inflate stream handles behind the prelude `Compress` /
/// `Decompress` objects (#2483): distinct opaque types, never `bytes`.
const COMPRESS: Ty = Ty::NativeHandle(NativeHandleKind::ZlibCompress);
const DECOMPRESS: Ty = Ty::NativeHandle(NativeHandleKind::ZlibDecompress);

/// The first argument of an internal streaming helper must be the stream handle
/// of the expected kind (#2483); a `bytes` value or the other kind is rejected.
fn expect_handle(checker: &mut Checker, func: &str, arg: &Arg, expected: &Ty) {
    let t = checker.infer(&arg.value);
    if &t != expected && !matches!(t, Ty::Unknown) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "zlib.{func}() expects a {}, found {}",
                expected.display(),
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The `_compressobj_*` / `_decompressobj_*` streaming primitives drive the
    // prelude `Compress` / `Decompress` objects over a raw `z_stream` handle
    // (#2483). Outside a compiler-internal (prelude-origin) body fall through to
    // `None`, so the registry reports "module 'zlib' has no function '…'", as if
    // the primitive did not exist (the json / xml / uuid convention).
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    match method {
        // zlib.compress(data, level?, wbits?) -> bytes.
        "compress" => {
            if args.is_empty() || args.len() > 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "zlib.compress(data, level?, wbits?) takes 1 to 3 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "zlib", "compress", &args[0]);
                if let Some(level) = args.get(1) {
                    expect_int(checker, "zlib", "compress", "level", level);
                }
                if let Some(wbits) = args.get(2) {
                    expect_int(checker, "zlib", "compress", "wbits", wbits);
                }
            }
            Some(Ty::Bytes)
        }
        // zlib.decompress(data, wbits?, bufsize?) -> bytes.
        "decompress" => {
            if args.is_empty() || args.len() > 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "zlib.decompress(data, wbits?, bufsize?) takes 1 to 3 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "zlib", "decompress", &args[0]);
                if let Some(wbits) = args.get(1) {
                    expect_int(checker, "zlib", "decompress", "wbits", wbits);
                }
                if let Some(bufsize) = args.get(2) {
                    expect_int(checker, "zlib", "decompress", "bufsize", bufsize);
                }
            }
            Some(Ty::Bytes)
        }
        // zlib.crc32(data, value?) / zlib.adler32(data, value?) -> int, the
        // running checksum of `data` from the given (or standard) start value.
        "crc32" | "adler32" => {
            if args.is_empty() || args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "zlib.{method}(data, value?) takes 1 or 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "zlib", method, &args[0]);
                if let Some(value) = args.get(1) {
                    expect_int(checker, "zlib", method, "value", value);
                }
            }
            Some(Ty::Int64)
        }
        // zlib.crc32_combine(crc1, crc2, len2) / adler32_combine(...) -> int.
        "crc32_combine" | "adler32_combine" => {
            if exact_arity(checker, method, args, 3, span) {
                for (i, name) in ["crc1", "crc2", "len2"].iter().enumerate() {
                    expect_int(checker, "zlib", method, name, &args[i]);
                }
            }
            Some(Ty::Int64)
        }
        // zlib.compressobj(level?, method?, wbits?, memLevel?, strategy?, zdict?)
        // -> Compress (streaming object, #2104).
        "compressobj" => {
            if args.len() > 6 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "zlib.compressobj(...) takes at most 6 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            for (i, a) in args.iter().enumerate() {
                if i == 5 {
                    expect_data(checker, "zlib", "compressobj", a);
                } else {
                    let what = ["level", "method", "wbits", "memLevel", "strategy"][i.min(4)];
                    expect_int(checker, "zlib", "compressobj", what, a);
                }
            }
            Some(Ty::Named("Compress".to_string(), vec![]))
        }
        // zlib.decompressobj(wbits?, zdict?) -> Decompress.
        "decompressobj" => {
            if args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "zlib.decompressobj(...) takes at most 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
            }
            if let Some(w) = args.first() {
                expect_int(checker, "zlib", "decompressobj", "wbits", w);
            }
            if let Some(z) = args.get(1) {
                expect_data(checker, "zlib", "decompressobj", z);
            }
            Some(Ty::Named("Decompress".to_string(), vec![]))
        }
        // --- internal streaming seam helpers (positional; prelude-only) --------
        // Each takes the opaque stream handle (`zlib.CompressHandle` /
        // `zlib.DecompressHandle`, #2483) as the first argument.
        "_compressobj_new" => {
            if exact_arity(checker, method, args, 6, span) {
                for a in &args[..5] {
                    checker.infer(&a.value);
                }
                expect_data(checker, "zlib", method, &args[5]);
            }
            Some(COMPRESS)
        }
        "_decompressobj_new" => {
            if exact_arity(checker, method, args, 2, span) {
                checker.infer(&args[0].value);
                expect_data(checker, "zlib", method, &args[1]);
            }
            Some(DECOMPRESS)
        }
        "_compressobj_compress" | "_compressobj_flush" | "_decompressobj_flush" => {
            if exact_arity(checker, method, args, 2, span) {
                let h = if method.starts_with("_compressobj") {
                    COMPRESS
                } else {
                    DECOMPRESS
                };
                expect_handle(checker, method, &args[0], &h);
                if method == "_compressobj_compress" {
                    expect_data(checker, "zlib", method, &args[1]);
                } else {
                    expect_int(checker, "zlib", method, "mode", &args[1]);
                }
            }
            Some(Ty::Bytes)
        }
        "_decompressobj_decompress" => {
            if exact_arity(checker, method, args, 3, span) {
                expect_handle(checker, method, &args[0], &DECOMPRESS);
                expect_data(checker, "zlib", method, &args[1]);
                expect_int(checker, "zlib", method, "max_length", &args[2]);
            }
            Some(Ty::Bytes)
        }
        "_compressobj_copy" => {
            if exact_arity(checker, method, args, 1, span) {
                expect_handle(checker, method, &args[0], &COMPRESS);
            }
            Some(COMPRESS)
        }
        "_decompressobj_copy" => {
            if exact_arity(checker, method, args, 1, span) {
                expect_handle(checker, method, &args[0], &DECOMPRESS);
            }
            Some(DECOMPRESS)
        }
        "_decompressobj_unused_data" | "_decompressobj_unconsumed_tail" => {
            if exact_arity(checker, method, args, 1, span) {
                expect_handle(checker, method, &args[0], &DECOMPRESS);
            }
            Some(Ty::Bytes)
        }
        "_decompressobj_eof" => {
            if exact_arity(checker, method, args, 1, span) {
                expect_handle(checker, method, &args[0], &DECOMPRESS);
            }
            Some(Ty::Bool)
        }
        _ => None,
    }
}
