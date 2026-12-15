//! `bz2` module — sema facet (#2441).
//!
//! bzip2 one-shot compression, backed by the system libbz2 (`-lbz2`). Surface
//! (`import bz2` accepted but not required, like `zlib`):
//!
//!   `bz2.compress(data: str|bytes, compresslevel?: int) -> bytes`
//!   `bz2.decompress(data: str|bytes) -> bytes`
//!
//! Both results are `bytes`. A corrupt / truncated stream or a bad level raises
//! a catchable `ValueError` (bz2 has no dedicated error class in v1).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::zlib::{expect_data, expect_int};
use super::ModuleCheck;
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "bz2", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    Some(match method {
        // bz2.compress(data, compresslevel?) -> bytes.
        "compress" => {
            if args.is_empty() || args.len() > 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "bz2.compress(data, compresslevel?) takes 1 to 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "bz2", "compress", &args[0]);
                if let Some(level) = args.get(1) {
                    expect_int(checker, "bz2", "compress", "compresslevel", level);
                }
            }
            Ty::Bytes
        }
        // bz2.decompress(data) -> bytes.
        "decompress" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "bz2.decompress(data) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, "bz2", "decompress", &args[0]);
            }
            Ty::Bytes
        }
        _ => return None,
    })
}
