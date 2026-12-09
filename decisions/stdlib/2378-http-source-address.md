---
title: http.Client(source_address=) — bind-before-connect + core net bind
status: Locked
issue: 2378
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http.Client(source_address=...)` (#2378)

**Status:** Locked

Deferred from #2367/#2365. CPython `HTTPConnection(source_address=...)` binds the
local address before connecting. Maintainer-assigned (implement, don't
report-and-stop) unless it forces a broad `net` redesign — it does not.

## Decision

```zap
http.Client(source_address=("127.0.0.1", 0))   # bind local addr before connect
```

`source_address` is `Optional[tuple[str, int64]]` on the `http.Client` factory: a
numeric IP and a local port (`0` = OS-chosen). Set once on the pool via the
prelude-internal `http._pool_set_source(pool, host, port)`; the pool stores it
and threads it into every dial.

### Net bind shape (assessment per the golden rule)

The bind capability is an **internal** connect variant, NOT a new public `net`
surface, so no core-`net` surface change needs reporting:

- `zap_net_connect_bind_impl(host, port, deadline, numeric, bind_host, bind_port)`
  is the real connect implementation; `zap_net_connect_impl` is now a thin
  wrapper passing `bind_host = NULL`. Every existing `net.connect*` caller routes
  through the wrapper, so their behavior is **byte-for-byte unchanged** (the
  default "none" bind).
- When `bind_host` is set, the socket is `bind()`'d (with `SO_REUSEADDR`) to the
  numeric local address resolved for that socket's family before `connect()`. A
  family mismatch (an IPv4 source against an IPv6 target address) fails the
  resolve and skips that address, so the bind naturally matches families.

The bind is threaded through all dial paths (`zap_http_dial`): direct plaintext,
direct TLS (`zap_tls_dial_raw_impl` gained the same two params, defaulting
NULL/0 for the `tls.*` callers), and the proxy paths (plaintext absolute-form and
the `CONNECT` tunnel). No public `net.connect(source_address=)` surface is added
here; that stays a possible future `net` ticket.

## Acceptance

`http.Client(source_address=...)` binds the stated local address, goldened over
loopback (the loopback server reads `http.peer_address` and asserts the chosen
local port). The `net` bind helper is internal. `seam_sigs`/`seam_kwargs` are not
needed: `http.Client` is a prelude factory (not a seam module function), so the
`source_address` keyword is bound by the ordinary function-call path.
