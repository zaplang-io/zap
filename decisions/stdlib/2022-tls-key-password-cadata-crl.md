---
title: tls key password, in-memory PEM (cadata), CRL checking and trust introspection
status: Locked
issue: 2022
pr:
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# tls key password, in-memory PEM and CRL

**Status:** Locked

## Context

`tls` could load certificates and keys only from files, with no way to supply a
private-key password non-interactively, no in-memory PEM, no CRL checking, and no
way to inspect a context's trust store (zaplang-io/zap#2022). An encrypted key
hit OpenSSL's built-in prompt (`Enter PEM pass phrase:`), blocking the worker
thread (or failing outright with no terminal).

## Decision

- `tls.load_cert_chain(ctx, certfile, keyfile="", password="")` — a `password`
  decrypts an encrypted private key **without prompting**. The load routes key
  decryption through a PEM-passphrase callback that returns the supplied password,
  or returns an empty result when none was given so OpenSSL fails the decryption
  and the call **raises** (`tls.SSLError`) rather than falling back to the terminal
  prompt. The password C string is scrubbed and freed before any raise.
- `tls.load_verify_locations(ctx, cafile="", capath="", cadata="")` and
  `tls.create_default_context(cafile="", capath="", cadata="")` — `cadata` is
  **in-memory PEM** (a secret manager / env var) loaded via an OpenSSL memory BIO
  and `X509_STORE_add_cert`, with no temp file. Malformed data raises. `cadata`
  carries CA **certificates**; CRLs are loaded via a `cafile` (a mixed-PEM scan
  would stop at the first non-certificate block) — recorded below.
- **CRL checking** is `tls.set_verify_flags(ctx, tls.VERIFY_CRL_CHECK_LEAF)` /
  `VERIFY_CRL_CHECK_CHAIN` (→ `X509_V_FLAG_CRL_CHECK` / `…_ALL`) together with CRLs
  loaded through `load_verify_locations`. No separate CRL-load function.
- Trust introspection: `tls.set_default_verify_paths(ctx)` /
  `tls.load_default_certs(ctx)` load the system trust store into a context;
  `tls.get_ca_certs(ctx) -> list[str]` returns the trusted CAs as **PEM text**;
  `tls.cert_store_stats(ctx) -> dict[str, int]` returns `x509` / `x509_ca` / `crl`
  counts.

## Consequences

- Encrypted keys, in-memory PEM and CRL revocation now work non-interactively;
  nothing ever prompts on the terminal.
- `get_ca_certs` returns PEM strings rather than CPython's decoded dicts /
  DER bytes, and `cadata` is certificate-only — recorded in `PYTHON_DIFFERENCES.md`.
