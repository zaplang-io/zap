---
title: datetime timezone / tzinfo surface
status: Accepted
issue: 1752
pr:
date: 2026-12-02
domain: stdlib
supersedes:
superseded-by:
---

# datetime timezone / tzinfo surface

**Status:** Accepted

## Decision

The `datetime` timezone surface gains the CPython `timezone` / aware-accessor
parity that fits the existing value-struct model (#1752):

- **`datetime.utc() -> TimeZone`** — the UTC constant (a fixed zone, offset 0,
  name `"UTC"`), CPython `timezone.utc` / `datetime.UTC`.
- **`datetime.fixed_offset(minutes, name="")`** — a named fixed-offset zone
  (the offset positional or `minutes=`, an optional `name=`), CPython
  `timezone(timedelta, name)`.
- **`datetime.tzname(dt) -> Optional[str]`** — a named zone's abbreviation
  (`EDT`/`CET`), `UTC` / `UTC±HH:MM` for a fixed offset, `None` for naive
  (CPython `dt.tzname()`).
- **`datetime.to_local(dt) -> DateTime`** — convert to the host local named
  zone (CPython `dt.astimezone()` with no argument), DST-resolved.
- **`datetime.now_in(tz)` / `from_timestamp_in(ts, tz)` -> DateTime** — an aware
  value in `tz` (CPython `datetime.now(tz)` / `fromtimestamp(ts, tz)`), the
  tz-taking constructors deferred from #1751.

## Intentionally scoped / deferred

- **User-defined `tzinfo` subclasses are out of scope.** Zones are the bundled
  IANA data plus fixed offsets; there is no user zone type (consistent with
  D-0225).
- **`utcoffset()` / `dst()` returning `Optional[timedelta]`** and **`tzinfo`
  read-back returning `Optional[TimeZone]`** are not added here: an
  `Optional[<value struct>]` result needs the tagged-Optional construction path
  that the lowering does not yet have for struct payloads (only the niche
  `Optional[str]` of `tzname` / `zone_abbreviation` is wired). `dst()` also has
  no standard-offset source in the bundled table (D-0225 keeps no DST flag).
  These are recorded as a follow-up rather than approximated.
- **`replace(tzinfo=, fold=)` and a `fold` accessor** are handled with the
  fold/ambiguity semantics in [[1748-datetime-naive-aware]] (which already
  revisits `replace` + fold), not here.
- **Second-resolution fixed offsets** (a `timedelta`/seconds argument to
  `fixed_offset`) are not added; the minute-resolution `fixed_offset` plus the
  bundled zones' own sub-minute LMT offsets cover the rendered cases.

## Consequences

- New module functions as above; `fixed_offset` binds bespoke in sema (dropped
  from the seam signatures, offset still bindable as `minutes=`). `tzname`
  reuses the niche `Optional[str]` machinery (shared `wrap_opt_str` with
  `zone_abbreviation`). New runtime `zap_datetime_tzname`. Host-verified by
  `zapdatetime_c`; sema surface pinned by `datetime_tz`.

Relates to [[1345-zone-abbreviation]], [[1751-datetime-constructors-calendar]]
and [[1748-datetime-naive-aware]].
