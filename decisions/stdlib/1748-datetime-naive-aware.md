---
title: datetime naive/aware mixing, same-zone arithmetic, replace fold
status: Accepted
issue: 1748
pr:
date: 2026-12-02
domain: stdlib
supersedes: the naive-as-UTC mixing of D-0225 (for comparison/subtraction)
superseded-by:
---

# datetime naive/aware mixing, same-zone arithmetic, replace fold

**Status:** Accepted

## Decision

1. **Naive/aware mixing matches CPython** (#1748). Comparing or subtracting a
   naive and an aware `DateTime` now raises a catchable **`TypeError`**:
   `datetime.before` / `after` / `diff` of a mixed pair raise, and
   `datetime.equal` of a mixed pair returns **`False`** (CPython's `==` returns
   `False` for mixed, never raising; only ordering/subtraction raise). This
   supersedes the previous naive-as-UTC behaviour (D-0225) for these operations:
   `equal(aware, naive)` was wrongly `True`, `before`/`diff` silently used 0.

2. **Same-zone arithmetic stays instant-based, which IS CPython parity.**
   `diff` / `before` / `after` of two aware values compare by the true instant.
   CPython's aware subtraction is *also* instant-based (`a - a.utcoffset()` minus
   `b - b.utcoffset()`), so e.g. `diff(add(p, 1 day), p)` across a DST boundary
   is 23 h (82800 s) in both Zap and CPython — `add` is wall-clock (re-resolving
   the offset) while subtraction is by instant. This is recorded as the decided
   behaviour (no change): Zap already matches CPython here.

3. **`replace` preserves the fold / overlap side** (#1748). On a fall-back
   overlap, `replace(dt, …)` now keeps dt's side (its carried offset identifies
   the fold) instead of snapping to `fold=0`. `resolve(ny, 2024-11-03 01:30,
   fold=1)` (−05:00) then `replace(second=1)` stays −05:00, matching CPython
   (which preserves `fold`). A unique/gap wall clock, or an edit that leaves the
   overlap, resolves as before.

## Rationale

The parity epic (#1740) exists to reach CPython behaviour; silently treating a
naive value as UTC in a comparison is a classic footgun CPython rejects with
`TypeError`. `equal` is kept non-raising (returning `False`) because CPython's
`==` is, so a mixed `==`/`equal` in a dict/set lookup degrades to "not equal"
rather than crashing. Same-zone `diff` needed only a recorded decision — the
audit's expected `86400` was the wall-clock reading, but CPython's aware
subtraction is instant-based (`82800`), which Zap already produces. `replace`
fold preservation has clear CPython parity and no prior justification for the
`fold=0` reset.

## Consequences

- `datetime.before` / `after` / `diff` raise `TypeError` on a naive/aware pair;
  `datetime.equal` returns `False`. STABILITY-listed behaviour change; in the PR
  body. No existing golden mixes awareness, so none change.
- `replace` on a named-zone value uses `zap_tz_resolve_preserve` (keep the
  overlap side) instead of `zap_tz_resolve_local(fold=0)`.
- New runtime `zap_datetime_require_comparable` (TypeError) and
  `zap_tz_resolve_preserve`. Host-verified by `zapdatetime_c`.

Supersedes the mixing clause of D-0225; relates to [[1149-named-zone-retention]]
and [[1747-datetime-operators-equality]] (which builds instant-based `==` on the
same awareness rules).
