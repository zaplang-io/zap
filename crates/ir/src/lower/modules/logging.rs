//! `logging` module — lowering facet (ticket #101, D-0056).
//!
//! The per-level emitters (`info`/`warning`/…) lower to the generic
//! `zap_logging_log(level, msg)` with the level prepended as an `i64` constant;
//! `log(level, msg)` passes both through. The level thresholds (`logging.DEBUG`,
//! …) are attributes, lowered by [`const_lower`] via the const sub-registry in
//! `super` (like `math.pi`).

use zapc_syntax::ast;
use zapc_syntax::seam_sigs::{logging_emitter, seam_method_params, split_logging_args};

use super::support::{call_bool, call_ret, call_void, lower_args};
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{FnLower, LowerError, RenderMode};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "logging",
    lower,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "logging",
    lower: const_lower,
};

/// Lower a `logging.<LEVEL>` attribute access to its `i64` threshold value
/// (Python's numeric levels).
pub(crate) const LOGGER: &str = "$logging_logger";
pub(crate) const HANDLER: &str = "$logging_handler";

fn logger_ty(lowerer: &FnLower) -> Ty {
    Ty::Struct(lowerer.ctx.ids[LOGGER])
}

fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    if name == "root" {
        let name = null(lowerer);
        return Some(call_ret(
            lowerer,
            "zap_logging_get_logger",
            vec![name],
            logger_ty(lowerer),
            false,
        ));
    }
    let v = level_value(name)?;
    Some((lowerer.iconst(Ty::I64, v), Ty::I64))
}

/// The numeric threshold for a named level, or `None` for an unknown name.
fn level_value(name: &str) -> Option<i64> {
    Some(match name {
        "NOTSET" => 0,
        "DEBUG" => 10,
        "INFO" => 20,
        "WARNING" | "WARN" => 30,
        "ERROR" => 40,
        "CRITICAL" | "FATAL" => 50,
        _ => return None,
    })
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if let Some((level, required)) = logging_emitter(method) {
        let logger = null(lowerer);
        return emit(lowerer, logger, method, args, level, required).map(Some);
    }
    if matches!(method, "set_level" | "setLevel") {
        let (level, ty) = lowerer.expr(&args[0].value)?;
        return Ok(Some(if ty == Ty::Ptr {
            call_void(lowerer, "zap_logging_set_level_name", vec![level], true)
        } else {
            call_void(lowerer, "zap_logging_set_level", vec![level], false)
        }));
    }
    if method == "getLogger" {
        let name = match args.first() {
            Some(arg) if !matches!(arg.value, ast::Expr::None(_)) => lowerer.expr(&arg.value)?.0,
            _ => null(lowerer),
        };
        return Ok(Some(call_ret(
            lowerer,
            "zap_logging_get_logger",
            vec![name],
            logger_ty(lowerer),
            false,
        )));
    }
    let mut a = lower_args(lowerer, args)?;
    let handler = Ty::Struct(lowerer.ctx.ids[HANDLER]);
    Ok(Some(match method {
        "StreamHandler" => {
            if a.is_empty() {
                a.push(lowerer.iconst(Ty::I64, 2));
            }
            call_ret(lowerer, "zap_logging_stream_handler", a, handler, true)
        }
        "NullHandler" => call_ret(lowerer, "zap_logging_null_handler", a, handler, false),
        "FileHandler" | "RotatingFileHandler" => {
            if a.len() < 2 {
                a.push(lowerer.strconst("a"));
            }
            while a.len() < 4 {
                a.push(lowerer.iconst(Ty::I64, 0));
            }
            call_ret(lowerer, "zap_logging_file_handler", a, handler, true)
        }
        "getHandlerByName" => {
            let raw = call_ret(lowerer, "zap_logging_handler_by_name", a, handler, false).0;
            let sid = *lowerer
                .ctx
                .ids
                .get("Optional$$logging_handler")
                .ok_or_else(|| crate::lower::err("logging Handler optional layout unavailable"))?;
            let ty = Ty::Struct(sid);
            let layout = crate::lower::optional_layout(lowerer.ctx, ty)
                .ok_or_else(|| crate::lower::err("invalid logging Handler optional layout"))?;
            (crate::lower::gen_opt_some(lowerer, &layout, raw), ty)
        }
        "getHandlerNames" => call_ret(
            lowerer,
            "zap_logging_handler_names",
            a,
            Ty::Set(Elem::Ptr),
            false,
        ),
        "disable" => {
            if a.is_empty() {
                a.push(lowerer.iconst(Ty::I64, 50));
            }
            call_void(lowerer, "zap_logging_disable", a, false)
        }
        "isEnabledFor" | "is_enabled_for" => call_bool(lowerer, "zap_logging_enabled", a),
        "get_level" | "getEffectiveLevel" => {
            call_ret(lowerer, "zap_logging_get_level", a, Ty::I64, false)
        }
        "getLevelName" => call_ret(lowerer, "zap_logging_get_level_name", a, Ty::Ptr, false),
        "addLevelName" => call_void(lowerer, "zap_logging_add_level_name", a, false),
        "getLevelNamesMapping" => call_ret(
            lowerer,
            "zap_logging_level_names",
            a,
            Ty::Dict(Elem::Ptr, Elem::I64),
            false,
        ),
        "set_stream" => call_void(lowerer, "zap_logging_set_stream", a, true),
        "set_format" => {
            if a.len() == 1 {
                a.push(null(lowerer));
            }
            call_void(lowerer, "zap_logging_set_format_fields", a, true)
        }
        _ => return Ok(None),
    }))
}

