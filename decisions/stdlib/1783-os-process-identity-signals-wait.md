---
title: os process identity, signalling and wait
status: Locked
issue: 1783
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `os` process identity, signalling and wait

**Status:** Locked

## Decision

Add the POSIX process-control surface to the `os` module, closing #1783:

- Identity: `os.getppid`, `os.getuid`, `os.geteuid`, `os.getgid`, `os.getegid`,
  `os.getpgid(pid)` — all `-> int64`.
- `os.getgroups() -> list[int64]`, `os.getlogin() -> str`.
- Session / credentials: `os.setsid() -> int64`, `os.setuid(uid)`,
  `os.setgid(gid)`.
- `os.kill(pid, sig)` — `sig 0` is a liveness probe.
- `os.waitpid(pid, options) -> (int64, int64)` (reaped pid, raw wait status),
  with the Zap-stable `os.WNOHANG` option.
- `os._exit(code)`, `os.abort()`.

All names are **positional-only** in CPython, so none takes a `seam_sigs` row.

**Signal numbers are the raw POSIX numbers** passed as `int64` (`0` the liveness
probe); Zap keeps the named `SIG*` constants in the `signal` module (as CPython
does), so `os` does not redefine them — the same ints the `process` module
already uses for `terminate(15)` / `kill(9)`.

**Windows.** These are POSIX-only. The credential, session and signal calls
raise `OSError` ("not supported on Windows") where there is no portable
equivalent; `_exit` / `abort` map to the C-library primitives on every platform.

### `os.waitpid` and runtime child reaping

`os.waitpid` calls `waitpid(2)` directly, wrapped in `enter/leave_blocking` so a
concurrent stop-the-world GC need not stall on a blocking wait. It **must not
target a `process.Popen` child**: the `Popen` machinery reaps its own children
with per-pid `waitpid`, and a second wait here would race it (`ECHILD`). The
runtime installs **no** global `SIGCHLD` auto-reaper, so `waitpid` on a pid the
program owns by other means is safe. With `WNOHANG` and a live-but-unexited
child it returns `(0, 0)` (CPython parity); with no children at all it raises
`ECHILD`.

### Buffered output

`os._exit(code)` terminates immediately via `_exit(2)` — no C stdio flush, no
`atexit`, and it does **not** flush Zap's buffered writers; `os.abort()` raises
`SIGABRT` and likewise flushes nothing. This matches CPython's `os._exit` /
`os.abort` (the "skip cleanup" primitives).

## Rationale

- **Raw signal ints, no `os`-level `SIG*`.** CPython defines the named signals
  in the `signal` module, not `os`; `os.kill` just takes an int. Duplicating the
  constants on `os` would fork the source of truth. Reusing the raw numbers also
  keeps `os.kill` consistent with the `process` module's existing `terminate`/
  `kill` signal ints.
- **`getgroups -> list[int64]`.** Supplementary groups are a variable-length set
  of ids; a `list[int64]` is the faithful shape (CPython returns a `list` of
  ints). The runtime sizes the list with a `getgroups(0, NULL)` probe then fills
  it in one pass.
- **`waitpid` must avoid Popen children.** The runtime deliberately has no global
  reaper so that `process.Popen` can own its children deterministically; the cost
  is that `os.waitpid` is only valid for pids the program created outside
  `Popen`. This is documented rather than policed, matching the low-level nature
  of the call.
- **POSIX-only, Windows raises.** `getuid`/`setsid`/`kill` and friends have no
  faithful Windows semantics; raising `OSError` is clearer than inventing a
  partial emulation. `_exit`/`abort` are the exceptions because the CRT provides
  exact equivalents.
