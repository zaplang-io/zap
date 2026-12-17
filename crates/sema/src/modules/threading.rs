//! `threading` module — sema facet (ticket #175).
//!
//! Python-`threading`-shaped OS-thread compatibility: a **migration escape
//! hatch**, explicitly not recommended (idiomatic Zap concurrency is coroutines
//! and channels). `threading.Thread(target=...)` returns the prelude `struct
//! Thread` (`crates/syntax/src/parser.rs`), whose methods (`start`, `join`,
//! `join_timeout`, `is_alive`) delegate to the flat `threading._*` runtime entry
//! points typed below. The thread runs its target on a dedicated OS thread
//! beyond `MAXPROCS` by pinning its coroutine via the #172 LockOSThread
//! substrate, so it still participates in precise-GC stop-the-world and the #120
//! moving collector through the ordinary shadow-stack roots.
//!
//! The `Lock`/`RLock`/`Event`/`Condition`/`Semaphore` primitives are shared with
//! the `sync` module (implemented once in the runtime, exposed on both
//! surfaces); their Python-shaped wrapper constructors are typed here.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, ArgSpread, Expr};
use zapc_syntax::span::Span;

use super::{expect_argc, expect_argc_range, ModuleCheck, ModuleConst};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "threading",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "threading",
    const_ty: |name| (name == "TIMEOUT_MAX").then_some(Ty::Float64),
};

/// Infer every argument (so each is still type-checked) and return the given
/// result type, requiring the argument count to fall within `[min, max]`.
fn infer_all(
    checker: &mut Checker,
    method: &str,
    args: &[Arg],
    min: usize,
    max: usize,
    span: Span,
) {
    if args.len() < min || args.len() > max {
        let want = if min == max {
            format!("{min}")
        } else {
            format!("{min}..{max}")
        };
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "threading.{method}() takes {want} argument(s), found {}",
                args.len()
            ),
            span,
        );
    }
    for (i, a) in args.iter().enumerate() {
        let t = checker.infer(&a.value);
        // #2483: the thread-lifecycle primitives take the prelude `Thread`'s
        // opaque `threading.ThreadHandle` first, never a forged `bytes`.
        if i == 0 && takes_thread_handle(method) && t != THREAD && !matches!(t, Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "threading.{method}() expects a threading.ThreadHandle, found {}",
                    t.display()
                ),
                a.span,
            );
        }
    }
}

/// The OS-thread record behind the prelude `Thread` (#2483).
const THREAD: Ty = Ty::NativeHandle(zapc_sema_types::NativeHandleKind::Thread);

/// The internal thread-lifecycle primitives whose first argument is the
/// `Thread`'s opaque handle.
fn takes_thread_handle(method: &str) -> bool {
    matches!(
        method,
        "_register"
            | "_finish"
            | "_await_entry"
            | "_join"
            | "_join_timeout"
            | "_is_alive"
            | "_daemon"
            | "_set_daemon"
            | "_ident"
            | "_native_id"
            | "_enter"
            | "_install_main"
    )
}

pub(crate) fn is_threading_wrapper(name: &str) -> bool {
    matches!(
        name,
        "Thread" | "Lock" | "RLock" | "Event" | "Condition" | "Semaphore" | "BoundedSemaphore"
    )
}

/// Check restrictions that depend on the original call spelling before the
/// shared binder normalizes keyword arguments to positional slots.
pub(super) fn validate_arguments(checker: &mut Checker, method: &str, args: &[Arg]) -> bool {
    if !is_threading_wrapper(method) && !matches!(method, "Barrier" | "Timer") {
        return true;
    }
    for arg in args {
        let message = if !matches!(arg.spread, ArgSpread::None) {
            "argument unpacking is unsupported"
        } else if method == "Thread" && arg.name.is_none() {
            "use named arguments, including target=..."
        } else {
            continue;
        };
        checker.error(
            ErrorCode::ZAP4023,
            format!("threading.{method}(): {message}"),
            arg.span,
        );
        return false;
    }
    true
}

