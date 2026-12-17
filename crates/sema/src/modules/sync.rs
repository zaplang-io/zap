//! Type checks for the positional-only flat synchronization API.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, ArgSpread, Expr};
use zapc_syntax::span::Span;

use super::{check_seam_arity, ModuleCheck};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "sync",
    check,
};

pub(crate) fn is_handle(checker: &Checker, ty: &Ty) -> bool {
    matches!(ty, Ty::Named(name, _) if zapc_syntax::seam::is_sync_type(name)
        && checker.structs.get(name).is_some_and(|info| info.is_prelude))
}

enum Operand {
    Handle(&'static str),
    Count,
    Seconds,
    Callback,
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The underscore-prefixed entry points are the `_mutex_*` / `_rlock_*` / `_rw_*` / `_cond_*` / `_sem_*` primitives behind the prelude lock wrappers (#2483). Outside a
    // compiler-internal (prelude-origin) body fall through to `None`, so the
    // registry reports "module 'sync' has no function '…'".
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    use Operand::*;
    let (public, operands, returns): (&str, &[Operand], Option<Ty>) = match method {
        "rwmutex" | "RWMutex" => ("RWMutex", &[], None),
        "_rw_rlock" | "_rw_runlock" | "_rw_wlock" | "_rw_wunlock" => {
            ("", &[Handle("$SyncRWMutex")], Some(Ty::Unit))
        }
        "mutex" | "Mutex" => ("Mutex", &[], None),
        "waitgroup" | "WaitGroup" => ("WaitGroup", &[], None),
        "once" | "Once" => ("Once", &[], None),
        "rlock" | "RLock" => ("RLock", &[], None),
        "event" | "Event" => ("Event", &[], None),
        "semaphore" | "Semaphore" => ("Semaphore", &[Count], None),
        "condition" | "Condition" => ("Condition", &[], None),
        "_mutex_release" => ("", &[Handle("$SyncMutex")], Some(Ty::Unit)),
        "_mutex_locked" => ("", &[Handle("$SyncMutex")], Some(Ty::Bool)),
        "_rlock_locked" => ("", &[Handle("$SyncRLock")], Some(Ty::Bool)),
        "_rlock_timeout" => ("", &[Handle("$SyncRLock"), Seconds], Some(Ty::Bool)),
        "_sem_release" => ("", &[Handle("$SyncSemaphore"), Count], Some(Ty::Unit)),
        "wait_timeout" => ("", &[Handle("$SyncWaitGroup"), Seconds], Some(Ty::Bool)),
        "_cond_acquire_timeout" | "_cond_wait_timeout" => {
            ("", &[Handle("$SyncCondition"), Seconds], Some(Ty::Bool))
        }
        "lock" | "unlock" => ("", &[Handle("$SyncMutex")], Some(Ty::Unit)),
        "trylock" => ("", &[Handle("$SyncMutex")], Some(Ty::Bool)),
        "lock_timeout" => ("", &[Handle("$SyncMutex"), Seconds], Some(Ty::Bool)),
        "add" => ("", &[Handle("$SyncWaitGroup"), Count], Some(Ty::Unit)),
        "done" | "wait" => ("", &[Handle("$SyncWaitGroup")], Some(Ty::Unit)),
        "once_begin" => ("", &[Handle("$SyncOnce")], Some(Ty::Bool)),
        "once_do" => ("", &[Handle("$SyncOnce"), Callback], Some(Ty::Unit)),
        "once_end" | "once_abort" => ("", &[Handle("$SyncOnce")], Some(Ty::Unit)),
        "rlock_lock" | "rlock_unlock" => ("", &[Handle("$SyncRLock")], Some(Ty::Unit)),
        "rlock_trylock" => ("", &[Handle("$SyncRLock")], Some(Ty::Bool)),
        "event_set" | "event_clear" | "event_wait" => ("", &[Handle("$SyncEvent")], Some(Ty::Unit)),
        "event_is_set" => ("", &[Handle("$SyncEvent")], Some(Ty::Bool)),
        "event_wait_timeout" => ("", &[Handle("$SyncEvent"), Seconds], Some(Ty::Bool)),
        "sem_acquire" | "sem_release" => ("", &[Handle("$SyncSemaphore")], Some(Ty::Unit)),
        "sem_acquire_timeout" => ("", &[Handle("$SyncSemaphore"), Seconds], Some(Ty::Bool)),
        "cond_acquire" | "cond_release" | "cond_wait" | "cond_notify_all" => {
            ("", &[Handle("$SyncCondition")], Some(Ty::Unit))
        }
        "cond_notify" => ("", &[Handle("$SyncCondition"), Count], Some(Ty::Unit)),
        _ => return None,
    };
    check_seam_arity(
        checker,
        "sync",
        method,
        args.len(),
        if method == "Semaphore" {
            0
        } else {
            operands.len()
        },
        operands.len(),
        span,
    );
    for (index, arg) in args.iter().enumerate() {
        let ty = checker.infer(&arg.value);
        if arg.name.is_some() || arg.spread != ArgSpread::None {
            checker.error(
                ErrorCode::ZAP4023,
                format!("sync.{method}() takes positional arguments"),
                arg.span,
            );
            continue;
        }
        let Some(operand) = operands.get(index) else {
            continue;
        };
        let (valid, expected) = match operand {
            Handle(name) => (
                matches!(&ty, Ty::Named(actual, _) if actual == name) && is_handle(checker, &ty),
                format!("sync.{}", name.trim_start_matches("Sync")),
            ),
            Count => (
                (ty.is_int() && checker.coercible(&ty, &Ty::Int64))
                    || matches!(ty, Ty::Uint8 | Ty::Uint16 | Ty::Uint32),
                "an int64 count".into(),
            ),
            Callback => (
                match &arg.value {
                    Expr::Lambda { params, body, .. } => {
                        params.is_empty() && matches!(checker.infer(body), Ty::Unit | Ty::Unknown)
                    }
                    _ => {
                        matches!(&ty, Ty::Func(sig) if sig.params.is_empty() && sig.ret == Ty::Unit)
                    }
                },
                "a callable with no arguments or result".into(),
            ),
            Seconds => (
                ty.is_numeric() && !matches!(ty, Ty::Bool | Ty::Bigint | Ty::Complex),
                "a real timeout in seconds".into(),
            ),
        };
        if matches!(arg.value, Expr::None(_))
            || (!valid && (ty != Ty::Unknown || matches!(arg.value, Expr::Lambda { .. })))
        {
            checker.error(
                ErrorCode::ZAP4021,
                format!("sync.{method}() expects {expected}, got {}", ty.display()),
                expr_span(&arg.value),
            );
        }
    }
    if let Some(ty) = returns {
        return Some(ty);
    }
    let name =
        zapc_syntax::seam::sync_type(&format!("sync.{public}")).expect("registered sync type");
    let ty = Ty::Named(name.into(), vec![]);
    if is_handle(checker, &ty) {
        Some(ty)
    } else {
        checker.error(
            ErrorCode::ZAP4024,
            format!("the builtin sync.{public} type is shadowed"),
            span,
        );
        Some(Ty::Unknown)
    }
}
