//! `threading` module — lowering facet (ticket #175).
//!
//! `threading.Thread(target=..., daemon=...)` constructs the prelude `struct
//! Thread` wrapping a fresh `zap_thread_new` handle (the datetime/json pattern:
//! a module method builds a compiler-known prelude type). The target is an
//! `fn()` value (I#163) stored in the struct and invoked by the prelude
//! `__thread_entry` trampoline via `CallClosure` — so the closure is called from
//! compiled Zap, rooted through the shadow stack, with no runtime C→Zap call.
//! The flat `threading._*` methods lower to the `zap_thread_*` / threading
//! runtime entry points in the "threading" section of `zaprt.c`.

use zapc_syntax::ast;

use super::support::{call_bool, call_bool_throwing, call_ret, call_void, lower_args};
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "threading",
    lower,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "threading",
    lower: |lowerer, name| {
        // Keep in sync with ZAP_THREAD_TIMEOUT_MAX in threading.inc.c.
        (name == "TIMEOUT_MAX").then(|| (lowerer.fconst(Ty::F64, 9_223_372_036.0), Ty::F64))
    },
};

fn wrapper_id(lowerer: &FnLower, name: &str) -> Result<u32, LowerError> {
    lowerer
        .ctx
        .ids
        .get(name)
        .copied()
        .filter(|sid| lowerer.ctx.prelude_ids.contains(sid))
        .ok_or_else(|| {
            err(format!(
                "threading.{name} requires the built-in prelude type"
            ))
        })
}

pub(super) fn callback_type(
    lowerer: &FnLower,
    method: &str,
) -> Result<Option<(&'static str, usize, Ty)>, LowerError> {
    match method {
        "Thread" => {
            let sid = wrapper_id(lowerer, "Thread")?;
            Ok(Some(("target", 0, lowerer.ctx.fields[sid as usize][0].1)))
        }
        "Timer" => Ok(Some((
            "function",
            1,
            lowerer.sigs["__threading_timer"].0[1],
        ))),
        "Barrier" => {
            let optional = lowerer.sigs["__threading_barrier"].0[1];
            let layout = super::super::optional_layout(lowerer.ctx, optional)
                .ok_or_else(|| err("threading.Barrier action is not optional"))?;
            Ok(Some(("action", 1, layout.payload_ty)))
        }
        _ => Ok(None),
    }
}

fn lower_thread_ctor(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let sid = wrapper_id(lowerer, "Thread")?;
    let [target, rest @ ..] = args else {
        return Err(err("threading.Thread requires target=..."));
    };
    if args.len() > 3 || args.iter().any(|a| a.name.is_some()) {
        return Err(err("invalid threading.Thread arguments"));
    }
    let target_ty = lowerer.ctx.fields[sid as usize][0].1;
    let target_v = lowerer.expr_coerced(&target.value, target_ty, zapc_diag::ErrorCode::ZAP4021)?;
    let daemon_v = match rest.first() {
        Some(arg) => lowerer.expr_coerced(&arg.value, Ty::I1, zapc_diag::ErrorCode::ZAP4021)?,
        None => {
            let d = lowerer.new_value(Ty::I1);
            lowerer.emit(Inst::BConst {
                dest: d,
                val: false,
            });
            d
        }
    };
    let name = match rest.get(1) {
        Some(arg) => lowerer.expr_coerced(&arg.value, Ty::Ptr, zapc_diag::ErrorCode::ZAP4021)?,
        None => {
            let null = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::NullConst { dest: null });
            null
        }
    };
    let (name, _) = call_ret(lowerer, "zap_thread_name", vec![name], Ty::Ptr, false);
    // `zap_thread_new` takes the daemon flag as an i64 word (its declared ABI);
    // widen the bool so the call parameter matches the function signature (an i1
    // argument produces an invalid LLVM module — caught only on the codegen leg).
    let daemon_word = lowerer.coerce(daemon_v, Ty::I1, Ty::I64);
    let (handle, _) = call_ret(
        lowerer,
        "zap_thread_new",
        vec![daemon_word],
        Ty::Bytes,
        false,
    );
    let d = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest: d, sid });
    lowerer.emit(Inst::FieldSet {
        base: d,
        sid,
        idx: 0,
        val: target_v,
    });
    lowerer.emit(Inst::FieldSet {
        base: d,
        sid,
        idx: 1,
        val: handle,
    });
    lowerer.emit(Inst::FieldSet {
        base: d,
        sid,
        idx: 2,
        val: name,
    });
    Ok((d, Ty::Struct(sid)))
}

