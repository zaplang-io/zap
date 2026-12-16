---
title: SIGPIPE is ignored so broken pipes raise BrokenPipeError; raw stdout/stderr writes keep program order
status: Accepted
issue: 1801
pr:
date: 2026-12-16
domain: stdlib
supersedes:
superseded-by:
---

# Broken pipes and output order (#1801, #1803)

**Status:** Accepted

## Decision

- **SIGPIPE.** The program prologue (`zap_signal_init` →
  `zap_io_process_init`) sets SIGPIPE to `SIG_IGN` when it still has the
  default disposition, as CPython does at start-up. A write to a pipe or socket
  whose reader has gone then fails with `EPIPE`, which the runtime raises as
  `BrokenPipeError` (an `OSError` via `ConnectionError`; `EPIPE` is now mapped
  in the shared errno → exception table). This covers every write path:
  `print`, `sys.write`, `print(file=...)`, `io.write`, `os.write`, `io.writer`,
  the `File` object and any C library code. The per-write `ZapPipeGuard`
  (#1892) stays; it is redundant but harmless under the ignore.
  `-DZAP_NO_DEFAULT_SIGNALS` does not turn the ignore off (it is I/O
  correctness, not a diagnostic default). An ignore inherited from the parent
  is left as it is.
- **Plain `print`.** It writes through C `stdout`, whose buffer reaches the
  descriptor at unpredictable points. After each plain `print` the lowering
  emits a throwing call to `zap_print_check`, which raises the stream error
  (`ferror(stdout)`) at that `print`.
- **Children** start with the default disposition: `posix_spawn` callers
  (`process.run`, `process.Popen`, `os.posix_spawn`) pass
  `POSIX_SPAWN_SETSIGDEF` for SIGPIPE; `os.execv` / `execvp` / `execve` reset
  `SIG_DFL` just before the exec and restore the ignore if it fails;
  `os.system` spawns `/bin/sh -c` the same way instead of calling `system(3)`,
  because a shell cannot undo an ignore it inherited. CPython resets it only in
  `subprocess`.
- **`signal.notify(Signal.SIGPIPE)` / `@on_signal`** install their own handler
  over the ignore and keep working.
- **Exit.** An `atexit` hook flushes stdout, stderr and the `io.writer` queue;
  a failure exits with status 120, CPython's status for a failed flush at
  shutdown (#1800 shares the hook).
- **Order (#1803).** A write that bypasses C `stdout` but lands on fd 1 or 2
  (`io.write`, an `io.writer` drain, `os.write`, and every stderr write)
  first flushes `stdout`, so stdout and stderr appear in program order on a
  shared pipe or file. `print`, `print(file=1)`, `sys.write` and the `input()`
  prompt already share C `stdout` (#1892).
- **Windows** has no SIGPIPE: a write to a closed pipe already fails with an
  error that the CRT maps to `EPIPE`, raised as `BrokenPipeError`.

## Rationale

The issue's reproduction (`prog | head -1`) killed the process with signal 13:
no `except`, no `finally`, no `__exit__`. Ignoring SIGPIPE process-wide is the
only policy that also covers buffered C stdio writes and C libraries; the
per-call guard cannot see when stdio decides to flush.

## Consequences

A Zap program in a pipeline that loses its reader now ends with a
`BrokenPipeError` report and status 1 (or 120 if the exit flush also fails)
instead of a silent signal death, exactly like CPython. Divergences are in
`docs/PYTHON_DIFFERENCES.md` ("Output order and broken pipes").
