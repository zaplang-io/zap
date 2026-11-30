---
title: Cross-type `==` / `!=` (CPython heterogeneous equality)
status: Locked
issue: 2179
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Cross-type `==` / `!=`

**Status:** Locked. Closes #2179 (part of the Python-parity epic #2171) and
settles **spec #1211 scope-point 1** — whether Zap permits heterogeneous
equality at all. The issue was labelled `design-decision`; the maintainer has
directed **CPython parity**, recorded here.

Before this change, `==` / `!=` between operands of different types was a
compile error: a scalar-vs-reference pair (`7 == "ab"`) reached lowering and
emitted a late, low-quality `codegen error: unsupported operation on a reference
type`, and a collection-vs-other pair (`[1] == 1`) emitted "a list compares for
equality only with another list". Comparing any value to `None` through `==` was
already total (`x == None`, #374/B3), but every other cross-type pair was
rejected.

## Decision

`==` and `!=` are **total** and match CPython exactly: heterogeneous equality is
permitted and **never raises** for any pair. The result is always a strict
`bool` (consistent with D-0022).

- **Numeric operands compare by value across kinds.** `int`, `float`, and `bool`
  interoperate numerically: `1 == 1.0`, `1 == True`, `True == 1`, `2 == 2.0`
  are `True`; `1 == 2.0` is `False`. This extends to the whole numeric tower
  (`bigint`, `complex`, `char`, tier-1 `enum`), which already shared the
  by-value comparison path.
- **Any other differing-type pair is simply unequal.** `7 == "ab"`, `[1] == 1`,
  `"x" == b"x"` (str vs bytes, as in CPython), `"x" == None` are all `False`,
  and their `!=` duals `True`. The operands are *not* evaluated against a bogus
  same-type comparison — the result is a compile-time constant `false` / `true`
  the moment the two value kinds are known to be incompatible.
- **Same-type pairs keep their existing equality.** Numbers by value; `str`,
  `bytes`, `list`, `dict`, `set`, `oset`, `deque`, and tuples by their existing
  structural equality.
- **`Optional[T]` compares by its payload.** An `Optional[T]` equals a bare
  value of the payload kind exactly when it holds a `Some` with that value
  (a `None` receiver is unequal); it equals `None` only when it holds `None`
  (#374/B3, #1368). An `Optional[T]` compared to a value of a *different* kind is
  never equal, and two differently-typed `Optional`s (`Optional[int]` vs
  `Optional[str]`) are equal only when **both** hold `None` — the only state in
  which their dynamic values coincide.
- **`None` on a nullable operand stays total** (`None == None` is `True`;
  `x == None` reflects whether a nullable `x` is empty), the existing
  `lower_is_none` path. Comparing a statically **never-None** operand to `None`
  (`int64 x; x == None`) remains the deliberate ZAP4074 compile error
  ("always constant; compare by value") from #374/B3 — a separate, stricter
  static stance that this change does **not** relax. So `7 == None` is a check-
  time error in Zap rather than a silent `False`; the heterogeneous-value rule
  here governs two differently-typed *values*, not the never-None-vs-`None` case.

### Scope

The guarantee covers the value and reference types with CPython value-equality
meaning: the numeric tower, `str`, `bytes`/`bytearray`, `list`, `dict`, `set`,
`oset`, `deque`, fixed and variadic tuples, and `Optional[T]` of any of these.
Two boundaries are deliberately preserved:

- **User structs keep D-0047 operator overloading.** When either operand is a
  user struct, its `__eq__` / `__req__` governs (a struct compared to an
  unrelated type with no applicable dunder is still the located D-0047 error, by
  design); the cross-type fold defers whenever a dunder could apply, so no
  resolving overload changes meaning.
- **`heap` keeps its "no value equality" rejection** (#1328): a heap's internal
  order is implementation-defined, so `==` / `!=` on a heap stays rejected and
  identity goes through `is` / `is not`.

Borrowed `strview` / `bytesview` equality (#1082) is unchanged (a view compares
with a `str`/`bytes` or another view).

## Representation (lowering-only, no new `Inst`)

Sema already types every such pair a strict `bool` (the `Eq | Ne` arm of
`arith_result` returns `Ty::Bool` for any non-`heap` pair, and no assignability
check constrains the operands), so **no sema change is needed** — the former
rejection was purely a lowering gap. IR lowering adds one dispatch
(`try_cross_type_eq`) at the top of `binop`'s `==` / `!=` handling, ahead of
every structural arm:

- An operand's **equality kind** is classified (`eq_kind`): one `Numeric` kind
  for the whole numeric tower, one `Str` kind for `str` (`Ty::Ptr`), one shared
  `Bytes` kind for `bytes` + `bytearray` (they compare by content), and one each
  for `list` / `dict` / `set` / `oset` / `deque` / variadic-tuple / fixed-tuple.
  A user struct, a view, a heap, and the opaque references have **no** kind, so
  the pair falls through to the existing dispatch untouched.
- `Optional` is unwrapped to its payload kind. `Optional[T]` vs a value of the
  same kind routes through the existing `optional_binop` (compare payload, a
  `None` receiver unequal); vs a different value kind folds to a constant; two
  differently-typed `Optional`s fold to "equal iff both `None`" by reading only
  the empty-variant bits (`gen_opt_is_none`), so mismatched payloads are never
  compared.
- A provably-unequal pair emits a single `Inst::BConst` (`false` for `==`,
  `true` for `!=`) — no runtime call, no new pointer value, nothing to GC-root.

Because the fold runs first, every downstream structural arm (list/dict/set/…)
now only ever sees a genuinely same-kind pair, and the "unsupported operation on
a reference type" / "compares only with another ⟨kind⟩" diagnostics are no
longer reachable for `==` / `!=` (they remain for the ordering operators, where
a cross-type comparison is still a type error).

## Consequences

- Heterogeneous `==` / `!=` is a supported, parity-correct, never-raising
  operation — one row for the conformance matrix (#1212), and the ugly
  codegen-stage diagnostic is gone.
- One lowering dispatch, one small classifier, one helper; no new ZIR `Inst`, no
  codegen arm, no sema change, no runtime change.
- Covered by the CPython differential fixture `tests/diff/cross_type_eq.zap`
  (numeric-by-value, differing-type-false, same-type structural, `None` on both
  sides, and the full `Optional` payload/`None` matrix for both `==` and `!=`)
  and the host lowering tests in `crates/ir/tests/cross_type_eq_2179.rs`.