fn require_type(checker: &mut Checker, arg: &Arg, parameter: &str, expected: &str, ty: &Ty) {
    checker.error(
        ErrorCode::ZAP4024,
        format!(
            "threading parameter '{parameter}' expects {expected}, found {}",
            ty.display()
        ),
        arg.span,
    );
}

fn check_callback(checker: &mut Checker, arg: &Arg, parameter: &str, optional: bool) {
    if optional && matches!(&arg.value, Expr::None(_)) {
        return;
    }
    if let Expr::Lambda { params, body, .. } = &arg.value {
        if params.is_empty() {
            let ty = checker.infer(body);
            if !matches!(ty, Ty::Unit | Ty::Unknown) {
                require_type(checker, arg, parameter, "a lambda returning None", &ty);
            }
        } else {
            checker.error(
                ErrorCode::ZAP4024,
                format!("threading parameter '{parameter}' expects a lambda with no parameters"),
                arg.span,
            );
        }
        return;
    }
    let ty = checker.infer(&arg.value);
    let payload = match (&ty, optional) {
        (Ty::Optional(inner), true) => inner,
        _ => &ty,
    };
    if matches!(&arg.value, Expr::None(_))
        || (!matches!(payload, Ty::Unknown)
            && !matches!(payload, Ty::Func(sig) if sig.params.is_empty() && sig.ret == Ty::Unit))
    {
        require_type(checker, arg, parameter, "fn() -> None", &ty);
    }
}

