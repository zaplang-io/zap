---
title: http client framing is overflow-safe and strictly parsed (chunk size, Content-Length, bounds)
status: Locked
issue: 1974
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# Overflow-safe, strict HTTP response framing on the client

**Status:** Locked

## Context

The keep-alive client (`zap_http_read_one` in
`crates/codegen/src/runtime/crypto_jose.inc.c`) decoded `Transfer-Encoding:
chunked` and `Content-Length` bodies, but the size parsing was neither
overflow-checked nor strict, and the growable receive buffer's capacity math
could wrap. Against a hostile or buggy peer this was a **remote-triggerable
memory-safety defect** (zaplang-io/zap#1974):

- A chunk size of `ffffffffffffffff` accumulated into a signed `long`, wrapped to
  `-1`, became `(size_t)-1` on the fill/reserve path, wrapped
  `zap_dyn_reserve`'s `len + extra + 1` to a tiny value that reported success,
  and was then `memcpy`'d at length `SIZE_MAX` — an out-of-bounds write
  (AddressSanitizer abort).
- A non-hex chunk size (`zz`) was read as `0`, i.e. the terminating chunk, so a
  malformed response returned an empty body as a silent `200` success.
- `Content-Length: 18446744073709551617` wrapped to `1`; `5abc` parsed as `5`.
- The header section, the chunk-size line and the chunk trailer had no size
  limit, so one connection could drive unbounded allocation.

CPython's `http.client` raises `IncompleteRead` / `OverflowError` / a protocol
error for each of these and caps header lines; it never crashes or returns a
truncated body as success.

## Decision

Make client response framing **overflow-safe and strict**, matching CPython's
reject-don't-corrupt behaviour. All changes are in the runtime fragment; the
surface is unchanged.

1. **`zap_dyn_reserve` cannot wrap.** It rejects (`-1`) any `extra` for which
   `len + extra + 1` would overflow `size_t`, and the capacity doubling falls
   back to the exact `need` rather than wrapping to `0`. A genuinely huge but
   non-wrapping request falls through to `realloc`, which returns `NULL` → `-1`
   (a graceful out-of-memory, raised as such).

2. **Chunk size is parsed by one overflow-checked helper**
   (`zap_http_parse_chunk_size`). A non-empty run of hex digits, optionally
   followed by a chunk-extension (`;…`) or trailing whitespace, yields an
   overflow-checked `uint64`. Anything else — empty, non-hex, stray junk, or a
   value exceeding 64 bits — is **malformed framing** and raises, never the old
   silent "`0` = last chunk". A declared chunk larger than `SIZE_MAX / 2` is
   rejected off the size line so the position/length arithmetic cannot wrap.

3. **`Content-Length` is strict and overflow-checked.**
   `zap_http_content_length` returns the length, `-1` when absent, or a new `-2`
   when present-but-invalid (sign, trailing junk, or a value that overflows or
   does not fit a `long`). The client raises on `-2` rather than framing the body
   off a wrapped or prefix-truncated length.

4. **The response cap is enforced before buffering.** A chunked response under
   `http.Client(max_response_bytes=N)` that *declares* a chunk which would carry
   the decoded body past the cap is rejected off the size line with
   `ResponseTooLargeError`, **before** a byte of that chunk is buffered or waited
   for (zaplang-io/zap#1974 repro 3) — a single huge declared chunk can no longer
   make the client buffer it or block. This completes
   `decisions/stdlib/1448-http-response-body-limit.md` (mid-stream rejection).

5. **Bounds.** The status/header section is capped at
   `ZAP_HTTP_MAX_HEADER_BYTES` (64 KiB) and any single chunk-size or trailer line
   at `ZAP_HTTP_MAX_LINE_BYTES` (16 KiB); exceeding either raises, so one
   connection cannot drive unbounded allocation.

Malformed-framing and truncation faults are raised through the existing
`zap_io_panic` path (catchable). Refining that into a dedicated HTTP protocol
error type under the `OSError` hierarchy is zaplang-io/zap#1992; this decision
does not change the exception *type*, only that these inputs are rejected rather
than mis-framed.

## Consequences

- A hostile chunk size, non-hex size, truncated chunk, and overflowing/invalid
  `Content-Length` are all catchable rejections, matching CPython.
- `max_response_bytes` is enforced before buffering in chunked framing, not only
  after.
- Behaviour for well-formed responses is byte-for-byte unchanged; the existing
  `http_client_*` goldens still pass.

## Verification

The overflow arithmetic was checked under AddressSanitizer + UBSan in a
standalone C harness; the runtime fragment compiles clean (`-fsyntax-only`,
`-Wall -Wextra`) in its real translation unit; and the `http_frame_*` golden
cases in `tests/golden/http.zap` reproduce each defect (a hostile/malformed reply
served over loopback) and assert a catchable rejection. The goldens run under
CI's full and ASan/UBSan legs — the gate for the memory-safety fix, since the
HTTP runtime fragment is OpenSSL/scheduler-coupled and not a standalone unit.
