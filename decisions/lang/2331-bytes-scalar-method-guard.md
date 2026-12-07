---
title: Unknown method on a bytes / scalar value is a located sema error
status: Accepted
issue: 2331
pr:
date: 2026-12-04
domain: lang
supersedes:
superseded-by:
---

# Unknown method on a `bytes` / scalar value is a located sema error

**Status:** Accepted

## Decision

A method call on a `bytes` value — and on an intrinsic scalar / float / `bool` /
`char` value — for a method the type does not define is a **located sema error**
(`ZAP4080`) at the call site, not a loose `Unknown` that only surfaces later as
the opaque `ZAP6001: method call on a non-struct value` in IR lowering.

- **`bytes`** exposes only `hex` / `view` / `translate` (and the capability
  dunders, below). Every other name — above all the Python `b.decode()` habit —
  is rejected. The message names the blessed `bytes` → `str` decode path,
  `str(b, "utf-8")` ([`lang/1459-str-bytes-decode`](1459-str-bytes-decode.md)),
  so the fix is one hop away.
- **Intrinsic scalars** (the numeric widths, `bool`, `char`, the untyped numeric
  literals) expose no arbitrary methods, so `(5).bit_length()` and friends are
  rejected the same way.
- **The intrinsic capability dunders** `__hash__` / `__eq__` / `__cmp__`
  (D-0139) are the one exception: IR lowers them on an intrinsic receiver
  (I#820), and a hand-written struct dunder names them on its scalar / `str` /
  `bytes` fields, so they stay accepted.

`bytes.decode([encoding])` as a Python-parity alias for `str(b, encoding)` is
**explicitly not adopted**; decode is spelled `str(b, "utf-8")`.

## Rationale

This restores the walled-garden invariant established by the tuple-method guard
([`#2059`](../../crates/ir/src/lower/pyinterop.rs)): **sema must not accept a
method call that lowering cannot lower.** `bytes` was the one byte-family
receiver without the guard its siblings already had — `str`, `bytearray`, and
`bytesview` all reject an unknown method with `ZAP4080`. Scalars/floats had no
guard at all. An accepted-but-unlowerable call produced a confusing
codegen-stage `ZAP6001` with no source location instead of a precise message at
the typo, and (for the real zlib golden that surfaced this) only failed the
merge-queue codegen legs, not host CI.

Rejected alternatives:

- **Add `bytes.decode([encoding])` as a real alias.** Zap already has one
  blessed, explicit decode spelling (`str(b, encoding)`); a second method-style
  spelling would be redundant surface with its own sema + lowering + `seam_sigs`
  cost, and would re-introduce the `encode`/`decode` asymmetry the explicit
  `str(bytes, …)` / `bytes(str)` forms were chosen to avoid. Reject-with-guidance
  keeps one obvious way.
- **Leave the capability dunders rejected too (like `str`'s arm).** Lowering
  genuinely lowers `__hash__`/`__eq__`/`__cmp__` on an intrinsic receiver, and
  hand-written struct dunders rely on it, so rejecting them would remove a
  supported capability. They stay on the loose path.

## Consequences

- `b"hi".decode()`, `(5).bit_length()`, `(3.5).is_integer()`, etc. now fail in
  sema with a located `ZAP4080` instead of lowering with `ZAP6001`.
- Generic code is unaffected: a `[T: Comparable]` body that calls `a.__cmp__(b)`
  is typed against the interface bound (not a concrete scalar), and the
  intrinsic-dunder lowering path it monomorphizes to is untouched.
- `bytearray` was already guarded (`check_bytearray_method`); only `bytes` and
  the scalars needed the new arm. Container receivers (`set`/`dict`/`heap`/…)
  are intercepted by their own method paths before the `ZAP6001` trap and are
  out of scope.
- Sibling guards to keep in step: the tuple `ZAP4065` arm (#2059) and the
  `str` / `bytearray` / `bytesview` `ZAP4080` arms all share this invariant.
