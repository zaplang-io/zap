---
title: `match`/type-switch over an `Any` scrutinee
status: Accepted
issue: 2158
pr:
date: 2026-12-08
domain: lang
supersedes:
superseded-by:
---

# `match`/type-switch over an `Any` scrutinee

**Status:** Accepted. Resolves #2158 (a deferred follow-up listed "out of v1" on
the `Any` epic, ADR `decisions/lang/1724-any-type.md`: *"`match x { T v => … }`
type-switch over `Any`"*). It adds **no new runtime and no new ZIR instruction**:
it is pure front-end sugar that lowers onto the merged unbox surface (#1727 —
`isinstance` descriptor-compare + `x as T` checked unbox).

## Context

The `Any` epic shipped the box (#1725), the descriptor substrate (#1726), the
unbox surface (#1727), `Any` containers (#1728) and the first-class `Type`
handle (#1730). The idiomatic way to branch on what an `Any` holds is today a
chain of `if isinstance(x, T): auto v = x as T; …`. That is verbose and repeats
the type name twice per arm. This ADR records the ergonomic multi-arm form.

## Decision

### Surface syntax

A type-switch reuses the existing `match:`/`case:` block grammar (D-0040), with a
new **type pattern**:

```zap
match x:                 # x : Any
    case Circle c:  ...  # binds c : Circle when x holds a Circle
    case Square s:  ...  # binds s : Square
    case str _:     ...  # matches a str, binds nothing
    case _:         ...  # the residual (optional)
```

A `case T b:` arm is **`<type> <binding>`** — a type written exactly as the `as`
cast accepts it (`Circle`, `int64`, `str`, `list[int64]`, `mod.Widget`),
immediately followed by a binding identifier. The binding is `_` to match a type
without binding its value (`case str _:`). The parser decides a type pattern
*speculatively*: it parses a type and keeps it as a type pattern only when a bare
binding identifier follows, otherwise rolling back to the ordinary pattern
grammar. So a bare capture (`case Circle:`), a struct/variant pattern
(`case Circle(r):`) and an enum variant (`case Day.Mon:`) are untouched — none is
a type followed by a bare identifier. The `match x { T v => … }` brace form from
the epic's illustrative note is **not** adopted — Zap's `match` is a colon/indent
block, not a brace expression.

### Scrutinee must be `Any`

A type-pattern arm requires the `match` subject to be statically `Any`. A
type-pattern over a concrete (non-`Any`, non-dynamic) scrutinee is a hard error
**`ZAP5083`** — a type-switch on a value whose type is already known is dead code
or a mistake (the `isinstance`-is-statically-decidable reasoning of ZAP5142). An
`Unknown`/`Py` (unchecked/dynamic) scrutinee is accepted leniently — the binding
is typed as the written type, no descriptor is known statically — mirroring how
every other pattern treats `Unknown` loosely.

### Case target type must be boxable (the "can never match" decision)

`T` in `case T b:` must be a type an `Any` can actually hold — exactly the
`any_boxable` predicate that governs `x as T` (#1727). A **non-boxable** `T` (a
tier-1 enum, an interface, a function type, `bytes`, a tuple, …) can *never* be
the runtime type carried by a boxed `Any`, so — answering the issue's "lint vs.
hard error" question — it is a **hard error `ZAP4093`**, the *same* code and rule
as the `x as T` checked downcast it desugars to. A lint would be too weak: the
arm's body binds a value that can never exist. This keeps the type-switch and the
cast it lowers to in lock-step: `case T b:` is admissible iff `b = x as T` is.

In practice the boxable set is: the word-size scalars (`bool`, `char`,
`int8/16/32/64`, `float32/64`), `str`, a user `struct`, and a tier-3
(data-carrying) `enum`. Tier-1 enums and interfaces are **not** boxable yet
(documented #1724 follow-ups), so a `case` on them is `ZAP4093` — identical to
`x as TierOneEnum`.

Container case types (`list[int]`, `dict[str, V]`, `set[T]`) are writable, since
the pattern type is the full `as`-cast type grammar. They match on the container
**kind only**: descriptors are **element-blind** (#1726 — every `list` shares one
`AnyDesc::List`), exactly as `x as list[int]` is element-blind. So the element
type in a container case is *not* checked at run time, and two container arms that
differ only in element type (`case list[int]:` then `case list[str]:`) make the
second unreachable (the existing dead-arm elision, #1326). This is the same
honest limitation `x as T` already has; the type-switch inherits it rather than
pretending to a check the `Any` substrate cannot make.

### No-match behaviour / exhaustiveness

An `Any` type-switch is **not** statically exhaustive-checkable: the set of
boxable runtime types is open (every module's structs, every scalar). So, unlike
an enum `match` (`ZAP5080`, a hard error on a missing variant), a missing case is:

- **not** a compile error, and
- **not** silently swallowed.

On no match the `match` falls through as a **no-op** (consistent with D-0040's
non-enum `match` = Python no-op), and sema emits a **default-on advisory warning
`ZAP5084`** whenever an `Any` type-switch has no `_` arm, nudging the author to
add `case _:` for the residual. It is suppressible per-site with `# noqa`
(optionally `# noqa: ZAP5084`) and promotable to fatal with `--warnings-as-errors`
(off by default). This answers the issue's "compile error vs. fall-through no-op"
question and satisfies the footgun-triage house rule (every compiles-but-breaks
pattern gets an explicit error/warning/doc decision). It mirrors the `Any`-family
advisory lints `ZAP5141` (overuse) and `ZAP5142` (statically-decidable
`isinstance`): teeth without a wall.

### Arm order

Arms are tried **top to bottom; the first matching descriptor wins**. A redundant
later arm whose descriptor is already covered is unreachable; the existing
dead-arm elision (#1326) drops a statically-dead arm before lowering. v1 adds no
dedicated duplicate-arm diagnostic — the earlier arm winning is the obvious
reading and is not a silent-breakage footgun.

## Lowering

Pure reuse of #1727 (ADR #7 — within the whole-program AOT binary, descriptor
**pointer identity is type identity**). For each `case T b:` arm, `pattern_cond`
emits `AnyGetDesc(x) == AnyDescOf(desc_T)` (an `i1`), and `bind_pattern` emits
`b = AnyGetData(x, desc_T)` typed `T`. The arms form the same `BrIf` chain every
`match` lowers to; `case _:` is the fallthrough. **No new runtime fn, no new ZIR
`Inst`** — the three instructions already exist and are already GC-rooted.

Cross-compilation-unit / dynamic-loading identity via `type_id` (#2160) is
**untouched** and stays deferred: the compare is the single-TU `desc`
pointer-compare the rest of the `Any` stack uses, never a `type_id` compare.

## Consequences

- `match x: / case T b:` is exactly as expressive as a hand-written
  `if isinstance(x, T): auto b = x as T` chain, with the type named once.
- Admissibility is defined by `any_boxable`, so the type-switch automatically
  gains any payload shape a future epic teaches the box/unbox surface (e.g. a
  tier-1-enum descriptor), with no type-switch-specific change.
- `ZAP5083` (non-`Any` scrutinee) and `ZAP5084` (no `_` arm) join the match
  diagnostics family (`ZAP5080`–`ZAP5082`); `ZAP4093` (non-boxable target) is
  shared verbatim with `x as T`.

<!-- Related: epic #1724 (ADR decisions/lang/1724-any-type.md); unbox surface
#1727; descriptor substrate #1726; `Type` handle #1730; match/patterns D-0040;
`as`-pattern #603/D-0111; dead-arm elision #1326; cross-TU identity #2160
(deferred). -->