fn check_seconds(checker: &mut Checker, arg: &Arg, parameter: &str, optional: bool) {
    let ty = checker.infer(&arg.value);
    let payload = match (&ty, optional) {
        (Ty::Optional(inner), true) => inner,
        _ => &ty,
    };
    let valid = (payload.is_int() && *payload != Ty::Bigint)
        || matches!(
            payload,
            Ty::Float32 | Ty::Float64 | Ty::UntypedFloat | Ty::Unknown
        );
    if !valid || (!optional && matches!(&arg.value, Expr::None(_))) {
        require_type(checker, arg, parameter, "seconds as a real number", &ty);
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The `_*` primitives (thread lifecycle over the raw thread record, the
    // lock / condition / semaphore internals, the main-thread registry) drive the
    // prelude `Thread` / `Lock` / … wrappers (#2483). Outside a compiler-internal
    // (prelude-origin) body fall through to `None`: "module 'threading' has no
    // function '…'".
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    if is_threading_wrapper(method) {
        if !checker.structs.get(method).is_some_and(|s| s.is_prelude) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "threading.{method}() requires the prelude type '{method}', which is shadowed"
                ),
                span,
            );
            return Some(Ty::Unknown);
        }
        match method {
            "Thread" => {
                // A failed keyword bind leaves the original names intact.
                if args.iter().any(|arg| arg.name.is_some()) {
                    return Some(Ty::Unknown);
                }
                if !(1..=3).contains(&args.len()) {
                    expect_argc_range(checker, "threading", method, args, 1, 3, span);
                } else {
                    check_callback(checker, &args[0], "target", false);
                    if let Some(daemon) = args.get(1) {
                        let ty = checker.infer(&daemon.value);
                        if matches!(&daemon.value, Expr::None(_))
                            || !matches!(ty, Ty::Bool | Ty::Unknown)
                        {
                            require_type(checker, daemon, "daemon", "bool", &ty);
                        }
                    }
                    if let Some(name) = args.get(2) {
                        let ty = checker.infer(&name.value);
                        if !matches!(ty, Ty::Str | Ty::Unknown) {
                            require_type(checker, name, "name", "str or None", &ty);
                        }
                    }
                }
            }
            "Condition" => {
                if args.len() > 1 {
                    expect_argc_range(checker, "threading", method, args, 0, 1, span);
                } else if let Some(lock) = args.first() {
                    let ty = checker.infer(&lock.value);
                    match &ty {
                        Ty::Named(name, _)
                            if matches!(name.as_str(), "Lock" | "RLock")
                                && checker.structs.get(name).is_some_and(|s| s.is_prelude) => {}
                        Ty::Unknown => {}
                        _ => require_type(checker, lock, "lock", "Lock, RLock or None", &ty),
                    }
                }
            }
            "Semaphore" | "BoundedSemaphore" => {
                if args.len() > 1 {
                    expect_argc_range(checker, "threading", method, args, 0, 1, span);
                } else if let Some(value) = args.first() {
                    let ty = checker.infer(&value.value);
                    if matches!(&value.value, Expr::None(_)) || (!ty.is_int() && ty != Ty::Unknown)
                    {
                        require_type(checker, value, "value", "an integer", &ty);
                    }
                }
            }
            _ => expect_argc(checker, "threading", method, args, 0, span),
        }
        return Some(Ty::Named(method.to_string(), vec![]));
    }
    match method {
        "Barrier" | "Timer" => {
            if !checker.structs.get(method).is_some_and(|s| s.is_prelude) {
                checker.error(
                    ErrorCode::ZAP4024,
                    format!("the prelude {method} type is shadowed"),
                    span,
                );
                return Some(Ty::Unknown);
            }
            if args.iter().any(|arg| arg.name.is_some()) {
                return Some(Ty::Unknown);
            }
            if method == "Timer" {
                if let [interval, function] = args {
                    check_seconds(checker, interval, "interval", false);
                    check_callback(checker, function, "function", false);
                } else {
                    expect_argc(checker, "threading", method, args, 2, span);
                }
            } else if !(1..=3).contains(&args.len()) {
                expect_argc_range(checker, "threading", method, args, 1, 3, span);
            } else {
                let ty = checker.infer(&args[0].value);
                if matches!(&args[0].value, Expr::None(_))
                    || (!matches!(&ty, Ty::Unknown)
                        && (!ty.is_int() || !checker.coercible(&ty, &Ty::Int64)))
                {
                    require_type(checker, &args[0], "parties", "an int64 count", &ty);
                }
                if let Some(action) = args.get(1) {
                    check_callback(checker, action, "action", true);
                }
                if let Some(timeout) = args.get(2) {
                    check_seconds(checker, timeout, "timeout", true);
                }
            }
            Some(Ty::Named(method.to_string(), vec![]))
        }
        "current_thread" | "main_thread" | "enumerate" | "_current" | "_load_main"
        | "_enumerate" => {
            expect_argc(checker, "threading", method, args, 0, span);
            if !checker.structs.get("Thread").is_some_and(|s| s.is_prelude) {
                checker.error(
                    ErrorCode::ZAP4024,
                    "the prelude Thread type is shadowed",
                    span,
                );
                return Some(Ty::Unknown);
            }
            let thread = Ty::Named("Thread".to_string(), vec![]);
            if matches!(method, "enumerate" | "_enumerate") {
                Some(Ty::List(Box::new(thread)))
            } else {
                Some(thread)
            }
        }
        "active_count" | "get_ident" | "get_native_id" => {
            expect_argc(checker, "threading", method, args, 0, span);
            Some(Ty::Int64)
        }
        "_pin" | "_unpin" => {
            expect_argc(checker, "threading", method, args, 0, span);
            Some(Ty::Unit)
        }
        "_has_main" => {
            expect_argc(checker, "threading", method, args, 0, span);
            Some(Ty::Bool)
        }
        "_enter" | "_set_daemon" | "_install_main" | "_sem_release" => {
            infer_all(checker, method, args, 2, 2, span);
            Some(Ty::Unit)
        }
        "_register" | "_finish" | "_await_entry" | "_join" | "_lock_release"
        | "_validate_timeout" => {
            infer_all(checker, method, args, 1, 1, span);
            Some(Ty::Unit)
        }
        "_join_timeout" | "_rlock_timeout" | "_cond_acquire_timeout" | "_cond_wait_timeout" => {
            infer_all(checker, method, args, 2, 2, span);
            Some(Ty::Bool)
        }
        "_is_alive" | "_daemon" | "_lock_locked" | "_rlock_locked" => {
            infer_all(checker, method, args, 1, 1, span);
            Some(Ty::Bool)
        }
        "_local_key" | "_local_clear" => {
            infer_all(checker, method, args, 1, 1, span);
            Some(Ty::Unit)
        }
        "_ident" | "_native_id" => {
            infer_all(checker, method, args, 1, 1, span);
            Some(Ty::Int64)
        }
        _ => None,
    }
}
