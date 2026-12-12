//! `hash` module — lowering facet (I#139 Tier 2, #962, D-0199).
//!
//! `hash.crc32c(data)` lowers to the `zap_hash_crc32c` runtime shim (a software
//! CRC32C, Castagnoli, bit-identical to the hardware `arch.*` path). The `data`
//! argument is a `bytes`/`str` reference, passed through as its pointer word; the
//! shim returns the 32-bit checksum.

use zapc_syntax::ast;

use super::support::{call_ret, lower_zapstr_data};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "hash",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    Ok(Some(match method {
        "crc32c" => {
            let [arg] = args else {
                return Err(err("hash.crc32c takes one argument"));
            };
            let data = lower_zapstr_data(lowerer, arg)?;
            call_ret(lowerer, "zap_hash_crc32c", vec![data], Ty::U32, false)
        }
        _ => return Ok(None),
    }))
}
