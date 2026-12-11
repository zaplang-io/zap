---
title: tls clears the OpenSSL error queue before every SSL I/O op
status: Locked
issue: 2009
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# OpenSSL error-queue hygiene

**Status:** Locked

## Context

OpenSSL's error queue is per thread, and `SSL_get_error` is only reliable when
the queue is empty before the I/O call. There was **no** `ERR_clear_error()`
anywhere under `crates/` (zaplang-io/zap#2009): a leftover entry from an earlier
failed call (a bad CA path, a rejected peer, a failed `crypto` PEM parse) on the
same worker thread turned the next `SSL_ERROR_WANT_READ` into a fatal
`SSL_ERROR_SSL`, so a healthy, idle connection's next read failed with
`Exception("tls: recv failed")`.

## Decision

Call `ERR_clear_error()` immediately before every `SSL_connect`, `SSL_accept` /
`SSL_do_handshake`, `SSL_read`, `SSL_write` and `SSL_shutdown` — inside the retry
loops, so each WANT_READ/WANT_WRITE retry re-clears. This is the OpenSSL-sanctioned
fix (an empty queue before the op makes `SSL_get_error` authoritative) and makes
the leftover-error bug structurally impossible regardless of what ran earlier on
the thread (`tls`, the `https`/`http` client, or `crypto`).

## Consequences

A failed operation on one connection (or a failed `crypto` call) can no longer
make I/O on another, healthy connection fail. The shared `https`/`http`-over-TLS
paths benefit automatically (they use the same `SSL_*` sites).
