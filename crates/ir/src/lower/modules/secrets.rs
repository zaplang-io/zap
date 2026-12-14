//! `secrets` module — lowering facet (ticket #1948).
//!
//! Emits the `zap_crypto_*` CSPRNG runtime calls. `token_*` reuse the existing
//! `crypto` token entry points (default 32 bytes); `randbits`/`randbelow` build
//! an arbitrary-precision `bigint` from the CSPRNG; `choice` reuses the shared
//! `random` sequence abstraction with a CSPRNG index that raises `IndexError`
//! on an empty sequence. Sema has already type-checked and keyword-bound the
//! arguments into positional order.

use zapc_syntax::ast;

use super::support::call_ret;
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "secrets",
    lower,
};

/// secrets.DEFAULT_ENTROPY — the default token size (CPython value is 32).
pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "secrets",
    lower: |lowerer, name| match name {
        "DEFAULT_ENTROPY" => Some((lowerer.iconst(Ty::I64, 32), Ty::I64)),
        _ => None,
    },
};

fn is_none_arg(arg: &ast::Arg) -> bool {
    matches!(arg.value, ast::Expr::None(_))
}

/// Lower an optional `nbytes` count to an i64, defaulting to 32 (the Python
/// DEFAULT_ENTROPY) when omitted or None.
fn lower_nbytes(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<Value, LowerError> {
    match args.first() {
        Some(a) if !is_none_arg(a) => {
            let (v, vt) = lowerer.expr(&a.value)?;
            Ok(lowerer.coerce(v, vt, Ty::I64))
        }
        _ => Ok(lowerer.iconst(Ty::I64, 32)),
    }
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        "token_bytes" => {
            let n = lower_nbytes(lowerer, args)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_crypto_random_bytes",
                vec![n],
                Ty::Bytes,
                true,
            )))
        }
        "token_hex" => {
            let n = lower_nbytes(lowerer, args)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_crypto_token_hex",
                vec![n],
                Ty::Ptr,
                true,
            )))
        }
        "token_urlsafe" => {
            let n = lower_nbytes(lowerer, args)?;
            Ok(Some(call_ret(
                lowerer,
                "zap_crypto_token_urlsafe",
                vec![n],
                Ty::Ptr,
                true,
            )))
        }
        // randbits(k) -> bigint.
        "randbits" => {
            if args.len() != 1 {
                return Err(err("secrets.randbits takes exactly one argument"));
            }
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let k = lowerer.coerce(v, vt, Ty::I64);
            Ok(Some(call_ret(
                lowerer,
                "zap_crypto_randbits",
                vec![k],
                Ty::Bigint,
                true,
            )))
        }
        // randbelow(n) -> bigint. The bound coerces to bigint (so an int literal
        // or a bigint both work).
        "randbelow" => {
            if args.len() != 1 {
                return Err(err("secrets.randbelow takes exactly one argument"));
            }
            let (v, vt) = lowerer.expr(&args[0].value)?;
            let bound = lowerer.coerce(v, vt, Ty::Bigint);
            Ok(Some(call_ret(
                lowerer,
                "zap_crypto_randbelow_big",
                vec![bound],
                Ty::Bigint,
                true,
            )))
        }
        // choice(seq) -> a uniformly random element (CSPRNG). Reuses the shared
        // `random` sequence abstraction; the index raises IndexError on empty.
        "choice" => {
            if args.len() != 1 {
                return Err(err("secrets.choice takes exactly one argument"));
            }
            let pop = super::random::Population::lower(lowerer, &args[0])?;
            let len = pop.len(lowerer)?;
            let (index, _) = call_ret(lowerer, "zap_crypto_choice_index", vec![len], Ty::I64, true);
            if pop.is_empty_tuple() {
                // zap_crypto_choice_index(0) raises IndexError, including inside
                // a try; the element read is unreachable.
                Ok(Some((index, Ty::I64)))
            } else {
                let element = pop.element;
                let value = pop.get(lowerer, index)?;
                Ok(Some((lowerer.box_if_value(value, element), element)))
            }
        }
        _ => Ok(None),
    }
}
