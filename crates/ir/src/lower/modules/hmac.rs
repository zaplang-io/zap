//! `hmac` module — lowering facet (ticket #1947).
//!
//! Emits the OpenSSL EVP_MAC-backed `zap_crypto_evp_hmac_*` runtime calls. The
//! handle is an opaque reference typed `Ty::Struct(hmac_evp_ctx_sid)` (mirroring
//! the hash-context handles), so method/attribute dispatch recognizes it. Every
//! entry point may raise (ValueError / MemoryError / TypeError), so each is a
//! throwing call (invoke). Sema has already type-checked and keyword-bound the
//! arguments into positional order.

use zapc_syntax::ast;

use super::support::{call_bool_throwing, call_ret, call_void, lower_zapstr_data};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "hmac",
    lower,
};

fn is_none_arg(arg: &ast::Arg) -> bool {
    matches!(arg.value, ast::Expr::None(_))
}

fn hmac_ty(lowerer: &FnLower) -> Ty {
    Ty::Struct(lowerer.ctx.hmac_evp_ctx_sid)
}

/// Lower an optional `msg` (None / the empty-string default → an empty str).
fn lower_msg(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<Value, LowerError> {
    if is_none_arg(arg) {
        let d = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::StrConst {
            dest: d,
            bytes: Vec::new(),
        });
        Ok(d)
    } else {
        lower_zapstr_data(lowerer, arg)
    }
}

/// Lower one bytes-like operand of `compare_digest`, returning the ZapStr-ABI
/// value and whether it is a `str` (so the runtime enforces ASCII, as Python's
/// `hmac.compare_digest` does). Sema guarantees both operands share a category.
fn lower_compare_operand(
    lowerer: &mut FnLower,
    arg: &ast::Arg,
) -> Result<(Value, bool), LowerError> {
    let (data, ty) = lowerer.expr(&arg.value)?;
    let is_str = ty == Ty::Ptr;
    let v = match ty {
        Ty::Ptr | Ty::Bytes => data,
        Ty::ByteArray => {
            call_ret(
                lowerer,
                "zap_bytearray_to_bytes",
                vec![data],
                Ty::Bytes,
                false,
            )
            .0
        }
        Ty::Struct(sid) if lowerer.is_bytesview_sid(sid) => {
            let (base, off, len) = lowerer.view_fields(data, sid);
            call_ret(
                lowerer,
                "zap_strview_to_str",
                vec![base, off, len],
                Ty::Bytes,
                false,
            )
            .0
        }
        _ => return Err(err("invalid hmac.compare_digest argument")),
    };
    Ok((v, is_str))
}

/// A method call on an `hmac` handle: `h.update(data)` / `h.digest()` /
/// `h.hexdigest()` / `h.copy()`.
pub(in crate::lower) fn lower_hmac_method(
    lowerer: &mut FnLower,
    handle: Value,
    name: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    match name {
        "update" => {
            let params = zapc_syntax::seam_sigs::seam_method_params("Hmac", name)
                .expect("Hmac.update signature");
            let args = super::lower_seam_args(lowerer, "Hmac", name, params, args)?;
            let [data] = args.as_slice() else {
                return Err(err("hmac.update requires data"));
            };
            let data = lower_zapstr_data(lowerer, data)?;
            Ok(call_void(
                lowerer,
                "zap_crypto_evp_hmac_update",
                vec![handle, data],
                true,
            ))
        }
        "digest" => Ok(call_ret(
            lowerer,
            "zap_crypto_evp_hmac_digest",
            vec![handle],
            Ty::Bytes,
            true,
        )),
        "hexdigest" => Ok(call_ret(
            lowerer,
            "zap_crypto_evp_hmac_hexdigest",
            vec![handle],
            Ty::Ptr,
            true,
        )),
        "copy" => {
            let ty = hmac_ty(lowerer);
            Ok(call_ret(
                lowerer,
                "zap_crypto_evp_hmac_copy",
                vec![handle],
                ty,
                true,
            ))
        }
        _ => Err(err("unknown hmac handle method")),
    }
}

/// An attribute read on an `hmac` handle: `h.name` / `h.digest_size` /
/// `h.block_size`.
pub(in crate::lower) fn lower_hmac_attr(
    lowerer: &mut FnLower,
    handle: Value,
    name: &str,
) -> Result<(Value, Ty), LowerError> {
    match name {
        "name" => Ok(call_ret(
            lowerer,
            "zap_crypto_evp_hmac_name",
            vec![handle],
            Ty::Ptr,
            true,
        )),
        "digest_size" => Ok(call_ret(
            lowerer,
            "zap_crypto_evp_hmac_digest_size",
            vec![handle],
            Ty::I64,
            true,
        )),
        "block_size" => Ok(call_ret(
            lowerer,
            "zap_crypto_evp_hmac_block_size",
            vec![handle],
            Ty::I64,
            true,
        )),
        _ => Err(err("unknown hmac handle attribute")),
    }
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        // hmac.new(key, msg, digestmod) -> handle. Bound args are [key, msg,
        // digestmod]; the runtime takes (digestmod, key, msg).
        "new" => {
            if args.len() != 3 {
                return Err(err("hmac.new takes key, msg and digestmod"));
            }
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let msg = lower_msg(lowerer, &args[1])?;
            let digestmod = lower_zapstr_data(lowerer, &args[2])?;
            let ty = hmac_ty(lowerer);
            Ok(Some(call_ret(
                lowerer,
                "zap_crypto_evp_hmac_open",
                vec![digestmod, key, msg],
                ty,
                true,
            )))
        }
        // hmac.digest(key, msg, digest) -> bytes (one-shot).
        "digest" => {
            if args.len() != 3 {
                return Err(err("hmac.digest takes key, msg and digest"));
            }
            let key = lower_zapstr_data(lowerer, &args[0])?;
            let msg = lower_msg(lowerer, &args[1])?;
            let digestmod = lower_zapstr_data(lowerer, &args[2])?;
            Ok(Some(call_ret(
                lowerer,
                "zap_crypto_evp_hmac_oneshot",
                vec![digestmod, key, msg],
                Ty::Bytes,
                true,
            )))
        }
        // hmac.compare_digest(a, b) -> bool (strict; TypeError on non-ASCII str).
        "compare_digest" => {
            if args.len() != 2 {
                return Err(err("hmac.compare_digest takes two arguments"));
            }
            let (a, a_str) = lower_compare_operand(lowerer, &args[0])?;
            let (b, b_str) = lower_compare_operand(lowerer, &args[1])?;
            let is_str = lowerer.iconst(Ty::I64, if a_str && b_str { 1 } else { 0 });
            Ok(Some(call_bool_throwing(
                lowerer,
                "zap_crypto_compare_digest",
                vec![a, b, is_str],
            )))
        }
        _ => Ok(None),
    }
}
