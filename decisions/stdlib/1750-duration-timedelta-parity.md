---
title: Duration timedelta parity — constructor, accessors, operators, overflow
status: Accepted
issue: 1750
pr:
date: 2026-12-02
domain: stdlib
supersedes:
superseded-by:
---

# Duration timedelta parity — constructor, accessors, operators, overflow

**Status:** Accepted

## Decision

The prelude `Duration` (the Zap `timedelta` equivalent, D-0227) gains the
CPython `timedelta` surface that does not require core operator/builtin work
(#1750):

- **Combined constructor** `time.duration(weeks=, days=, hours=, minutes=,
  seconds=, milliseconds=, microseconds=, nanoseconds=) -> Duration` — all
  optional integer keywords (default 0), raising `OverflowError` past the
  ±292-year int64-nanosecond range.
- **Normalized accessors** (methods, since the module-level `time.seconds` /
  `micros` are the unit constructors): `d.days()` (signed), `d.seconds()`
  (0..86399), `d.microseconds()` (0..999999), `d.total_seconds()` (float) —
  CPython's `timedelta.days`/`seconds`/`microseconds`/`total_seconds()`.
- **Operators**: `-d` (`__neg__`), `2 * d` (reflected `__rmul__`, so `k * d`
  works, not just `d * k`), `d % d2` (floor-modulo `Duration`), plus the
  existing `d + d2` / `d - d2` / `d * k`.
- **`str(d)`** renders the CPython `str(timedelta)` form `1 day, 1:01:01`
  (`repr` stays the derived `Duration(nanos=...)`).
- **Overflow → `OverflowError`**: `datetime.diff` of two far-apart instants
  (e.g. 1900↔2400) exceeds the `Duration` range and now raises instead of
  wrapping silently; so does `time.duration(...)`.

## Blocked on a core gap (zaplang-io/zap#2270)

Full operator parity needs operator-dunder **overloading by operand type**
(e.g. `d / 2 -> Duration` vs `d / d2 -> float`, `d // …`, `d * 1.5`) and
`abs()`/`divmod()`/`sum()` dispatching to struct dunders — neither of which the
language supports today (`StructInfo.methods` is keyed by name; the builtins
accept only numeric scalars). Per the report-a-core-defect rule these are
reported as **#2270** (a core lang issue, outside the datetime/time surface) and
NOT worked around. The dependent operators — `d / x`, `d // x`, `d * float`,
`divmod(d, d2)`, `abs(d)`, `sum(durations)` — stay unavailable pending #2270;
everything above that does not depend on it is shipped here.

## Rationale

The accessors are methods (not `time.days(d)`), because the module already
owns `time.seconds`/`micros` as the duration *constructors* — a `time.seconds`
accessor would collide. `str` gets the human `timedelta` form while `repr`
stays structural, matching CPython. Overflow is a real correctness bug
(silent wrap), not a parity nicety, so it raises.

## Consequences

- `str(d)` / `print(d)` change from the derived `Duration(nanos=…)` repr to the
  `timedelta` form. `repr(d)` is unchanged.
- `datetime.diff` over a >±292-year span now raises `OverflowError` (was a
  silently wrapped negative). STABILITY-listed; in the PR body.
- New runtime: `zap_duration_from_components` / `_days` / `_seconds` / `_micros`
  / `_pystr` / `_checked_span` (overflow via `__builtin_*_overflow`). Exercised
  host-side by `zapdatetime_c`.

Relates to D-0227 (the `Duration` type) and [[1746-datetime-range-validation]]
(the `OverflowError` id). The blocked operators depend on zaplang-io/zap#2270.