/// Build a single-field wrapper struct `TypeName { _h: <handle> }` over a fresh
/// runtime handle produced by `new_func(handle_args)`. Backs the Python-shaped
/// `threading.Lock()`/`RLock()`/`Event()`/`Condition()`/`Semaphore(n)`
/// constructors; the handle itself comes from the shared `sync` runtime.
fn lower_wrapper_ctor(
    lowerer: &mut FnLower,
    type_name: &str,
    new_func: &str,
    handle_args: Vec<Value>,
) -> Result<(Value, Ty), LowerError> {
    let sid = wrapper_id(lowerer, type_name)?;
    let handle = lowerer.new_value(lowerer.ctx.fields[sid as usize][0].1);
    if matches!(new_func, "zap_sem_new" | "zap_bounded_sem_new") {
        lowerer.throwing_call(Some(handle), new_func, handle_args);
    } else {
        lowerer.emit(Inst::Call {
            dest: Some(handle),
            func: new_func.to_string(),
            args: handle_args,
        });
    }
    let d = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest: d, sid });
    lowerer.emit(Inst::FieldSet {
        base: d,
        sid,
        idx: 0,
        val: handle,
    });
    Ok((d, Ty::Struct(sid)))
}

fn lower_condition_ctor(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    if let Some(arg) = args.first() {
        let (lock, ty) = lowerer.expr(&arg.value)?;
        if let Ty::Struct(sid) = ty {
            let name = lowerer.ctx.names.get(sid as usize).map(String::as_str);
            let plain = match name {
                Some("Lock") if wrapper_id(lowerer, "Lock")? == sid => 1,
                Some("RLock") if wrapper_id(lowerer, "RLock")? == sid => 0,
                _ => return Err(err("threading.Condition requires Lock or RLock")),
            };
            let handle = lowerer.new_value(lowerer.ctx.fields[sid as usize][0].1);
            lowerer.emit(Inst::FieldGet {
                dest: handle,
                base: lock,
                sid,
                idx: 0,
            });
            let plain = lowerer.iconst(Ty::I64, plain);
            return lower_wrapper_ctor(
                lowerer,
                "Condition",
                "zap_cond_with_lock",
                vec![handle, plain],
            );
        }
        if ty != Ty::Ptr {
            return Err(err("threading.Condition requires Lock, RLock or None"));
        }
    }
    lower_wrapper_ctor(lowerer, "Condition", "zap_cond_new", vec![])
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // The constructors build a prelude wrapper struct inline; the rest are flat
    // runtime calls over the opaque handle.
    match method {
        "Thread" => return Ok(Some(lower_thread_ctor(lowerer, args)?)),
        "Condition" => return Ok(Some(lower_condition_ctor(lowerer, args)?)),
        "Timer" | "Barrier" => {
            wrapper_id(lowerer, method)?;
            let first = args
                .first()
                .ok_or_else(|| err(format!("missing {method} arguments")))?;
            let function = if method == "Timer" {
                "__threading_timer"
            } else {
                "__threading_barrier"
            };
            return lowerer
                .call(&ast::Expr::Name(function.to_string(), first.span), args)
                .map(Some);
        }
        _ => {}
    }
    if let Some((type_name, new_func)) = match method {
        "Lock" => Some(("Lock", "zap_mutex_new")),
        "RLock" => Some(("RLock", "zap_rlock_new")),
        "Event" => Some(("Event", "zap_event_new")),
        _ => None,
    } {
        return Ok(Some(lower_wrapper_ctor(
            lowerer,
            type_name,
            new_func,
            vec![],
        )?));
    }
    if matches!(method, "Semaphore" | "BoundedSemaphore") {
        // Semaphore(value=1): the initial permit count (defaults to 1).
        let count = match args.first() {
            Some(a) => {
                let (v, vt) = lowerer.expr(&a.value)?;
                lowerer.convert(v, vt, Ty::I64)
            }
            None => {
                let d = lowerer.new_value(Ty::I64);
                lowerer.emit(Inst::IConst { dest: d, val: 1 });
                d
            }
        };
        return Ok(Some(lower_wrapper_ctor(
            lowerer,
            method,
            if method == "Semaphore" {
                "zap_sem_new"
            } else {
                "zap_bounded_sem_new"
            },
            vec![count],
        )?));
    }
    let thread_result = match method {
        "main_thread" => Some(("__threading_main", false)),
        "current_thread" => Some(("__threading_current", false)),
        "enumerate" => Some(("__threading_enumerate", true)),
        "_load_main" => Some(("zap_threading_main", false)),
        "_current" => Some(("zap_threading_current", false)),
        "_enumerate" => Some(("zap_threading_enumerate", true)),
        _ => None,
    };
    if let Some((function, list)) = thread_result {
        let sid = wrapper_id(lowerer, "Thread")?;
        let ty = if list {
            Ty::List(Elem::Struct(sid))
        } else {
            Ty::Struct(sid)
        };
        return Ok(Some(call_ret(lowerer, function, vec![], ty, false)));
    }
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // Pin / unpin the calling coroutine's dedicated OS thread.
        "_pin" => call_void(lowerer, "zap_threading_pin", a, false),
        "active_count" => call_ret(lowerer, "zap_threading_active_count", a, Ty::I64, false),
        "get_ident" => call_ret(lowerer, "zap_threading_get_ident", a, Ty::I64, false),
        "get_native_id" => call_ret(lowerer, "zap_threading_get_native_id", a, Ty::I64, false),
        "_has_main" => call_bool(lowerer, "zap_threading_has_main", a),
        "_install_main" => call_void(lowerer, "zap_threading_install_main", a, false),
        "_ident" => call_ret(lowerer, "zap_thread_ident", a, Ty::I64, false),
        "_native_id" => call_ret(lowerer, "zap_thread_native_id", a, Ty::I64, false),
        "_daemon" => call_bool(lowerer, "zap_thread_daemon", a),
        "_set_daemon" => call_void(lowerer, "zap_thread_set_daemon", a, true),
        "_local_key" => call_void(lowerer, "zap_threading_local_key", a, false),
        "_local_clear" => call_void(lowerer, "zap_threading_local_clear", a, false),
        "_await_entry" => call_void(lowerer, "zap_thread_await_entry", a, false),
        "_enter" => call_void(lowerer, "zap_thread_enter", a, false),
        "_unpin" => call_void(lowerer, "zap_runtime_unlock_os_thread", a, false),
        // Thread lifecycle over the handle.
        "_register" => call_void(lowerer, "zap_thread_register", a, true),
        "_finish" => call_void(lowerer, "zap_thread_finish", a, false),
        "_lock_locked" => call_bool(lowerer, "zap_thread_lock_locked", a),
        "_rlock_locked" => call_bool(lowerer, "zap_thread_rlock_locked", a),
        "_rlock_timeout" => call_bool_throwing(lowerer, "zap_rlock_lock_timeout", a),
        "_cond_acquire_timeout" => call_bool_throwing(lowerer, "zap_cond_acquire_timeout", a),
        "_cond_wait_timeout" => call_bool_throwing(lowerer, "zap_cond_wait_timeout", a),
        "_sem_release" => call_void(lowerer, "zap_sem_release_n", a, true),
        "_validate_timeout" => call_void(lowerer, "zap_threading_validate_timeout", a, true),
        "_lock_release" => call_void(lowerer, "zap_thread_lock_release", a, true),
        "_join" => call_void(lowerer, "zap_thread_join", a, true),
        "_join_timeout" => call_bool_throwing(lowerer, "zap_thread_join_timeout", a),
        "_is_alive" => call_bool(lowerer, "zap_thread_is_alive", a),
        _ => return Ok(None),
    }))
}

impl FnLower<'_> {
    pub(in crate::lower) fn thread_property_method(
        &self,
        sid: u32,
        name: &str,
    ) -> Option<&'static str> {
        if self.ctx.prelude_ids.contains(&sid) {
            zapc_syntax::parser::threading_property_getter(&self.ctx.names[sid as usize], name)
        } else {
            None
        }
    }

    pub(in crate::lower) fn lower_thread_property_set(
        &mut self,
        receiver: Value,
        sid: u32,
        property: &str,
        value: Value,
    ) -> Result<(), LowerError> {
        if property != "daemon" {
            let wrapper = &self.ctx.names[sid as usize];
            return Err(err(format!("{wrapper}.{property} is read-only")));
        }
        self.throwing_call(None, "Thread___set_daemon", vec![receiver, value]);
        Ok(())
    }
}
