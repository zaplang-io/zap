---
title: datetime range validation + Python-equivalent exceptions
status: Accepted
issue: 1746
pr:
date: 2026-12-02
domain: stdlib
supersedes: D-0226 (the "no range validation" clause)
superseded-by:
---

# datetime range validation + Python-equivalent exceptions

**Status:** Accepted

## Decision

The `datetime` constructors and mutators that take **user-supplied** civil
fields now **range-validate** them and raise a catchable exception on an
out-of-range value, matching CPython's `datetime`:

- `datetime.date(y, mo, d)`, `datetime.time(h, mi, s)`, the naive
  `datetime.datetime(...)` constructor (#1751), `datetime.replace(dt, …)` and
  `datetime.resolve(tz, …)` raise **`ValueError`** when a field is out of range:
  year ∉ 1..9999 (MINYEAR..MAXYEAR), month ∉ 1..12, day out of range for the
  month (leap-aware), hour ∉ 0..23, minute/second ∉ 0..59, microsecond ∉
  0..999999 / nanosecond ∉ 0..999_999_999, `fold` ∉ {0, 1}.
- `datetime.fixed_offset(minutes)` raises **`ValueError`** unless the offset is
  strictly within ±24h (|minutes| < 1440), as CPython's `timezone` requires.
- `datetime` arithmetic (`add`, and `diff`/constructors in #1750) that leaves a
  representable calendar (year 1..9999) raises **`OverflowError`** — a new
  built-in exception id (25) under `ArithmeticError`, so both `except
  OverflowError` and `except ArithmeticError` catch it, as in CPython.
- An unknown IANA zone name to `datetime.zone(name)` (and the internal
  `astimezone`/`resolve`/`local_zone` lookups) now raises **`KeyError`** instead
  of a bare `Exception`, so `except KeyError` catches it — CPython's
  `zoneinfo.ZoneInfoNotFoundError` is a subclass of `KeyError`. (We map to
  `KeyError` directly rather than minting a distinct `ZoneInfoNotFoundError`
  type; `except KeyError` is the parity-relevant catch.)

The **internal** constructors (`from_timestamp`, `now`, the ISO/strptime
parsers) feed already-valid civil fields and are not re-validated. The memory
safety of the formatters on any `int64` field is a separate, unconditional
guarantee (#1741) that does not depend on this validation.

## Rationale

D-0226 recorded "no range validation, matching the lenient `parse` family." The
datetime-parity epic (#1740) exists precisely to reach CPython parity, and
lenient storage was a silent-wrong-value footgun: `date(2024, 2, 30)` answered a
weekday for March 1; `replace(dt, month=13)` printed month 13; an out-of-range
`microsecond` was silently dropped by `isoformat`. CPython raises `ValueError` /
`OverflowError` / a `KeyError` subclass at these points, and matching it is both
less surprising and catchable. The maintainer directed resolving the
design-decision sub-issues toward parity.

The parsers (`parse` / `strptime`) get their own strictness in #1744 / #1743;
this ADR governs the construction/mutation surface.

## Consequences

- Programs that relied on lenient out-of-range construction now see a catchable
  `ValueError` / `OverflowError` / `KeyError`. This is a behaviour change on
  STABILITY-listed surface; it is listed in the PR body for maintainer review
  and recorded in `docs/STABILITY.md`.
- One golden (`tests/golden/datetime.zap`, the `nanosecond=1000000000` case)
  moved from documenting lenient storage to expecting a caught `ValueError`.
- Adds `ZAP_EXC_OVERFLOW_ERROR = 25` to the built-in exception hierarchy
  (`crates/codegen/src/zaprt.c`, the sema known-builtins, and the ir id map),
  ⊂ `ArithmeticError`.
- Validators live in `crates/codegen/src/runtime/time_datetime.inc.c`
  (`zap_datetime_check_*`) and are wired at the construction sites in
  `crates/ir/src/lower/modules/datetime.rs` via `throwing_call`, so a
  `try/except` catches them. Exhaustively exercised host-side by the
  `zapdatetime_c` runtime unit test (leap days, month ends, hour 23/24, offset
  ±1439/±1440, years 1/9999).

Relates to [[1149-named-zone-retention]], and supersedes the "no range
validation" clause of D-0226 (its `replace` / `Date` / `Time` surface stands).
