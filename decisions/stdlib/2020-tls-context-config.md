---
title: tls context version / cipher / ALPN / verify-mode / options configuration
status: Locked
issue: 2020
pr:
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# tls context configuration

**Status:** Locked

## Context

A `tls.Context` (#2013/#560) could set only trust anchors and a client
certificate; the protocol floor was fixed at TLS 1.2 and nothing else was
configurable (zaplang-io/zap#2020). There was no way to require TLS 1.3, restrict
ciphers, negotiate ALPN (so HTTP/2, gRPC and other ALPN protocols were
unreachable), relax one verification aspect while keeping another (CA check on,
hostname check off — the only alternative was `connect_insecure`, which turns
everything off), or set X.509 / protocol options.

## Decision

Add a context-configuration surface on `tls.Context`, Python's `ssl.SSLContext`
knobs spelled as free functions (Zap has no field assignment on an opaque handle):

- `tls.set_minimum_version(ctx, v)` / `tls.set_maximum_version(ctx, v)`
- `tls.set_ciphers(ctx, spec)` (TLS ≤1.2) / `tls.set_ciphersuites(ctx, spec)` (TLS 1.3)
- `tls.get_ciphers(ctx) -> list[str]`
- `tls.set_alpn_protocols(ctx, protocols)` — an **ordered** `list[str]`, never a
  dict (dict iteration order is unspecified in Zap, #1066; ALPN is preference-ordered)
- `tls.set_check_hostname(ctx, on)`
- `tls.set_verify_mode(ctx, mode)` / `tls.get_verify_mode(ctx) -> int`
- `tls.set_verify_flags(ctx, flags)` (CRL checking etc.)
- `tls.set_options(ctx, options)`
- `tls.selected_alpn_protocol(conn) -> str` (the negotiated protocol, "" if none)

The policy constants are **flat module `int64` constants**
(`tls.CERT_NONE`/`CERT_OPTIONAL`/`CERT_REQUIRED`, `tls.TLS1`/`TLS1_1`/`TLS1_2`/
`TLS1_3`, `tls.VERIFY_CRL_CHECK_LEAF`/`_CHAIN`/`VERIFY_X509_STRICT`, `tls.OP_*`,
`tls.PURPOSE_SERVER_AUTH`/`PURPOSE_CLIENT_AUTH`), mirroring the `logging` level
thresholds and `crypto` constants — **not** a tier-1 enum (which carries no
runtime value, #2190) and **not** a nested `tls.TLSVersion.TLSv1_3` (Zap has no
module-scoped enum-type surface). Each value is Zap's own stable integer; the
runtime maps it to the OpenSSL constant, so the ABI never depends on
version-variable `SSL_OP_*` / `X509_V_FLAG_*` macro values. The shared value table
lives in `zapc_syntax::seam_sigs::tls_const_value`, read by both the sema constant
facet and the IR constant lowering so the two cannot drift.

Verification stays **on by default**, and Python's coupling is kept: enabling
`check_hostname` while `verify_mode` is `CERT_NONE`, or setting `CERT_NONE` while
`check_hostname` is on, raises `ValueError`. `check_hostname` drives the
per-connection `SSL_set1_host` identity check only; the chain verify mode stays on
the context, so a client can keep CA checking while turning hostname matching off.

## Consequences

- TLS 1.3-only, custom cipher policy, ALPN (HTTP/2 etc.), CRL checking, and
  independent hostname/chain policy are now expressible without `connect_insecure`.
- `check_hostname` and the server ALPN list are stored on the context's config,
  hung off the `SSL_CTX` via ex_data (lifetime = the `SSL_CTX` refcount) so the
  state survives GC of the handle wrapper and is shared by every connection.
- Session resumption (`ssl.SSLContext.session`) is deferred to a linked follow-up.