fn null(lowerer: &mut FnLower) -> Value {
    let dest = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::NullConst { dest });
    dest
}

fn map_kind(ty: Ty) -> Option<i64> {
    match ty {
        Ty::Dict(Elem::Ptr, Elem::Ptr) => Some(1),
        Ty::Dict(Elem::Ptr, Elem::I64) => Some(2),
        Ty::Dict(Elem::Ptr, Elem::F64) => Some(3),
        Ty::Dict(Elem::Ptr, Elem::Bool) => Some(4),
        _ => None,
    }
}

fn emit(
    lowerer: &mut FnLower,
    logger: Value,
    method: &str,
    args: &[ast::Arg],
    level: Option<i64>,
    required: usize,
) -> Result<(Value, Ty), LowerError> {
    let args = lowerer.materialize_seam_args(args, None)?;
    let (prefix, substitutions) = split_logging_args(&args, required);
    let params = seam_method_params("logging", method).expect("logging emitter signature");
    let args = super::reorder_seam_args("logging", method, params, &prefix);
    let level = match level {
        Some(level) => lowerer.iconst(Ty::I64, level),
        None => lowerer.expr(&args[0].value)?.0,
    };
    let (msg, _) = lowerer.expr(&args[required - 1].value)?;
    let exc_info = if let Some(arg) = args.get(required) {
        let (v, ty) = lowerer.expr(&arg.value)?;
        lowerer.coerce(v, ty, Ty::I64)
    } else {
        lowerer.iconst(Ty::I64, i64::from(method == "exception"))
    };
    let exc = lowerer
        .active_exc
        .last()
        .copied()
        .unwrap_or_else(|| null(lowerer));
    let (extra, extra_kind) = match args.get(required + 1) {
        Some(arg) if !matches!(&arg.value, ast::Expr::None(_)) => {
            let (v, ty) = lowerer.expr(&arg.value)?;
            (v, map_kind(ty).unwrap_or(0))
        }
        _ => (null(lowerer), 0),
    };

    let enabled = call_bool(lowerer, "zap_logging_prepare", vec![logger, level]).0;
    let write = lowerer.new_block();
    let done = lowerer.new_block();
    lowerer.set_term(Term::BrIf {
        cond: enabled,
        then_bb: write,
        else_bb: done,
    });
    lowerer.position(write);

    let mut values = substitutions
        .iter()
        .map(|arg| &arg.value)
        .map(|expr| {
            if matches!(expr, ast::Expr::None(_)) {
                Ok((lowerer.strconst("None"), Ty::Ptr))
            } else {
                lowerer.expr(expr)
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut mapping = null(lowerer);
    let mut mapping_kind = 0;
    if let [(value, ty)] = values.as_slice() {
        if let Some(kind) = map_kind(*ty) {
            mapping = *value;
            mapping_kind = kind;
            values.clear();
        }
    }
    let args = if values.is_empty() {
        null(lowerer)
    } else {
        let list = call_ret(lowerer, "zap_list_new", vec![], Ty::List(Elem::Ptr), false).0;
        for (v, ty) in values {
            let kind = if ty.is_float() {
                "f"
            } else if ty == Ty::I1 {
                "b"
            } else if ty.int_width().is_some() && ty != Ty::Char {
                if matches!(ty, Ty::U8 | Ty::U16 | Ty::U32 | Ty::U64) {
                    "u"
                } else {
                    "i"
                }
            } else {
                "s"
            };
            let kind = lowerer.strconst(kind);
            let text = lowerer.render_value(v, ty, RenderMode::Str)?;
            call_void(lowerer, "zap_list_push_ptr", vec![list, kind], false);
            call_void(lowerer, "zap_list_push_ptr", vec![list, text], false);
        }
        list
    };
    let mapping_kind = lowerer.iconst(Ty::I64, mapping_kind);
    let extra_kind = lowerer.iconst(Ty::I64, extra_kind);
    call_void(
        lowerer,
        "zap_logging_logger_record",
        vec![
            logger,
            level,
            msg,
            args,
            mapping,
            mapping_kind,
            extra,
            extra_kind,
            exc_info,
            exc,
        ],
        false,
    );
    lowerer.set_term(Term::Br(done));
    lowerer.position(done);
    Ok((lowerer.iconst(Ty::I32, 0), Ty::I32))
}

pub(crate) fn lower_logger_method(
    lowerer: &mut FnLower,
    logger: Value,
    method: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    if let Some((level, required)) = logging_emitter(method) {
        return emit(lowerer, logger, method, args, level, required);
    }
    let (module, params) = if let Some(params) = seam_method_params("logging.Logger", method) {
        ("logging.Logger", params)
    } else {
        (
            "logging",
            seam_method_params("logging", method).expect("checked logger method"),
        )
    };
    let args = super::lower_seam_args(lowerer, module, method, params, args)?;
    let ty = logger_ty(lowerer);
    let children = Ty::List(Elem::Struct(lowerer.ctx.ids[LOGGER]));
    if matches!(method, "setLevel" | "set_level") {
        let (level, ty) = lowerer.expr(&args[0].value)?;
        let (symbol, throwing) = if ty == Ty::Ptr {
            ("zap_logging_logger_set_level_name", true)
        } else {
            ("zap_logging_logger_set_level", false)
        };
        return Ok(call_void(lowerer, symbol, vec![logger, level], throwing));
    }
    let mut values = vec![logger];
    values.extend(lower_args(lowerer, &args)?);
    Ok(match method {
        "addHandler" => call_void(lowerer, "zap_logging_logger_add_handler", values, false),
        "removeHandler" => call_void(lowerer, "zap_logging_logger_remove_handler", values, false),
        "hasHandlers" => call_bool(lowerer, "zap_logging_logger_has_handlers", values),
        "getName" => call_ret(lowerer, "zap_logging_logger_name", values, Ty::Ptr, false),
        "getParent" => call_ret(lowerer, "zap_logging_logger_parent", values, ty, false),
        "getChild" => call_ret(lowerer, "zap_logging_logger_child", values, ty, false),
        "getChildren" => call_ret(
            lowerer,
            "zap_logging_logger_children",
            values,
            children,
            false,
        ),
        "setPropagate" => call_void(lowerer, "zap_logging_logger_set_propagate", values, false),
        "setDisabled" => call_void(lowerer, "zap_logging_logger_set_disabled", values, false),
        "getPropagate" => call_bool(lowerer, "zap_logging_logger_propagate", values),
        "getDisabled" => call_bool(lowerer, "zap_logging_logger_disabled", values),
        "getEffectiveLevel" | "get_level" => call_ret(
            lowerer,
            "zap_logging_logger_effective_level",
            values,
            Ty::I64,
            false,
        ),
        "isEnabledFor" | "is_enabled_for" => {
            call_bool(lowerer, "zap_logging_logger_enabled", values)
        }
        _ => return Err(crate::lower::err("unknown logging logger method")),
    })
}

pub(crate) fn lower_handler_method(
    lowerer: &mut FnLower,
    handler: Value,
    method: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let module = "logging.Handler";
    let params = seam_method_params(module, method).expect("checked handler method");
    let args = super::lower_seam_args(lowerer, module, method, params, args)?;
    let mut values = vec![handler];
    if method == "setLevel" {
        let (level, ty) = lowerer.expr(&args[0].value)?;
        let (symbol, throwing) = if ty == Ty::Ptr {
            ("zap_logging_handler_set_level_name", true)
        } else {
            ("zap_logging_handler_set_level", false)
        };
        return Ok(call_void(lowerer, symbol, vec![handler, level], throwing));
    }
    values.extend(lower_args(lowerer, &args)?);
    Ok(match method {
        "setFormat" => call_void(lowerer, "zap_logging_handler_set_format", values, true),
        "setName" => call_void(lowerer, "zap_logging_handler_set_name", values, false),
        "getName" => call_ret(lowerer, "zap_logging_handler_name", values, Ty::Ptr, false),
        "setTerminator" => call_void(lowerer, "zap_logging_handler_set_terminator", values, false),
        "getTerminator" => call_ret(
            lowerer,
            "zap_logging_handler_terminator",
            values,
            Ty::Ptr,
            false,
        ),
        "isClosed" => call_bool(lowerer, "zap_logging_handler_closed", values),
        "flush" => call_void(lowerer, "zap_logging_handler_flush", values, false),
        "close" => call_void(lowerer, "zap_logging_handler_close", values, false),
        _ => return Err(crate::lower::err("unknown logging handler method")),
    })
}
