//! `runtime` module — sema facet (ticket #77, D-0058).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, ModuleCheck};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "runtime",
    check,
};

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // runtime.coroutine_dump(): dump coroutine stacks + scheduler summary.
        "coroutine_dump" => {
            expect_argc(checker, "runtime", "coroutine_dump", args, 0, span);
            Some(Ty::Unit)
        }
        // runtime.num_coroutines() -> int64.
        "num_coroutines" => {
            expect_argc(checker, "runtime", "num_coroutines", args, 0, span);
            Some(Ty::Int64)
        }
        // runtime.maxprocs() -> int64: the effective worker-M count (ticket #172).
        "maxprocs" => {
            expect_argc(checker, "runtime", "maxprocs", args, 0, span);
            Some(Ty::Int64)
        }
        // runtime.lock_os_thread(): pin the calling coroutine to its own OS
        // thread until unlock_os_thread (ticket #172, Go's LockOSThread analogue).
        "lock_os_thread" => {
            expect_argc(checker, "runtime", "lock_os_thread", args, 0, span);
            Some(Ty::Unit)
        }
        // runtime.unlock_os_thread(): release the pin (balances nested locks).
        "unlock_os_thread" => {
            expect_argc(checker, "runtime", "unlock_os_thread", args, 0, span);
            Some(Ty::Unit)
        }
        // runtime.profile_start(): begin CPU profiling (ticket #78, D-0058). The
        // output path / sample rate come from ZAP_PROFILE_OUT / ZAP_PROFILE_HZ;
        // folded stacks are written at profile_stop. Same effect as SIGUSR2.
        "profile_start" => {
            expect_argc(checker, "runtime", "profile_start", args, 0, span);
            Some(Ty::Unit)
        }
        // runtime.profile_stop(): stop CPU profiling and write the folded output.
        "profile_stop" => {
            expect_argc(checker, "runtime", "profile_stop", args, 0, span);
            Some(Ty::Unit)
        }
        // runtime._syscall_sleep_ns(ns): FFI-0 P-handoff test hook (#540) — a
        // simulated blocking C call (nanosleep bracketed in the handoff
        // primitive), used by the scheduler stress goldens. Underscore-internal:
        // not a user-facing API, but typed like any one-int-arg method.
        "_syscall_sleep_ns" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "runtime._syscall_sleep_ns() takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                let at = checker.infer(&args[0].value);
                if !at.is_numeric() && !matches!(at, Ty::Unknown) {
                    checker.error(
                        ErrorCode::ZAP4024,
                        format!(
                            "runtime._syscall_sleep_ns() expects a number, found {}",
                            at.display()
                        ),
                        expr_span(&args[0].value),
                    );
                }
            }
            Some(Ty::Unit)
        }
        // FFI-3 (#543) GC-contract self-tests — handle survives GC
        // (`_ffi_root_selftest`) and finalizer-based C-resource release
        // (`_ffi_finalizer_selftest`). Each takes no argument and returns an
        // int64 result code. Underscore-internal, like `_syscall_sleep_ns`.
        "_ffi_root_selftest" => {
            expect_argc(checker, "runtime", "_ffi_root_selftest", args, 0, span);
            Some(Ty::Int64)
        }
        "_ffi_finalizer_selftest" => {
            expect_argc(checker, "runtime", "_ffi_finalizer_selftest", args, 0, span);
            Some(Ty::Int64)
        }
        // FFI-4 (#544) GC-contract self-tests: ABA safety (stale/double `unroot`
        // never frees a reused slot's later occupant), atomic-leaf non-scan, cstr
        // round-trip, and `ffi.on_finalize`. Each takes no argument, int64 result.
        "_ffi_aba_selftest" => {
            expect_argc(checker, "runtime", "_ffi_aba_selftest", args, 0, span);
            Some(Ty::Int64)
        }
        "_ffi_leaf_selftest" => {
            expect_argc(checker, "runtime", "_ffi_leaf_selftest", args, 0, span);
            Some(Ty::Int64)
        }
        "_ffi_cstr_selftest" => {
            expect_argc(checker, "runtime", "_ffi_cstr_selftest", args, 0, span);
            Some(Ty::Int64)
        }
        "_ffi_onfinalize_selftest" => {
            expect_argc(
                checker,
                "runtime",
                "_ffi_onfinalize_selftest",
                args,
                0,
                span,
            );
            Some(Ty::Int64)
        }
        // #2237: a pinned numeric-`array` buffer is address-stable + intact across
        // a forced evacuation (with a C write-through visible afterwards). No
        // argument, int64 result.
        "_ffi_array_pin_selftest" => {
            expect_argc(checker, "runtime", "_ffi_array_pin_selftest", args, 0, span);
            Some(Ty::Int64)
        }
        "_ffi_errno_capture_selftest" => {
            expect_argc(
                checker,
                "runtime",
                "_ffi_errno_capture_selftest",
                args,
                0,
                span,
            );
            Some(Ty::Int64)
        }
        _ => None,
    }
}
