---
title: tls raises typed SSLError / SSLCertVerificationError / SSLEOFError
status: Locked
issue: 2014
pr:
date: 2026-12-10
domain: stdlib
supersedes:
superseded-by:
---

# The tls SSL error hierarchy

**Status:** Locked

## Context

Every `tls` failure was a bare `Exception` (or, for the handshake path, a generic
`OSError`): a program could not tell a certificate problem from an unreachable
host without matching message text, and even the text did not say why
verification failed — `SSL_get_verify_result` was never read
(zaplang-io/zap#2014). CPython's `ssl` module raises `ssl.SSLError` (a subclass of
`OSError`) and `ssl.SSLCertVerificationError` (a subclass of `SSLError` *and*
`ValueError`, carrying `verify_code` / `verify_message`).

## Decision

Add three module-qualified built-in exceptions, spelled like `zlib.error` /
`linalg.LinAlgError`:

- `tls.SSLError` ⊂ `OSError` (stable id 40).
- `tls.SSLCertVerificationError` ⊂ `tls.SSLError` (41), carrying `verify_code`
  and `verify_message`.
- `tls.SSLEOFError` ⊂ `tls.SSLError` (42), for an abrupt connection close.

`except OSError` and `except Exception` keep catching every TLS failure.

- A handshake with a non-OK `SSL_get_verify_result` raises
  `SSLCertVerificationError` carrying the verify code and
  `X509_verify_cert_error_string`; any other handshake / protocol error raises
  `SSLError` with the OpenSSL reason. The context loaders (bad PEM / mismatched
  key) raise `SSLError`; a missing cert / key / CA **file** raises
  `FileNotFoundError` (checked before OpenSSL sees the path).
- The `verify_code` / `verify_message` / `reason` accessors reuse the existing
  exception `os_errno` / `os_strerror` slots (no new exception fields): a
  `$ssl_error$` except-binding marker gates them so they are typed only on a TLS
  error binding.

### Divergences from CPython (recorded)

1. **Single parent.** Zap's exception hierarchy is single-parent, so
   `SSLCertVerificationError` is placed under `SSLError` only (not also under
   `ValueError` as in CPython). `except OSError` still catches it; `except
   ValueError` does not.
2. **No `library` attribute.** CPython's `SSLError.library` needs a second string
   slot; Zap exposes only `reason` (the human-readable OpenSSL string) in the one
   `os_strerror` slot. `library` is deferred — a follow-up if a use case appears.
3. `SSLZeroReturnError` / `SSLSyscallError` are not added in this epic (clean TLS
   shutdown and a raw syscall failure map to EOF / `OSError`); a follow-up may add
   them if needed.

## Consequences

Callers can branch on a certificate failure vs an unreachable host and read
`e.verify_code` / `e.verify_message`. Existing `except Exception` code is
unaffected. The ids must stay in sync across `exception_type_id_name` (ir),
`ZAP_EXC_*` + `zap_exception_parent` (zaprt.c), and the sema name lists.
