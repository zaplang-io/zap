---
title: Uuid construction is validated and immutable (memory safety)
status: Accepted
issue: 1953
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `Uuid` construction is validated and immutable (memory safety)

**Status:** Accepted

## Decision

A `Uuid` can never hold a representation that is not exactly 16 bytes, and the
runtime accessors never read past it:

- The prelude `value struct Uuid`'s `raw` field carries
  `@validate(min_len=16, max_len=16)` (D-0101), so the positional constructor
  `Uuid(raw)` raises a catchable `ValueError` on a wrong-length value.
- `u.raw` is **read-only**: assigning to it is `error[ZAP4001] Uuid.raw is
  read-only` (modelled on the `Thread`/`Barrier` property stores).
- The internal `uuid._*` seam helpers (`_format`, `_hex`, `_urn`, `_bytes_le`,
  `_int`, `_field`, `_version`, `_variant`) are not callable from user code:
  outside a prelude-origin body an underscore-prefixed `uuid` method is a plain
  `error[ZAP3003] module 'uuid' has no function '…'` (the `json` pattern, #1971).
- As defence in depth, every C accessor guards `len == 16` before reading.

## Rationale

The previous surface (`value struct Uuid { bytes raw }` with a writable field and
argc-only-checked `_*` helpers) let `Uuid(b"abc")`, `u.raw = b"x"` and
`uuid._format(42)` build or feed a short/ill-typed value into C accessors that
read 16 bytes unconditionally — an out-of-bounds heap read (the issue's
AddressSanitizer case). Validating at the one user-facing construction site plus
making the field read-only closes both write vectors; the module generators build
values directly (bypassing the validator) so the hot path is unaffected. Gating
the `_*` helpers removes the ill-typed-argument vector and is consistent with how
`json`'s internal tokenizer seam is already hidden.

## Consequences

- `Uuid` is immutable, matching CPython's immutable `UUID`.
- The `_*` helpers remain reachable from the `Uuid` prelude methods (a
  prelude-origin body is "internal"), so the accessors keep working.
- The C guards make each accessor memory-safe in isolation, independent of the
  construction/assignment guarantees.
