---
title: os constants and system queries
status: Locked
issue: 1784
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `os` constants and system queries

**Status:** Locked

## Decision

Add the `os` module's path/OS constants and system-query functions, closing
#1784:

- **String constants** `os.name`, `os.sep`, `os.extsep`, `os.pathsep`,
  `os.linesep`, `os.curdir`, `os.pardir`, `os.devnull`, `os.defpath` are
  **compile-time POSIX-portable `str` values** — identical on every target, so a
  cross-built program sees the same values. They resolve both as the Python
  attribute form (`os.sep`, no call) and the legacy call form (`os.sep()`).
- **`os.altsep` is intentionally absent** (Python's is `None` on POSIX). A
  missing `os` attribute reports a **module-aware** `ZAP3003` ("module 'os' has
  no attribute 'altsep'"), not the misleading "unknown name 'os'".
- **Queries**: `os.cpu_count() -> int64` and `os.process_cpu_count() -> int64`
  (logical CPUs / CPUs available to this process, `0` when indeterminable);
  `os.urandom(n) -> bytes`; `os.uname() -> UnameResult`
  (`sysname`/`nodename`/`release`/`version`/`machine`);
  `os.get_terminal_size(fd=1) -> TerminalSize` (`columns`/`lines`). `fd` binds
  by name (its only `seam_sigs` row).

## Rationale

- **String constants are compile-time literals.** The path separators and names
  are a fixed part of the OS model (the single-"/" policy of D-0211 extended to
  the whole surface). Making them compile-time `str` constants, rather than
  runtime queries, means they fold into expressions (`"a" + os.sep + "b"`) and a
  cross-built binary agrees with its target. Registering `os` as a constant
  module is also what lets `os.sep` (no call) resolve instead of reporting
  "unknown name 'os'".
- **`os.altsep` omitted, module-aware error.** Python's `os.altsep` is `None` on
  POSIX; Zap has no `None` scalar constant to hand back, and an alternate
  separator is meaningless under the single-"/" model. Omitting it is correct,
  but a bare "unknown name 'os'" would misdiagnose the cause, so a missing `os`
  attribute names the module and attribute.
- **`cpu_count` returns `0`, not `None`.** CPython returns `None` when the count
  is indeterminable. Zap has no `None` scalar, so `0` is the documented sentinel
  (callers test `> 0`). This keeps the result a plain `int64` rather than forcing
  an `Optional[int64]` on the common path.
- **`uname` / `get_terminal_size` return value structs.** A named value struct
  (`UnameResult` / `TerminalSize`) is clearer and more stable than a positional
  tuple, and it is built from the same one-call handle + getter pattern the
  module uses elsewhere. `get_terminal_size`'s `fd` defaults to `1` (stdout),
  matching CPython.
- **`urandom` reuses the CSPRNG.** `os.urandom` returns `bytes` from the runtime
  CSPRNG and raises `ValueError` on a negative size, matching CPython's contract.
