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

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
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
                expect_string(checker, method, "filename", filename);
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
            ))
        }
        "_codec_new" | "_codec_read" | "_codec_write" => Some(Ty::Bytes),
        "_codec_done" | "_codec_needs_input" => Some(Ty::Bool),
        "_codec_mtime" => Some(Ty::Int64),
        "_codec_close" | "_codec_feed" | "_codec_rewind" => Some(Ty::Unit),
        _ => None,
    }
}
