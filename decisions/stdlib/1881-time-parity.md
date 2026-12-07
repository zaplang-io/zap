---
title: Time clocks and calendar parity
status: Accepted
issue: 1881
pr:
date: 2026-12-07
domain: stdlib
supersedes:
superseded-by:
---

# Time clocks and calendar parity (#1881)

`perf_counter` and `perf_counter_ns` read the same monotonic clock as
`monotonic` and `monotonic_ns`. `process_time` and `process_time_ns` measure
process CPU use. `thread_time` and `thread_time_ns` measure the current OS
thread's CPU use. A coroutine can resume on a different worker after a park, so
thread clock samples taken across a park can refer to different OS threads.
Use the monotonic clock for elapsed time in a coroutine.

The read-only clock-ID API accepts positional arguments. `CLOCK_*` attributes
resolve to the target C library's values. Reading an unavailable attribute
raises `OSError` with the clock's name. `get_clock_info(name)` reports the
implementation, monotonicity, adjustability and nominal resolution of the
requested clock. Unknown names raise `ValueError`.

System clock mutation (`clock_settime` and `clock_settime_ns`) and
`pthread_getcpuclockid` are omitted. The latter takes a native thread identifier
whose lifetime Zap's coroutine and thread APIs cannot guarantee at the call
site.

`time` provides a named, value-typed `StructTime` and a positional
`time.struct_time((year, month, day, hour, minute, second, weekday, yearday, isdst))`
constructor. The weekday starts at Monday (0), and the yearday starts at 1.
Explicit floating timestamps are floored. UTC handles years 1 through 9999
independently of the target CRT, and the native C library determines the range
and DST behavior of local conversions. Unknown zone metadata uses an empty
abbreviation and zero offset.

`time.tzset()` reloads the target library's `TZ` configuration. `timezone` and
`altzone` report seconds west of UTC, `daylight` reports whether DST was observed
in the current year, and `tzname` returns a pair of abbreviations. The metadata
is a snapshot taken when first read or reloaded. The target C library defines
which `TZ` spellings it accepts.

`time.strftime(format[, t])` uses local time when `t` is omitted.
`time.strptime(text[, format])` uses `"%a %b %d %H:%M:%S %Y"` by default.
Both share the `datetime` directive implementation and use the C locale.
The parser rejects trailing input. `%Z` recognizes UTC, GMT, and the
local zone's abbreviations. `%f` is a parse directive for `time`.
`StructTime` stores time and UTC offset at whole-second precision.

For sleep, NaN and negative lengths raise `ValueError` and infinite
seconds and unrepresentable positive seconds raise `OverflowError`.
Zero retains the cancellation check and yield behavior of coroutine sleep.
Fractional duration units truncate toward zero at the nanosecond boundary.
Integer nanosecond APIs require integer arguments, and integer conversions
that exceed the representation raise `OverflowError`.
