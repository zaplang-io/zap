//! `bz2` module — lowering facet (#2441).
//!
//! Emits the backing `zap_bz2_*` runtime calls (implemented in `bz2.inc.c` over
//! the system libbz2). `str`/`bytes` data passes straight through as a `ZapStr*`;
//! the results are typed `Ty::Bytes` so inferred locals take the binary path. The
//! calls are fallible (corrupt stream, bad level, OOM), so they are
//! [`FnLower::throwing_call`]s an enclosing `try` can catch.

use zapc_syntax::ast;

use super::support::lower_zapstr_data;
use super::zlib::checked_int;
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "bz2", lower };

/// CPython `bz2.compress` default compression level.
const DEFAULT_LEVEL: i64 = 9;

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    Ok(Some(match method {
        // bz2.compress(data, compresslevel=9) -> bytes.
        "compress" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("bz2.compress takes 1 to 2 arguments"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let level = match args.get(1) {
                Some(a) => checked_int(lowerer, a)?,
                None => lowerer.iconst(Ty::I64, DEFAULT_LEVEL),
            };
            let d = lowerer.new_value(Ty::Bytes);
            lowerer.throwing_call(Some(d), "zap_bz2_compress", vec![data, level]);
            (d, Ty::Bytes)
        }
        // bz2.decompress(data) -> bytes.
        "decompress" => {
            if args.len() != 1 {
                return Err(err("bz2.decompress takes exactly one argument"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let d = lowerer.new_value(Ty::Bytes);
            lowerer.throwing_call(Some(d), "zap_bz2_decompress", vec![data]);
            (d, Ty::Bytes)
        }
        _ => return Ok(None),
    }))
}
