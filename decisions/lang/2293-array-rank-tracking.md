---
title: Rank tracking in the numeric array type (array[dtype] carries its axis count)
status: Locked
issue: 2293
pr:
date: 2026-12-03
domain: lang
supersedes:
superseded-by:
---

# Rank tracking in the numeric array type

**Status:** Locked

## Decision

Phase 3 of RFC #2290 (epic #2294) extends the sema numeric-array type with its
**rank** — the number of axes — where that count is statically certain. The type
shape changes from the Phase-1/2 `Ty::Array(Option<Dtype>)` to:

```
Ty::Array(Option<Dtype>, Option<u8>)   //  Array(dtype, rank)
```

The two payloads are **independent** `Option`s and each decays to `None` on its
own ("carry at leaves, decay on flow", applied per-payload):

- `dtype` — unchanged from Phase 1 (#2291, `2291-sema-array-dtype.md`) and
  Phase 2 (#2292, `2292-array-dtype-promotion.md`).
- `rank: Some(n)` — the axis count is certain; `rank: None` — not statically
  known (the decay state, behaving exactly like the pre-#2291 loose array).

Rank is established and transformed as follows:

| Site | Rank rule |
|---|---|
| N-D `array[d]([...])` **literal** | the list **nesting depth** (flat `[...]` → 1, `[[...]]` → 2, …), read off the first-element chain (rectangularity is a lowering check) |
| element-wise arithmetic `a OP b` / `a OP scalar` (`+ - * /`, bitwise, comparison mask) | the NumPy **broadcast** rank = `max` of the operand ranks (both known) / the array operand's rank for `array OP scalar`; `None` if any array operand's rank is unknown |
| unary `-a` / `~a`, `abs(a)`, `math.*(a)` element-wise map | **preserves** the operand's rank |
| basic single-axis slice `a[i:j]` / `a[::k]` | **preserves** rank (basic slicing never adds/drops an axis) |
| single **scalar index** `a[i]` | **drops one axis**: rank-`n` (n ≥ 2) → a rank-`(n-1)` sub-array keeping the dtype; rank-1 → a **scalar element** typed as the dtype's scalar `Ty` |
| `reshape(...)` to a runtime shape | `rank: None` (shape is runtime — RFC non-goal) |
| mask / fancy (array-index) gather `a[mask]` / `a[idx]`, multi-axis subscript `m[i, j]` / `m[:, 1]`, reductions | `rank: None` / loose `Unknown` (not resolved without shape) |

**Rank never gates.** `display` shows only the dtype (`array[f64]` / `array`), so
every diagnostic string is byte-identical to the pre-#2293 spelling; and
`assignable` compares **only** the dtype — a known-rank array is assignable to any
`array[d]` slot and vice versa. No rank mismatch is ever a new rejection.

**Shape is never typed.** Rank is the axis *count* only. Static shape checking and
broadcasting validity stay entirely at runtime (an explicit RFC non-goal). The
guiding invariant is unchanged across all three phases: **strictly more precise,
never more restrictive.**

## Rationale

- **Soundness by construction.** Rank is carried only where it is structurally
  certain — a literal's nesting depth, the `max`-rank broadcast of element-wise
  ops, the axis-count-preserving view ops, and the single-axis drop of a scalar
  index — each matching the ZIR `Ty::Array(Dtype, rank)` the lowering already
  produces. Every ambiguous case (runtime reshape, mask/fancy gather, multi-axis
  subscript, reduction, or an array whose rank was never established) decays to
  `rank: None` and still type-checks.
- **The scalar-index drop fixes the Phase-1 conservatism.** Phase 1 deliberately
  left a plain index `a[i]` loose because the type carried no rank, so `m[1]` on
  an N-D array could not be distinguished from a scalar element. With rank known,
  the drop is exact: `m[1]` on a rank-2 array is a rank-1 ROW (SPEC §15), and only
  a rank-1 index reaches a scalar — so `m[1].ndim` still type-checks while
  `a1d[i]` now has a precise scalar type.
- **No annotation rank syntax invented.** The surface `array[dtype]` carries a
  dtype but no rank (there is no `array[f64, 2]` spelling), so an annotated array
  is `rank: None`. Rank is read from literals and rank-transforming ops only; a
  rank-bearing annotation surface is a possible future surface change, out of
  scope here.

## Consequences

- **No codegen/runtime change — front-end typing only.** The change is confined
  to `crates/sema_types` (the type shape + `display`/`assignable`/`to_ast_type`)
  and `crates/sema` (rank production/transformation). The sema→mono bridge
  (`to_ast_type`) still returns `None` for arrays, so no monomorph instance is
  minted over an array; the ZIR `Ty::Array(Dtype, rank)` stays authoritative for
  codegen. The whole existing array corpus (golden / conformance / diff) compiles
  and behaves identically — the acceptance gate, run by PR CI.
- **One superseded Phase-1 characterizing assertion.** `a[0]` on a rank-1 literal
  was `<unknown>` "pending rank (#2293)" in Phase 1; it is now the dtype's scalar.
  The Phase-1 test is updated in place to document the supersession; the N-D
  `m[1].ndim` regression guard still holds.
- **No new `Ty` variant, ZIR `Inst`, runtime symbol, or monomorph name.** The one
  existing variant gains a field; two free helpers (`array_literal_rank`,
  `array_broadcast_rank`, plus a small `array_rank` accessor) feed the existing
  expression-typing sites.
- **Axis-reduction rank-drop is a documented deferral.** The issue lists an axis
  reduction (`m.sum(axis=k)`) as rank-dropping, but reductions are method calls
  that sema types loosely (`Unknown`, no `Ty::Array`), so they already carry no
  static rank — which is sound (never more restrictive) and exactly what `reshape`
  requires. Typing their rank drop statically needs method-level reduction typing
  sema does not currently do; it is left as an optional follow-up refinement
  rather than expanding the method-dispatch machinery in this M-sized phase. The
  runtime/ZIR rank is authoritative, so behaviour is unchanged.
- **Epic #2294 closes with this phase** — Phase 3 is the final phase; Phases 1
  (#2291/PR #2296), 2 (#2292/PR #2301) and the typed-pin consumer (#2246/PR #2299)
  are merged.

<!-- Core: Ty::Array(Option<Dtype>, Option<u8>) in crates/sema_types/src/lib.rs
     (display/assignable ignore rank; to_ast_type still None). Rank production in
     crates/sema/src/lib.rs: array_literal_rank (literal nesting depth),
     array_broadcast_rank + the comparison-mask fold (element-wise broadcast),
     the scalar-index drop in Expr::Index, slice/unary/abs rank preservation, and
     the math.* element-wise maps in crates/sema/src/modules/math.rs. Tests:
     crates/sema/tests/array_rank_2293.rs; Phase-1 plain-index assertion updated
     in crates/sema/tests/array_dtype_2291.rs. -->
