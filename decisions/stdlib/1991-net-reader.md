---
title: net.reader / readline / read_exact (free functions); recv peek=; recv_into/sendfile deferred
status: Locked
issue: 1991
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# Buffered line / exact-length reads for `net`

**Status:** Locked

## Context

The only stream read was `net.recv(conn, n)` (up to `n` bytes from one read), so
every line or length-prefixed protocol needed its own buffering loop
(zaplang-io/zap#1991). `io.reader` takes a raw fd and `net` exposes none.

## Decision

- **Free functions, not methods.** The issue proposed method syntax
  `r.readline()`, but the codebase does not dispatch methods on opaque handles:
  `io`'s buffered reader (D-0212, #969) is the free functions `io.reader(fd)` /
  `io.readline(r)` / `io.readn(r, n)`. `net` mirrors that:
  - `net.reader(conn) -> net.Reader` — a buffered reader over a socket.
  - `net.readline(r) -> bytes` — a line including the trailing `\n`; the trailing
    partial line then empty `bytes` once the stream is drained.
  - `net.read_exact(r, n) -> bytes` — exactly `n` bytes; `EOFError` on a short
    stream; a negative `n` is a `ValueError`.
  - `net.recv(conn, n, peek=True)` — `MSG_PEEK` (the bytes stay in the kernel
    buffer), an optional keyword.
  Returns `bytes` (not `io`'s `str`), and honors the socket's `set_timeout` /
  `set_read_timeout` / `set_read_deadline` via the same recv park path. This is
  consistency with a locked decision (D-0212), not a fresh divergence.
- **`net.Reader` is a distinct typed handle** (`Ty::NetHandle(Reader)`), not the
  untyped `bytes` handle `io.reader` uses — so a non-reader value cannot be read
  as a `ZapNetReader` (the memory-safety the socket handles gained in #1977).
  Plaintext only (a raw read over TLS would return undecrypted records; a TLS
  reader is a follow-up). A precise GC object: the `sock` field is traced (keeps
  the socket alive); the malloc fill buffer is freed by a GC finalizer.

## Deferred (filed as linked sub-issues of #2000 for PR D)

- `recv_into` / `recvfrom_into` (read into a caller buffer) and `sendfile` — the
  issue marks these lower priority. Deferred, not dropped (defer-nothing).
