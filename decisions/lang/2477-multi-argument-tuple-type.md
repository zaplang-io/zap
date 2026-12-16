---
title: tuple[A, B, ...] with two or more type arguments is the fixed tuple
status: Accepted
issue: 2477
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `tuple[A, B, ...]` with two or more type arguments is the fixed tuple

**Status:** Accepted. Refines #1461 (the variadic `tuple[T]`).

## Decision

- `tuple[A, B]`, `tuple[A, B, C]`, ... is the fixed heterogeneous tuple
  `(A, B, ...)`. This is Python's meaning (`tuple[str, int]` is a 2-tuple).
- `tuple[T]` stays the variadic tuple (#1461). Python's spelling of the
  variadic tuple, `tuple[T, ...]`, is accepted as the same type.
- `...` anywhere else in a type argument list is a located parse error
  (ZAP2010).
- The parser desugars the multi-argument form to `Type::Tuple`, once. Sema,
  mono and IR lowering all see one form, so no stage can drop arguments again.
  `zap fmt` prints the canonical spellings, `(A, B)` and `tuple[T]`.

## Rationale

Before #2477, every argument after the first was silently dropped in sema, mono
and lowering. `tuple[str, int64]` was the variadic `tuple[str]`, so
`f(("a", 2))` was ZAP4021 and `u[1] + 1` was ZAP4012. The alternative, a
located error that sends users to `(A, B)`, rejects Python's spelling of a
common annotation. Only the one-argument form differs from Python
(`tuple[int]` is a 1-tuple there). That difference is #1461's and is kept.

## Consequences

The multi-argument and parenthesized spellings are one type. A program that
relied on the silent drop (none in the tree: the prelude's
`http.Client(source_address=...)` was corrected in #2467) now gets the fixed
tuple.
