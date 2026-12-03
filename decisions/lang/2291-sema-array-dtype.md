---
title: Numeric arrays get a first-class dtype-carrying sema type, Ty::Array(Option<Dtype>)
status: Locked
issue: 2291
pr:
date: 2026-12-03
domain: lang
supersedes:
superseded-by:
---

# Numeric arrays get a first-class dtype-carrying sema type, `Ty::Array(Option<Dtype>)`

**Status:** Locked

## Decision

A numeric `array` is now a first-class sema type `Ty::Array(Option<Dtype>)`
(reusing the closed `zapc_ir_core::Dtype`: `F64 F32 I64 I32 I16 I8 Uint8 U16 U32
U64 Bool Complex`), **precise at the leaves and decaying to unknown on flow**
("carry at leaves, decay on flow"). This replaces the previous `resolve_type`
erasure of `array[...]` to `Ty::Unknown` (#24) — the element dtype used to live
only in the ZIR (`Ty::Array(Dtype, rank)`). It is Phase 1 of RFC #2290 (epic
#2294) and the foundation #2246 (typed `p.ptr : cptr[T]`) reads.

- `Some(d)` — a **leaf** with a known dtype, produced only where the dtype is
  written explicitly: an `array[d]([...])` literal and a binding / parameter /
  return annotated `array[d]`. (The RFC's third leaf, a `array(x, dtype=d)` cast,
  is not yet a language construct — see Consequences.)
- `None` — a **dtype-unknown** array, the *decay state*. It behaves **exactly**
  like the pre-#2291 loose (`Unknown`) array.

**Decay on flow** — precision is produced only where certain and **dropped, never
guessed**, the moment a value flows through an operation Phase 1 does not type:

| Form | Result |
|---|---|
| `array[d]([...])` literal; annotated `array[d]` binding/param/return | `Array(Some(d))` |
| index `a[i]` / multi-axis `m[i, j]` (plain integer / slice-spec) | `Unknown` — ambiguous without rank (see below) |
| mask / fancy array-valued index (`a[a>3]`, `a[idx_array]`), slice `a[i:j]` | `Array(None)` |
| transpose, reshape | `Array(None)` / loose |
| `a OP b`, `a OP scalar`, comparison mask, bitwise mask, unary `-a` / `~m`, reductions | `Array(None)` |
| array from a non-annotated call return | loose (`Unknown`, interchangeable) |
| reassignment `a = <expr>` | the expr's type (so `a` may decay) |

**Assignability** (`assignable`, `crates/sema_types/src/lib.rs`): `Array(Some(d))`
is assignable to `Array(None)` and to every context that accepted a loose array;
`Array(None)` is interchangeable with the old `Unknown` array; an array paired
with any non-array type widens in both directions, exactly as the `Unknown`-typed
array did. The **only** new diagnostic is a dtype **mismatch between two KNOWN
leaves** at an annotated binding (`array[f64] a = array[i32]([...])` → `ZAP4001`),
and only there — never inside array arithmetic, which decays to `Array(None)`
before any assignability check.

### Indexing stays loose without rank

A plain integer index `a[i]` cannot be soundly narrowed to a scalar in Phase 1,
because the type carries **no rank**: on a 1-D array `a[i]` is a scalar element,
but on an N-D array it is a rank-reduced sub-array (`m[1]` is a *row*, SPEC §15),
and a multi-axis subscript (`m[i, j]` scalar vs `m[:, j]` column) is likewise
rank/kind-dependent. Narrowing `a[i]` to the dtype's scalar wrongly rejects
`m[1].ndim` — a real regression the conformance corpus catches. So a plain /
multi-axis index stays `Unknown` (the pre-#2291 loose result); precise
scalar-element typing is deferred to rank tracking (#2293). Only an index that is
**itself an array** (a boolean mask or a fancy integer-array gather) provably
yields an array at any rank, and a slice `a[i:j]` is always a view, so those
soundly decay to `Array(None)`.

## Rationale

The design must be **strictly more precise, never more restrictive** than the
`Unknown` erasure it replaces — the trap the RFC names is that *a partial
parameterised type is worse than `Unknown`*: if sema typed `a : array[f64]` but
lacked a rule for `a * b`, it would wrongly *reject* valid array programs (the
exact #24 regression). "Carry at leaves, decay on flow" sidesteps this: the dtype
is known only at the three leaf forms and is dropped to `None` at the first
operation, so no valid program is newly rejected. `Array(None)` is deliberately a
wildcard identical to the old `Unknown` array everywhere it flows (arithmetic,
indexing, slicing, reductions, masks, iteration, `str`/f-string rendering, `pin`,
assignment to a loose slot).

Alternatives rejected:

- **Status quo (`Unknown`).** Zero cost, but the element type stays invisible
  exactly where it is wanted (the #2246 pin site can't type `p.ptr`), diagnostics
  degrade to `Unknown`, and every "what dtype?" consumer bolts on a side-channel.
- **Full static numeric type system** (promotion lattice + broadcasting + shape).
  Large, and parts (shape) are fundamentally not static; out of scope.
- **FFI-only annotation side-channel** (the NARROW option for #2246). Solves one
  site, non-reusable. Rejected in favour of the shared type.
- **`Array(Box<Ty>)` over an arbitrary element.** The element set is the closed
  `Dtype` enum, so this is `array[dtype]`, not `Array[T]`; object sequences stay
  `list[T]`. Reusing `ir_core::Dtype` keeps the sema leaf dtype and the
  authoritative ZIR dtype in lockstep (no duplicated enum).

## Blast radius (a new `Ty` variant)

A new variant forces an arm in every exhaustive `match` on `Ty`. Most map
`Array(_)` to the old loose-array behaviour; the notable ones:

- **`assignable`** — the two-known-leaf equal-dtype rule, plus the array↔anything
  wildcard (the no-regression guarantee); `coercible` inherits it.
- **`display`** — `array[f64]` for a known leaf, bare `array` for a decayed one.
- **`to_ast_type`** — returns `None` (fails closed), **exactly as `Unknown` did**,
  so monomorphization mints no new `Foo$array` instance and mono's
  `rewrite_expr` (which bridges a `CTy::Unknown` through `type_at().to_ast_type()`)
  is byte-for-byte unchanged. This is what keeps codegen untouched.
- **sema consumers** — `arith_result` (a single top guard decays any array operand
  to `Array(None)`), the chained-comparison mask, `iterable_elem`, unary
  `-`/`~`, `Expr::Index`/`Expr::Slice`, the `str`/`repr`/f-string render sets, and
  the `pin` (ZAP5146) pinnable set each gained an `Array(_)` arm alongside
  `Ty::Unknown`.
- **scalar predicates** (`is_numeric`/`is_int`/widths) correctly report `false`/
  `None` for an array (an array is not a scalar); the `arith_result` top guard
  handles array operands before those predicates are consulted.

## Consequences

- **No codegen/runtime change.** The ZIR `Ty::Array(Dtype, rank)` stays
  authoritative and is still built from the AST annotation in lowering; this is
  front-end typing only. The whole existing array corpus (golden / conformance /
  diff) compiles and behaves identically — the acceptance gate.
- **No promotion, no rank** in Phase 1: `array[i32] * array[f64]` is `Array(None)`
  (Phase 2, #2292, would narrow same-family cases), and the type carries no rank
  (Phase 3, #2293). No static shape/broadcasting (always runtime).
- **The `array(x, dtype=d)` cast** named as a leaf in the RFC is **not yet a
  language construct** (no `dtype=` array constructor exists today), so Phase 1
  produces a leaf for the two forms that do exist and that cast will slot in as a
  third leaf if/when the construct lands. Deferred, not dropped.
- **#2246 unblocked:** `with pin(xs) as p:` reads `xs : Array(Some(d))` for an
  annotated leaf and can type `p.ptr : cptr[d]`, falling back to `cptr[cvoid]` on
  a decayed array — a direct read of the sema type, no side-channel.
- No new ZIR `Inst`, runtime symbol, or monomorph name. `sema_types` gains a
  dependency on the dependency-free `ir_core` (no cycle).

<!-- Core: Ty::Array(Option<Dtype>) in crates/sema_types/src/lib.rs (variant +
     assignable + display + to_ast_type=None); leaves + decay in crates/sema/src/lib.rs
     (resolve_type "array" arm, the array-literal check_call path, arith_result top
     guard, Expr::Compare/Index/Slice, Unary, iterable_elem, str/repr/f-string render,
     pin ZAP5146). Characterizing tests: crates/sema/tests/array_dtype_2291.rs. -->
