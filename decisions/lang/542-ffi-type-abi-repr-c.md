---
title: C FFI type & ABI mapping + @repr(c) (FFI-2)
status: Proposed
issue: 542
pr:
date: 2026-12-01
domain: lang
supersedes:
superseded-by:
---

# C FFI type & ABI mapping + `@repr(c)` (FFI-2)

**Status:** Proposed

FFI-2 of the C-FFI epic #539 (design `docs/design/c-ffi.md` §4). Builds on the
FFI-1 (#541) surface syntax: it gives the FFI **type vocabulary** real meaning in
the type system and implements the **`@repr(c)`** C-ABI struct layout. It does
**not** make an `extern` block callable — the call boundary + GC pinning are
FFI-3 (#543). Prereqs (unsigned ints D-0019, value structs I#75, C bitfields
I#173) all landed.

## Decision

### 1. FFI type vocabulary

Resolvable as ordinary type expressions anywhere (plain declarations, `extern "c":`
signatures):

- **`c_*` platform-width aliases** resolve directly to the matching fixed-width
  scalar — they introduce **no** new type identity: `c_int → int32`,
  `c_long → int64`, `c_size → usize`, `c_char → int8`. This is the LP64 model of
  the supported targets (x86-64 SysV / aarch64 AAPCS, Linux + macOS).
- **`cptr[T]`, `cstr`, `cvoid`** are new, **distinct** sema types
  (`Ty::CPtr(Box<Ty>)`, `Ty::CStr`, `Ty::CVoid`): a raw `T*`, a `const char*`, and
  C `void`. `cptr[cvoid]` is `void*`. They take part in **no implicit conversion**
  (only an identical `cptr[T]` is assignable, via the `from == to` fast path;
  every cross-type pair falls through to `false`), so a Zap GC reference can never
  silently flow to/from a C pointer. `cptr[T]` requires **exactly one** pointee
  type (a bare `cptr`, or one with >1 argument, is `ZAP4098`); an unknown pointee
  (`cptr[PGconn]` for an opaque C handle) resolves permissively to `cptr[Unknown]`.
- At the IR level all three lower to **one** raw `zapc_ir_core::Ty::CPtr`
  (physically the LLVM opaque `ptr`, the pointee erased — C pointers are untyped
  at the ABI). `Ty::CPtr` is **excluded from `Ty::is_ptr`**, so the precise moving
  collector never traces it: a C pointer addresses non-Zap memory (C's `malloc`
  arena, a borrowed/pinned payload, a C-owned handle), and tracing it would misread
  foreign memory as Zap objects. A C pointer is therefore **not** storable in a Zap
  GC collection (`list`/`dict`/`set`/channel) — it would sit in a traced slot — and
  that is an IR-lowering rejection.

### 2. `@repr(c)` C-ABI struct layout

- `@repr(c)` on a `struct` makes it a **C-ABI value aggregate**: fields are emitted
  in **declared order** as a normal **non-packed** LLVM struct, so the target
  datalayout supplies the natural C alignment/padding. **LLVM's default aggregate
  layout IS the platform C ABI** on x86-64 SysV / aarch64 AAPCS, so there is **no
  hand-rolled padding codegen** — the flag's job is only to (a) pin declared field
  order and (b) make the struct a value aggregate (`is_value`), whether or not it
  was *also* written `value struct`. The §3 example (`@repr(c) struct Timespec:`)
  is a plain struct; `@repr(c)` itself confers the value-aggregate representation
  (a plain reference struct, D-0023, has a heap header + unspecified layout and is
  unsuitable for C).
- **Field-type policy (ZAP5144).** Every field must be a C-ABI type: a fixed-width
  integer (`int8/16/32/64`, `uint8/16/32/64`), a `c_*` alias, `float32`/`float64`,
  `bool`, `char`, or a raw pointer (`cptr[T]`/`cstr`). A **GC reference** (`str`,
  `bytes`, `list`/`dict`/`set`, `Optional[...]`, a tuple, a class instance) is
  rejected — this keeps the aggregate a **collector leaf**, consistent with the
  GC-transparent `Ty::CPtr`. A `cvoid` field (no storage) is rejected (use
  `cptr[cvoid]`).
- **Bitfields** reuse the I#173 C-style bitfield machinery unchanged: a
  `@repr(c) value struct` whose every field has a `: N` width lowers to a single
  packed backing integer (no pointers — already a GC leaf and a C bitfield unit).
- `@repr(...)` takes exactly one representation keyword, and the only one supported
  is `c` (a missing / non-`c` / keyword / extra argument is `ZAP5143`; `@repr(packed)`
  and other reprs are reserved). It applies to a `struct`, not a function/enum
  (`ZAP5047`).

### Nested `@repr(c)` struct fields — split to a follow-up

A **nested** `@repr(c)`-struct-in-struct is a valid C concept, but a value-struct
field is physically stored **as a pointer** (D-0051, for copy semantics), which is
**wrong** for a C struct that embeds the nested bytes **inline**. Correct nested
layout needs inline-aggregate field codegen (embed the nested struct TYPE as a
by-value member + GEP-based access), which is beyond the pointer-based value-struct
field machinery. To avoid a silent miscompile, FFI-2 **rejects a struct-typed field**
in a `@repr(c)` struct now (`ZAP5144`, with a message pointing at the follow-up).
The inline-nested layout is tracked as follow-up **#2224** under epic #539.

## Rationale

- **`c_*` as aliases, not new types.** The `c_*` names are *spellings* of the
  platform widths, not distinct types — modelling them as new `Ty` would force a
  signed/unsigned/width story they don't have. `usize` already exists as the
  canonical pointer-width unsigned (D-0019), so `c_size` maps straight to it.
- **`cptr`/`cstr`/`cvoid` as distinct types + one GC-transparent IR pointer.** The
  design doc mandates a *raw, non-GC pointer* (§4). A distinct sema type gives
  boundary type-safety (no implicit Zap↔C pointer conversion) and a diagnosable
  name; the single `Ty::CPtr` excluded from `is_ptr` is the minimal, correct GC
  story — physically a `ptr`, invisible to the collector — so a `@repr(c)` struct
  with C-pointer fields stays a leaf. Erasing them to the GC `Ptr` instead would
  plant a latent trace-of-foreign-memory crash on exactly the struct FFI-2 must lay
  out and test.
- **Lean on LLVM's datalayout for `@repr(c)` padding.** Codegen already builds a
  non-packed struct `struct_type(fields, false)`, whose layout on the supported
  ABIs is the C layout — so the layout guarantee is a *contract + validation* layer,
  not new padding codegen. This is the smallest change that is also correct, and it
  reuses the existing value-struct inline/register/sret ABI (D-0051/D-0067) for the
  by-value pass.
- **Keep the aggregate a collector leaf.** The field-type policy (no GC references)
  + GC-transparent `Ty::CPtr` means a `@repr(c)` struct never holds a traced
  pointer, so the precise collector treats it as a leaf (`struct_has_ptr == false`)
  — the invariant FFI-3's pinning contract builds on.
- **Split nested inline layout.** It is the one piece needing genuinely new codegen
  (inline aggregate fields) that cannot be validated without on-hardware LLVM;
  rejecting it now (rather than miscompiling) keeps FFI-2 a correct, testable,
  reviewable PR, and the flat case covers the overwhelming majority of real C
  structs and every padding/alignment case.

## Consequences

- New sema types `Ty::CPtr`/`Ty::CStr`/`Ty::CVoid`; new IR type
  `zapc_ir_core::Ty::CPtr` (GC-transparent). New diagnostics `ZAP4098` (malformed
  `cptr`), `ZAP5143` (malformed `@repr`), `ZAP5144` (non-C field in a `@repr(c)`
  struct). `@repr` is now a built-in struct decorator (distinct from the `repr()`
  builtin function). `StructLayout` carries a `repr_c` flag.
- Sema now **resolves** `extern "c":` signature types (so FFI types get meaning +
  diagnostics there) without binding the functions callable — the call boundary
  stays FFI-3.
- **Target scope.** The "LLVM default layout == C ABI" assumption holds for x86-64
  SysV / aarch64 AAPCS only; other ABIs (e.g. Windows LLP64, where C `long` is
  32-bit) are out of scope / future, as is the whole C-FFI surface's **Experimental**
  status (STABILITY.md §1.5/§4).
- **Testing.** Front-end resolution, the field-type policy, and the IR layout
  plumbing (declared order, `repr_c`/`is_value`, GC-transparent `cptr` field) are
  host-tested (`crates/sema/tests/ffi_type_vocab_542.rs`,
  `crates/ir/tests/repr_c_layout_542.rs`). The end-to-end byte layout — mixed-width
  padding, a float field, bitfields, pass-by-value — is the `repr_c_layout` golden,
  CI-verified (local LLVM is down). Numeric `sizeof`/`offsetof` readouts need either
  the FFI-3 call boundary or a `size_of`/`offset_of` surface (not in FFI-2); the GC
  descriptor already computes offsets from the LLVM target data, so the layout is
  exercised, just not printed as raw bytes.
- FFI-3 (#543) lowers an `extern` call to the boundary transition and pins the
  payloads; it builds on these types and the `@repr(c)` leaf invariant.

See also epic #539, the design `docs/design/c-ffi.md` §4, the FFI-1 ADR
[lang/541-extern-link-syntax](541-extern-link-syntax.md), unsigned ints
(#552/D-0019), value structs (D-0051), and C bitfields (D-0068/I#173).
