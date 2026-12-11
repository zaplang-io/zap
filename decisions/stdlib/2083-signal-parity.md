---
title: Signal delivery and platform support
status: Accepted
issue: 2083
domain: stdlib
supersedes: D-0058 (signal surface)
---

# Signal delivery and platform support

## SIGINT and Ctrl-C (#2088)

An application with no handler or subscription for `SIGINT` keeps the
inherited OS disposition. A terminal Ctrl-C normally terminates the process.
The OS can terminate a blocked or CPU-bound application without waiting for
a scheduler checkpoint. Zap does not synthesize a `KeyboardInterrupt`
exception or unwind and flush buffers on that path.

A command-line application that needs cleanup can opt in to cooperative
cancellation with `scope(cancel_on=[Signal.SIGINT])`. It can also use
`signal.notify` or a handler to implement its own shutdown policy. Zap
dispatches those signal deliveries asynchronously.
