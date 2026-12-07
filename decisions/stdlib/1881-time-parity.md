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
