---
title: http.read_request strictly validates the request line, body framing and limits
status: Locked
issue: 1994
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# Robust, strict server request parsing

**Status:** Locked

## Context

`zap_http_read_request` accepted almost anything (zaplang-io/zap#1994): it
scanned the whole header block for spaces (so `garbage\r\n\r\n` parsed `garbage`
as the method and ran on into the headers), accepted any version token, read the
*first* of duplicate `Content-Length` headers (a request-smuggling vector),
treated a negative/overflowing `Content-Length` as a zero body, returned a body
shorter than its declared length as a success, dropped `Transfer-Encoding:
chunked` bodies entirely, never answered `Expect: 100-continue`, and bounded
nothing.

CPython's `http.server` replies 400 to a bad request line or version, 505 to an
unsupported major version, caps the request line and headers, and answers
`Expect: 100-continue`.

## Decision

`read_request` now validates strictly and raises a catchable error on any
malformed input (the server maps it to the right 4xx/5xx), while leaving
well-formed requests byte-for-byte unchanged.

- **Request line.** Parsed from the first line only: exactly three non-empty
  tokens (method, request-target, version). The method must be a token
  (`zap_http_bad_method`), the target must have no space/control byte
  (`zap_http_bad_url`), and the version must match `HTTP/<major>.<minor>`.
  Anything else raises (→ 400); a recognized but unsupported major (≥ 2) is a
  distinct error (→ 505).
- **Content-Length.** A duplicate `Content-Length` is rejected (smuggling), as is
  `Content-Length` together with `Transfer-Encoding` (smuggling). An
  invalid/negative/overflowing value is rejected (reusing the strict,
  overflow-checked parser from #1974). A body shorter than the declared length
  (peer closed early) raises (truncated), instead of a silent short success.
- **Chunked request body.** Decoded with the same strict, overflow-checked chunk
  parser as the client (#1974); a malformed or incomplete chunked body raises.
- **`Expect: 100-continue`.** Answered with an interim `HTTP/1.1 100 Continue`
  before the body is read, so an HTTP/1.1 client waiting for the go-ahead sends
  it.
- **Limits.** The status/header section is capped at `ZAP_HTTP_MAX_HEADER_BYTES`
  (64 KiB, as CPython), each chunk-size/trailer line at `ZAP_HTTP_MAX_LINE_BYTES`
  (16 KiB), and the request body (declared or chunked-decoded) at a safe default
  `ZAP_HTTP_MAX_BODY_BYTES` (64 MiB). A body past the ceiling raises (→ 413).

## Scope / follow-up

- **Configurable limits.** The body/header ceilings are safe compile-time
  defaults here. Exposing them as `read_request` keyword parameters
  (`max_header_bytes`, `max_body_bytes`) is additive surface — it needs
  `seam_sigs.rs` rows and `seam_kwargs` cases across the sema/lowering/codegen
  seam — and lands as a later slice of #1994, built on these same ceilings.
- **Pipelining.** Bytes received past the body (a pipelined next request) are
  still discarded; returning them to the caller requires the streaming request
  reader of #2001, so it is out of scope here.
- **Error type.** Faults raise through the existing `zap_io_panic` /
  `ValueError` paths (catchable). Refining server protocol faults into the
  dedicated HTTP/`OSError` hierarchy is #1992.

## Verification

The fragment compiles clean (`-fsyntax-only`, `-Wall -Wextra`) in its real TU.
The `http_server_*` golden cases drive a raw-socket client sending each
malformed/edge request (bad request line, bad version, duplicate/negative
Content-Length, truncated body, a chunked body, and an `Expect: 100-continue`
exchange) and assert the server rejects or handles each correctly; they run under
CI's full and ASan/UBSan legs.
