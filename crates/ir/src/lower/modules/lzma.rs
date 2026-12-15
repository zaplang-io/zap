//! `lzma` module — lowering facet (#2441).
//!
//! Emits the backing `zap_lzma_*` runtime calls (implemented in `lzma.inc.c` over
//! the system liblzma). `str`/`bytes` data passes straight through as a
//! `ZapStr*`; the results are typed `Ty::Bytes` so inferred locals take the
//! binary path. The calls are fallible (corrupt stream, OOM), so they are
//! [`FnLower::throwing_call`]s an enclosing `try` can catch.

use zapc_syntax::ast;

use super::support::lower_zapstr_data;
use super::zlib::checked_int;
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "lzma",
    lower,
};

/// CPython `lzma.compress` default preset.
const DEFAULT_PRESET: i64 = 6;

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    Ok(Some(match method {
        // lzma.compress(data, preset=6) -> bytes.
        "compress" => {
            if args.is_empty() || args.len() > 2 {
                return Err(err("lzma.compress takes 1 to 2 arguments"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let preset = match args.get(1) {
                Some(a) => checked_int(lowerer, a)?,
                None => lowerer.iconst(Ty::I64, DEFAULT_PRESET),
            };
            let d = lowerer.new_value(Ty::Bytes);
            lowerer.throwing_call(Some(d), "zap_lzma_compress", vec![data, preset]);
            (d, Ty::Bytes)
        }
        // lzma.decompress(data) -> bytes.
        "decompress" => {
            if args.len() != 1 {
                return Err(err("lzma.decompress takes exactly one argument"));
            }
            let data = lower_zapstr_data(lowerer, &args[0])?;
            let d = lowerer.new_value(Ty::Bytes);
            lowerer.throwing_call(Some(d), "zap_lzma_decompress", vec![data]);
            (d, Ty::Bytes)
        }
        _ => return Ok(None),
    }))
}
