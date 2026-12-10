---
title: net socket handles are distinct opaque types (net.Socket / net.Listener), and every net argument is type-checked
status: Locked
issue: 1977
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# Typed `net` socket handles

**Status:** Locked

## Context

Every `net` listener, connection and datagram socket was typed `bytes`, and the
`net` checker verified only the argument *count* (`expect_argc`), never the
types. Two defects combined (zaplang-io/zap#1977):

1. A handle typed `bytes` could be indexed, sliced, concatenated, printed,
   `len()`-ed or sent over the network **as data**.
2. Any `str` / `bytes` / `int` passed where a socket was expected passed sema and
   lowering. The runtime casts the value to `ZapSock { int kind; int fd; void
   *pd; ... }`, so e.g. `net.close_conn("x")` read the string's length word as
   `kind`/`fd`, closed fd 0, and treated the string bytes as a netpoll pointer —
   a memory-safety hole, the same root cause as #1785.

## Decision

- **Two distinct opaque handle types.** A connection is `net.Socket` and a
  listener is `net.Listener`, modelled as `Ty::NetHandle(NetHandleKind)` — a
  sema-only opaque GC reference type, exactly like the crypto context handle
  (`Ty::CryptoCtx`). It lowers to the one GC pointer word (`Ty::Bytes` at the IR
  level, chosen by the `net` lowering facet), so **IR, codegen and GC-rooting are
  unchanged**; this is a front-end typing change only.
- **Spellable in source** as `net.Socket` / `net.Listener` (the `mod.Type`
  module-qualified type grammar, I#283/D-0081), resolved in `resolve_type`. It
  never bridges into monomorphization (`to_ast_type` → `None`): a socket is not a
  valid generic type argument.
- **Not data.** `assignable` admits a handle only to the same kind or to/from an
  erased `Unknown` slot — never to `bytes` or any other concrete type, and
  `net.Socket` is not assignable to `net.Listener` or vice versa. Indexing,
  slicing, `len()` and `print` on a handle are `ZAP4024` compile errors, as for
  the crypto handle.
- **Every argument is type-checked.** The `net` facet now checks each positional
  argument against its declared kind (socket / listener / either / text / payload
  / packed-bytes / int / bool), emitting `ZAP4024` on a mismatch and `ZAP4025` on
  the wrong count. Cross-kind misuse (a listener where a connection is expected)
  is a compile error.

## Shared handles with `tls` / `http`

`http` accepts both transports through one connection argument, so its handle
argument kind is widened to accept `net.Socket` (alongside the still-`bytes`
`http`/`tls` handles). A `net.Listener` is deliberately rejected there — `http`
operates on a connection, never a listener.

## Divergence flagged for a maintainer decision

`tls` handles remain typed `bytes` in this PR (the `net` epic's scope is `net`),
so the net↔tls typing is **asymmetric**: `net.send(tls_handle)` is a compile
error (a `bytes` value is not a `net.Socket`), but `tls.send(net_socket)` is a
compile error for the opposite reason, and a `bytes`-typed `tls` handle can still
reach a `net` call only via an erased (`Unknown`) path — which the #1978 runtime
transport guard catches. Giving `tls` its own `tls.Conn` / `tls.Listener` types
is a natural follow-up (noted on the `tls` epic #2031); it is not required for
this fix and is left for a maintainer design decision.
