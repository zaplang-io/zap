---
title: Keep sys.exit as process termination with typed arguments and flushing
status: Locked
issue: 1890
date: 2026-12-13
domain: stdlib
---

# Keep sys.exit as process termination with typed arguments and flushing

Zap follows the fail-stop decision in
[catchable input errors](../lang/1566-catchable-input-errors.md).
`sys.exit` terminates the process from any thread or coroutine after flushing
output. There is no `SystemExit` exception or Zap unwind. Omitted and literal
`None` statuses mean zero. The accepted numeric types are the signed machine
integers, `uint8` through `uint32`, and `bool`. Text is emitted to stderr
with a newline and uses status one. Flush errors during termination use status
120. Native operating systems determine which exit status bits are observable.

The runtime tracks pending writer bytes in native memory until they are flushed
or the process exits. Explicit `sys.exit` drains the pending writers even if
their Zap handles have been collected. A writer I/O failure preserves any
unsent buffer bytes. Normal return and uncaught exception cleanup are tracked
in #1800. `os._exit` retains its immediate, no-flush contract.
