---
title: tls.recv stays str and gains a bytes reader; negative size and unclean EOF defined
status: Locked
issue: 2017
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# tls.recv semantics and the unified reader

**Status:** Locked

## Context

`tls.recv` returned `str` holding raw bytes (binary data or a split UTF-8
sequence gave an invalid `str`), `recv(c, -1)` returned `""` instead of raising,
an unclean TCP close raised, and there was no buffered line / exact-length read
(zaplang-io/zap#2017). The issue asked to decide the return type "once for both
`net` and `tls`."

## Decision

- **`tls.recv` stays `str`**, consistent with `net.recv` (which stayed `str`): a
  net/tls asymmetry is avoided, and existing `tls` code is unchanged. Binary-safe
  reads use the reader below.
- **`recv(c, -1)` raises `ValueError`** (CPython `recv` on a negative size);
  `recv(c, 0)` returns `""` (CPython `recv(0)`).
- **Unclean EOF returns `""`.** A peer that closes TCP without a TLS
  `close_notify` is treated like a clean close (`SSL_read` returning 0, whether
  reported as `SSL_ERROR_ZERO_RETURN`, `SSL_ERROR_SYSCALL` or `SSL_ERROR_SSL`),
  returning an empty read — CPython's default `suppress_ragged_eofs=True`. A
  genuine protocol / syscall error (`SSL_read < 0`) still raises. `tls.SSLEOFError`
  (#2014) exists in the hierarchy but `recv` does not raise it (there is no
  `suppress_ragged_eofs=False` knob in v1).
- **Unified reader.** `tls.reader(conn)` returns the same `net.Reader` as
  `net.reader`, and `net`'s buffered reader fill (`zap_net_reader_pull`) is made
  kind-aware: a TLS connection decrypts via `zap_tls_reader_fill`. So
  `net.readline` / `net.read_exact` (which return `bytes`) read a TLS connection
  binary-safely — "the same reader as net". `net.reader` itself stays
  plaintext-only.

## Consequences

Binary round trips (bytes ≥ 0x80, NUL, split multi-byte) go through
`tls.reader` + `net.read_exact`, not `recv`. A truncated connection reads as `""`
like a graceful one. The reader is kind-dispatched at runtime; `readline` /
`read_exact` read the socket's timeout fields only for a plaintext conn (a TLS
conn has a different struct layout and its fill owns its budget).
