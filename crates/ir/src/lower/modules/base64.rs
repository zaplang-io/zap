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

fn int_or(
    lowerer: &mut FnLower,
    arg: Option<&ast::Arg>,
    default: i64,
) -> Result<Value, LowerError> {
    if let Some(arg) = arg {
        let (value, ty) = lowerer.expr(&arg.value)?;
        return Ok(lowerer.coerce(value, ty, Ty::I64));
    }
    Ok(lowerer.iconst(Ty::I64, default))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if matches!(method, "b64encode" | "b64decode") {
        let data_arg = args
            .first()
            .ok_or_else(|| err("base64 codec requires data"))?;
        let (data, ty) = lowerer.expr(&data_arg.value)?;
        let altchars = ptr_or_null(lowerer, args.get(1))?;
        let (func, runtime_args) = if method == "b64encode" {
            ("zap_base64_b64encode", vec![data, altchars])
        } else {
            let validate = int_or(lowerer, args.get(2), 0)?;
            let is_text = lowerer.iconst(Ty::I64, i64::from(ty == Ty::Ptr));
            (
                "zap_base64_b64decode",
                vec![data, altchars, validate, is_text],
            )
        };
        return Ok(Some(call_ret(lowerer, func, runtime_args, Ty::Bytes, true)));
    }
    if matches!(
        method,
        "standard_b64encode"
            | "urlsafe_b64encode"
            | "standard_b64decode"
            | "urlsafe_b64decode"
            | "encodebytes"
            | "decodebytes"
    ) {
        let data_arg = args
            .first()
            .ok_or_else(|| err("base64 codec requires data"))?;
        let (data, ty) = lowerer.expr(&data_arg.value)?;
        let is_text = lowerer.iconst(Ty::I64, i64::from(ty == Ty::Ptr));
        let (func, runtime_args, throwing) = match method {
            "standard_b64encode" | "urlsafe_b64encode" => {
                let urlsafe = lowerer.iconst(Ty::I64, i64::from(method == "urlsafe_b64encode"));
                let pad = lowerer.iconst(Ty::I64, 1);
                ("zap_base64_encode", vec![data, urlsafe, pad], false)
            }
            "urlsafe_b64decode" => ("zap_base64_urlsafe_b64decode", vec![data, is_text], true),
            "encodebytes" => ("zap_base64_encodebytes", vec![data], false),
            _ => {
                let altchars = ptr_or_null(lowerer, None)?;
                let validate = lowerer.iconst(Ty::I64, 0);
                (
                    "zap_base64_b64decode",
                    vec![data, altchars, validate, is_text],
                    true,
                )
            }
        };
        return Ok(Some(call_ret(
            lowerer,
            func,
            runtime_args,
            Ty::Bytes,
            throwing,
        )));
    }
    if matches!(
        method,
        "b16encode" | "b16decode" | "b32encode" | "b32hexencode" | "b32decode" | "b32hexdecode"
    ) {
        let data_arg = args
            .first()
            .ok_or_else(|| err("base64 codec requires data"))?;
        let (data, _) = lowerer.expr(&data_arg.value)?;
        let (func, runtime_args, throwing) = match method {
            "b16encode" => ("zap_base64_b16encode", vec![data], false),
            "b16decode" => {
                let casefold = int_or(lowerer, args.get(1), 0)?;
                ("zap_base64_b16decode", vec![data, casefold], true)
            }
            "b32encode" | "b32hexencode" => {
                let hex = lowerer.iconst(Ty::I64, i64::from(method == "b32hexencode"));
                ("zap_base64_b32encode", vec![data, hex], false)
            }
            _ => {
                let casefold = int_or(lowerer, args.get(1), 0)?;
                let map01 = ptr_or_null(lowerer, args.get(2))?;
                let hex = lowerer.iconst(Ty::I64, i64::from(method == "b32hexdecode"));
                (
                    "zap_base64_b32decode",
                    vec![data, casefold, map01, hex],
                    true,
                )
            }
        };
        return Ok(Some(call_ret(
            lowerer,
            func,
            runtime_args,
            Ty::Bytes,
            throwing,
        )));
    }
    // Each method is `(runtime selectors, result type)`: encoders pick the
    // alphabet (urlsafe) and padding; decoders pick only the alphabet.
    let (urlsafe, pad, decode) = match method {
        "encode" => (0, 1, false),
        "encode_nopad" => (0, 0, false),
        "urlsafe_encode" => (1, 1, false),
        "urlsafe_encode_nopad" => (1, 0, false),
        "decode" => (0, 0, true),
        "urlsafe_decode" => (1, 0, true),
        _ => return Ok(None),
    };
    if args.len() != 1 {
        return Err(err("base64 codec takes exactly one argument"));
    }
    let (v, _) = lowerer.expr(&args[0].value)?;
    if decode {
        // Decode validates its input, raising a catchable exception on a bad
        // character, so it routes through `throwing_call`.
        let us = lowerer.iconst(Ty::I64, urlsafe);
        let d = lowerer.new_value(Ty::Bytes);
        lowerer.throwing_call(Some(d), "zap_base64_decode", vec![v, us]);
        Ok(Some((d, Ty::Bytes)))
    } else {
        let us = lowerer.iconst(Ty::I64, urlsafe);
        let pd = lowerer.iconst(Ty::I64, pad);
        let d = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: "zap_base64_encode".to_string(),
            args: vec![v, us, pd],
        });
        Ok(Some((d, Ty::Ptr)))
    }
}
