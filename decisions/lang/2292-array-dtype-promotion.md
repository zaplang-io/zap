---
title: Minimal same-family dtype promotion for array arithmetic (array[d] OP … carries d)
status: Locked
issue: 2292
pr:
date: 2026-12-03
domain: lang
supersedes:
superseded-by:
---

# Minimal same-family dtype promotion for array arithmetic

**Status:** Locked

## Decision

Phase 2 of RFC #2290 (epic #2294) **narrows** the Phase-1 "decay on every
operation" rule (#2291, `decisions/lang/2291-sema-array-dtype.md`) for the
non-surprising element-wise arithmetic cases, so a dtype known at the inputs
**survives a simple op** instead of decaying to `Array(None)`. It does NOT change
the type's shape — it stays `Ty::Array(Option<Dtype>)` (rank is Phase 3, #2293).

A numeric-array arithmetic result carries a dtype only for the subset below, and
the carried dtype is **exactly** the dtype the lowering already produces
(`crates/ir/src/lower/arrays.rs`: `Dtype::promote` / `Dtype::promote_scalar`, with
NumPy true-division's float lift). The sema type can therefore never disagree with
the runtime. The subset is restricted to ops that **preserve the dtype within a
family**, so the carried value is self-evidently the runtime value:

| Case | Op(s) | Result |
|---|---|---|
| `array[d] OP array[d]`, same INTEGER dtype | `+ - *` | `array[d]` |
| `array[f] OP array[f']`, float family (incl. widening `f32`×`f64`) | `+ - * /` | `array[` wider float `]` |
| `array[f] OP scalar`, float array + weak numeric scalar | `+ - * /` | `array[f]` |
| `array[d] OP scalar`, integer array + SAME-sign or untyped-literal int scalar | `+ - *` | `array[d]` |

Every other case **decays** to `Array(None)` (and still compiles — never a new
rejection):

- **Integer true division** `array[int] / …` — NumPy `/` lifts an integer result
  to `f64`, a dtype *change*, so we decay rather than carry a value the op alters.
- **Mixed signed/unsigned** — we **respect #552** (no implicit signed↔unsigned
  conversion; see its scalar enforcement via `ZAP4015` in `arith_result`). We
  NEVER silently promote across the sign boundary; we decay. This covers both
  `array[i32] OP array[u32]` and an integer array with a concrete opposite-sign
  scalar.
- **Cross-family int×float** (`array[i32] * array[f64]`), **mixed-width same-sign
  integers** (`array[i32] + array[i64]`), **`bool`/`complex` operands**, an
  integer array with a **float scalar**, and any **`Array(None)`** operand.
- **Non-arithmetic array ops** — comparison masks (`a > 3`), bitwise combinators
  (`m1 & m2`), `@` matmul, unary ops, and the array-unsupported `** // %` — keep
  decaying exactly as Phase 1 (only `+ - * /` are passed through to a non-`None`
  promotion result).

This is deliberately **minimal** — explicitly NOT the full NumPy promotion lattice
(an RFC non-goal). The guiding invariant is unchanged from Phase 1: **strictly
more precise, never more restrictive.**

## Rationale

- **Soundness by construction.** Carrying a dtype only where the op *preserves* it
  (same-int `+ - *`, float family, weak-scalar-on-float) means the one value we
  could return equals `Dtype::promote(...)` / `promote_scalar(...)` with the `/`
  lift — the same functions the lowering calls — so a carried dtype is never a
  guess and never contradicts codegen. Dtype-*changing* promotions (int `/` → f64,
  int + float → f64, mixed-sign widening) are left to decay: correct but less
  precise, which the invariant explicitly permits.
- **#552 is a hard boundary, not a promotion.** Zap does no implicit
  signed↔unsigned conversion for scalars (`ZAP4015`). Mirroring that at the array
  level, a mixed-sign array op decays — it is neither promoted (which would cross
  the boundary) nor rejected (arrays never raise `ZAP4015`; the pre-#2291 loose
  array never did, and Phase 1/2 preserve that).

## Consequences

- **No codegen/runtime change.** The ZIR `Ty::Array(Dtype, rank)` stays
  authoritative and the lowering is untouched; this is front-end result-typing
  only. The whole existing array corpus (golden / conformance / diff) compiles and
  behaves identically — the acceptance gate.
- **One behavioural consequence of added precision.** A now-known arithmetic leaf
  assigned into a *mismatched* annotated array binding (`array[f64] r = a + a`
  where `a : array[i32]`) is the RFC's sanctioned **one new diagnostic** — a dtype
  mismatch between two known leaves (`ZAP4001`, the equal-dtype rule in
  `assignable`) — where Phase 1 decayed `a + a` and silently widened it. No
  golden/conformance/diff `.zap` relies on the old free pass (the corpus has no
  annotated array binding or return fed by a mismatched arithmetic result), so the
  gate is unaffected; this is strictly more precise, catching a real dtype lie.
  A *matching* annotation, a bare `array` slot, and every *decayed* result still
  widen freely.
- **#2246 bonus.** `with pin(a + b) as p:` on a same-dtype float arithmetic result
  now reads a known leaf and types `p.ptr : cptr[d]` instead of `cptr[cvoid]` —
  a free precision gain from carrying the dtype, still sound (the runtime array is
  that dtype).
- **No new `Ty` variant, ZIR `Inst`, runtime symbol, or monomorph name.** A single
  free function `array_arith_dtype(op, l, r)` feeds the existing `arith_result`
  array guard; `sema_types` keeps its `ir_core` dependency from Phase 1.
- **Phase 3 (#2293) rank tracking** layers on top of this result-typing without
  changing the `Ty::Array(Option<Dtype>)` shape.

<!-- Core: array_arith_dtype(op, l, r) free fn in crates/sema/src/lib.rs feeding
     the arith_result array guard (return Ty::Array(array_arith_dtype(...))).
     Mirrors crates/ir/src/lower/arrays.rs promote/promote_scalar + true-div lift.
     Characterizing tests: crates/sema/tests/array_dtype_promote_2292.rs; Phase-1
     decay assertions updated in crates/sema/tests/array_dtype_2291.rs. -->
