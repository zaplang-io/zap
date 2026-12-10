---
title: net.set_timeout / get_timeout (unified accept+send+recv timeout); connect timeout_ms; 0 = none
status: Locked
issue: 1984
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# A unified `net` operation timeout

**Status:** Locked

## Context

Timeouts covered reads only. `accept` parked with timeout 0, so
`set_read_timeout`/`set_read_deadline` on a listener were silently ignored
(zaplang-io/zap#1984); `send` had no timeout; `connect` had only the absolute
`connect_deadline`; and there was no getter and no `settimeout`.

## Decision

- **`net.set_timeout(sock, ms)`** — the unified operation timeout (Python's
  `settimeout`): bounds **accept, send and recv**. Stored in a new per-handle
  `timeout_ms` field (on `ZapSock` and `ZapTls`, via a `zap_conn_*` dispatch
  twin), distinct from the read-only `set_read_timeout`. `net.get_timeout(sock)`
  reads it back. Cross-transport (Conn): valid on plaintext and TLS handles.
- **accept** now parks bounded by the listener's timeout (composed with any
  `set_read_timeout`), raising `TimeoutError` instead of waiting forever.
- **send** honors `timeout_ms` (a bounded write-readiness park → `TimeoutError`).
- **recv** composes `timeout_ms` with `set_read_timeout` (the nearer nonzero
  wins). TLS recv composes it too; **TLS send remains unbounded** (it was never
  bounded — `zap_tls_send` uses the unbounded WANT path), recorded as a follow-up.
- **`net.connect(host, port, timeout_ms=0)`** — an optional relative dial timeout
  (0 = none); a positive value becomes one absolute deadline covering resolution
  + every attempt (the `connect_deadline` path). `seam_sigs` + `seam_kwargs`.

## Divergence from Python (recorded)

- **`0` means "no timeout" (park forever), NOT Python's `0` = non-blocking.** Zap
  calls park only the calling coroutine, so a busy non-blocking mode is
  unnecessary; `set_timeout(sock, 0)` clears the timeout. A negative value is a
  `ValueError`.
- **No non-blocking "try receive".** Deferred (coroutines make it unnecessary);
  if a reviewer wants it, it is filed as a linked sub-issue of #2000. Recorded in
  `docs/PYTHON_DIFFERENCES.md`.
