---
title: Nested @repr(c) inline aggregate layout + GEP field access (#2224)
status: Proposed
issue: 2224
pr:
date: 2026-12-01
domain: lang
supersedes:
superseded-by:
---

# Nested `@repr(c)` inline aggregate layout + GEP field access (#2224)

**Status:** Proposed

Follow-up to FFI-2 (#542, [lang/542-ffi-type-abi-repr-c](542-ffi-type-abi-repr-c.md)),
part of the C-FFI epic #539 (`docs/design/c-ffi.md` §4).

## Decision

A `@repr(c)` struct field whose type is **itself a `@repr(c)` struct** is laid out
**inline** — the nested struct's bytes sit at the field's offset, a by-value LLVM
struct member, not a pointer — so Zap and C agree on the aggregate's bytes.

Concretely:

- **sema** (`non_c_abi_field_reason`): a field whose named type is a `@repr(c)`
  struct is now an allowed C-ABI field (the FFI-2 `ZAP5144` "tracked follow-up"
  rejection is removed). A non-`@repr(c)` struct/enum/interface field is still
  rejected (`ZAP5144`). A `@repr(c)` struct that contains itself by value, directly
  or through a chain of `@repr(c)` fields, is rejected (`ZAP5001`) —
  `check_value_struct_recursion` now treats a `@repr(c)` struct as an inline
  aggregate node even when it is not written `value struct` (`is_value == false`).
- **codegen** (`build_struct_type`): a `@repr(c)` parent embeds a `@repr(c)`
  `Ty::Struct(fsid)` field as the nested LLVM struct **type** (built first, by a
  memoized recursion over the type edges, so declaration order in source does not
  matter and a shared nested type is built once), not the opaque `ptr` that
  `basic()` gives. `FieldGet` on such a field yields the interior sub-struct
  address (a GEP, **no load**); `FieldSet` copies the nested bytes (an aggregate
  load+store, i.e. a sized memcpy at natural alignment), not an 8-byte pointer.
- The nested aggregate stays a **collector leaf**: a `@repr(c)` struct holds no GC
  references (FFI-2 field policy), so an inline `@repr(c)` member adds none. Its GC
  type descriptor and `struct_has_ptr` are forced leaf, overriding the generic
  `Ty::Struct(_).is_ptr() == true` that would otherwise mis-mark the inline member
  as a traced pointer.

Within-Zap by-value **register/sret** passing of a nested aggregate is left as the
ordinary heap/by-pointer value-struct representation (the parent keeps
`inline == false` because it has a value-aggregate field, D-0051): the layout C
sees through a pointer is correct, and expanding the by-value register ABI to
nested aggregates overlaps #2225's by-value C-ABI classification work, so it is not
done here.

## Rationale

- **Why nested could not ride the FFI-2 flat path.** A `value struct` field is
  physically stored **as a pointer** (D-0051, so a shallow copy preserves value
  semantics). C embeds a nested struct's bytes **inline** at the member's offset. A
  pointer-stored nested field hands C an 8-byte pointer where it expects the nested
  struct's bytes — wrong offsets / garbage, a silent miscompile. FFI-2 therefore
  rejected it (`ZAP5144`) rather than ship that; #2224 is the genuinely new
  inline-aggregate field codegen.
- **Interior-pointer GC safety.** `FieldGet` of an inline member is an *interior*
  pointer into the parent. It is never held across a safepoint as a bare interior
  pointer: an inline `@repr(c)` member is a value aggregate, so an lvalue read
  (`auto i = o.inner`) copies it to a fresh base-pointed allocation (the D-0051
  value-copy discipline), and a sub-field read (`o.inner.x`) consumes the interior
  pointer immediately. The parent `@repr(c)` object is a GC **leaf** that the
  collector never traces into; the on-hardware goldens validate this under both
  collectors (ASan lane added in FFI-9, #549).
- **Why keep the heap/by-pointer representation (not expand inline register
  passing).** The inline-register value-struct ABI (D-0051) deliberately excludes a
  struct with a value-aggregate field. Making a nested `@repr(c)` parent
  register-passed would extend that ABI to nested aggregates — the same aggregate
  register classification that #2225 (by-value C-ABI passing) must build and
  validate per target. Doing only the **layout** here keeps #2224 the minimal,
  correct, reviewable change: C reading the struct through a pointer sees the right
  bytes, which is what nested `@repr(c)` is for.
- **Verification mechanism — reuse the FFI-3 boundary + a C shim, not a new
  `size_of`/`offset_of` surface.** The orchestrator reserved this choice; we took
  option (a). A new compile-time `size_of[T]()`/`offset_of[T]()` builtin is new
  language surface (naming, generality beyond FFI, its own ADR) and is not needed
  here. The `repr_c_nested` golden pins the C-ABI `sizeof`/`offsetof` of the
  equivalent C struct via test-only C shims (`zap_ffitest_nested_*`) and proves
  inline field access end-to-end Zap-side. (There is no v1 way to hand a
  Zap-constructed `@repr(c)` value's address to C — `pin` is buffer-only
  [`ZAP5146`], and a `cptr[T]` only arrives *from* C — so byte-identical cross-ABI
  **arg/return** equality is asserted with by-value passing in #2225.)

## Consequences

- Nested `@repr(c)` C structs (the common `struct { struct inner; … }` shape) are
  expressible and their fields are readable/writable with correct C layout. The C
  linked-list shape stays a pointer back-edge (`cptr[Node]`), unaffected.
- `ZAP5144` no longer fires for a `@repr(c)` member; `ZAP5001` now also guards
  `@repr(c)` self-containment. The `ZAP5001` message is reworded to cover both a
  `value struct` (use a reference struct) and a `@repr(c)` struct (use `cptr[...]`).
- Validation is **codegen/CI-only** (no local LLVM): host tests pin the sema policy
  (`crates/sema/tests/ffi_type_vocab_542.rs`) and the lowering shape — the nested
  field lowers as `Ty::Struct(fsid)`, not `Ptr`
  (`crates/ir/tests/repr_c_layout_542.rs`). The end-to-end byte behaviour is the
  `tests/golden/repr_c_nested` golden, run on the zap-ci LLVM-18 box under both
  collectors (ASan lane added in FFI-9, #549).
- Out of scope / follow-ups: by-value `@repr(c)` aggregate C-ABI passing (#2225);
  `cstr`/slice marshalling and handle ergonomics (FFI-4/#544). The C-FFI surface
  stays **Experimental** (STABILITY.md §1.5/§4).

See also epic #539, the design `docs/design/c-ffi.md` §4, the FFI-2 ADR
[lang/542-ffi-type-abi-repr-c](542-ffi-type-abi-repr-c.md), the FFI-3 ADR
[runtime/543-ffi-boundary-gc](../runtime/543-ffi-boundary-gc.md), value structs
(D-0051), and the moving-collector mark-in-place carve-out (#120).
