//! `base64` module — lowering facet (ticket #337, D-0056).
//!
//! Lower the Base64 seam to the runtime codecs in `base64.inc.c`.

use zapc_syntax::ast;

use super::support::call_ret;
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "base64",
    lower,
};

fn ptr_or_null(lowerer: &mut FnLower, arg: Option<&ast::Arg>) -> Result<Value, LowerError> {
    if let Some(arg) = arg.filter(|arg| !matches!(arg.value, ast::Expr::None(_))) {
        return Ok(lowerer.expr(&arg.value)?.0);
    }
    let dest = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::NullConst { dest });
    Ok(dest)
}

fn int_or_zero(lowerer: &mut FnLower, arg: Option<&ast::Arg>) -> Result<Value, LowerError> {
    if let Some(arg) = arg {
        let (value, ty) = lowerer.expr(&arg.value)?;
        return Ok(lowerer.coerce(value, ty, Ty::I64));
    }
    Ok(lowerer.iconst(Ty::I64, 0))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let data_arg = args
        .first()
        .ok_or_else(|| err("base64 codec requires data"))?;
    let (data, data_ty) = lowerer.expr(&data_arg.value)?;
    let (func, runtime_args, result, throwing) = match method {
        "encode"
        | "encode_nopad"
        | "urlsafe_encode"
        | "urlsafe_encode_nopad"
        | "standard_b64encode"
        | "urlsafe_b64encode" => {
            let urlsafe = lowerer.iconst(Ty::I64, i64::from(method.starts_with("urlsafe")));
            let pad = lowerer.iconst(Ty::I64, i64::from(!method.ends_with("_nopad")));
            let result = if method.ends_with("_b64encode") {
                Ty::Bytes
            } else {
                Ty::Ptr
            };
            ("zap_base64_encode", vec![data, urlsafe, pad], result, false)
        }
        "decode" | "urlsafe_decode" => {
            let urlsafe = lowerer.iconst(Ty::I64, i64::from(method == "urlsafe_decode"));
            ("zap_base64_decode", vec![data, urlsafe], Ty::Bytes, true)
        }
        "b64encode" => {
            let altchars = ptr_or_null(lowerer, args.get(1))?;
            (
                "zap_base64_b64encode",
                vec![data, altchars],
                Ty::Bytes,
                true,
            )
        }
        "b64decode" | "standard_b64decode" | "decodebytes" => {
            let altchars = ptr_or_null(lowerer, args.get(1))?;
            let validate = int_or_zero(lowerer, args.get(2))?;
            let is_text = lowerer.iconst(Ty::I64, i64::from(data_ty == Ty::Ptr));
            (
                "zap_base64_b64decode",
                vec![data, altchars, validate, is_text],
                Ty::Bytes,
                true,
            )
        }
        "urlsafe_b64decode" => {
            let is_text = lowerer.iconst(Ty::I64, i64::from(data_ty == Ty::Ptr));
            (
                "zap_base64_urlsafe_b64decode",
                vec![data, is_text],
                Ty::Bytes,
                true,
            )
        }
        "encodebytes" => ("zap_base64_encodebytes", vec![data], Ty::Bytes, false),
        "b16encode" => ("zap_base64_b16encode", vec![data], Ty::Bytes, false),
        "b16decode" => {
            let casefold = int_or_zero(lowerer, args.get(1))?;
            (
                "zap_base64_b16decode",
                vec![data, casefold],
                Ty::Bytes,
                true,
            )
        }
        "b32encode" | "b32hexencode" => {
            let hex = lowerer.iconst(Ty::I64, i64::from(method == "b32hexencode"));
            ("zap_base64_b32encode", vec![data, hex], Ty::Bytes, false)
        }
        "b32decode" | "b32hexdecode" => {
            let casefold = int_or_zero(lowerer, args.get(1))?;
            let map01 = ptr_or_null(lowerer, args.get(2))?;
            let hex = lowerer.iconst(Ty::I64, i64::from(method == "b32hexdecode"));
            (
                "zap_base64_b32decode",
                vec![data, casefold, map01, hex],
                Ty::Bytes,
                true,
            )
        }
        "a85encode" => {
            let foldspaces = int_or_zero(lowerer, args.get(1))?;
            let wrapcol = int_or_zero(lowerer, args.get(2))?;
            let pad = int_or_zero(lowerer, args.get(3))?;
            let adobe = int_or_zero(lowerer, args.get(4))?;
            (
                "zap_base64_a85encode",
                vec![data, foldspaces, wrapcol, pad, adobe],
                Ty::Bytes,
                false,
            )
        }
        "a85decode" => {
            let foldspaces = int_or_zero(lowerer, args.get(1))?;
            let adobe = int_or_zero(lowerer, args.get(2))?;
            let ignorechars = ptr_or_null(lowerer, args.get(3))?;
            let is_text = lowerer.iconst(Ty::I64, i64::from(data_ty == Ty::Ptr));
            (
                "zap_base64_a85decode",
                vec![data, foldspaces, adobe, ignorechars, is_text],
                Ty::Bytes,
                true,
            )
        }
        "b85encode" | "z85encode" => {
            let pad = int_or_zero(lowerer, args.get(1))?;
            let z85 = lowerer.iconst(Ty::I64, i64::from(method == "z85encode"));
            (
                "zap_base64_b85encode",
                vec![data, pad, z85],
                Ty::Bytes,
                false,
            )
        }
        "b85decode" | "z85decode" => {
            let z85 = lowerer.iconst(Ty::I64, i64::from(method == "z85decode"));
            ("zap_base64_b85decode", vec![data, z85], Ty::Bytes, true)
        }
        _ => return Ok(None),
    };
    Ok(Some(call_ret(
        lowerer,
        func,
        runtime_args,
        result,
        throwing,
    )))
}
