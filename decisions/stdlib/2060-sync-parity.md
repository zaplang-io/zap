---
title: Opaque synchronization primitives and Python-shaped queues
status: Accepted
issue: 2060
pr: 2411
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# Synchronization handles and Python parity (#2060)

## Opaque nominal types (#2061)

`sync.mutex()`, `sync.rlock()`, `sync.waitgroup()`, `sync.once()`, `sync.event()`,
`sync.semaphore(n)` and `sync.condition()` return distinct reference types.
Use the corresponding `sync.Mutex`, `sync.RLock`, `sync.WaitGroup`, `sync.Once`,
`sync.Event`, `sync.Semaphore` and `sync.Condition` names in declarations.
Programs that used `bytes` annotations for these values must change the
annotations. The runtime representation stays a traced pointer. Handles support
identity tests and have no byte or content operations.

The existing flat functions are positional-only. Counts must fit the signed
`int64` ABI. Timeouts take real seconds and convert integer and float arguments
to `float64` before calling the runtime.
