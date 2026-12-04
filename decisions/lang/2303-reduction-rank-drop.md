---
title: Static rank-drop for axis reductions (m.sum(axis=k) drops one axis in the type)
status: Locked
issue: 2303
pr:
date: 2026-12-04
domain: lang
supersedes:
superseded-by:
---

# Static rank-drop for axis reductions

**Status:** Locked

## Decision

A follow-up to RFC #2290 **Phase 3** (rank tracking, #2293,
`2293-array-rank-tracking.md`). Phase 3 typed the rank drop of a scalar index
(`m[i]` drops one axis) but left array **reductions** rank-unknown, because a
reduction is a method call that sema typed loosely (`Unknown`, no `Ty::Array`).
This change teaches sema to type the rank drop of an **axis reduction**
statically — the "method-level reduction typing" the Phase-3 ADR flagged as a
deferred refinement.

Following Zap's actual reduction convention (`crates/ir/src/lower/arrays.rs`
`lower_array_reduce`, #507 / D-0170):

| Reduction form over `Ty::Array(d, rank)` | Result rank |
|---|---|
| `m.<reduce>(axis=k)` on a known-rank `Some(n)`, n ≥ 2 | `Some(n-1)` — one axis **dropped** |
| full reduction: no `axis=`, **or** `axis=` on a rank-1 array | **scalar** — left loose (`Unknown`), unchanged |
| receiver rank is `None` (rank-unknown) | `None` — loose `Unknown`, unchanged |
| any non-reduction method | unchanged (loose `Unknown` fallback) |

The reduction methods are `sum`, `min`, `max`, `mean`, `prod`. The result
**dtype stays `None`** (untracked) — the only new information is the result
**rank**.

Two facts about the language fix the rule and keep it bounded:

- **Axis-DROP, no `keepdims`, no multi-axis list.** The lowering collapses one
  axis (NumPy's drop convention, `zap_array_reduce_axis` / `zap_array_mean_axis`)
  and accepts a **single `axis=` keyword only** — there is no `keepdims` option
  and no `axis=(0,1)` list. So the only axis form is a single dropped axis
  (`n → n-1`); there is no `r-n` or rank-preserving case to type.
- **The rank drop is independent of the axis VALUE.** A single `axis=` keyword
  drops exactly one axis whichever integer it names, so sema keys the drop on the
  **presence** of the `axis=` keyword, not on it being a compile-time constant. A
  dynamic `axis=k` (a variable) is therefore typed just as precisely as a literal.

**Rank never gates.** `display` shows only the dtype (the result prints as the
bare `array`), and `assignable` compares only the dtype — a known-rank reduction
result flows into any `array[d]` slot and into any scalar slot, exactly as the
pre-#2303 loose `Unknown` did. No reduction result is ever a new rejection.

**Scope is rank only.** Reduction **dtype** is deliberately untouched (a separate
concern): the result dtype stays `None`, and the full (scalar) reduction stays
loose rather than inventing a scalar dtype. The guiding invariant is unchanged:
**strictly more precise, never more restrictive.**

## Rationale

- **Soundness by construction.** The rank drop is recovered only where it is
  structurally certain — a recognised reduction method, over a receiver with a
  statically known rank ≥ 2, with an `axis=` keyword present — matching the ZIR
  rank the lowering already produces for the axis form. Every other case (full
  reduction to a scalar, a rank-unknown receiver, a non-reduction method) decays
  to the pre-#2303 loose result and still type-checks.
- **Chained reductions keep precision.** Because the result is a real
  `Ty::Array(None, Some(r-1))`, it threads back through the Phase-3 machinery: a
  rank-3 array reduced twice is a rank-1 array, a reduction result feeds
  element-wise arithmetic (which preserves rank), and a following scalar index
  drops to the element — none of which was observable while reductions were
  `Unknown`.
- **Keying on axis presence, not constant-ness, is both correct and more
  precise.** A single axis keyword drops one axis regardless of its value, so
  requiring a literal would be needlessly conservative without buying any
  soundness. (It also needs no constant-folding machinery.)
- **The full (scalar) reduction stays loose on purpose.** Typing its result would
  require choosing a scalar **dtype** — the separate reduction-dtype concern that
  is explicitly out of scope — and a concrete scalar type *can* gate
  assignability, which would risk a new rejection. Leaving it `Unknown` is the
  never-more-restrictive choice and is exactly today's behaviour.
- **The rank-bearing annotation surface (`array[f64, 2]`) is declined** (recorded
  in the issue): rank is already inferred from literals and rank-transforming ops;
  a written-rank surface would add only compile-time boundary *enforcement*, not
  inference, and is not worth a grammar commitment. Rank stays inference-only.

## Consequences

- **No codegen/runtime change — front-end typing only.** The change is confined
  to `crates/sema` (one new method-call helper + its call site in the array-receiver
  method dispatch). No `Ty` variant, ZIR `Inst`, runtime symbol, monomorph name,
  or signature changes; `sema_types` is untouched. The sema→mono bridge still
  erases arrays (`to_ast_type` → `None`), so the ZIR `Ty::Array(Dtype, rank)`
  stays authoritative for codegen. The whole existing array corpus (golden /
  conformance / diff) compiles and behaves identically — the acceptance gate, run
  by PR CI.
- **One superseded Phase-3 characterizing assertion.** `array_rank_2293.rs`'s
  `reductions_are_rank_unknown` documented reductions as rank-unknown; it is
  updated in place (renamed `reductions_type_check`) to record the supersession,
  and the module doc's decay list is amended. The new intent documentation lives
  in `crates/sema/tests/array_reduction_rank_2303.rs`.
- **Reduction dtype remains a future refinement.** `mean` always yields a float
  and the integer reductions preserve the integer family, but typing the
  reduction *dtype* (and so the full-reduction scalar type) is a separate concern
  left untouched here.

<!-- Core: crates/sema/src/lib.rs check_array_reduction_rank (recognises
     sum/min/max/mean/prod; axis= keyword present + receiver rank Some(n>=2) =>
     Array(None, Some(n-1)); otherwise None => loose Unknown fallback) + its call
     site in the Ty::Array receiver arm of the method-call dispatch. Convention
     source: crates/ir/src/lower/arrays.rs lower_array_reduce (axis-DROP, single
     axis= keyword only, no keepdims). Tests:
     crates/sema/tests/array_reduction_rank_2303.rs; superseded assertion updated
     in crates/sema/tests/array_rank_2293.rs. No sema_types / GRAMMAR / codegen
     change. -->
