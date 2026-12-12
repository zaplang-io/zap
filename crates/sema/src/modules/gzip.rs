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
use zapc_syntax::span::Span;

use super::zlib::{check_decompress, expect_data, expect_int};
use super::ModuleCheck;
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "gzip",
    check,
};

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
            if let Some(mtime) = args.get(2).filter(|arg| !matches!(arg.value, Expr::None(_))) {
                expect_int(checker, "gzip", method, "mtime", mtime);
            }
            Some(Ty::Bytes)
        }
        // gzip.decompress(data) -> bytes.
        "decompress" => {
            check_decompress(checker, "gzip", args, span);
            Some(Ty::Bytes)
        }
        _ => None,
    }
}
