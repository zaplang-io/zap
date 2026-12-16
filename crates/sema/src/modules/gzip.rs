//! `gzip` module — sema facet (ticket #106, D-0056/D-0060).
//!
//! DEFLATE compression with the gzip wrapper (RFC 1952): a CRC32-checked stream
//! (ISO CRC32, poly 0x04C11DB7 — the gzip checksum, NOT CRC32C). Backed by the
//! system zlib (`-lz`). Shares the argument type-checking with [`zlib`](super::zlib).
//! Surface (`import gzip` accepted but not required):
//!
//!   `gzip.compress(data: str|bytes, compresslevel?: int, *, mtime?: int|None) -> bytes`
//!   `gzip.decompress(data: str|bytes) -> bytes`

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::seam_sigs::gzip_text_mode;
use zapc_syntax::span::Span;

use super::zlib::{check_decompress, expect_data, expect_int};
use super::ModuleCheck;
use crate::{expr_span, Checker, Ty};
use zapc_sema_types::NativeHandleKind;

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "gzip",
    check,
};

fn expect_string(checker: &mut Checker, method: &str, name: &str, arg: &Arg) {
    let ty = checker.infer(&arg.value);
    if !matches!(ty, Ty::Str | Ty::Unknown) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "gzip.{method}() {name} must be a str, found {}",
                ty.display()
            ),
            expr_span(&arg.value),
        );
    }
}

fn check_stream(checker: &mut Checker, ty: &Ty, arg: &Arg) {
    if !checker.coercible(ty, &Ty::Named("GzipStream".into(), vec![])) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "gzip: file object must implement GzipStream, found {}",
                ty.display()
            ),
            expr_span(&arg.value),
        );
    }
}

fn non_none(args: &[Arg], index: usize) -> Option<&Arg> {
    args.get(index)
        .filter(|arg| !matches!(arg.value, Expr::None(_)))
}

/// The streaming codec handle behind the prelude `GzipFile` (#2483): a distinct
/// opaque type, never `bytes`.
const CODEC: Ty = Ty::NativeHandle(NativeHandleKind::GzipCodec);

/// Infer every argument of an internal codec call; the first (when the call
/// takes the codec) must be a `gzip.Codec`, never a forged `bytes` (#2483).
fn check_codec_call(checker: &mut Checker, method: &str, args: &[Arg]) {
    for (i, a) in args.iter().enumerate() {
        let t = checker.infer(&a.value);
        if i == 0 && method != "_codec_new" && t != CODEC && !matches!(t, Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "gzip.{method}() expects a gzip.Codec, found {}",
                    t.display()
                ),
                expr_span(&a.value),
            );
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The `_codec_*` primitives drive the prelude `GzipFile` over a raw codec
    // handle (#2483). Outside a compiler-internal (prelude-origin) body fall
    // through to `None`: "module 'gzip' has no function '…'".
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    if method.starts_with("_codec_") {
        check_codec_call(checker, method, args);
    }
    match method {
        // gzip.compress(data, level?) -> bytes (RFC 1952, CRC32 trailer).
        "compress" => {
            if let Some(data) = args.first() {
                expect_data(checker, "gzip", method, data);
            } else {
                checker.error(ErrorCode::ZAP4025, "gzip.compress requires data", span);
            }
            if let Some(level) = args.get(1) {
                expect_int(checker, "gzip", method, "compresslevel", level);
            }
            if let Some(mtime) = args
                .get(2)
                .filter(|arg| !matches!(arg.value, Expr::None(_)))
            {
                expect_int(checker, "gzip", method, "mtime", mtime);
            }
            Some(Ty::Bytes)
        }
        // gzip.decompress(data) -> bytes.
        "decompress" => {
            check_decompress(checker, "gzip", args, span);
            Some(Ty::Bytes)
        }
        "open" => {
            if let Some(filename) = args.first() {
                let ty = checker.infer(&filename.value);
                if !matches!(ty, Ty::Str) && !matches!(filename.value, Expr::None(_)) {
                    check_stream(checker, &ty, filename);
                } else if matches!(filename.value, Expr::None(_)) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        "gzip.open requires a path or GzipStream",
                        expr_span(&filename.value),
                    );
                }
            } else {
                checker.error(ErrorCode::ZAP4025, "gzip.open requires filename", span);
            }
            if let Some(mode) = args.get(1) {
                expect_string(checker, method, "mode", mode);
            }
            if let Some(level) = args.get(2) {
                expect_int(checker, "gzip", method, "compresslevel", level);
            }
            let text = args
                .get(1)
                .and_then(|mode| gzip_text_mode(&mode.value))
                .is_some();
            for (idx, name) in [(3, "encoding"), (4, "errors"), (5, "newline")] {
                if let Some(arg) = args
                    .get(idx)
                    .filter(|arg| !matches!(arg.value, Expr::None(_)))
                {
                    expect_string(checker, method, name, arg);
                    if !text {
                        checker.error(
                            ErrorCode::ZAP4024,
                            format!("gzip.open() {name} requires a literal text mode"),
                            expr_span(&arg.value),
                        );
                    }
                }
            }
            Some(Ty::Named(
                if text { "GzipTextFile" } else { "GzipFile" }.into(),
                vec![],
            ))
        }
        "GzipFile" => {
            if args.len() > 5 {
                checker.error(
                    ErrorCode::ZAP4025,
                    "gzip.GzipFile takes at most five arguments",
                    span,
                );
            }
            if let Some(filename) = non_none(args, 0) {
                expect_string(checker, method, "filename", filename);
            } else if non_none(args, 3).is_none() {
                checker.error(
                    ErrorCode::ZAP4025,
                    "gzip.GzipFile requires filename or fileobj",
                    span,
                );
            }
            if let Some(mode) = non_none(args, 1) {
                expect_string(checker, method, "mode", mode);
            }
            if let Some(level) = args.get(2) {
                expect_int(checker, "gzip", method, "compresslevel", level);
            }
            if let Some(fileobj) = non_none(args, 3) {
                let ty = checker.infer(&fileobj.value);
                check_stream(checker, &ty, fileobj);
            }
            if let Some(mtime) = non_none(args, 4) {
                expect_int(checker, "gzip", method, "mtime", mtime);
            }
            Some(Ty::Named("GzipFile".into(), vec![]))
        }
        "_codec_new" => Some(CODEC),
        "_codec_read" | "_codec_write" | "_codec_member_name" => Some(Ty::Bytes),
        "_codec_done" | "_codec_needs_input" => Some(Ty::Bool),
        "_codec_mtime" => Some(Ty::Int64),
        "_codec_close" | "_codec_feed" | "_codec_rewind" => Some(Ty::Unit),
        _ => None,
    }
}
