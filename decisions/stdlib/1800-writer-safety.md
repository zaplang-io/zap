---
title: io.writer safety — exit flush, close always releases the fd, eager fd check, closed with
status: Accepted
issue: 1800
pr:
date: 2026-12-16
domain: stdlib
supersedes:
superseded-by:
---

# `io.writer` safety

**Status:** Accepted. Corrects D-0240 (`DECISIONS.md`, frozen), which says a
syscall failure in the writer raises `RuntimeError`: since #1320 it raises
`OSError` (or its subclass, e.g. `BrokenPipeError`).

## Decision

- **Exit flush.** Bytes an `io.writer` has queued are written at a normal
  return from `main`, at `sys.exit` and after an uncaught exception: the
  prologue registers an `atexit` hook (`zap_io_process_init`) that flushes
  stdout, stderr and every queued writer record. A failed flush ends the
  process with status 120 (see 1801). `os._exit` skips it.
- **Collected while running.** The queued bytes live in native memory on the
  writer list, not in the handle, so a writer that becomes unreachable keeps
  them (and its descriptor) until exit, when they are written. No finalizer
  writes from inside the collector.
- **`close_` always releases the descriptor.** If the final flush fails, the
  fd is still closed, the unsent bytes are dropped (never retried against a
  reused descriptor number), the writer is marked closed and the flush error is
  raised. A later `close_` is a no-op.
- **Partial writes** (already on main since #1892): a failed drain keeps only
  the unsent bytes, so a retry never repeats delivered data.
- **Eager descriptor check.** `io.writer(fd)` raises `OSError` for a closed or
  invalid fd and `io.UnsupportedOperation` for a read-only one (POSIX
  `F_GETFL`). Windows has no portable access-mode query; there the failure
  still surfaces at the first flush.
- **`with` on a closed writer** raises `ValueError`; `Writer.closed()` reports
  the state. The same entry check now applies to `File`, `fs.temp_file` and
  `LineReader` (1807).
- **`io.close_fd(fd)` / `os.close(fd)`** first write every queued writer
  record for `fd`, so a later open that reuses the number never receives stale
  bytes from the exit flush.
- **`fs.temp_file`** shares the write-through `File` handle (#2434), so it has
  no queued data to lose; the goldens cover it alongside the writer.

## Rationale

CPython's `BufferedWriter` is flushed at finalization and its `close` closes
the raw file even when the flush fails. The descriptor-reuse hazard is
specific to Zap's exit-time list: without draining at `close_fd` / `os.close`
the exit flush could write into an unrelated file.
