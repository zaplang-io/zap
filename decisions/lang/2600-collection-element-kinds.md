---
title: Container element kinds and collection-method arguments are checked in sema
status: Accepted
issue: 2600
pr:
date: 2026-12-24
domain: lang
supersedes:
superseded-by:
---

# Container element kinds and collection-method arguments are checked in sema

**Status:** Accepted.

## Context

Sema let through several container types and method arguments that lowering
then rejected with an unlocated `ZAP6001`, or (for `deque`) accepted and
stored with the wrong representation:

- `heap[fn(..)]` and `oset[fn(..)]` (#2600), `oset[Interface]` (#2613), and a
  function value inside a tuple / `Optional` / struct key (#2612);
- `set[fn(..)]` and `dict[fn(..), V]` compiled and lowered the function key
  through the `str` key path, hashing the closure record as a string: a
  run-time SIGSEGV (#2635), found when this PR's golden first ran one;
- a collection constructor whose type argument is not a bare name was typed
  with an `Unknown` element (#2611), so `list[list[int64]]()`,
  `set[(int64, str)]()` or `dict[str, fn(int64) -> int64]()` had no element
  checks at all; `tuple[A, B]` in that position resolved to the variadic
  `tuple[A]` (#2618);
- `dict.get(k, default)` checked the default with plain `assignable` (#2601),
  which wildcards every `fn` and rejects a bare payload for an `Optional[V]`
  value; `get` / `setdefault` / `pop` let a `None` default through for a
  non-nullable value (#2614); `list.count` / `index` / `remove` rejected a
  payload probe of a `list[Optional[T]]` and could not lower `None` (#2615);
- a `lambda` infers `Unknown`, so a wrong parameter count against its
  expected `fn` type reached lowering at every typed position (#2616).

## Decision

1. **A constructor's type argument resolves as an annotation does.** Sema's
   `chan_elem_from_expr` resolves every compound type argument fully;
   `expr_type_arg` reads a `fn(..)` type argument (`Expr::TypeArg`) and a
   parenthesized tuple nested in a subscript, and both sema and lowering
   desugar `tuple[A, B, ...]` (two or more arguments) to the fixed tuple, as
   the type parser does (#2477).
2. **Element kinds by position.**

   | Position | Function value | Interface |
   |---|---|---|
   | `list` / `deque` / `channel` element, `dict` value | yes | yes |
   | `set` element, `dict` key (bare) | **no** (`ZAP4024`) | `Hashable`-refining (#2300) |
   | part of a tuple / `Optional` / value-struct key | **no** (`ZAP4024`) | as its own rule |
   | `heap` element | **no** (not orderable, `ZAP4024`) | no |
   | `oset` element | **no** (`ZAP4024`) | **no** (`ZAP4024`) |

   A function value has no identity or hash yet: every reference to a
   function builds a fresh closure record, so even identity hashing would not
   find `inc` in a set it was added to. Python hashes functions by identity;
   that is a later feature (it needs a stable function identity first).

   Every written type is checked: an annotation, a parameter, a field, and a
   constructor's type argument. An annotated local with a constructor reports
   the annotation and the constructor (each is a written type).
3. **Defaults and probes use the element-store rule** (`elem_store_ok`, ADR
   `2558-collection-element-store.md`): `dict.get` / `setdefault` / `pop`
   defaults and `list` / `deque` `count` / `index` / `remove` probes. A
   bare `None` meets the value / element type through the typed-position
   funnel (`ZAP4101`, #2606). `get` is a read, but its default is returned as
   a `V`, so it is built exactly like `setdefault`'s: lowering wraps a bare
   payload in `Some`, builds `None` as the empty case and widens an int into
   a float value. Int-to-float widening matches the store rule.
4. **A lambda is checked where its expected type is known.** The same funnel
   that checks a bare `None` compares a lambda's parameter count with its
   expected `fn` type (through `Optional`), reporting `ZAP4001` at the lambda.
   Its parameter and return types stay lowering's, as before.
5. **Lowering backstop.** `key_fn_args`, which every keyed operation calls,
   refuses a function key kind (as it refuses a nested collection) instead of
   falling to the `str` key path.

## Consequences

- Each rejection above is a located sema error; lowering's own messages
  remain as backstops and now carry the default's location for `dict.get`.
- `oset[fn]` was never buildable and `set[fn]` / `dict[fn, V]` crashed at run
  time; the #2558 tests that used them as valid containers were updated.
- `set[fn].add(lambda ..)` (#2617) is now a located `ZAP4024` at the set's
  type rather than a lowering failure at the lambda; it compiles once function
  values become hashable.
- Comparing function values (`f == g`, `f in l`, `l.count(f)`) still passes
  sema and fails in lowering; whether functions compare by identity is a
  separate decision (#2619).
