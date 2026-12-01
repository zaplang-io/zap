---
title: By-value @repr(c) aggregate C-ABI passing (SysV/AAPCS classification, #2225)
status: Proposed
issue: 2225
pr:
date: 2026-12-01
domain: runtime
supersedes:
superseded-by:
---

# By-value `@repr(c)` aggregate C-ABI passing (#2225)

**Status:** Proposed

Follow-up to FFI-3 (#543, [runtime/543-ffi-boundary-gc](543-ffi-boundary-gc.md)),
part of the C-FFI epic #539 (`docs/design/c-ffi.md` §4).

## Decision

A `@repr(c)` struct may cross an `extern "c"` boundary **by value** (as a
parameter or return), not only by pointer. Codegen classifies each by-value
aggregate per the platform C ABI and emits the coerced form the C side expects.

- **Classifier** (`zapc_ir_core::cabi`, host-unit-tested, no LLVM): maps a
  `@repr(c)` struct to a `CAbiArg` —
  - **x86-64 System V**: eightbyte classification (INTEGER / SSE, the merge rule,
    the 2-eightbyte cap). ≤16 bytes → register pieces (`CPiece`s: an integer or
    floating word plus its byte offset); >16 bytes → MEMORY (`Indirect { on_stack:
    true }`).
  - **aarch64 AAPCS**: an HFA/HVA (1–4 members, all the same floating type) → one
    SIMD register per member (checked first, so a 4-`double` 32-byte HFA stays in
    registers); a ≤16-byte non-HFA composite → 1–2 general registers; a larger
    composite → by hidden reference (`Indirect { on_stack: false }`).
  - A packed bitfield `@repr(c)` struct (I#173) is its single backing integer; a
    nested `@repr(c)` member (#2224) is flattened into the leaf set so the
    classification sees the whole tree.
- **Codegen** (`declare_extern_fn` / `emit_extern_abi_call`): an extern function's
  LLVM declaration uses the coerced parameter/return types with the matching
  `byval(T)` / `sret(T)` + `align` attributes; the call site loads each register
  piece from the aggregate's storage (or passes a `byval` / hidden-reference
  pointer, or an `sret` result slot) and reconstructs an aggregate result into a
  fresh slot the body then addresses by pointer. This mirrors what a C frontend
  (clang) emits — LLVM does **not** apply the C ABI to an aggregate that appears
  verbatim in a signature, so the frontend must coerce.
- **sema**: a by-value `@repr(c)` parameter/return is accepted (the FFI-3
  `ZAP5145` by-value rejection is lifted); a non-`@repr(c)` struct or a GC value
  is still rejected.
- **GC safety at the boundary**: a by-value aggregate argument is spilled to a
  **stack** copy in the GC-active region, in lowering, **before** the FFI-0
  `zap_entersyscall` bracket. Once the thread is BLOCKED the bracket permits a
  concurrent moving collection to relocate heap objects (§2.2 Rule 1), so the
  codegen coercion — which reads the aggregate's bytes — must read a non-moving
  location; a stack slot is never relocated and a `@repr(c)` aggregate is a GC
  leaf. A by-value return is reconstructed into a stack slot from register values
  / the `sret` stack slot, so the return path touches no heap in the blocked
  window either.

## Rationale

- **Why by-value could not land in FFI-3.** FFI-2's in-memory layout already
  matches the C ABI, and FFI-3 made extern calls work — but only passing a
  `@repr(c)` aggregate by *pointer*. By-*value* passing is a separate concern: the
  calling convention classifies each aggregate into registers vs memory, and
  codegen must emit the coerced register / `byval` / `sret` form. FFI-3 had no such
  classifier, so a by-value signature would mis-pass on at least one target; it
  shipped by-pointer-only with `ZAP5145` pointing here.
- **Classifier in `ir_core`, per-type, no register budget.** Keeping it out of the
  LLVM-linked codegen crate makes the subtle logic host-unit-testable (the walled
  garden for the eightbyte / HFA / boundary cases). It is *per type*: it emits the
  coerced word sequence and relies on LLVM's backend to assign those words to
  registers or spill them to the stack, which reproduces the ABI for the
  overwhelming majority of signatures. It does **not** implement the SysV
  "all-or-nothing" MEMORY demotion of a *mixed-class* aggregate under precise
  register pressure (many aggregate args); that rare case is a documented v1
  limitation of the Experimental C-FFI surface, not a silent claim of
  completeness.
- **Why the stack spill, not pinning.** The aggregate is passed by *value* (a
  copy), so the clean capture is a stack copy made while the thread is still
  GC-active; it needs no pin table entry and no root (stack is never relocated,
  the aggregate is a leaf). Reading the source heap object after `entersyscall`
  would race a concurrent evacuation — the exact hazard the bracket introduces.

## Consequences

- A `@repr(c)` struct can be an `extern "c"` parameter and return type directly,
  across both supported targets. By-pointer (`cptr[T]`) still works unchanged.
- Validation is codegen/ABI, **CI-only** (no local LLVM): the classifier is
  host-unit-tested (`zapc_ir_core::cabi` tests); sema accept/reject is host-tested
  (`crates/sema/tests/ffi_boundary_543.rs`); the lowering stack spill before the
  bracket is host-tested (`crates/ir/tests/ffi_boundary_543.rs`). The byte-level
  ABI is the `tests/golden/ffi_byval_abi` golden, which calls C reference shims
  (`zap_ffitest_pair_*` / `dvec` / `mix` / `big`) that take and return the
  aggregates by value across the all-int / mixed int+float / two-double / 24-byte
  (MEMORY+sret) shape matrix, run on the zap-ci LLVM-18 box under both collectors
  and both arches.
- Documented v1 limitation: register-exhaustion MEMORY demotion of a mixed-class
  aggregate under heavy aggregate-argument pressure (SysV) is not modelled; the
  C-FFI surface stays **Experimental** (STABILITY.md §1.5/§4).
- Out of scope / future: Windows x64 and other ABIs; `str`→`cstr` / slice
  marshalling and the handle/callback ergonomics (FFI-4/#544, FFI-6/#546).

See also epic #539, the design `docs/design/c-ffi.md` §4, the FFI-3 ADR
[runtime/543-ffi-boundary-gc](543-ffi-boundary-gc.md), the nested-layout
follow-up [lang/2224-nested-repr-c-inline-layout](../lang/2224-nested-repr-c-inline-layout.md),
and the FFI-0 P-handoff bracket [runtime/540-ffi0-p-handoff](540-ffi0-p-handoff.md).
