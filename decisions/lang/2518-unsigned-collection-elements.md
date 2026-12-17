---
title: Unsigned integers are not collection elements yet; sema says so
status: Accepted
issue: 2518
pr:
date: 2026-12-17
domain: lang
supersedes:
superseded-by:
---

# Unsigned integers are not collection elements yet; sema says so

**Status:** Accepted.

## Decision

A `uint8` / `uint16` / `uint32` / `uint64` / `usize` as a direct collection
element, `dict` key or value, or channel element is a located `ZAP4024` in
sema, worded like the existing `bigint` element error. An unsigned field of a
struct, tuple or `Optional` element is unaffected.

## Rationale

Lowering already refuses these elements (a #552 follow-up): the uniform
element word reads back as a signed `int64`, so a `uint64` above `INT64_MAX`
would print negative. Sema now reports it at the type instead of an unlocated
`ZAP6001`. Storing unsigned elements needs unsigned element kinds through the
runtime and is a separate feature.

## Consequences

`list[int64]`, a struct / tuple field, or `array[uint8]` for dense byte data
are the alternatives, listed in `docs/PYTHON_DIFFERENCES.md`.
