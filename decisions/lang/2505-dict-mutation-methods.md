---
title: dict has update, pop, popitem, setdefault and clear
status: Accepted
issue: 2505
pr:
date: 2026-12-17
domain: lang
supersedes:
superseded-by:
---

# `dict` has `update`, `pop`, `popitem`, `setdefault` and `clear`

**Status:** Accepted.

## Decision

| Method | Result | Meaning |
|---|---|---|
| `d.update([other], **kw)` | `None` | merge a dict or an iterable of `(key, value)` pairs, then set each keyword as a `str` key |
| `d.pop(key)` | `V` | remove and return; `KeyError` (the `d[k]` message) when absent |
| `d.pop(key, default)` | `V` | remove and return, or `default` when absent |
| `d.popitem()` | `(K, V)` | remove and return some entry; `KeyError: 'popitem(): dictionary is empty'` when empty |
| `d.setdefault(key, default)` | `V` | `d[key]`, inserting `default` first when absent |
| `d.setdefault(key)` | `V` | the same with `default = None`; needs an `Optional` value type |
| `d.clear()` | `None` | remove every entry; aliases see the empty dict |

- `update(other)` accepts exactly what `d |= other` accepts (#2494): the
  types must store as `d`'s, so a `dict[str, int64]` is not merged into a
  `dict[str, float64]` (ZAP4024).
- Keyword arguments are positional-only, as in CPython: `pop(k, default=0)`
  is ZAP4023. `update(key=value)` is the one keyword form; it needs a
  `str`-keyed dict (ZAP4023 otherwise).
- Keys probe as in `d[k]` / `d.get(k)`, including a bare `K` or `None` for a
  `dict[Optional[K], V]` (#2496).
- Arity errors are ZAP4025 and type errors ZAP4024, at the call.

## Rationale

These are the dict methods Python programs use most; `|=` (#2494) was the
only in-place merge. `popitem()` cannot be LIFO because the dict has no
insertion order (#1066): it pops from the end of the hash table, remembering
where it stopped, so draining a dict with `popitem()` is linear. The
one-argument `setdefault` inserts `None`, which a non-`Optional` value type
cannot hold, so it is a compile-time error rather than a run-time one.

## Consequences

- New runtime entry points `zap_dict_clear`, `zap_dict_popitem_slot`,
  `zap_dict_slot_{key,val}_{i64,ptr,f64}` and `zap_dict_remove_slot`; the
  `ZapDict` header gains a `pop_hint` word.
- `dict.fromkeys` and `dict.__reversed__` are not provided.
