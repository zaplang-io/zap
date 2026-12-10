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
pub(crate) const FORMATTER: &str = "$logging_formatter";
pub(crate) const FILTER: &str = "$logging_filter";
pub(crate) const RECORD: &str = "$logging_record";

pub(crate) fn record_kind(lowerer: &FnLower, ty: Ty) -> Option<&'static str> {
    [
        (FORMATTER, "Formatter"),
        (FILTER, "Filter"),
        (RECORD, "LogRecord"),
    ]
    .into_iter()
    .find_map(|(symbol, class)| (ty == Ty::Struct(lowerer.ctx.ids[symbol])).then_some(class))
}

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
    if method == "basicConfig" {
        return lower_basic_config(lowerer, args).map(Some);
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
    if let Some(result) = lower_extension_constructor(lowerer, method, args)? {
        return Ok(Some(result));
    }
    let mut a = lower_args(lowerer, args)?;
    let handler = Ty::Struct(lowerer.ctx.ids[HANDLER]);
    Ok(Some(match method {
        "LogRecord" => {
            if a.len() < 4 {
                a.push(lowerer.strconst(""));
            }
            if a.len() < 5 {
                a.push(lowerer.iconst(Ty::I64, 0));
            }
            if a.len() < 6 {
                a.push(lowerer.strconst(""));
            }
            call_ret(
                lowerer,
                "zap_logging_saved_record",
                a,
                Ty::Struct(lowerer.ctx.ids[RECORD]),
                false,
            )
        }
        "shutdown" => call_void(lowerer, "zap_logging_shutdown", a, false),
        "setUtc" => call_void(lowerer, "zap_logging_set_utc", a, false),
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
    let msg_arg = &args[required - 1];
    let (msg, _) = lowerer.expr(&msg_arg.value)?;
    let name = lowerer.func.name.clone();
    let origin = lowerer
        .ctx
        .module_locations
        .iter()
        .filter(|(prefix, _)| name.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len());
    let loc = origin.map(|(_, loc)| loc).or(lowerer.ctx.loc.as_ref());
    let name = origin
        .and_then(|(prefix, _)| name.strip_prefix(prefix))
        .unwrap_or(&name);
    let (file, line) = crate::lower::LocInfo::file_line(loc, msg_arg.span);
    let file = lowerer.strconst(&file);
    let line = lowerer.iconst(Ty::I64, i64::from(line));
    let function = lowerer.strconst(name);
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
    let dispatch = call_ret(
        lowerer,
        "zap_logging_dispatch",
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
            file,
            line,
            function,
        ],
        Ty::Ptr,
        false,
    )
    .0;
    let worker = dispatch_worker(lowerer)?;
    let run = lowerer.new_block();
    branch_present(lowerer, dispatch, run, done);
    lowerer.position(run);
    call_void(lowerer, worker, vec![dispatch], true);
    lowerer.set_term(Term::Br(done));
    lowerer.position(done);
    Ok((lowerer.iconst(Ty::I32, 0), Ty::I32))
}

pub(super) fn lower_callback_args(
    lowerer: &mut FnLower,
    method: &str,
    params: &[&str],
    args: &[ast::Arg],
) -> Option<Result<Vec<ast::Arg>, LowerError>> {
    if !matches!(method, "Handler" | "Formatter" | "Filter") {
        return None;
    }
    let record = Ty::Struct(lowerer.ctx.ids[RECORD]);
    let materialized = args
        .iter()
        .enumerate()
        .map(|(index, arg)| {
            let parameter = arg.name.as_deref().or_else(|| params.get(index).copied());
            let callback = match (method, parameter) {
                ("Handler", Some("emit")) => Some(("emit", vec![record, Ty::Ptr], Ty::Void)),
                ("Formatter", Some("render")) => Some(("render", vec![record], Ty::Ptr)),
                ("Filter", Some("predicate")) => Some(("predicate", vec![record], Ty::I1)),
                ("Filter", Some("transform")) => Some(("transform", vec![record], record)),
                _ => None,
            };
            let contextual = callback.map(|(name, params, ret)| {
                let id = lowerer.ctx.fn_sigs.borrow_mut().intern(params, ret);
                (name, 0, Ty::Func(id))
            });
            lowerer
                .materialize_seam_args(std::slice::from_ref(arg), contextual)
                .map(|mut materialized| materialized.remove(0))
        })
        .collect::<Result<Vec<_>, _>>();
    Some(materialized.map(|args| super::reorder_seam_args("logging", method, params, &args)))
}

fn lower_extension_constructor(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    let str_at = |lowerer: &mut FnLower, i: usize, fallback: &str| -> Result<Value, LowerError> {
        match args.get(i) {
            Some(arg) if !matches!(arg.value, ast::Expr::None(_)) => {
                Ok(lowerer.expr(&arg.value)?.0)
            }
            _ => Ok(lowerer.strconst(fallback)),
        }
    };
    let opt_arg = |i: usize| {
        args.get(i)
            .filter(|arg| !matches!(arg.value, ast::Expr::None(_)))
    };
    let callback = |lowerer: &mut FnLower, i: usize| -> Result<Value, LowerError> {
        let Some(arg) = opt_arg(i) else {
            return Ok(lowerer.iconst(Ty::I64, 0));
        };
        let (closure, _) = lowerer.expr(&arg.value)?;
        Ok(call_ret(
            lowerer,
            "zap_logging_store_callback",
            vec![closure],
            Ty::I64,
            true,
        )
        .0)
    };
    let (symbol, values, result) = match method {
        "Handler" => (
            "zap_logging_callback_handler",
            vec![callback(lowerer, 0)?],
            HANDLER,
        ),
        "Formatter" => {
            let format = str_at(lowerer, 0, "")?;
            let datefmt = str_at(lowerer, 1, "")?;
            let style = str_at(lowerer, 2, "%")?;
            let utc = if let Some(arg) = opt_arg(3) {
                let (value, ty) = lowerer.expr(&arg.value)?;
                lowerer.coerce(value, ty, Ty::I64)
            } else {
                lowerer.iconst(Ty::I64, -1)
            };
            let fields = if let Some(arg) = opt_arg(4) {
                lowerer.expr(&arg.value)?.0
            } else {
                null(lowerer)
            };
            let render = callback(lowerer, 5)?;
            (
                "zap_logging_formatter_with_render",
                vec![format, datefmt, style, utc, fields, render],
                FORMATTER,
            )
        }
        "Filter" => {
            let name = str_at(lowerer, 0, "")?;
            let replacement = if let Some(arg) = opt_arg(1) {
                lowerer.expr(&arg.value)?.0
            } else {
                null(lowerer)
            };
            let predicate = callback(lowerer, 2)?;
            let transform = callback(lowerer, 3)?;
            (
                "zap_logging_filter_with_callbacks",
                vec![name, replacement, predicate, transform],
                FILTER,
            )
        }
        _ => return Ok(None),
    };
    let ty = Ty::Struct(lowerer.ctx.ids[result]);
    Ok(Some(call_ret(lowerer, symbol, values, ty, true)))
}

fn branch_present(lowerer: &mut FnLower, value: Value, yes: BlockId, no: BlockId) {
    let absent = null(lowerer);
    let cond = lowerer.new_value(Ty::I1);
    lowerer.emit(Inst::ICmp {
        dest: cond,
        pred: CmpPred::Ne,
        lhs: value,
        rhs: absent,
    });
    lowerer.set_term(Term::BrIf {
        cond,
        then_bb: yes,
        else_bb: no,
    });
}

fn call_hook(
    lowerer: &mut FnLower,
    symbol: &str,
    target: Value,
    params: &[Ty],
    result: Ty,
) -> (Value, u32) {
    let signature = lowerer
        .ctx
        .fn_sigs
        .borrow_mut()
        .intern(params.to_vec(), result);
    let (closure, _) = call_ret(lowerer, symbol, vec![target], Ty::Func(signature), false);
    (closure, signature)
}

// Keep the callback state machine in one generated Zap function per module.
// The compiler roots its record and plan slots across closures. Each call can
// unwind through the ordinary Zap exception edge without a native frame owning
// a lock or relying on raw pointers into a movable GC object.
fn dispatch_worker(lowerer: &FnLower) -> Result<&'static str, LowerError> {
    const NAME: &str = "$logging_dispatch";
    if lowerer
        .ctx
        .generated
        .borrow()
        .iter()
        .any(|func| func.name == NAME)
    {
        return Ok(NAME);
    }
    let mut worker = FnLower::new(
        NAME.into(),
        vec![Ty::Ptr],
        Ty::Void,
        false,
        false,
        lowerer.sigs,
        lowerer.ctx,
    );
    let plan = 0;
    let record_ty = Ty::Struct(worker.ctx.ids[RECORD]);
    let base_slot = worker.entry_alloca(record_ty);
    let record_slot = worker.entry_alloca(record_ty);
    let text_slot = worker.entry_alloca(Ty::Ptr);
    let record = call_ret(
        &mut worker,
        "zap_logging_dispatch_record",
        vec![plan],
        record_ty,
        false,
    )
    .0;
    worker.store(record_slot, record);

    let step = worker.new_block();
    let done = worker.new_block();
    let reject = worker.new_block();
    worker.set_term(Term::Br(step));
    worker.position(step);
    let kind = call_ret(
        &mut worker,
        "zap_logging_dispatch_step",
        vec![plan],
        Ty::I64,
        false,
    )
    .0;

    // Keep these tags synchronized with runtime/logging_dispatch.inc.c.
    let branches: Vec<_> = (1..=9).map(|tag| (tag, worker.new_block())).collect();
    for &(tag, body) in &branches {
        let constant = worker.iconst(Ty::I64, tag);
        let cond = worker.new_value(Ty::I1);
        worker.emit(Inst::ICmp {
            dest: cond,
            pred: CmpPred::Eq,
            lhs: kind,
            rhs: constant,
        });
        let next = worker.new_block();
        worker.set_term(Term::BrIf {
            cond,
            then_bb: body,
            else_bb: next,
        });
        worker.position(next);
    }
    worker.set_term(Term::Br(done));

    for (tag, body) in branches {
        worker.position(body);
        match tag {
            1 | 3 => {
                let record = worker.load(record_slot, record_ty);
                let updated = if tag == 1 {
                    call_ret(
                        &mut worker,
                        "zap_logging_dispatch_prefix",
                        vec![plan, record],
                        record_ty,
                        false,
                    )
                    .0
                } else {
                    let (closure, sig) = call_hook(
                        &mut worker,
                        "zap_logging_dispatch_callback",
                        plan,
                        &[record_ty],
                        record_ty,
                    );
                    worker.emit_closure_call(closure, sig, vec![record])?.0
                };
                let keep = worker.new_block();
                branch_present(&mut worker, updated, keep, reject);
                worker.position(keep);
                worker.store(record_slot, updated);
            }
            2 => {
                let record = worker.load(record_slot, record_ty);
                let (closure, sig) = call_hook(
                    &mut worker,
                    "zap_logging_dispatch_callback",
                    plan,
                    &[record_ty],
                    Ty::I1,
                );
                let (cond, _) = worker.emit_closure_call(closure, sig, vec![record])?;
                worker.set_term(Term::BrIf {
                    cond,
                    then_bb: step,
                    else_bb: reject,
                });
                continue;
            }
            4 => {
                let record = worker.load(record_slot, record_ty);
                worker.store(base_slot, record);
            }
            5 => {
                let record = worker.load(base_slot, record_ty);
                worker.store(record_slot, record);
            }
            6 | 7 => {
                let record = worker.load(record_slot, record_ty);
                let text = if tag == 6 {
                    let (closure, sig) = call_hook(
                        &mut worker,
                        "zap_logging_dispatch_callback",
                        plan,
                        &[record_ty],
                        Ty::Ptr,
                    );
                    worker.emit_closure_call(closure, sig, vec![record])?.0
                } else {
                    call_ret(
                        &mut worker,
                        "zap_logging_dispatch_format",
                        vec![plan, record],
                        Ty::Ptr,
                        false,
                    )
                    .0
                };
                let keep = worker.new_block();
                branch_present(&mut worker, text, keep, reject);
                worker.position(keep);
                worker.store(text_slot, text);
            }
            8 => {
                let text = worker.load(text_slot, Ty::Ptr);
                call_void(
                    &mut worker,
                    "zap_logging_dispatch_write",
                    vec![plan, text],
                    false,
                );
            }
            9 => {
                let record = worker.load(record_slot, record_ty);
                let text = worker.load(text_slot, Ty::Ptr);
                let (closure, sig) = call_hook(
                    &mut worker,
                    "zap_logging_dispatch_callback",
                    plan,
                    &[record_ty, Ty::Ptr],
                    Ty::Void,
                );
                worker.emit_closure_call(closure, sig, vec![record, text])?;
            }
            _ => unreachable!(),
        }
        worker.set_term(Term::Br(step));
    }
    worker.position(reject);
    call_void(
        &mut worker,
        "zap_logging_dispatch_reject",
        vec![plan],
        false,
    );
    worker.set_term(Term::Br(step));
    worker.position(done);
    worker.set_term(Term::Ret(None));
    lowerer.ctx.generated.borrow_mut().push(worker.func);
    Ok(NAME)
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
        "addFilter" => call_void(lowerer, "zap_logging_logger_add_filter", values, false),
        "removeFilter" => call_void(lowerer, "zap_logging_logger_remove_filter", values, false),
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
        "addFilter" => call_void(lowerer, "zap_logging_handler_add_filter", values, false),
        "removeFilter" => call_void(lowerer, "zap_logging_handler_remove_filter", values, false),
        "setFormatter" => call_void(lowerer, "zap_logging_handler_set_formatter", values, false),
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

pub(crate) fn lower_record_method(
    lowerer: &mut FnLower,
    receiver: Value,
    class: &str,
    method: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let module = format!("logging.{class}");
    let params = seam_method_params(&module, method).expect("checked record method");
    let args = super::lower_seam_args(lowerer, &module, method, params, args)?;
    if matches!(
        (class, method),
        ("Formatter", "format") | ("Filter", "filter")
    ) {
        return call_record_method(lowerer, receiver, class, &args);
    }
    let mut values = vec![receiver];
    values.extend(lower_args(lowerer, &args)?);
    Ok(match (class, method) {
        ("Formatter", "formatTime") => call_ret(
            lowerer,
            "zap_logging_formatter_time",
            values,
            Ty::Ptr,
            false,
        ),
        ("Formatter", "formatException") => call_ret(
            lowerer,
            "zap_logging_formatter_exception",
            values,
            Ty::Ptr,
            false,
        ),
        ("Formatter", "usesTime") => call_bool(lowerer, "zap_logging_formatter_uses_time", values),
        ("Formatter", "setUtc") => {
            call_void(lowerer, "zap_logging_formatter_set_utc", values, false)
        }
        ("LogRecord", "getMessage") => call_ret(
            lowerer,
            "zap_logging_record_message",
            values,
            Ty::Ptr,
            false,
        ),
        ("LogRecord", "getName") => {
            call_ret(lowerer, "zap_logging_record_name", values, Ty::Ptr, false)
        }
        ("LogRecord", "getLevel") => {
            call_ret(lowerer, "zap_logging_record_level", values, Ty::I64, false)
        }
        ("LogRecord", "getField") => {
            call_ret(lowerer, "zap_logging_record_field", values, Ty::Ptr, true)
        }
        ("LogRecord", "withMessage") => call_ret(
            lowerer,
            "zap_logging_record_with_message",
            values,
            Ty::Struct(lowerer.ctx.ids[RECORD]),
            false,
        ),
        _ => return Err(crate::lower::err("unknown logging record method")),
    })
}

fn call_record_method(
    lowerer: &mut FnLower,
    receiver: Value,
    class: &str,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let (record, ty) = lowerer.expr(&args[0].value)?;
    let predicate = class == "Filter";
    let result = if predicate { Ty::I1 } else { Ty::Ptr };
    let symbol = if predicate {
        "zap_logging_filter_callback"
    } else {
        "zap_logging_formatter_callback"
    };
    let slot = lowerer.entry_alloca(result);
    let done = lowerer.new_block();
    if predicate {
        let prefix = call_bool(lowerer, "zap_logging_filter_accept", vec![receiver, record]).0;
        lowerer.store(slot, prefix);
        let accepted = lowerer.new_block();
        lowerer.set_term(Term::BrIf {
            cond: prefix,
            then_bb: accepted,
            else_bb: done,
        });
        lowerer.position(accepted);
    }
    let (closure, sig) = call_hook(lowerer, symbol, receiver, &[ty], result);
    let invoke = lowerer.new_block();
    let fallback = lowerer.new_block();
    branch_present(lowerer, closure, invoke, fallback);
    lowerer.position(invoke);
    let value = lowerer.emit_closure_call(closure, sig, vec![record])?.0;
    lowerer.store(slot, value);
    lowerer.set_term(Term::Br(done));
    lowerer.position(fallback);
    if !predicate {
        let value = call_ret(
            lowerer,
            "zap_logging_formatter_render",
            vec![receiver, record],
            Ty::Ptr,
            true,
        )
        .0;
        lowerer.store(slot, value);
    }
    lowerer.set_term(Term::Br(done));
    lowerer.position(done);
    Ok((lowerer.load(slot, result), result))
}

fn lower_basic_config(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let mut values = Vec::with_capacity(12);
    let has = |index: usize| {
        args.get(index)
            .filter(|a| !matches!(a.value, ast::Expr::None(_)))
    };
    let mut level_kind = 0;
    let mut level_number = lowerer.iconst(Ty::I64, 0);
    let mut level_name = null(lowerer);
    if let Some(a) = has(0) {
        let (value, ty) = lowerer.expr(&a.value)?;
        if ty == Ty::Ptr {
            level_kind = 2;
            level_name = value;
        } else {
            level_kind = 1;
            level_number = lowerer.coerce(value, ty, Ty::I64);
        }
    }
    values.extend([
        lowerer.iconst(Ty::I64, level_kind),
        level_number,
        level_name,
    ]);
    for index in 1..=4 {
        values.push(match has(index) {
            Some(a) => lowerer.expr(&a.value)?.0,
            None => null(lowerer),
        });
    }
    let has_stream = lowerer.iconst(Ty::I64, i64::from(has(5).is_some()));
    let stream = match has(5) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => lowerer.iconst(Ty::I64, 2),
    };
    values.extend([has_stream, stream]);
    values.push(match has(6) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => null(lowerer),
    });
    values.push(match has(7) {
        Some(a) => {
            let (value, ty) = lowerer.expr(&a.value)?;
            lowerer.coerce(value, ty, Ty::I64)
        }
        None => lowerer.iconst(Ty::I64, 0),
    });
    values.push(match has(8) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => lowerer.strconst("%"),
    });
    Ok(call_void(lowerer, "zap_logging_basic_config", values, true))
}
