---
title: Uuid constructor forms, module constants, repr, and CPython parse leniency
status: Accepted
issue: 1955
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `Uuid` constructor forms, module constants, repr, and CPython parse leniency

**Status:** Accepted

## Decision

The `uuid` module offers the CPython `UUID(...)` construction surface, split to
avoid the `bytes` keyword collision, plus the module-level constant values:

- **Constructors** (all raise a catchable `ValueError` on bad input, and accept
  an optional `version=` that stamps the version/variant bits):
  - `uuid.UUID(hex)` — a hex/urn/braced string, the common case.
  - `uuid.from_bytes(data)` — 16 big-endian bytes.
  - `uuid.from_bytes_le(bytes_le)` — 16 little-endian (mixed-endian) bytes.
  - `uuid.from_int(value)` — a `bigint` in `[0, 2**128)`.
  - `uuid.from_fields(time_low, time_mid, time_hi_version,
    clock_seq_hi_variant, clock_seq_low, node)` — the six CPython fields.

  CPython spells four of these as keyword arguments to one `UUID()`
  (`hex=`/`bytes=`/`bytes_le=`/`fields=`/`int=`). `bytes` is a reserved Zap type
  keyword and cannot be an argument name, so a single `UUID(bytes=...)` surface
  is impossible; the named constructors are the portable spelling and read
  identically to NumPy/stdlib factory helpers.
- **Module constants as values:** `uuid.NAMESPACE_DNS`, `NAMESPACE_URL`,
  `NAMESPACE_OID`, `NAMESPACE_X500`, `uuid.NIL`, `uuid.MAX` are `Uuid` values;
  `uuid.RESERVED_NCS`, `uuid.RFC_4122`, `uuid.RESERVED_MICROSOFT`,
  `uuid.RESERVED_FUTURE` are the CPython variant `str`s. Delivered through the
  `CONST_MODULES`/`ModuleConst` bare-attribute facet (sema + ir in lockstep).
- **repr** is `UUID('xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx')`, matching CPython.
- **Parse leniency** matches CPython `UUID(hex)`: strip surrounding braces,
  remove any `urn:`/`uuid:` prefixes and all hyphens, then require exactly 32
  hex digits (else `ValueError`).

## Rationale

CPython code constructs UUIDs from every one of these representations; omitting
any of them forces awkward manual conversions. Constants are values in CPython
(`uuid.NAMESPACE_DNS` is a `UUID`, `uuid.RFC_4122` is a string), so exposing them
as values rather than zero-arg calls preserves `uuid.uuid5(uuid.NAMESPACE_DNS,
name)` verbatim. The parse rules mirror CPython so round-tripping and copy-pasted
URNs/braced forms work unchanged.

## Consequences

- The seam gains `UUID`, `from_bytes`, `from_bytes_le`, `from_int`,
  `from_fields` (all with `version=`), recorded in `seam_sigs.rs` with matching
  `seam_kwargs.rs` cases.
- `NIL`/`MAX` as constants coexist with the `nil()`/`max()` generators (the
  generators predate D-0232); both are kept for source compatibility.
