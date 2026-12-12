//! `gzip` module — lowering facet (ticket #106, D-0056/D-0060).
//!
//! Emits the `zap_gzip_*` runtime calls (gzip framing over the system zlib).
//! Reuses [`zlib`](super::zlib)'s `compress`/`decompress` argument lowering; the
//! only difference is the backing runtime symbol (which selects the gzip wrapper
//! and its CRC32 trailer).

use zapc_syntax::ast;
use zapc_syntax::ast::Expr;

use super::support::lower_zapstr_data;
use super::zlib::{checked_int, lower_decompress};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "gzip",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        "compress" => {
            let data = lower_zapstr_data(
                lowerer,
                args.first().ok_or_else(|| err("gzip.compress requires data"))?,
            )?;
            let level = match args.get(1) {
                Some(arg) => checked_int(lowerer, arg)?,
                None => lowerer.iconst(Ty::I64, 6),
            };
            let (mtime, now) = match args.get(2) {
                Some(arg) if matches!(arg.value, Expr::None(_)) => (lowerer.iconst(Ty::I64, 0), 1),
                Some(arg) => (checked_int(lowerer, arg)?, 0),
                None => (lowerer.iconst(Ty::I64, 0), 0),
            };
            let now = lowerer.iconst(Ty::I64, now);
            let dest = lowerer.new_value(Ty::Bytes);
            lowerer.throwing_call(Some(dest), "zap_gzip_compress", vec![data, level, mtime, now]);
            Ok(Some((dest, Ty::Bytes)))
        }
        "decompress" => Ok(Some(lower_decompress(
            lowerer,
            "zap_gzip_decompress",
            args,
        )?)),
        _ => Ok(None),
    }
}
