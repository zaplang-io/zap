---
title: tls peer-certificate / connection inspection + PEM/DER helpers
status: Locked
issue: 2019
pr:
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# tls peer / connection inspection

**Status:** Locked

## Context

A `tls.Conn` exposed no way to inspect what the handshake negotiated — the peer
certificate, the protocol version, the cipher — so a program could not log the
negotiated TLS parameters, pin or audit a peer certificate, or implement
certificate-dependent logic (zaplang-io/zap#2019). There were also no module-level
helpers for the certificate-format conversions CPython's `ssl` module offers
(`DER_cert_to_PEM_cert`, `PEM_cert_to_DER_cert`, `cert_time_to_seconds`,
`get_server_certificate`). Note #773 deliberately keeps general X.509 parsing out
of `crypto`; this surface is narrower — it reads what the live TLS handshake
already validated for one connection, not an arbitrary certificate parser.

## Decision

Add, on a `tls.Conn` (each drives the lazy handshake first, rejects a
plaintext/closed handle):

- `tls.getpeercert(conn)` → an **ordered tuple**
  `(subject, issuer, subject_alt_name, not_before, not_after, serial_number, version)`.
- `tls.getpeercert_der(conn) -> bytes` (CPython `binary_form=True`).
- `tls.version(conn) -> str` ("TLSv1.3").
- `tls.cipher(conn) -> (name, protocol, bits)`.
- `tls.session_reused(conn) -> bool`, `tls.server_hostname(conn) -> str`,
  `tls.get_verified_chain(conn) -> list[str]` (PEM, leaf first).

Module-level: `tls.get_server_certificate(host, port, timeout=) -> str` (PEM,
an unverified probe dial like CPython's), `tls.DER_cert_to_PEM_cert(der) -> str`,
`tls.PEM_cert_to_DER_cert(pem) -> bytes`, `tls.cert_time_to_seconds(s) -> int`.

`tls.selected_alpn_protocol(conn)` already shipped with the ALPN surface (#2020).

### getpeercert returns a tuple, not CPython's nested dict

CPython's `getpeercert()` returns a nested dict with tuple-of-tuple RDNs and a
tuple of `('DNS', name)` / `('IP Address', addr)` SAN pairs. Zap chooses
an **ordered tuple** instead (maintainer decision, in-session 2026-12-11):

- Zap stdlib has no nominal named-field struct return; module aggregates return
  anonymous positional tuples (`net.recvfrom`, `net.getnameinfo`) or dicts, and a
  dict's iteration order is unspecified (#1066) — wrong for an ordered record.
- The tuple is fixed-shape and ordered; `subject` / `issuer` are single RFC 4514
  DN strings (not nested RDN tuples), `subject_alt_name` an ordered `list[str]` of
  `"DNS:name"` / `"IP:addr"`, the times the OpenSSL text form, `serial_number` an
  uppercase hex string, and `version` an int (1/2/3).

### No peer certificate

`getpeercert` **raises `ValueError`** when the peer presented no certificate (a
Zap tuple has no empty form); `getpeercert_der` returns empty `bytes`. CPython
returns `{}` / `None` respectively.

## Consequences

- Peer inspection is available without a general X.509 parser, honoring #773.
- The tuple shape diverges from CPython's dict; recorded in `PYTHON_DIFFERENCES.md`.
- Inspection on a `tls.SSLObject` (the #2026 memory-BIO engine) is not yet
  exposed — a documented follow-up; the C getters operate on the same `SSL*` and
  can be lifted to SSLObject later.
