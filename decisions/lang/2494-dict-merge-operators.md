---
title: dict supports the PEP 584 merge operators | and |=
status: Accepted
issue: 2494
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `dict` supports the PEP 584 merge operators `|` and `|=`

**Status:** Accepted.

## Decision

| Operator | Meaning | Operands |
|---|---|---|
| `a \| b` | a new dict: `a`'s entries, then `b`'s (right side wins on a shared key) | two dicts whose key/value types store as `a`'s |
| `a \|= b` | update `a` in place (aliases see it), like `a.update(b)` | a dict, or any iterable of `(key, value)` pairs |

The result of `a | b` has `a`'s type. Any other operand is a located
`ZAP4014`. A display operand adopts the other dict's types, so `a | {}` and
`a |= {"k": 1}` work. `&`, `^` and `-` on dicts stay errors, as in Python.

## Rationale

PEP 584 (Python 3.9). The operands must store the same way because the merge
copies stored words (#2493): a `dict[str, int64]` merged into a
`dict[str, float64]` would otherwise reinterpret the values. The `|=` operand
is broader, as in Python, because each pair is converted as it is stored.

## Consequences

- `dict` has no `update()` method yet; `|=` is the in-place merge until it
  does (#2505).
- `collections.Counter` keeps its own `|` (element-wise max), unchanged.
