---
title: open() takes CPython's full signature and mode grammar, including 'x' and an int file
status: Accepted
issue: 1793
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `open()` signature and modes

**Status:** Accepted. Amends [1791-io-file-object](1791-io-file-object.md):
`encoding` / `errors` / `newline` are no longer keyword-only.

## Decision

- **Signature.** `open(file, mode="r", buffering=-1, encoding="utf-8",
  errors="strict", newline=None, closefd=True)`, every parameter
  positional-or-keyword in CPython's order. `path=` stays accepted as a synonym
  for `file` (the keyword before this change). `encoding` / `errors` /
  `newline` = `None` select the defaults, as in CPython. The parameter table is
  `zapc_syntax::OPEN_BUILTIN_PARAMS`, shared by the sema check and the lowering.
- **Modes** (`open` and `io.open`). Exactly one of `r` / `w` / `a` / `x`, at
  most one `+`, at most one of `b` / `t`, no character twice, nothing else.
  Any other string raises `ValueError` with CPython's messages ("invalid mode:
  '…'", "must have exactly one of create/read/write/append mode", "can't have
  text and binary mode at once"). `x` is `O_CREAT | O_EXCL`: an existing path
  raises `FileExistsError`. The `U` mode (removed in Python 3.11) is rejected.
- **`io.open(path, mode="r")`.** The mode defaults to `"r"`; the descriptor is
  created `0666 & ~umask` and close-on-exec like the `File` object's, instead
  of `0644` and inheritable.
- **`file` as an int.** `open(fd, ...)` wraps an open descriptor (CPython's
  `FileIO(fd)`): no `open(2)` call, so `w` does not truncate; `a` moves to the
  end. `closefd=False` leaves the descriptor open on `close_` / `with` exit and
  is a `ValueError` with a path. A negative fd is a `ValueError`; a closed or
  invalid one `OSError`. `File.name` is then the number as a `str`.
- **`buffering`.** Validated as in CPython: `0` in text mode is a `ValueError`
  ("can't have unbuffered text I/O"). All values are honoured trivially:
  `File` writes are write-through (decision 1791), so unbuffered, line-buffered
  and fully buffered output are indistinguishable except in cost; reads keep
  the 8 KiB buffer (`io.DEFAULT_BUFFER_SIZE`).
- **Not provided:** `opener` (no Zap callable can stand in for CPython's
  `opener(path, flags) -> fd`); `TextIOWrapper.reconfigure`.

## Rationale

The previous surface rejected valid Python (`open(p, "x")`,
`open(p, "r", -1, "utf-8")`, `io.open(p)`) and accepted invalid modes
(`"rw"`, `"rr"`, `"rbt"`) by letting the last letter win. One parser now serves
`open` and `io.open`, so the two cannot drift.

## Consequences

`open` remains a built-in desugaring to prelude factories (`__zap_open`,
`__zap_open_fd`) so that no `open` symbol is ever emitted (see 1791). The
runtime entry `zap_io_file_open` gained `fd`, `buffering` and `closefd`
parameters.
