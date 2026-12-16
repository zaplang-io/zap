---
title: The prelude's sync handle types have unspellable internal names
status: Accepted
issue: 2478
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# The prelude's sync handle types have unspellable internal names

**Status:** Accepted.

## Decision

The prelude structs behind `sync.Mutex`, `sync.RWMutex`, `sync.WaitGroup`,
`sync.Once`, `sync.RLock`, `sync.Event`, `sync.Semaphore`, `sync.Condition`
and the `RWMutex` read/write guards are named `$SyncMutex`, ...
(`zapc_syntax::seam::prelude_internal_type`). The prelude source keeps writing
`SyncMutex`. Its identifier tokens are renamed before the prelude is parsed, the
same way the compiler's synthesized `$gen:` / `$exc:` types are unspellable.

- A user type named `SyncMutex` (or any of the others) is an ordinary user type.
  It shadows nothing, drops no prelude item (#2473), and every `sync.X`
  annotation inside the prelude keeps resolving to the internal handle.
- Diagnostics and runtime messages name the source spelling: `sync.Mutex`
  (`sync_source_name`). The internal `$` name never appears in a message.

## Rationale

A user `struct SyncMutex` hijacked every `sync.Mutex` annotation inside the
prelude. The program got a correct "builtin type is shadowed" error plus
spurious errors located in prelude code. The other option was to report only
the one shadowing error. That still forbids an innocent user name for an
internal detail the user never wrote.

## Consequences

Generated symbols for the handle methods are `$SyncMutex__acquire`, ... The
`$` is already valid in generated names (`$gen:`).
