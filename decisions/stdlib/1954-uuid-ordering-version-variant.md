---
title: Uuid ordering, version (Optional), variant (string) + variant constants
status: Accepted
issue: 1954
pr:
date: 2026-12-04
domain: stdlib
supersedes: D-0232
superseded-by:
---

# `Uuid` ordering, `version` (Optional), `variant` (string) + variant constants

**Status:** Accepted

## Decision

Revisits the D-0232 integer `version()`/`variant()` choice toward CPython parity:

- **Ordering.** `Uuid` derives `@derive(Ord)`, comparing the 16 raw bytes as an
  unsigned big-endian 128-bit integer, so the `<`, `<=`, `>`, `>=` operators
  work. `@derive(Ord)` is generalized to a `bytes` field (via the
  existing `zap_str_cmp` = `memcmp` + length tiebreak); `Eq`/`Hash` stay
  auto-derived (D-0139).
- **`version`** returns `Optional[int64]`: `Some(v)` for `1..8` only when the
  variant is `RFC_4122`, else `None` (CPython returns `None` otherwise).
- **`variant`** returns a `str` — one of the module string constants
  `uuid.RESERVED_NCS`, `uuid.RFC_4122`, `uuid.RESERVED_MICROSOFT`,
  `uuid.RESERVED_FUTURE` — so the portable CPython check
  `u.variant == uuid.RFC_4122` is a plain string comparison. These are the exact
  CPython strings (e.g. `uuid.RFC_4122 == "specified in RFC 4122"`), exposed as
  module constant values (see 1955).

## Rationale

`uuid7` is documented as time-ordered for database keys, yet D-0232's value had
no ordering; CPython orders by the 128-bit integer, which is byte order for the
canonical big-endian representation — exactly what `memcmp` gives. Returning a
bare version nibble and an integer variant diverged from CPython (`nil.version`
is `None`, not `0`; `variant` is a descriptive string). Matching the string
constants makes variant-class comparisons portable without inventing a Zap-only
spelling.

## Consequences

- `list[Uuid].sort()` / `sorted()` still depend on a separate, pre-existing
  limitation (value-struct elements are rejected by the sort/min-max lowering,
  which never consults `__cmp__` — `list[Date]`/`list[Time]` are equally
  affected despite `@derive(Ord)`). The iterable `min`/`max` builtins share that
  limitation (their reduce loop compares element words, not `__cmp__`). That is a
  core gap reported separately as I#2329 (report-and-stop per the workspace
  golden rule); the comparison operators work here.
- The golden `uuid_basic` outputs for `version`/`variant` change accordingly.
