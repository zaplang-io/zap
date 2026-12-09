---
title: http.Client(proxy=) — explicit per-client proxy override
status: Locked
issue: 2379
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http.Client(proxy=...)` explicit proxy override (#2379)

**Status:** Locked

Deferred from #2367. PR #2370 delivered transparent environment proxy
(`HTTP_PROXY`/`HTTPS_PROXY`/`NO_PROXY`, absolute-form for plaintext, `CONNECT`
tunnel for https). The remaining gap is an explicit, per-client override beside
the env default — CPython `HTTPConnection.set_tunnel`.

## Decision

`proxy` is `Optional[str]` on the `http.Client` factory, with three behaviors —
**explicit wins over env**:

| call                                   | behavior                              |
|----------------------------------------|---------------------------------------|
| (omitted)                              | use the environment proxy (#2367)     |
| `proxy="http://127.0.0.1:8080"`        | use this explicit proxy, ignore env   |
| `proxy=""` (empty string)              | force a direct connection, ignore env |

This is the unambiguous mapping expressible with a single `Optional[str]` default
of `None` (= env): a non-empty string is the explicit proxy, an **empty** string
forces direct. It is a deliberate spelling choice (recorded here) over the
issue's illustrative `proxy=None` for force-direct, because `None` and an omitted
argument are indistinguishable in an `Optional[str]` and the default must mean
"use env". `http.Client(proxy=None)` therefore also means env (the default).

The pool stores a `proxy_mode` (`ENV` / `EXPLICIT` / `DIRECT`) and, for
`EXPLICIT`, the parsed proxy host/port (a malformed proxy URL raises
`ValueError` at construction), set once via the prelude-internal
`http._pool_set_proxy(pool, mode, url)`. `zap_http_dial`'s proxy resolution reads
the mode: `DIRECT` never consults the environment; `EXPLICIT` uses the stored
host/port (still honouring `NO_PROXY` so a host can be excluded, matching the env
path); `ENV` (and a NULL opts — the one-shot verbs and the streaming client)
falls back to the #2367 environment logic. The absolute-form / `CONNECT`
machinery from #2367 is reused unchanged. With no override, behaviour is
byte-for-byte the env path.

## Acceptance

Explicit per-client proxy override (and force-direct) goldened with an
in-process proxy/server harness. `seam_sigs`/`seam_kwargs` are not needed:
`http.Client` is a prelude factory, so the `proxy` keyword is bound by the
ordinary function-call path.
