---
title: process run family is a typed prelude surface returning CompletedProcess; children get clean descriptors and signals; waits park
status: Locked
issue: 2058
pr:
date: 2026-12-18
domain: stdlib
supersedes:
superseded-by:
---

# `process` runtime correctness (epic #2058, PR 1)

**Status:** Locked. Amends D-0237 (#976) where noted below; the rest of D-0237
stands.

Issues: #2045, #2046, #2047, #2048, #2049, #2051, #2052.

## Context

The parity audit of `process` against CPython's `subprocess` (#2058) found that
the module's arguments were never type-checked, children inherited the
program's descriptors and blocked signals, `run`'s options diverged silently,
`Popen` discarded output and hung on its default pipes, every child wait held a
scheduler worker without observing cancellation, and the result was a bare
tuple whose signal-death status could not be told from an exit code.

## Decision

1. **The run family is a prelude surface (#2045).** `process.run`,
   `process.check_run` and `process.run_shell` are prelude functions
   (`__process_run` & co.) reached through the seam callee-rewrite
   (`zapc_syntax::seam::SEAM_GENERIC_CTORS`), over internal positional
   `process._run` / `process._run_shell` primitives. Their declared signatures
   type-check every argument, positional or keyword, with the ordinary
   mismatch diagnostics, reported under the name the user wrote
   (`'process.run'`):

   ```zap
   def run(list[str] cmd, dict[str, str] env={}, str cwd="",
           Optional[float64] timeout=None, Optional[str] input=None,
           bool capture_output=True, bool merge_stderr=False) -> CompletedProcess
   ```

   `run_shell` takes `str cmd`. An `int` timeout widens to `float64`. The seam
   keyword rows for the three functions are removed (the prelude binds
   keywords). Unchanged from D-0237: `check_run` for CPython's `check=True`,
   `run_shell` for `shell=True`, `env` augments the inherited environment.

2. **`CompletedProcess` (#2052).** The result is a prelude struct with
   CPython's fields in CPython's order — `args: list[str]`,
   `returncode: int64`, `stdout: str`, `stderr: str` — plus
   `check_returncode()` (raises `RuntimeError` on a non-zero status; CPython
   raises `CalledProcessError`, which #2053 adds). `run_shell`'s `args` is
   `[cmd]`. Named-struct destructuring follows the field order, so the former
   `auto code, out, err = process.run(...)` becomes field access or a
   four-name unpack. `process.CompletedProcess(args, returncode, stdout="",
   stderr="")` builds one directly. A stream that was not captured (or stderr
   merged into stdout) is `""` until #2054 settles bytes versus text.

3. **Exit status (#2052).** A death by signal N is `-N` everywhere (`run`,
   `Popen.wait`, `poll`, `returncode`), as in CPython — no longer `128 + N`.
   `Popen.poll()` and `Popen.returncode()` return `Optional[int64]` (`None`
   while running); the `-256` sentinel and the raising `returncode()` are gone.
   `returncode()` never reaps by itself (CPython's attribute).

4. **Descriptors (#2046).** Every pipe is close-on-exec from creation
   (`pipe2(O_CLOEXEC)` on Linux) and every spawn closes all other descriptors
   in the child (`closefrom(3)` file action on glibc >= 2.34;
   `POSIX_SPAWN_CLOEXEC_DEFAULT` with `addinherit_np` for the kept std streams on
   macOS). On Windows the child inherits only its three std handles, through a
   `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`. Not provided: `pass_fds` (#2056).

5. **Signals (#2047).** Every `process` spawn sets an empty signal mask and
   default dispositions for all catchable signals (CPython's
   `restore_signals`); the `os` spawn family sets the empty mask and resets
   only SIGPIPE (CPython's `os.posix_spawn`). `Popen.write` goes through the
   SIGPIPE guard (#1801), so a child that stopped reading raises
   `BrokenPipeError`.

6. **`run` options (#2048).** An explicit `input` (even `""`) is the child's
   whole stdin; omitting it (or `None`) inherits stdin. `merge_stderr` sends
   stderr wherever stdout goes, captured or not (also `Popen`). A `timeout` of
   zero or below has already passed: the child is killed and reaped and
   `TimeoutError` is raised at once; `None` waits forever (D-0237's
   `timeout=0` = "no timeout" is withdrawn). A NaN timeout is a `ValueError`.

7. **Pipe capture (#2048, POSIX).** `run` captures through pipes read to
   end-of-file instead of temp files, so output a background grandchild writes
   after the direct child exits is kept, and a child reopening `/dev/stdout`
   cannot truncate earlier output. stdin, stdout, stderr and the child's
   pidfd are multiplexed through a private epoll set whose own descriptor is
   parked on the netpoller (Linux), or a `poll()` loop elsewhere. Windows keeps
   temp-file capture (its netpoller covers sockets only), so there the direct
   child's exit still ends the capture.

8. **Waits park and cancel (#2051).** `run` and `Popen.wait()` park the
   coroutine: the child's pidfd is registered with the netpoller (Linux
   >= 5.3); without one the wait re-checks on a 10 ms scheduler-timer tick.
   Where there is neither (macOS, the native main thread) the wait takes short
   blocking naps that still observe cancellation. A scope cancellation of `run`
   SIGKILLs and reaps the child, then raises `Cancelled` (CPython's
   `subprocess.run` kills on any exception); a cancelled `Popen.wait()` leaves
   the child running (CPython's wait never kills).

9. **`Popen` streams (#2049).** `stdin` / `stdout` / `stderr` default to
   `False` — inherited, CPython's `None` — and `True` pipes the stream (the
   richer PIPE / DEVNULL / descriptor targets are #2056). `wait()` no longer
   closes the stream pipes, so output still buffered stays readable after the
   child exits. `close_()` releases every pipe the handle holds (`close` is a
   keyword, #2525; CPython releases through `with`, which #2050 adds). The child's
   pidfd is released when it is reaped.

## Consequences

- Source break: three-name unpacking of a run result and reads of
  `Popen.poll()` / `returncode()` as `int64` no longer compile; `Popen` callers
  that relied on the default pipes must pass `stdin=True` / `stdout=True` /
  `stderr=True`.
- `docs/PYTHON_DIFFERENCES.md` gains a `process` section for the remaining
  differences (Windows temp-file capture, `close_`, `args` as `list[str]`).
- Missing-required / duplicate-keyword calls to the run family are reported
  by lowering (unlocated) rather than sema — a general sema gap, #2524.
- `close_()` instead of `close()` until `close` can be a method name; #2525
  then added `Popen.close()`, keeping `close_()` as an alias.
- The `aws-core` `credential_process` provider migrates in zaplang-io/aws#32.
