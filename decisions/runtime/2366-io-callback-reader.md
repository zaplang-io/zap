---
title: core io gains a non-fd, callback-backed buffered reader backend
status: Locked
issue: 2366
pr:
date: 2026-12-09
domain: runtime
supersedes:
superseded-by:
---

# A non-fd, callback-backed `io` buffered reader

**Status:** Locked

## Context

`io.reader(fd)` / `io.readn` / `io.readall` / `io.readline` / `io.lines`
(`crates/codegen/src/runtime/os_fs.inc.c`, `zap_io_reader*`) were strictly
fd-backed: each fill is a blocking `read()` syscall on an `int` fd, with the 8
KiB window buffered *inside* the handle's GC `ZapStr` and the raw `r` pointer
held across the `read()`. That is safe only because a blocking file `read()`
never reaches a moving-GC safepoint.

The `http` streaming surface (zaplang-io/zap#2366 — `http.body_reader`,
`http.req_body_reader`, `http.request_from`) needs a reader that pulls bytes
from something that is **not an fd read**: an `SSL*` TLS session, and/or an HTTP
body framed by `Content-Length` / `Transfer-Encoding: chunked`. It must also
**park on the netpoller** so other coroutines run while a slow peer dribbles
bytes. A park is a moving-GC safepoint: the precise/moving Immix collector may
relocate the `ZapStr` handle during the park, which would leave every raw C
pointer derived from it (including the one into the inline buffer being filled)
stale. This is exactly why the one-shot HTTP client copies `fd`/`pd`/`ssl` into a
C-stack struct and reads into a malloc'd buffer — no GC-interior pointer is ever
held across a park.

## Decision

Add a **callback/opaque-ctx reader backend** beside the fd one, reusing the same
`io.readn`/`readall`/`readline`/`lines` entry points, so `http` is a thin
composition. The backend respects the existing GC contract; it does **not**
change the GC-visibility or coroutine-park model.

- `void *zap_io_reader_new_cb(fill_cb, fin_cb, ctx)` builds a reader in
  `ZAP_IO_MODE_CB`. All of its buffering state lives in a **malloc'd, stable,
  non-GC `zap_io_cbreader`** (its own `char *buf`, `pos`/`len`, `eof`,
  `fill_cb`/`fin_cb`/`ctx`). The GC handle holds only `{mode, void *cb}` — a raw
  non-GC pointer in the atomically-traced `ZapStr` data, which the collector
  never follows or moves.
- Each io read entry point reads the cbreader address out of the handle **once,
  before any park**, into a C local, then operates purely on the malloc'd
  cbreader until the single result allocation. So the only pointers live across a
  park are a code pointer, the malloc'd ctx, and a stack temp — never a
  GC-interior pointer. Matches the one-shot client's discipline exactly.
- The `fill_cb(ctx, dst, cap)` pulls bytes into a raw buffer (`>0` bytes, `0`
  EOF, `<0` after its own raise) and **must not allocate a GC object** (same rule
  the fd fill already obeys). `fin_cb(ctx)` runs exactly once at EOF or on an
  explicit `zap_io_reader_close`, freeing the backend/transport.
- `int64_t zap_io_readn_into(h, dst, cap)` reads up to `cap` bytes into a raw
  caller buffer and **allocates no Zap object**, so a caller (the chunked
  uploader) can pump a reader into a socket without the reader handle moving
  across a send park.

*Rejected:* storing the buffer inside the GC handle and re-deriving `r` after a
park — the handle value passed into the read entry point is itself a stale C copy
after a move, so re-derivation does not help; the buffer must live in stable
non-GC memory.

*Rejected:* a GC finalizer on the reader to free the transport — Zap's precise
collector runs no finalizers; lifetime is handled by run-fin-on-EOF plus an
explicit close.

## Consequences

- fd readers are byte-for-byte unchanged (`ZAP_IO_MODE_FD`), and the two new
  symbols are additive.
- An abandoned CB reader (a partial read never driven to EOF and never closed)
  leaks its transport until `http.close_reader` is called — the documented
  limitation, mirroring CPython needing `close()`/a context manager. Reading to
  EOF (`io.readall` / `io.lines`) frees it automatically.
