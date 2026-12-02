---
title: datetime strftime directive parity, %Z abbreviation, and __str__
status: Accepted
issue: 1749
pr:
date: 2026-12-02
domain: stdlib
supersedes: the numeric `%Z` of D-0225 / #1345
superseded-by:
---

# datetime strftime directive parity, %Z abbreviation, and __str__

**Status:** Accepted

## Decision

`datetime.strftime` / 2-arg `datetime.format`, `isoformat`, and the string
conversion of the civil types now match CPython (#1749):

- **strftime directives.** The directives previously emitted literally now
  expand: `%f` (microseconds), `%w`/`%u` (weekday Sun-0 / Mon-1), `%U`/`%W`
  (week of year, Sunday / Monday first), `%V`/`%G` (ISO week / ISO year), `%c`
  (`Tue Mar  5 14:07:09 2024`), `%x` (`03/05/24`), `%X` (`14:07:09`), `%:z`
  (`+05:30`), and the glibc passthroughs `%F %T %D %R %e %h %s`. `%c`/`%x`/`%X`
  use the fixed C-locale forms (deterministic, locale-free — the module keeps
  its own English name tables).
- **`%Z`.** A value carrying a retained named zone now renders the IANA
  **abbreviation** at its instant (`EDT`/`CET`), reusing the #1345
  `zone_abbreviation` lookup; a fixed-offset aware value renders `UTC` (zero) or
  `UTC±HH:MM`; a naive value is empty. This revisits D-0225 / #1345, which chose
  the numeric `UTC±HH:MM` form while the abbreviation was unavailable; it now is.
- **`__str__`.** `str(dt)` / `print(dt)` / f-strings render like CPython:
  `DateTime` → the ISO form with a **space** separator and the offset suffix
  when aware; `Date` → `YYYY-MM-DD`; `Time` → `HH:MM:SS[.ffffff]`. `repr` stays
  the default structural form.
- **`strftime` on `Date` / `Time`.** Previously `ZAP4024`; now accepted (a
  `Date`'s time is 00:00:00, a `Time`'s date is 1900-01-01, CPython parity).
- **`isoformat(sep=, timespec=)`.** `isoformat` takes optional keyword
  selectors: `sep=` (the date/time separator, DateTime only) and `timespec=`
  (`auto`/`hours`/`minutes`/`seconds`/`milliseconds`/`microseconds`, plus a
  `nanoseconds` Zap extension; DateTime and Time). An unknown `timespec` raises
  `ValueError`.

## Rationale

The parity epic (#1740) exists to close exactly these gaps: silently emitting a
documented directive as a literal, printing a struct dump for `print(dt)`, and
the numeric `%Z`. The `%Z`-abbreviation reversal is now possible because #1345
already bundles the per-instant abbreviation; the numeric form was a stopgap.
Keeping `%c`/`%x`/`%X` in the fixed C locale preserves the determinism the whole
module is built on (bundled tables, no host-locale dependence).

## Consequences

- `%Z` on a **named-zone** value changes from `UTC±HH:MM` to the abbreviation;
  on a fixed-offset value it changes from `UTC+00:00` to `UTC` for a zero offset.
  Existing goldens use `%Z` only on fixed-offset / naive values (unchanged for
  the zero case → `UTC+…` still holds for non-zero fixed offsets). Listed in the
  PR body and `docs/STABILITY.md`.
- `print`/`str`/f-strings of a `DateTime`/`Date`/`Time` change from the struct
  repr to the ISO string. No golden depended on the struct repr.
- `strftime` gains a `nanosecond` + `zone_id` runtime parameter; `isoformat` /
  `zap_time_isoformat` gain `sep` / `timespec`. `isoformat` is now bespoke-bound
  in sema (removed from the seam signatures). Exercised host-side by
  `zapdatetime_c`.

Relates to [[1345-zone-abbreviation]] and [[1743-datetime-strict-parsing]];
revisits the numeric `%Z` of D-0225 / #1345.
