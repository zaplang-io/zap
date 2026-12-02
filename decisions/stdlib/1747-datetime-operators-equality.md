---
title: DateTime instant-based equality/ordering (Date/DateTime +/- withheld)
status: Accepted
issue: 1747
pr:
date: 2026-12-02
domain: stdlib
supersedes: D-0221 / D-0225 (field-by-field DateTime equality)
superseded-by:
---

# DateTime instant-based equality/ordering (Date/DateTime +/- withheld)

**Status:** Accepted

## Decision

`DateTime` equality, hashing and ordering become **instant-based** (#1747):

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

The arithmetic **operators** (`dt + Duration`, `dt - dt2`, `date + Duration`,
`date - date2`) are **withheld** pending a core fix (see below); the arithmetic
surface is the named functions `datetime.add` / `datetime.diff` meanwhile.

## Blocked on core gaps (zaplang-io/zap#2270)

- **Forward `__add__` / `__sub__` on `Date` / `DateTime`.** A forward `__add__`
  (or `__sub__`) whose parameter is a struct that itself carries a *reflected*
  operator handler collides with the reflected-operator fall-through: the
  #1200 dispatch is param-aware in sema but operand-erased in lowering, so a
  `Date`/`DateTime` operator shadows the reflected path and breaks unrelated
  reflected-operator programs (observed: it broke the `tail_meta_1`
  reflected-`struct Shift` golden). Until #2270 resolves the sema-vs-lowering
  mismatch, the prelude keeps `datetime.add(dt, d)` / `datetime.diff(a, b)` as
  the arithmetic surface and declares no `+`/`-` on `Date`/`DateTime`.
- **`dt - Duration` / `date - Duration`** additionally need
  operator-overloading by operand type (`__sub__` cannot carry both the
  `… - DateTime -> Duration` and `… - Duration -> DateTime` forms). Also #2270.
- **`sorted` / `min` / `max` over `Date` / `Time` / `DateTime`** — the builtins
  accept only scalar element types, not a struct's `__cmp__`. Also #2270.

Per the report-a-core-defect rule these are reported and NOT worked around; only
the instant `==` / hash / ordering, which depend on no core gap, ship here.

## Rationale

Instant-based `==` is the headline parity fix: two spellings of the same instant
(`12:00Z` and `17:30+05:30`) must be equal and hash alike for dict/set and
`sorted` to behave, exactly as the comparison operators already did via
`datetime.equal`/`before`. Keeping `__eq__` non-raising on mixed awareness (and
`__cmp__` raising) mirrors CPython's rich-comparison split.

Shipping `==`/hash/ordering while withholding `+`/`-` is deliberate: the
equality/ordering dunders are self-contained, whereas a forward arithmetic
dunder on these structs perturbs global operator dispatch through the #1200 gap.
Holding the operators costs only the `dt + d` spelling (`datetime.add` covers
it); shipping them would regress unrelated reflected-operator code.

## Consequences

- `==` / `hash` on a `DateTime` (and on any struct embedding one under
  `@derive(Eq, Hash)`) is now instant-based, not structural. No existing golden
  compares `DateTime` values with `==` or keys a dict/set on one, so none change.
- New prelude methods on `DateTime` (`__eq__` / `__hash__` / `__cmp__`); internal
  backings `datetime._dt_cmp` / `_dt_hash` and runtime `zap_datetime_cmp`.
  Host-verified by `zapdatetime_c`; sema surface pinned by `datetime_tz`
  (`datetime_date_instant_equality_and_ordering_1747`). The `+`/`-` operators,
  and their backings `datetime._date_add` / `_date_diff`, are NOT wired into the
  prelude pending #2270.

Supersedes the field-by-field equality of D-0221 / D-0225; builds on
[[1748-datetime-naive-aware]] (the awareness rules) and
[[1750-duration-timedelta-parity]] (unary `-`). Withheld operators depend on
zaplang-io/zap#2270.
