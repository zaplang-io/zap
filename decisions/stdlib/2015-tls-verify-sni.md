---
title: tls omits SNI for IP literals, verifies IP SANs, and adopts strict default verify flags
status: Locked
issue: 2015
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# tls certificate verification and SNI defaults

**Status:** Locked

## Context

Verification and hostname checking were on by default and the floor was TLS 1.2
(as in Python), but some defaults differed from CPython 3.13 (zaplang-io/zap#2015):
`tls.connect` sent SNI unconditionally (even for an IP literal, which RFC 6066
forbids); IP-literal dials were matched with `SSL_set1_host` (which does not match
IP SANs on OpenSSL 1.1.1); the return values of `SSL_set1_host` /
`SSL_set_tlsext_host_name` were discarded (a failed `set1_host` would silently
leave hostname checking OFF); and the two CPython 3.13 verify flags were not set.

## Decision

- **SNI for DNS names only.** `zap_tls_set_identity` sends
  `SSL_set_tlsext_host_name` only when the target is a DNS name; an IPv4 / IPv6
  literal sends no SNI.
- **IP-literal verification** uses `X509_VERIFY_PARAM_set1_ip_asc` (matches the
  certificate's IP SANs); a DNS name uses `SSL_set1_host`. Both return values are
  **checked** — a failure aborts the handshake rather than dialing with identity
  checking off.
- **Adopt the CPython 3.13 strict flags** `X509_V_FLAG_X509_STRICT` and
  `X509_V_FLAG_PARTIAL_CHAIN` on `tls.create_default_context` and the 2-argument
  verified `tls.connect` (and the `https` proxy tunnel). So a leaf without an
  Authority Key Identifier is rejected and an intermediate loaded as a trust
  anchor is accepted, matching CPython 3.13. A bare `tls.SSLContext()` keeps
  OpenSSL's defaults (as in Python).

## Consequences

Closer parity with CPython 3.13 on what is accepted and what is sent. A
certificate that a CPython-3.13 default context would reject (leaf without AKI) is
now rejected here too; programs that relied on the laxer default and dial by IP
get correct IP-SAN matching. `connect_insecure` is unchanged (verification off).
