---
title: net buffer I/O — recv_into / recvfrom_into / sendfile
status: Locked
issue: 2395
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# `net` zero-copy / buffer I/O

**Status:** Locked

## Context

#1991 added the buffered reader and `recv(..., peek=)` and deferred the
buffer-oriented I/O CPython's `socket` exposes: `recv_into` / `recvfrom_into`
(read into a caller buffer, avoiding the intermediate allocation) and `sendfile`
(stream a file to the socket). zaplang-io/zap#2395.

## Decision

- `net.recv_into(conn, buf, nbytes=0) -> int64` — read directly into a
  `bytearray`'s storage and return the count (0 at EOF). Fills at most
  `min(len(buf), nbytes)` bytes (`nbytes <= 0` = the whole buffer). Does NOT
  change the buffer's length (CPython `recv_into` parity — the returned count
  says how many bytes are valid). Honors `set_timeout` / `set_read_timeout` /
  `set_read_deadline`. `nbytes` is an optional-trailing keyword
  (`SeamDefault::Int("0")`). The buffer argument must be a `bytearray` (a new
  `ByteArrayMut` arg kind) — an immutable `bytes` / `str` is a `ZAP4024`.
- `net.recvfrom_into(sock, buf) -> (count, host, port)` — the datagram form; fills
  the `bytearray` and reports the numeric sender address.
- `net.sendfile(conn, path) -> int64` — stream a file's whole contents to the
  socket, returning the bytes sent; honors the socket send timeout. **Divergence:**
  takes a file **path** (`str`), not an open file object — Zap has no
  socket-shaped file-object parity, and `io.reader` is fd-based. The
  implementation is a portable read-then-park-aware-send loop; a kernel
  `sendfile(2)` fast path is a transparent future optimization that does not
  change the observable behavior.

## GC safety

`ZapByteArray.data` is a GC *atomic* buffer that a moving collection may relocate
during a park. `recv_into` / `recvfrom_into` therefore re-read `buf->data`
**after** each park, immediately before the `recv`/`recvfrom` (no allocation in
between) — the same discipline `zap_bytearray_grow` uses. The result tuples are
built only after the final syscall, with no park in between.
