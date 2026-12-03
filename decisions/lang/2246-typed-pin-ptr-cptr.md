---
title: A pinned numeric array's p.ptr is the element-typed cptr[d], and distinct concrete cptr pointees stop interconverting
status: Locked
issue: 2246
pr:
date: 2026-12-03
domain: lang
supersedes:
superseded-by:
---

# A pinned numeric array's `p.ptr` is the element-typed `cptr[d]`

**Status:** Locked

Phase-1 consumer of `Ty::Array(Option<Dtype>)` (#2291, epic #2294). Refines the
C-FFI raw-pointer interconversion rule of **#544 (FFI-4)**.

## Decision

Two coupled front-end-typing changes, no codegen/runtime change:

### A. Typed `p.ptr` at the pin site

`with pin(xs) as p:` where the pinned operand `xs` has the known-dtype array type
`Array(Some(d))` (#2291) now types `p.ptr` as the element-typed `cptr[d]`
(`array[f64]`→`cptr[float64]`, every dtype in the closed `Dtype` set), instead of
the uniform opaque `cptr[cvoid]` the `Pin` prelude struct declares. `p.len` stays
`int64`.

The dtype is read directly from the sema type at the pin site — no annotation
side-channel. It is recorded per alias in a scope-parallel table
(`pin_ptr_dtypes`, maintained alongside `scopes` in `push_scope`/`pop_scope`,
cleared on any (re)declaration of the alias name), and consulted when a `p.ptr`
field-read is typed. A pin falls back to the opaque `cptr[cvoid]`, **exactly as
before**, in every other case:

- a **decayed** `Array(None)` operand — an inferred/op-flowed/sliced/reassigned
  array, or an array returned from a non-annotated call (the #2291 decay state);
- a **non-array** pinnable: `bytes` / `str` / `bytearray`, and a `leaf(n)` handle;
- a reassigned or non-`Name` pin alias base.

So the typed pointer is produced only for a directly-pinned known-dtype array;
everything else is byte-for-byte unchanged.

### B. Surgical refinement of #544's raw-pointer interconversion

Typing `p.ptr` is **inert on its own**: before this change `assignable`
(`crates/sema_types/src/lib.rs`) admitted *every* `cptr`/`cstr` pair
(`(CPtr|CStr, CPtr|CStr) => true`) — the #544 rule "C does no pointer-type
checking across the FFI" — so a `cptr[f64]` already flowed into a `cptr[f32]`
parameter silently. For a typed `p.ptr` to make a mismatched `extern` signature a
compile error, that rule is tightened to:

- `cstr` stays interconvertible with **every** raw pointer (both directions);
- `cptr[cvoid]` is the **universal `void*` sink** on both sides — compatible with
  any pointee;
- an **erased** pointee (`cptr[Unknown]`, i.e. the opaque forward-declared-handle
  case `cptr[PGconn]`) stays a wildcard;
- otherwise two **known-concrete** pointees must be **equal**; two distinct
  concrete pointees now **reject** (`ZAP4021` at the argument), the one new
  diagnostic.

The mismatch is a **hard compile error** (not a warning) — the maintainer's
footgun-triage call: a typed element base passed to a differently-typed C
parameter is a real pointer-type bug, and the user can still opt into the opaque
contract by declaring the parameter `cptr[cvoid]`.

## Rationale

### Why this refines #544 rather than reversing it

#544's blanket interconversion existed when `p.ptr` was *always* `cptr[cvoid]`;
its motivating flows are all cvoid/cstr (a `cptr[cvoid]` pin passing to a `cstr`
parameter, a C-returned `void*` flowing between parameters, `ffi.from_cstr`). All
of those are **preserved intact**: cvoid is still the universal sink in both
directions and cstr is still wildcard, so a decayed/opaque pin's `cptr[cvoid]`
keeps relying on the `extern` decl exactly as today. The refinement touches only
a case #544 never had a stake in — two *distinct, known-concrete* pointees, which
only became constructible now that a pin yields a typed `cptr[d]`.

### Precedent (D-0067)

This is the raw-pointer analogue of the `fn_sigs_compatible` tightening
(`coercible`, `crates/sema/src/lib.rs`, D-0067 "full checking"): a permissive
boundary rule tightened to reject **concrete-vs-concrete disagreement** while
every **erased / one-sided** pairing stays permissive. Two concrete `Ty::Func`
values that disagree on a parameter type reject; an erased/`Unknown` function
value stays permissive. The cptr refinement follows the identical shape, so it
sits squarely within an already-accepted design principle.

### Corpus-scan evidence (nothing relied on distinct-concrete interconversion)

The whole test/golden corpus uses `cptr[cvoid]` for 89 of 95 raw-pointer
annotations; the only concrete pointees are `cptr[int64]`, `cptr[int32]`, the
nested `cptr[cptr[int64]]`, and the opaque `cptr[demo_*]`/`cptr[PGconn]` handles
(which resolve to a wildcard `cptr[Unknown]`). No test or golden passes a
`cptr[A]` into a `cptr[B]` parameter with `A`, `B` distinct known-concrete
pointees, so the tightening newly-rejects **nothing** in the existing corpus. The
full FFI/pin + golden/conformance suite was re-run under LLVM-18 on the x86 CI box
(end-to-end codegen/runtime) as the no-regression gate.

## Consequences

- **No codegen/runtime change.** The runtime borrow (`zap_ffi_array_ptr`) and the
  lowering of a `with pin` with-head are untouched; this is front-end typing only.
  The `ffi_array` golden (which pins `array[f64]`/… and passes `p.ptr` to
  `cptr[cvoid]` externs) compiles and behaves identically — cvoid still sinks any
  typed pointer.
- **New value.** A mismatched C `extern` signature against a directly-pinned
  known-dtype array is now a compile error, not a silent interconversion; the
  opaque/decayed cases keep relying on the `extern` decl.
- **No `Pin[T]` generic handle.** The alternative — parameterising the `Pin`
  prelude struct to `Pin[T]` via the generic-struct/monomorphization machinery —
  would reach codegen (the `Pin` struct is a compiler intrinsic recognised in
  lowering) for a front-end-only need; rejected in favour of the scope-parallel
  dtype table, which keeps the change entirely in sema.
- **No rank / no strided surface.** Only the element dtype is read; the
  `(ptr, shape, strides)` surface for non-contiguous arrays stays deferred
  (#2237). A plain integer array index remains `Unknown` (rank deferred, #2293),
  so this does not depend on rank.

<!-- Core: assignable cptr refinement + cptr_pointee_compatible in
     crates/sema_types/src/lib.rs; pin-site dtype capture (pin arm) + scope-parallel
     pin_ptr_dtypes table (push/pop_scope, declare_kind, record/lookup helpers) +
     p.ptr Attr interception + dtype_scalar_ty in crates/sema/src/lib.rs.
     Characterizing tests: crates/sema/tests/typed_pin_ptr_2246.rs. Refines #544
     (decisions/runtime/544-ffi4-mem-lifetimes.md); precedent D-0067 fn_sigs_compatible. -->
