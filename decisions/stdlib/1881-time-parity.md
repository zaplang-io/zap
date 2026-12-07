# Time clocks and calendar parity (#1881)

`perf_counter` and `perf_counter_ns` read the same monotonic clock as
`monotonic` and `monotonic_ns`. `process_time` and `process_time_ns` measure
process CPU use. `thread_time` and `thread_time_ns` measure the current OS
thread's CPU use. A coroutine can resume on a different worker after a park, so
thread clock samples taken across a park can refer to different OS threads.
Use the monotonic clock for elapsed time in a coroutine.
