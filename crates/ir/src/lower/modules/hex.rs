//! Shared lowering for the hex codecs and their crypto aliases.

use zapc_syntax::ast;
use zapc_syntax::seam_sigs::is_omitted_seam_expr;

use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "hex", lower };

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    Ok(Some(match method {
        "encode" => lower_encode(lowerer, args)?,
        "decode" => lower_decode(lowerer, args)?,
        _ => return Ok(None),
    }))
}

fn input_args(lowerer: &mut FnLower, data: Value, ty: Ty) -> Vec<Value> {
    let is_bytearray = lowerer.iconst(Ty::I64, i64::from(ty == Ty::ByteArray));
    if let Ty::Struct(sid) = ty {
        if lowerer.is_bytesview_sid(sid) {
            let (base, offset, length) = lowerer.view_fields(data, sid);
            return vec![base, offset, length, is_bytearray];
        }
    }
    let offset = lowerer.iconst(Ty::I64, 0);
    let length = lowerer.iconst(Ty::I64, -1);
    vec![data, offset, length, is_bytearray]
}

pub(super) fn lower_encode(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let Some((data, separator_args)) = args.split_first() else {
        return Err(err("hex encoder requires a data argument"));
    };
    let (data, ty) = lowerer.expr(&data.value)?;
    encode(lowerer, data, ty, separator_args)
}

fn encode(
    lowerer: &mut FnLower,
    data: Value,
    ty: Ty,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let mut operands = input_args(lowerer, data, ty);
    let (separator, kind) =
        if let Some(arg) = args.first().filter(|a| !is_omitted_seam_expr(&a.value)) {
            let (value, ty) = lowerer.expr(&arg.value)?;
            (value, if ty == Ty::Bytes { 1 } else { 2 })
        } else {
            let null = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::NullConst { dest: null });
            (null, 0)
        };
    let group = if let Some(arg) = args.get(1) {
        let (value, ty) = lowerer.expr(&arg.value)?;
        lowerer.coerce(value, ty, Ty::I64)
    } else {
        lowerer.iconst(Ty::I64, 1)
    };
    operands.extend([separator, lowerer.iconst(Ty::I64, kind), group]);
    let dest = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(dest), "zap_hex_encode", operands);
    Ok((dest, Ty::Ptr))
}

pub(super) fn lower_decode(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let [data] = args else {
        return Err(err("hex decoder requires one data argument"));
    };
    let (data, ty) = lowerer.expr(&data.value)?;
    let operands = input_args(lowerer, data, ty);
    let dest = lowerer.new_value(Ty::Bytes);
    lowerer.throwing_call(Some(dest), "zap_hex_decode", operands);
    Ok((dest, Ty::Bytes))
}

pub(in crate::lower) fn lower_method(
    lowerer: &mut FnLower,
    receiver: &str,
    data: Value,
    ty: Ty,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let params = zapc_syntax::seam_sigs::seam_method_params(receiver, "hex")
        .expect("binary hex method signature");
    let args = super::lower_seam_args(lowerer, receiver, "hex", params, args)?;
    encode(lowerer, data, ty, &args)
}

pub(in crate::lower) fn lower_fromhex(
    lowerer: &mut FnLower,
    as_bytearray: bool,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let [arg] = args else {
        return Err(err("fromhex requires one text argument"));
    };
    let (data, _) = lowerer.expr(&arg.value)?;
    let result_ty = if as_bytearray {
        Ty::ByteArray
    } else {
        Ty::Bytes
    };
    let mutable = lowerer.iconst(Ty::I64, i64::from(as_bytearray));
    let dest = lowerer.new_value(result_ty);
    lowerer.throwing_call(Some(dest), "zap_bytes_fromhex", vec![data, mutable]);
    Ok((dest, result_ty))
}
