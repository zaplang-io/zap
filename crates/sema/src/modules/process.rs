//! `process` module — sema facet (ticket #97, D-0056; subprocess ergonomics
//! #976, D-0237).
//!
//! Blocking capture: the public `run` / `check_run` / `run_shell` are prelude
//! functions (`__process_run` / `__process_check_run` / `__process_run_shell`,
//! reached through the seam callee-rewrite in `zapc_syntax::seam`), so every
//! argument is type-checked by their declared signatures (#2045) and they
//! return the prelude `CompletedProcess` (#2052). They drive the internal,
//! positional-only `_run` (argv) / `_run_shell` (shell string) primitives here,
//! which spawn, feed stdin, capture, wait and return the
//! `(returncode, stdout, stderr)` triple.
//!
//! Streaming: the prelude `Popen` struct (built by `process.Popen(...)` ⇒
//! `__process_popen`) drives these internal, positional-only `_popen_*`
//! primitives — spawn-with-pipes, incremental stdin write, non-blocking
//! stdout/stderr reads parked on the netpoller, `poll`/`wait`/`returncode`,
//! `terminate`/`kill`. The handle is a stable non-GC `int64` (the `http.Client`
//! pool pattern — safe to hold and mutate across a netpoller park). Streaming is
//! POSIX-only for now (D-0237).

use zapc_diag::ErrorCode;
use zapc_sema_types::NativeHandleKind;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, ModuleCheck, ModuleConst};
use crate::{expr_span, Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "process",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "process",
    const_ty,
};

/// `process.PIPE` / `STDOUT` / `DEVNULL` (#2056): CPython's `subprocess`
/// redirection constants (-1 / -2 / -3), passed as a stream argument of the run
/// family and `Popen` alongside a file descriptor (`>= 0`) or `None`.
fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "PIPE" | "STDOUT" | "DEVNULL" => Some(Ty::Int64),
        _ => None,
    }
}

/// The child-process handle behind the prelude `Popen` (#2483): a distinct
/// opaque type, never a bare `int64`.
const POPEN: Ty = Ty::NativeHandle(NativeHandleKind::Popen);

/// Arity plus the handle check for a `_popen_*` primitive taking the handle
/// first: a bare `int64` (a forged `malloc` address) is rejected.
fn expect_popen(checker: &mut Checker, method: &str, args: &[Arg], n: usize, span: Span) {
    expect_argc(checker, "process", method, args, n, span);
    if let Some(h) = args.first() {
        let t = checker.infer(&h.value);
        if t != POPEN && !matches!(t, Ty::Unknown) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "process.{method}() expects a process.PopenHandle, found {}",
                    t.display()
                ),
                expr_span(&h.value),
            );
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // The `_popen_*` primitives drive the prelude `Popen` over a raw `ZapPopen`
    // address (#2483). Outside a compiler-internal (prelude-origin) body fall
    // through to `None`: "module 'process' has no function '…'".
    if method.starts_with('_') && !checker.in_internal_fn {
        return None;
    }
    Some(match method {
        // --- internal blocking-capture primitives (prelude run family) ---
        // _run(cmd: list[str], env: dict[str,str], has_env: bool, cwd: str,
        // timeout: float64, has_timeout: bool, input: bytes, has_input: bool,
        // stdin: int64, stdout: int64, stderr: int64, executable: str,
        // pass_fds: list[int64], sflags: int64, pgid: int64)
        // -> (returncode, stdout bytes, stderr bytes, timed_out); `_run_shell`
        // takes the command as one `str`. Arguments are typed by the prelude
        // callers.
        "_run" | "_run_shell" => {
            expect_argc(checker, "process", method, args, 15, span);
            Ty::Tuple(vec![Ty::Int64, Ty::Bytes, Ty::Bytes, Ty::Int64])
        }
        // --- internal streaming primitives (prelude `Popen` only; positional) ---
        // _popen_spawn(argv: list[str], env: dict[str,str], has_env: bool,
        // cwd: str, stdin: int64, stdout: int64, stderr: int64, executable: str,
        // pass_fds: list[int64], sflags: int64, pgid: int64, text: bool) -> the
        // opaque ZapPopen handle (a stable non-GC malloc address, the
        // `http.Client` pool pattern).
        "_popen_spawn" => {
            expect_argc(checker, "process", method, args, 12, span);
            POPEN
        }
        // _popen_write(h, data: bytes) -> int64 (bytes written == len(data)).
        "_popen_write" => {
            expect_popen(checker, method, args, 2, span);
            Ty::Int64
        }
        // _popen_close_stream(h, which: int64) / _popen_close(h).
        "_popen_close_stream" => {
            expect_popen(checker, method, args, 2, span);
            Ty::Unit
        }
        "_popen_close" => {
            expect_popen(checker, method, args, 1, span);
            Ty::Unit
        }
        // _popen_read / _popen_read1 / _popen_readline(h, which: int64,
        // n: int64) -> bytes (which: 1=out, 2=err).
        "_popen_read" | "_popen_read1" | "_popen_readline" => {
            expect_popen(checker, method, args, 3, span);
            Ty::Bytes
        }
        // _popen_fileno / _popen_piped(h, which) -> int64.
        "_popen_fileno" | "_popen_piped" => {
            expect_popen(checker, method, args, 2, span);
            Ty::Int64
        }
        // _popen_communicate(h, input: bytes, has_input: bool, timeout: float64,
        // has_timeout: bool) -> int64 (1 finished, 0 timed out).
        "_popen_communicate" => {
            expect_popen(checker, method, args, 5, span);
            Ty::Int64
        }
        // _popen_take(h, which) -> bytes (communicate's accumulated output).
        "_popen_take" => {
            expect_popen(checker, method, args, 2, span);
            Ty::Bytes
        }
        // _popen_poll(h) -> int64 (1 once the child has exited, reaping it
        // without blocking; else 0).
        "_popen_poll" | "_popen_exited" | "_popen_returncode" | "_popen_pid" => {
            expect_popen(checker, method, args, 1, span);
            Ty::Int64
        }
        // _popen_wait(h, timeout: float64, has_timeout: bool) -> int64 (1
        // exited, 0 timed out; parks).
        "_popen_wait" => {
            expect_popen(checker, method, args, 3, span);
            Ty::Int64
        }
        // _popen_signal(h, sig: int64) — send_signal / terminate / kill.
        "_popen_signal" => {
            expect_popen(checker, method, args, 2, span);
            Ty::Unit
        }
        _ => return None,
    })
}
