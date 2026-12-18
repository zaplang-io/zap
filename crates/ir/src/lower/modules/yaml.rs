//! YAML lowering and internal parsing seams.

use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::seam_sigs::{seam_method_params, seam_param_default, SeamDefault};

use super::support::{call_ret, call_void, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "yaml",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    Ok(Some(match method {
        "load" | "safe_load" | "load_all" | "safe_load_all" => {
            let (input, ty) = lowerer.expr(&args[0].value)?;
            let is = |name: &str| matches!(ty, Ty::Struct(sid) if lowerer.ctx.ids.get(name) == Some(&sid));
            let reader = match ty {
                Ty::Ptr => None,
                // Opaque io.Reader handles and bytes share the IR carrier. The
                // source type distinguishes them (as it does in the checker).
                Ty::Bytes
                    if matches!(
                        lowerer.ctx.types.type_at(crate::lower::expr_span(&args[0].value)),
                        Some(crate::mono::SemaTy::IoHandle(kind)) if kind.spelling() == "io.Reader"
                    ) =>
                {
                    Some("__yaml_read_reader")
                }
                Ty::Bytes => None,
                _ if is("File") => Some("__yaml_read_file"),
                _ if is("TempFile") => Some("__yaml_read_temp"),
                _ if is("LineReader") => Some("__yaml_read_lines"),
                _ if is("StringIO") => Some("__yaml_read_sio"),
                _ if is("BytesIO") => Some("__yaml_read_bio"),
                _ => return Err(err("invalid yaml load stream")),
            };
            let input = if let Some(reader) = reader {
                call_ret(lowerer, reader, vec![input], lowerer.sigs[reader].1, true).0
            } else {
                input
            };
            let function = if method.ends_with("_all") {
                "__yaml_load_all"
            } else {
                "__yaml_loads"
            };
            call_ret(
                lowerer,
                function,
                vec![input],
                lowerer.sigs[function].1,
                true,
            )
        }
        "dump" | "safe_dump" | "dump_all" | "safe_dump_all" => lower_dump(lowerer, method, args)?,
        "_lex" => {
            let values = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_yaml_lex", values, Ty::Bytes, true)
        }
        "_quote" => {
            let values = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_yaml_quote", values, Ty::Ptr, true)
        }
        _ => return Ok(None),
    }))
}

fn lower_dump(
    lowerer: &mut FnLower,
    method: &str,
    args: &[Arg],
) -> Result<(Value, Ty), LowerError> {
    let all = method.ends_with("_all");
    let (mut value, ty) = if all {
        lowerer.expr_collection_context(&args[0].value, lowerer.sigs["__yaml_dump_all"].0[0])?
    } else {
        lowerer.expr(&args[0].value)?
    };
    let output = if let Some(arg) = args
        .get(1)
        .filter(|arg| !matches!(arg.value, Expr::None(_)))
    {
        Some(lowerer.expr(&arg.value)?)
    } else {
        None
    };
    let params = seam_method_params("yaml", method).expect("YAML dump signature");
    let mut opts = Vec::with_capacity(params.len() - 2);
    for (i, name) in params.iter().enumerate().skip(2) {
        let default = seam_param_default("yaml", method, name).expect("YAML dump option default");
        let value = if let Some(a) = args.get(i) {
            let (v, ty) = lowerer.expr(&a.value)?;
            match default {
                SeamDefault::Int(_) => lowerer.widen_int_to_i64(v, &ty),
                _ => v,
            }
        } else {
            match default {
                SeamDefault::Bool(b) => {
                    let value = lowerer.new_value(Ty::I1);
                    lowerer.emit(Inst::BConst {
                        dest: value,
                        val: b,
                    });
                    value
                }
                SeamDefault::Int(n) => {
                    lowerer.iconst(Ty::I64, n.parse().expect("YAML integer default"))
                }
                _ => unreachable!("only bool and int YAML options"),
            }
        };
        opts.push(value);
    }
    if !all {
        let Ty::Struct(sid) = ty else {
            return Err(err("yaml.dump: cannot determine the static type of this value; assign it to a typed variable first"));
        };
        if lowerer.ctx.ids.get("__JsonText") == Some(&sid) {
            let text = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::FieldGet {
                dest: text,
                base: value,
                sid,
                idx: 0,
            });
            value = call_ret(
                lowerer,
                "__yaml_loads",
                vec![text],
                lowerer.sigs["__yaml_loads"].1,
                true,
            )
            .0;
        } else if lowerer.ctx.ids.get("JsonValue") != Some(&sid) {
            return Err(err("yaml.dump: expected an encodable value"));
        }
    }
    let (fmt, _) = call_ret(
        lowerer,
        "__yaml_format",
        opts,
        lowerer.sigs["__yaml_format"].1,
        true,
    );
    let function = if all {
        "__yaml_dump_all"
    } else {
        "__yaml_dumps"
    };
    let text = call_ret(lowerer, function, vec![value, fmt], Ty::Ptr, true);
    if let Some((stream, ty)) = output {
        let Ty::Struct(sid) = ty else {
            return Err(err("invalid yaml dump stream"));
        };
        let function = match lowerer.ctx.names[sid as usize].as_str() {
            "File" => "__yaml_write_file",
            "TempFile" => "__yaml_write_temp",
            "Writer" => "__json_write_buffer",
            "StringIO" => "__json_write_sio",
            "BytesIO" => "__yaml_write_bio",
            _ => return Err(err("invalid yaml dump stream")),
        };
        Ok(call_void(lowerer, function, vec![stream, text.0], true))
    } else {
        Ok(text)
    }
}
