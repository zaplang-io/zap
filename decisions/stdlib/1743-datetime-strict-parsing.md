---
title: datetime strict strptime / fromisoformat parsing
status: Accepted
issue: 1743
pr:
date: 2026-12-02
domain: stdlib
supersedes: the lenient v1 parse contract (#99, #338)
superseded-by:
---

# datetime strict strptime / fromisoformat parsing

**Status:** Accepted

## Decision

`datetime.strptime`, `datetime.parse` and `datetime.rfc3339_parse` are now
**strict**, matching CPython's `datetime.strptime` / `datetime.fromisoformat`:

- They raise a catchable **`ValueError`** on a format/value mismatch, on
  unconverted trailing data, on an unknown `strptime` directive, and on an
  out-of-range field (via the #1746 validators).
- `strptime` directives match CPython: `%f` (microseconds → sub-second
  fraction), `%j` (day-of-year → calendar date), `%z` (→ an **aware** value
  carrying the offset), `%y` pivot (00–68 → 20xx, 69–99 → 19xx), `%U`/`%W`/`%w`
  (week-of-year + weekday → date, CPython's `_calc_julian_from_U_or_W`),
  `%G`/`%V`/`%u` (ISO week date). Omitted fields default to **1900-01-01**
  (CPython), not the former 1970-01-01.
- `datetime.parse` is the strict `fromisoformat` equivalent: it accepts extended
  (`2024-01-15`) and basic (`20240115`) calendar dates, ISO week dates
  (`2024-W03-1` / `2024W031`), a `T`/space/`t` separator, `HH[:MM[:SS]]` /
  `HHMMSS` times, a `.`/`,` fraction, and a `Z` / `±HH[:MM[:SS]]` / `±HHMM`
  offset; it is **naive** when no offset is present and **aware** when one is
  (previously it dropped offsets and misread basic forms as a 20240115-digit
  year). `datetime.rfc3339_parse` additionally **requires** an offset (`Z` or
  `±…`), and now reads a sub-minute `±HH:MM:SS` offset so an `isoformat`→parse
  round trip of a historical LMT holds.
- New `datetime.parse_date(s) -> Date` and `datetime.parse_time(s) -> Time`
  (CPython `date.fromisoformat` / `time.fromisoformat`).

## Rationale

The leniency was the explicit "v1 contract" (#99, #338): parsers never raised
and returned a best-effort value. The parity epic (#1740) reverses it — silent
wrong values (`"2024-13-45"` → `2025-02-14`, a dropped offset shifting the
instant by hours, `%j`/`%z`/`%f` ignored) are worse than a catchable error, and
CPython raises here. Valid inputs are unaffected: the existing SigV4 / ISO-8601
/ RFC-822 `strptime` and `parse` forms parse to the same values, so those
goldens keep passing; only malformed input and the previously-misread forms
change.

Keeping `parse`/`rfc3339_parse` as the strict entry points (rather than adding
new names) is deliberate: they are the names in use (including the
`@derive(Json)` `iso8601` decoder, which decodes `datetime.format(dt)` output —
a full offset-less extended date-time the strict scanner still accepts as
naive), so the round trip is unchanged while the footguns are removed.

## Consequences

- Malformed / out-of-range / trailing-data input to `strptime` / `parse` /
  `rfc3339_parse` now raises `ValueError`; an offset-less string to
  `rfc3339_parse` now raises instead of defaulting to `+00:00`. This is a
  behaviour change on STABILITY-listed surface; listed in the PR body and
  `docs/STABILITY.md`.
- `strptime`'s omitted-field default moved 1970→1900, and the `%y` pivot
  changed; neither affects the full-field forms the corpus uses.
- A shared strict scanner lives in `time_datetime.inc.c`
  (`zap_iso_parse` / `zap_strptime_scan`) with `*_validate` wrappers that raise;
  the lowering calls validate (throwing) first, then the value accessors.
  Exhaustively exercised host-side by `zapdatetime_c`.

Builds on [[1746-datetime-range-validation]] (the field validators / exception
ids). Relates to the #1148 sub-second fraction and #1055 sub-minute offsets.
