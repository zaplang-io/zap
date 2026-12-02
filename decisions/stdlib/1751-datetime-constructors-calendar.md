---
title: datetime constructors, calendar methods, and min/max constants
status: Accepted
issue: 1751
pr:
date: 2026-12-02
domain: stdlib
supersedes:
superseded-by:
---

# datetime constructors, calendar methods, and min/max constants

**Status:** Accepted

## Decision

The `datetime` module gains the CPython construction / calendar / constant
surface (#1751):

- **Constructors.** `datetime.datetime(year, month, day, hour=0, minute=0,
  second=0, microsecond=0, nanosecond=0) -> DateTime` (a NAIVE value) and a
  flexible `datetime.time(hour=0, minute=0, second=0, microsecond=0,
  nanosecond=0) -> Time` — civil fields positional or keyword (reordered), the
  first three of `datetime` required, plus the keyword sub-second. Both
  range-validate (#1746). `date(y, mo, d)` is unchanged.
- **Name-parity aliases.** `today()` / `utcnow()` (UTC-naive, like `now()`, per
  D-0056), `utcfromtimestamp(ts)`, and `date_from_timestamp(ts) -> Date`.
- **Calendar.** `to_ordinal(x) -> int` and `from_ordinal(n) -> Date` (proleptic
  Gregorian ordinal, 0001-01-01 == 1); `isocalendar(x) -> (iso_year, iso_week,
  iso_weekday)` and `from_isocalendar(iso_year, week, weekday) -> Date`. The
  `weekday` / `isoweekday` / `day_of_year` helpers now accept a `Date` too (the
  separate `date_weekday` / … stay), and `replace(...)` now works on `Date`
  (year/month/day) and `Time` (hour/minute/second + sub-second), returning the
  same type.
- **Constants** (zero-arg functions, the module-function convention):
  `minyear()` (1), `maxyear()` (9999), `min()` / `max()` (naive `DateTime`
  bounds), `date_min()` / `date_max()`, `time_min()` / `time_max()`,
  `resolution()` (a 1-nanosecond `Duration`).

## Rationale

These are the everyday CPython entry points the audit found missing
(constructing a value without a zone or a parse, the calendar/ordinal queries,
the range constants). Civil fields bind by name OR position to match CPython
and preserve the existing keyword-reordered `time(second=, hour=, minute=)`
form. Constants are functions because Zap modules expose functions, not
attributes; the accessors `weekday`/`isoweekday`/`day_of_year` are unified to
accept `Date` so one name serves both.

## Intentionally scoped

- `datetime.now(tz)` / `fromtimestamp(ts, tz)` (an aware value in a given zone)
  land with the timezone surface in [[1752-datetime-timezone-surface]], not here.
- `timetuple()` / `utctimetuple()` (CPython's 9-field `struct_time`) are
  **omitted**: `isocalendar` / `weekday` / `day_of_year` / `to_ordinal` cover
  the component queries without a bespoke 9-tuple type.

## Consequences

- New module functions as above; `time()` and `datetime()` bind bespoke in sema
  (dropped from / never added to the seam signatures). New runtime:
  `zap_datetime_to_ordinal` / `_iso_year` / `_iso_week` / `_iso_weekday` /
  `_from_isocalendar` (and `zap_days_from_civil`). Host-verified by
  `zapdatetime_c`; sema surface pinned by `datetime_tz`.

Relates to [[1746-datetime-range-validation]] (validation) and
[[1752-datetime-timezone-surface]] (the tz-taking constructors).
