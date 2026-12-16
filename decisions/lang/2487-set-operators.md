---
title: set supports Python's | & - ^ operators and their in-place forms
status: Accepted
issue: 2487
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# `set` supports `|` `&` `-` `^` and `|=` `&=` `-=` `^=`

**Status:** Accepted.

## Decision

For `set[T]` values `a` and `b`:

| Operator | Same as | Result |
|---|---|---|
| `a \| b` | `a.union(b)` | a new `set[T]` |
| `a & b` | `a.intersection(b)` | a new `set[T]` |
| `a - b` | `a.difference(b)` | a new `set[T]` |
| `a ^ b` | `a.symmetric_difference(b)` | a new `set[T]` |
| `a \|= b`, `&=`, `-=`, `^=` | the `update` / `_update` forms | `a`, mutated in place |

Both operands must be sets of the same element type, as in Python (`{1} | [2]`
is a `TypeError` there). An untyped literal member adapts (`a | {9}`). Any
other operand is a located `ZAP4014` that names the set operator and the
method that accepts any iterable, never the integer "bitwise operator needs
integers" message. Python's precedence applies (`-` above `&` above `^` above
`|`, all above comparisons).

The in-place forms mutate the left set itself: an alias taken before
`a |= b` sees the change, as with CPython's `set.__ior__`. The target may be a
name, a subscript (`d[k] |= s`) or a field (`self.s -= t`). Self-aliased forms
are defined: `s |= s` and `s &= s` keep `s`, `s -= s` and `s ^= s` empty it.

## Rationale

The named methods existed (#2480) but the operator forms, the usual Python
spelling, did not.

Lowering reuses the #2480 composition (`set_copy`, `set_filter`,
`set_for_each` over a `zap_set_items` snapshot, `add` / `contains` / `discard`
keyed by the element kind), so struct, tuple and exception members use their
own `__hash__` / `__eq__`, and every intermediate set stays rooted across user
callbacks. The in-place forms are handled in `aug_combine`, the shared
chokepoint for name, subscript and field targets.

## Consequences

- `frozenset` does not exist, so there is no mixed `set | frozenset` rule.
- The dict merge operators `|` / `|=` (PEP 584) are tracked in #2494.
