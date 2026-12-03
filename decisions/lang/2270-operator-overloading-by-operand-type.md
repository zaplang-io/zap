---
title: Operator-dunder overloading by operand type + abs/divmod/sum struct dispatch
status: Accepted
issue: 2270
pr:
date: 2026-12-03
domain: lang
supersedes:
superseded-by:
---

# Operator-dunder overloading by operand type + abs/divmod/sum struct dispatch

**Status:** Accepted

Governing issue I#2270 (reported by the datetime-parity epic I#1740 as the core
blocker for full CPython `timedelta` operator parity on the prelude `Duration`,
I#1750). Amends [`lang/1200-param-aware-fallthrough`](1200-param-aware-fallthrough.md)
— specifically its **"One forward dunder per name"** clause — and extends the
`abs` / `divmod` / `sum` builtins. Builds on the parameter-aware forward/reflected
dispatch of #1200 and the reflected-operator rule set of
[`lang/1180-reflected-operators`](1180-reflected-operators.md).

## Problem

`StructInfo.methods` is keyed by method name, so a struct could define a given
operator dunder exactly once. CPython `timedelta` needs operand-type-dispatched
operators, some with a different **return type** per operand:

* `d * k` — `k: int` **or** `float` → Duration (two operand types, one return).
* `d / x` — `x: int`/`float` → Duration, but `x: Duration` → `float` (the ratio).
* `d // x` — `x: int` → Duration, but `x: Duration` → `int`.

A single method cannot express a per-operand return type, and `abs` / `divmod` /
`sum` accepted only numeric scalars, so `abs(d)`, `divmod(d, d2)`,
`sum(durations)` were `ZAP4024`.

## Decision

### 1. Forward/reflected operator dunders may be overloaded by operand type

A struct may declare several same-named **operator** dunders — the forward
binary arithmetic/bitwise/shift/matmul dunders (`__add__` … `__rshift__`) and
their reflected forms (`__radd__` …). For `a OP b`:

1. The left owns the operator when **any** of its forward-dunder overloads
   accepts `b`. The overload set is scanned in **source order** and the first
   whose first non-`self` parameter accepts `b` is selected; the expression
   takes **that overload's** return type.
2. Otherwise the reflected fall-through of #1200 applies, scanning the right
   operand's reflected overload set by the left operand's type.
3. Otherwise `ZAP4071`, naming both escape hatches (unchanged from #1200).

This **supersedes** the #1200 "one forward dunder per name" clause for exactly
these operator dunders. A single declaration is a one-element overload set, so
every existing program is unchanged. **Only** these binary operators overload:
comparison (`__eq__`/`__cmp__`), index (`__getitem__`/`__setitem__`), unary
(`__abs__`/`__neg__`) and every non-operator method stay single-definition (a
second declaration keeps the pre-#2270 last-one-wins behaviour) — they have no
right-operand type to dispatch on, so overloading them is meaningless.

**Two-site split (unchanged from #1200).** Sema selects the overload from the
declared (concrete) signatures via `StructInfo::operator_candidates`; an erased
type-variable parameter stays permissive and the concrete decision is deferred
to lowering, which selects from the **monomorphized** signatures. The two sites
use the same rule (first source-order overload whose parameter accepts the
operand), so they always agree.

**Distinct symbols.** Each overload lowers to a distinct ZIR/codegen symbol: the
first declaration keeps the base `{Struct}__{dunder}` name (so interface
itables, direct method calls, reflection and `@derive`d dunders are untouched),
and each later same-named operator dunder gets `{Struct}__{dunder}$ov{k}`
(`k` = 1, 2, …). `$` already separates compiler-internal symbol parts and no code
recovers a struct/method by splitting on `__`, so the suffix is collision-free.

### 2. abs / divmod / sum dispatch to the operator dunders

* `abs(x)` → `x.__abs__()` when `x`'s type defines `__abs__` (result = its return
  type); otherwise the numeric-scalar rule, unchanged.
* `divmod(a, b)` → `a.__divmod__(b)` when defined, else
  `(a.__floordiv__(b), a.__mod__(b))` — each component taking its own
  (operand-selected) dunder return type; otherwise the numeric-scalar rule. A
  struct left defining none of these is `ZAP4024`.
* `sum(xs[, start])` accumulates a struct element/start that defines `__add__`
  (result = the struct type): `sum(xs, start)` seeds with `start`; `sum(xs)` with
  no start folds **from the first element** (a struct has no additive identity to
  default to); an empty iterable with no start raises `ValueError`, while an empty
  iterable **with** a start reduces to the start. A struct element without
  `__add__` stays `ZAP4024`. This supersedes the "struct / Decimal totals are a
  follow-up (#1858)" deferral for the `__add__` case.

`abs` / `divmod` / `sum` remain positional-only builtins (no keyword arguments),
so `seam_sigs.rs` / `seam_kwargs.rs` are unaffected.

## Downstream

Unblocks the `timedelta`-parity operators on the prelude `Duration` (#1750:
`d / 2`, `d / d2`, `d // 2`, `d // d2`, `d * 1.5`, `divmod(d, d2)`, `abs(d)`,
`sum(durations)`) and the `fractions` (#1838) / `decimal` (#1849) arithmetic
subs. Those stdlib consumers are separate follow-ups; this decision delivers only
the core capability.

## Alternatives considered

* **Change `StructInfo.methods` to `HashMap<String, Vec<FnSig>>`.** Rejected: it
  would ripple through every methods consumer (conformance, reflection, direct
  calls). A dedicated `operator_overloads` side map keeps the overload concern
  local to operator dispatch.
* **Require a start for a struct `sum`.** Rejected: the issue explicitly wants
  `sum(list_of_durations)` to work. Folding from the first element avoids needing
  a default-constructible zero while still matching the numeric result.
