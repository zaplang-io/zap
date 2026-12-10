---
title: tls contexts, listeners and connections are distinct opaque handle types
status: Locked
issue: 2013
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# Typed tls handles

**Status:** Locked

## Context

`tls` contexts, listeners and connections were all typed `bytes`, and the `tls`
checker verified only the argument count (zaplang-io/zap#2013). So a wrong object
or argument reached the runtime unchecked — the runtime casts the value to
`ZapTls` / `ZapTlsListener` / `ZapTlsCtx`, and e.g. `tls.connect("h", 443, b"abc")`
segfaulted inside `SSL_CTX_up_ref` (the string's length word used as the
`SSL_CTX *`). A connection handle could be indexed, sliced, printed or `len()`ed
as data, and any `str`/`bytes`/`int` could flow where a handle was expected. This
mirrors the `net` defect fixed by typed handles (#1977).

## Decision

- Introduce a sema-only `Ty::TlsHandle(TlsHandleKind { Conn, Context, Listener })`,
  modelled on `Ty::NetHandle` (#1977). A connection is `tls.Conn`, a configuration
  context is `tls.Context`, a listener is `tls.Listener`, spellable in annotations
  and resolved in `resolve_type`.
- The `tls` sema facet checks every argument against its declared kind (a `P`
  enum like `net`'s): a wrong primitive type or a cross-kind handle (a context
  where a connection is expected, etc.) is a `ZAP4024` compile error; arity stays
  `ZAP4025`.
- A handle cannot be read as data (index / slice / `len` / `print` are rejected),
  is an identity type (`is`), and is assignable only to the same kind or an
  erased `Unknown` — never to `bytes`.
- The lowering is unchanged: a `tls` handle lowers to the one GC pointer word
  (`Ty::Bytes` / `Ty::Ptr`), so IR / codegen / GC-rooting are untouched.
- A `tls.Conn` still flows through the `net` transport-seam calls
  (timeouts/deadlines/address queries — `P::Conn`) and the `http` client's
  connection argument, which widen to accept it. This closes the net/tls typing
  asymmetry the net epic (#2000) flagged: `net.set_read_timeout(tls_conn, …)` and
  the `http` client on a TLS connection keep type-checking.

## Consequences

- Cross-kind and non-handle misuse is now caught at compile time; the segfault is
  structurally impossible. Existing `tls`/`http` goldens were re-annotated to the
  typed handles (e.g. `tls.Listener l`, `tls.Context ctx`).
- A `tls` handle is not a generic type argument (`to_ast_type` fails closed), like
  the `net` and crypto handles.
