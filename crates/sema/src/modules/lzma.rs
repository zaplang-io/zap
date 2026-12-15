//! `lzma` module — sema facet (#2441).
//!
//! xz/lzma one-shot compression, backed by the system liblzma (`-llzma`).
//! Surface (`import lzma` accepted but not required, like `zlib`):
//!
//!   `lzma.compress(data: str|bytes, preset?: int) -> bytes`   (the .xz container)
//!   `lzma.decompress(data: str|bytes) -> bytes`
//!
//! Both results are `bytes`. A corrupt / truncated stream raises a catchable
//! `ValueError` (lzma has no dedicated error class in v1).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::zlib::{expect_data, expect_int};
use super::ModuleCheck;
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "lzma",
    check,
};

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    Some(match method {
        // lzma.compress(data, preset?) -> bytes.
        "compress" => {
            if args.is_empty() || args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "lzma.compress(data, preset?) takes 1 to 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "lzma", "compress", &args[0]);
                if let Some(preset) = args.get(1) {
                    expect_int(checker, "lzma", "compress", "preset", preset);
                }
            }
            Ty::Bytes
        }
        // lzma.decompress(data) -> bytes.
        "decompress" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "lzma.decompress(data) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "lzma", "decompress", &args[0]);
            }
            Ty::Bytes
        }
        _ => return None,
    })
}
