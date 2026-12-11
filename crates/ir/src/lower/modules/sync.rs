//! `sync` module — lowering facet (ticket #103, D-0032).
//!
//! Emits the backing `zap_mutex_*` / `zap_waitgroup_*` / `zap_once_*` runtime
//! calls. The handle is a `Ptr`; the count argument is an `int64` word.
//! [`lower_args`] passes the handle through and coerces integer arguments to
//! `i64`. Most are infallible from the lowering's view and lower to plain
//! (non-throwing) calls. The misuse paths that raise a **catchable** exception
//! in the runtime — a negative `WaitGroup` counter (`add`/`done`) and releasing
//! an un-acquired `RLock` (`rlock_unlock`) — lower through an unwind edge
//! (`throwing: true`) so `try/except` in the calling frame catches them (#1566).

use zapc_syntax::ast;

use super::support::{call_bool, call_bool_throwing, call_ret, call_void, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "sync",
    lower,
};

fn handle_type(lowerer: &FnLower, name: &str) -> Result<Ty, LowerError> {
    lowerer
        .ctx
        .ids
        .get(name)
        .copied()
        .filter(|sid| lowerer.ctx.prelude_ids.contains(sid))
        .map(Ty::Struct)
        .ok_or_else(|| err(format!("missing builtin synchronization type {name}")))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if method == "once_do" {
        let span = args
            .first()
            .ok_or_else(|| err("missing Once argument"))?
            .span;
        return lowerer
            .call(&ast::Expr::Name("__sync_once_do".into(), span), args)
            .map(Some);
    }
    let timed = matches!(
        method,
        "lock_timeout" | "event_wait_timeout" | "sem_acquire_timeout"
    );
    let a = if timed {
        let [handle, seconds] = args else {
            return Err(err("invalid sync timeout arguments"));
        };
        let (handle, _) = lowerer.expr(&handle.value)?;
        let (seconds, ty) = lowerer.expr(&seconds.value)?;
        let seconds = lowerer.convert(seconds, ty, Ty::F64);
        vec![handle, seconds]
    } else {
        lower_args(lowerer, args)?
    };
    Ok(Some(match method {
        // Mutex
        "mutex" => call_ret(
            lowerer,
            "zap_mutex_new",
            a,
            handle_type(lowerer, "SyncMutex")?,
            false,
        ),
        "lock" => call_void(lowerer, "zap_mutex_lock", a, false),
        "unlock" => call_void(lowerer, "zap_mutex_unlock", a, false),
        "trylock" => call_bool(lowerer, "zap_mutex_trylock", a),
        // WaitGroup
        "waitgroup" => call_ret(
            lowerer,
            "zap_waitgroup_new",
            a,
            handle_type(lowerer, "SyncWaitGroup")?,
            false,
        ),
        // A negative resulting counter raises a catchable exception in the
        // runtime (#1566), so `add`/`done` must lower through an unwind edge.
        "add" => call_void(lowerer, "zap_waitgroup_add", a, true),
        "done" => call_void(lowerer, "zap_waitgroup_done", a, true),
        "wait" => call_void(lowerer, "zap_waitgroup_wait", a, false),
        // Once
        "once" => call_ret(
            lowerer,
            "zap_once_new",
            a,
            handle_type(lowerer, "SyncOnce")?,
            false,
        ),
        "once_begin" => call_bool_throwing(lowerer, "zap_once_begin", a),
        "once_end" => call_void(lowerer, "zap_once_end", a, true),
        "once_abort" => call_void(lowerer, "zap_once_abort", a, true),
        // Mutex timed acquire (I#175).
        "lock_timeout" => call_bool_throwing(lowerer, "zap_mutex_lock_timeout", a),
        // RLock (I#175).
        "rlock" => call_ret(
            lowerer,
            "zap_rlock_new",
            a,
            handle_type(lowerer, "SyncRLock")?,
            false,
        ),
        "rlock_lock" => call_void(lowerer, "zap_rlock_lock", a, false),
        // Releasing an un-acquired RLock raises a catchable exception (#1566).
        "rlock_unlock" => call_void(lowerer, "zap_rlock_unlock", a, true),
        "rlock_trylock" => call_bool(lowerer, "zap_rlock_trylock", a),
        // Event (I#175).
        "event" => call_ret(
            lowerer,
            "zap_event_new",
            a,
            handle_type(lowerer, "SyncEvent")?,
            false,
        ),
        "event_set" => call_void(lowerer, "zap_event_set", a, false),
        "event_clear" => call_void(lowerer, "zap_event_clear", a, false),
        "event_is_set" => call_bool(lowerer, "zap_event_is_set", a),
        "event_wait" => call_void(lowerer, "zap_event_wait", a, false),
        "event_wait_timeout" => call_bool_throwing(lowerer, "zap_event_wait_timeout", a),
        // Semaphore (I#175).
        "semaphore" => call_ret(
            lowerer,
            "zap_sem_new",
            a,
            handle_type(lowerer, "SyncSemaphore")?,
            true,
        ),
        "sem_acquire" => call_void(lowerer, "zap_sem_acquire", a, false),
        "sem_acquire_timeout" => call_bool_throwing(lowerer, "zap_sem_acquire_timeout", a),
        "sem_release" => call_void(lowerer, "zap_sem_release", a, true),
        // Condition (I#175).
        "condition" => call_ret(
            lowerer,
            "zap_cond_new",
            a,
            handle_type(lowerer, "SyncCondition")?,
            false,
        ),
        "cond_acquire" => call_void(lowerer, "zap_cond_acquire", a, false),
        "cond_release" => call_void(lowerer, "zap_cond_release", a, true),
        "cond_wait" => call_void(lowerer, "zap_cond_wait", a, true),
        "cond_notify" => call_void(lowerer, "zap_cond_notify", a, true),
        "cond_notify_all" => call_void(lowerer, "zap_cond_notify_all", a, true),
        _ => return Ok(None),
    }))
}
