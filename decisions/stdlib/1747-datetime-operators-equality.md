---
title: DateTime instant-based equality/ordering + Date/DateTime operators
status: Accepted
issue: 1747
pr:
date: 2026-12-02
domain: stdlib
supersedes: D-0221 / D-0225 (field-by-field DateTime equality)
superseded-by:
---

# DateTime instant-based equality/ordering + Date/DateTime operators

**Status:** Accepted

## Decision

`DateTime` equality, hashing and ordering become **instant-based**, and `Date`
/ `DateTime` gain arithmetic/comparison operators (#1747):

- **`==` / hash on `DateTime`.** The prelude `DateTime` now declares a custom
  `__eq__` + `__hash__` (opting out of the structural auto-derive, D-0139):
  two aware values for the SAME instant are equal and hash alike, matching
  `datetime.equal` and CPython. A naive/aware mismatch is unequal (`False`),
  never an error (#1748). The hash is a function of the instant + sub-second, so
  equal values collide in dicts/sets as required. This supersedes the
  field-by-field equality of D-0221 / D-0225.
- **Ordering.** `DateTime.__cmp__` gives `<` / `<=` / `>` / `>=` by instant
  (sub-second tie-break), raising `TypeError` on a naive/aware mismatch (#1748).
  `Date` already orders civilly via its `@derive(Ord)`.
- **Arithmetic.** `dt + Duration -> DateTime` (wall-clock add), `dt - dt2 ->
  Duration` (instant difference); `date + Duration -> Date` (day-resolution,
  CPython `date + timedelta`) and `date - date2 -> Duration`.

## Blocked on core gaps (zaplang-io/zap#2270)

- **`dt - Duration` / `date - Duration`** (subtracting a duration to get a
  `DateTime`/`Date`) need operator-overloading by operand type — `__sub__` is
  already taken by the `… - DateTime -> Duration` form, and a struct can define
  a dunder only once. Spell it `dt + (-duration)` for now (unary `-` on
  `Duration` ships in #1750). Reported as #2270.
- **`sorted` / `min` / `max` over `Date` / `Time` / `DateTime`** — the builtins
  accept only scalar element types, not a struct's `__cmp__`. Reported on #2270.

Per the report-a-core-defect rule these are reported and NOT worked around; the
operators that don't depend on them are shipped here.

## Rationale

Instant-based `==` is the headline parity fix: two spellings of the same instant
(`12:00Z` and `17:30+05:30`) must be equal and hash alike for dict/set and
`sorted` to behave, exactly as the comparison operators already did via
`datetime.equal`/`before`. Keeping `__eq__` non-raising on mixed awareness (and
`__cmp__` raising) mirrors CPython's rich-comparison split.

## Consequences

- `==` / `hash` on a `DateTime` (and on any struct embedding one under
  `@derive(Eq, Hash)`) is now instant-based, not structural. No existing golden
  compares `DateTime` values with `==` or keys a dict/set on one, so none change.
- New prelude methods on `DateTime` (`__eq__`/`__hash__`/`__cmp__`/`__add__`/
  `__sub__`) and `Date` (`__add__`/`__sub__`); internal backings
  `datetime._dt_cmp`/`_dt_hash`/`_date_add`/`_date_diff` and runtime
  `zap_datetime_cmp`. Host-verified by `zapdatetime_c`; sema surface pinned by
  `datetime_tz`.

Supersedes the field-by-field equality of D-0221 / D-0225; builds on
[[1748-datetime-naive-aware]] (the awareness rules) and
[[1750-duration-timedelta-parity]] (unary `-`). Blocked operators depend on
zaplang-io/zap#2270.
