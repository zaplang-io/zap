---
title: Share the standard stream state
status: Locked
issue: 1888
date: 2026-12-13
domain: stdlib
supersedes: D-0217 (per-call allocation)
---

# Share the standard stream state

There is one buffered cursor for standard input. `input()`, `sys.stdin()`,
`io.reader(0)`, and `io.read(0, n)` consume that cursor. Each call serializes
access to the buffer. `os.read` and duplicated descriptors remain raw.
`input` strips a trailing newline and preceding carriage return and raises
`EOFError` when it reads no data. The reader verbs preserve trailing newlines.
Terminal EOF ends the current read and leaves the stream available to read again.

Standard streams use stable runtime storage. `sys.write` accepts text or bytes
and flushes before returning. `sys.flush(stream=...)` flushes the same output
as `print(..., flush=True)`. Both standard output accessors return canonical
handles, which the output verbs validate by identity. A failed flush raises
`OSError`. On Darwin, guarded writes enable the descriptor's kernel-level
SIGPIPE suppression. This setting is shared by duplicates of the same open
file. On other POSIX targets the write temporarily blocks SIGPIPE on the
calling thread and restores the original signal mask.

See #1891 and #1892.

The standard streams, platform and argument vector may be read as module
attributes. The original call spelling remains valid. Each argv access
returns a snapshot so its mutations are local to the caller. Stream handles
stay tied to their process descriptors, so rebinding and the `__std*__`
attributes are omitted. See #1894.
