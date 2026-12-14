---
title: Guard native and coroutine stacks
status: Locked
issue: 1896
date: 2026-12-13
domain: runtime
---

# Guard native and coroutine stacks

A coroutine's fixed stack is an OS reservation with a protected page below
the usable range. POSIX uses mmap and mprotect. Windows reserves the mapping
and commits the usable pages. The scheduler reuses finished stack mappings.
Boehm scans the usable ranges of live coroutine stacks. Immix traces the
shadow chain.

Each generated function calls the stack headroom check on entry. Its fast path
compares the current stack address to a cached thread-local limit. The scheduler
updates the limit when a coroutine switches in and restores the native limit
when it switches out. LLVM probes prologues that cross a page. POSIX uses inline
probes and an alternate fault stack on the main, worker, monitor, poller, and
signal threads. Windows uses ABI stack probes and reserves headroom for its
fault handler. Native threads use the OS stack reservation. Guard faults and
software checks report a fatal stack overflow with status 70.

`ZAP_STACK_SIZE` sets usable coroutine stack space in KiB, from 32 to 8192,
rounded up to a page. It defaults to 128 KiB. The guard page is additional.
Available recursion depth depends on frame size and the runtime margin.
Zap omits a recursion-limit API and a catchable recursion exception.
