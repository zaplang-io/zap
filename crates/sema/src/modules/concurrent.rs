//! `concurrent` module — sema facet (ticket #184, D-0078).
//!
//! Experimental lock-free collections built on the prelude `Atomic[T]`
//! (D-0066). This phase ships exactly two surfaces:
//!
//! - `concurrent.Counter()` / `concurrent.Counter(start)` — a lock-free counter
//!   (a real type, over `Atomic[int64]`). It returns the prelude `struct Counter`
//!   (`crates/syntax/src/parser.rs`), exactly the `threading.Thread()` /
//!   `threading.Lock()` pattern: a module constructor over a compiler-known
//!   prelude type.
//! - the MPSC `Queue[T]` — an unbounded multi-producer / single-consumer
//!   lock-free FIFO. `Queue[T]` is **generic**; its underlying constructor is the
//!   bare prelude free function `new_queue[T]()` (the monomorphizer keys on bare
//!   names, D-0078), usable as `Queue[int64] q = new_queue()` (T from the
//!   annotation) or `Queue[str] q = new_queue[str]()` (explicit). The natural
//!   module-qualified spelling `concurrent.Queue[T]()` / `concurrent.Queue()`
//!   also works (I#996, D-0202): it is pure front-end **sugar** that the sema +
//!   mono facets rewrite to `new_queue` (see `zapc_syntax::seam`), so the
//!   monomorphizer still keys only on the bare name. `Queue` therefore reaches
//!   this check facet only as the bare prelude type; it needs no `"Queue"` arm
//!   here (the module facet handles only the non-generic `Counter`).
//!
//! The `concurrent.futures` surface (#2072–#2076,
//! `decisions/stdlib/2072-concurrent-futures.md`) — `ThreadPoolExecutor`,
//! `Future[T]`, `wait`, `as_completed` — is prelude Zap reached through the
//! same seam sugar (`zapc_syntax::seam`); this facet only adds the `wait`
//! constants (`FIRST_COMPLETED`, …) and the `ProcessPoolExecutor` diagnostic.
//!
//! Reclamation leans entirely on the tracing moving Immix collector; the types
//! are pure Zap over the `Atomic[T]` intrinsics and add **no** `zaprt.c` / `zapgc`
//! / runtime-C code (the central finding of the design, §4).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::span::Span;

use super::ModuleCheck;
use crate::{Checker, Ty};

/// `concurrent.FIRST_COMPLETED` / `FIRST_EXCEPTION` / `ALL_COMPLETED` (#2076):
/// the `return_when` values of `concurrent.wait`, members of the prelude enum
/// `FuturesReturnWhen` (checked at compile time, unlike Python's strings).
pub(super) const MODULE_CONST: super::ModuleConst = super::ModuleConst {
    name: "concurrent",
    const_ty: |name| match name {
        "FIRST_COMPLETED" | "FIRST_EXCEPTION" | "ALL_COMPLETED" => {
            Some(Ty::Named("FuturesReturnWhen".to_string(), vec![]))
        }
        _ => None,
    },
};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "concurrent",
    check,
};

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // concurrent.Counter() / concurrent.Counter(start): a lock-free counter
        // over Atomic[int64]. `start` (the initial value) is optional and
        // defaults to 0.
        "Counter" => {
            if args.len() > 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "concurrent.Counter() takes 0 or 1 argument(s), found {}",
                        args.len()
                    ),
                    span,
                );
            }
            // `start` is an `int64` parameter: type-check it exactly like an
            // ordinary `int64` parameter of a user function (same coercion
            // rule, same ZAP4021/ZAP4022 codes), so a `str` / `float` /
            // `uint64` / `None` start is a located compile error instead of a
            // raw value reaching the `int64` ABI (#2069).
            for a in args {
                let at = checker.infer(&a.value);
                if matches!(at, Ty::Unknown) && !matches!(a.value, Expr::None(_)) {
                    continue;
                }
                let ok = !matches!(a.value, Expr::None(_)) && checker.coercible(&at, &Ty::Int64);
                if !ok {
                    let shown = if matches!(a.value, Expr::None(_)) {
                        "None".to_string()
                    } else {
                        at.display()
                    };
                    let (code, label) = match a.name.as_deref() {
                        Some(n) => (ErrorCode::ZAP4022, format!("keyword argument '{n}'")),
                        None => (ErrorCode::ZAP4021, "argument 1".to_string()),
                    };
                    checker.error(
                        code,
                        format!("{label} to 'concurrent.Counter' has type {shown}, expected int64"),
                        crate::expr_span(&a.value),
                    );
                }
            }
            // A user type named `Counter` replaces the prelude `Counter` and
            // drops its backing constructor (#689). The module-qualified
            // spelling would then build the *user* type through a function
            // that no longer exists, so report the collision here, located
            // at the call (#2069).
            if !checker.sigs.contains_key("__concurrent_counter") {
                checker.error(
                    ErrorCode::ZAP3003,
                    "concurrent.Counter is unavailable: a user type named 'Counter' \
                     shadows the built-in lock-free counter type; rename the user type"
                        .to_string(),
                    span,
                );
                return Some(Ty::Unknown);
            }
            Some(Ty::Named("Counter".to_string(), vec![]))
        }
        // Coroutines already run in parallel on the M:N scheduler with no
        // interpreter lock, so a process pool has no throughput role, and Zap
        // does not provide process isolation (#2072). Point at the thread pool.
        "ProcessPoolExecutor" => {
            for a in args {
                checker.infer(&a.value);
            }
            checker.error(
                ErrorCode::ZAP3003,
                "concurrent.ProcessPoolExecutor is not provided: Zap coroutines already \
                 run in parallel with no interpreter lock — use \
                 concurrent.ThreadPoolExecutor (its tasks run on the parallel scheduler)"
                    .to_string(),
                span,
            );
            Some(Ty::Unknown)
        }
        _ => None,
    }
}
