---
title: Uuid CPython field accessors (attribute and method spelling)
status: Accepted
issue: 1956
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `Uuid` CPython field accessors (attribute and method spelling)

**Status:** Accepted

## Decision

`Uuid` exposes the full CPython `UUID` read-only accessor set, each reachable
with both the CPython attribute spelling (`u.int`) and a method call (`u.int()`):

- **Representations:** `int` (`bigint`), `bytes` (16 BE bytes, via the existing
  `to_bytes()`), `bytes_le` (16 mixed-endian bytes), `hex` (`str`), `urn`
  (`str`), `fields` (a 6-tuple of the fields below).
- **Named fields** (`int64`): `time_low`, `time_mid`, `time_hi_version`,
  `clock_seq_hi_variant`, `clock_seq_low`, `node`, plus the composed
  `time` (60-bit timestamp, version-aware for v1/v6) and `clock_seq` (14-bit).
- **Classification:** `version` (`Optional[int64]`, see 1954) and `variant`
  (`str`, see 1954).

Attribute spelling is delivered through the generic prelude property getter
(`threading_property_getter`), which maps a bare attribute to the same-named
zero-arg method; the named-field values are computed by the runtime
`uuid._field(raw, sel)` seam helper (selector-indexed) so there is one C
implementation per field formula.

## Rationale

CPython exposes these as attributes (`u.int`, `u.hex`, `u.time_low`, …) and a
large body of code reads them. Supporting only methods would break every such
read; supporting only attributes would be surprising for a value that otherwise
has methods. Providing both, with the attribute form delegating to the method,
costs nothing extra and matches how `threading` already bridges attribute reads.
`bytes` reuses the pre-existing `to_bytes()` because `bytes` is a reserved
keyword and cannot be a bare attribute; `u.to_bytes()` is the method spelling and
`u.bytes_le` / `u.bytes_le()` cover the little-endian form.

## Consequences

- All accessors are read-only (the `raw` field is immutable, see 1953).
- Every accessor is memory-safe regardless of how the value was built: the C
  helpers guard `len == 16` before reading (see 1953).
- The accessor methods are recorded in `seam_sigs.rs` where they take arguments;
  the zero-arg prelude methods need no seam signature.
