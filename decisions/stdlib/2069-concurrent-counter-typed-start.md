---
title: concurrent.Counter start is a checked int64; prelude name collisions are reported
status: Accepted
issue: 2069
pr:
date: 2026-12-15
domain: stdlib
supersedes:
superseded-by:
---

# `concurrent.Counter` start is a checked `int64`

**Status:** Accepted

## Decision

`concurrent.Counter(start)` checks `start` exactly like an ordinary `int64`
parameter (same coercion rule, ZAP4021 positional / ZAP4022 keyword, located at
the argument). `str`, `float`, `bigint`, `uint64`, list, `None` and `bool`
values are rejected (an ordinary `int64` parameter rejects `bool` too); narrower
signed integers widen.

When a user type named `Counter` or `Queue` replaces the prelude type,
`concurrent.Counter(...)` / `concurrent.Queue(...)` is a located ZAP3003 that
names the collision ("rename the user type"), instead of building the user type
through a missing constructor or reporting the internal `new_queue`.

## Rationale

The module facet inferred the argument and never checked it, so any value
reached the `int64` ABI. Keeping both spellings working under a collision would
require renaming the public prelude types users annotate with (`Counter c`,
`Queue[int64] q`); a located diagnostic is the smaller, honest fix.

## Consequences

Programs that passed a non-`int64` start no longer compile.
