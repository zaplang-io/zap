---
title: all net I/O failures raise OSError; the connection-error subtree is deferred
status: Locked
issue: 1980
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by: 2394
---

# `net` failures are `OSError`

**Status:** Locked

## Context

`socket.error` is `OSError` in Python; failures raise `OSError` or a subclass.
In Zap, #1992 already moved the shared `zap_io_panic` path (connect / DNS /
send / recv) to `OSError` and put `TimeoutError` under `OSError`. But the
remaining `net` failure sites still called `zap_net_panic`, which raises a bare
`Exception`, so `except OSError` missed them (zaplang-io/zap#1980): `listen`,
`accept`, `udp_bind`/`udp_connect`, `sendto`, the Unix-domain calls, the resolver
helpers and the multicast/peer-cred paths. `net.port` on a closed socket returned
`0` instead of raising.

## Decision

- **Every socket / resolver I/O failure in `net` raises `OSError`** via a new
  `zap_net_os_panic` helper (`zap_panic_typed(ZAP_EXC_OS_ERROR, …)`). All the
  `zap_net_panic` I/O-failure sites were converted. `zap_net_panic` (base
  `Exception`) is kept only for out-of-memory and the platform-unsupported option
  gates (e.g. SO_REUSEPORT / keepalive tuning / peer_cred on a platform that
  lacks them), which are not socket I/O failures. `TimeoutError` remains ⊂
  `OSError` (#1992), so a timeout is caught by `except OSError`.
- **`net.port` on a closed socket raises `OSError`** (getsockname → EBADF), so a
  program can tell "port 0" from "this socket is gone".
- Existing `except Exception` code keeps working (`OSError` ⊂ `Exception`).

## Deferred: the connection-error subtree and errno

Python distinguishes `ConnectionRefusedError`, `ConnectionResetError`,
`BrokenPipeError`, `socket.gaierror`, `socket.herror`, and carries `errno`.
Adding these is a **language exception-hierarchy change** (a new builtin subtree
and errno-carrying exceptions), not a `net`-local change, and #1992 deliberately
chose to map everything to `OSError` rather than grow the hierarchy. We follow
that precedent here: `net` failures are catchable as `OSError`, and the
finer-grained connection subtree + `errno` is **deferred** to a dedicated
follow-up (a linked sub-issue of #2000) for a maintainer design decision. Until
then `except ConnectionRefusedError:` remains a `ZAP3001` unknown-exception-type
error, documented rather than silently diverging.
