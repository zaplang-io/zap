---
title: os file-descriptor operations
status: Locked
issue: 1782
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `os` file-descriptor operations

**Status:** Locked

## Decision

Add the POSIX file-descriptor layer to the `os` module, closing #1782:

- `os.open(path, flags, mode=0o777) -> int64` (the fd), `os.close(fd)`.
- `os.read(fd, n) -> bytes`, `os.write(fd, data) -> int64`.
- `os.pread(fd, n, offset) -> bytes`, `os.pwrite(fd, data, offset) -> int64`
  (positioned, do not move the fd offset; **POSIX-only**, raise on Windows).
- `os.lseek(fd, pos, whence) -> int64`.
- `os.pipe() -> (int64, int64)` (read fd, write fd).
- `os.dup(fd) -> int64`, `os.dup2(fd, fd2) -> int64`.
- `os.fsync(fd)`, `os.ftruncate(fd, length)`, `os.isatty(fd) -> bool`.

The flag constants `os.O_RDONLY`/`WRONLY`/`RDWR`/`CREAT`/`EXCL`/`TRUNC`/`APPEND`/
`NONBLOCK`/`SYNC`/`CLOEXEC` and the whence constants `os.SEEK_SET`/`SEEK_CUR`/
`SEEK_END` are **Zap-stable `int64` codes** translated to the host's native
`open(2)` / `lseek(2)` values in the runtime.

**`read`/`pread`/`write`/`pwrite` are binary.** `read`/`pread` return `bytes`
and `write`/`pwrite` take `bytes`, unlike the text-typed `io` surface. `isatty`
never raises (a bad fd is simply "not a tty").

`os.open`'s `mode` binds by name (`os.open(p, flags, mode=0o644)`) and defaults
to `0o777` (masked by the umask); every other fd function is **positional-only**,
as in CPython (`os.read(fd, n, /)`). Only `os.open` takes a `seam_sigs` row.

### `os.close` and the member-name grammar

`close` is a reserved keyword, so `os.close(fd)` previously could not parse. The
attribute-name parser (`member_name`) is broadened to accept **any keyword after
`.`**, not just type-name keywords and `None`. A `.name` position is
unambiguous — it can only be a member name — so this is a purely additive parser
change (more programs parse, none change meaning). `docs/GRAMMAR.ebnf` is updated
accordingly.

## Rationale

- **Binary `read`/`write`.** Raw descriptor I/O is byte-exact by definition;
  typing the result `str` (like `io.read`) would corrupt non-UTF-8 data and
  miscount lengths. `bytes` is the correct type and keeps `os.read`/`write`
  faithful to CPython's `os.read` returning `bytes`.
- **Zap-stable `O_*` / `SEEK_*`.** The host's `O_CREAT` etc. differ across
  platforms; baking them into portable programs would be a cross-build hazard.
  The runtime maps the fixed Zap codes to native flags (`ZAP_OPEN_*` macros kept
  in lockstep with the lowering constant table), so the same program is correct
  on every target — the same policy `os.access`'s flags take (#1780).
- **`os.pipe` via a snapshot handle.** `pipe(2)` returns two fds from one call;
  the lowering builds the `(r, w)` tuple from a two-int64 handle read back by
  getter — the same shape `fs.stat` / `os.uname` use — so codegen needs no
  tuple-returning-runtime-call special case.
- **`pread`/`pwrite` POSIX-only.** There is no portable Windows `pread`/`pwrite`
  with the same atomic-positioned semantics; rather than emulate it unfaithfully
  they raise `OSError` on Windows, consistent with how the module gates other
  POSIX-only calls.
- **Broadening `member_name` instead of renaming `os.close`.** Renaming would
  diverge from Python for no reason. Since a post-`.` position cannot be anything
  but a member name, admitting every keyword there is safe and also unblocks any
  future `.close()` / keyword-named method without another grammar change.
