---
title: Streaming HMAC handle is a distinct opaque type, not plain bytes
status: Accepted
issue: 1942
pr:
date: 2026-11-30
domain: stdlib
supersedes:
superseded-by:
---

# Streaming HMAC context handle is an opaque, non-forgeable type

**Status:** Accepted.

## Decision

`crypto.hmac_new(hash_name, key)` returns a **distinct opaque handle type**, not
`bytes`:

- The handle has its own resolved type (`Ty::CryptoCtx(CryptoCtxKind::Hmac)`),
  parameterized by a context *kind* so an HMAC context is a different type from a
  (future) streaming-hash context (#1934) — one mechanism, kinds kept distinct.
- Nothing is assignable to the handle except an identical handle (and the
  `Unknown`/`py` wildcards), so passing a `bytes`, `str`, `int`, hash handle, or
  any other value to `crypto.hmac_update` / `hmac_digest` / `hmac_hexdigest` is a
  **compile error** (`ZAP4024`). Previously `hmac_update` inferred its handle
  argument without checking it and `hmac_digest`/`hmac_hexdigest` checked only
  the argument count, so any value was accepted and the runtime cast the raw
  payload straight to its 360-byte `zap_hmac_ctx` and read out of bounds.
- The handle exposes **no** `bytes`/`str` operations and bridges to **no** AST
  annotation (`Ty::to_ast_type` returns `None`): it cannot be indexed, sliced,
  concatenated, decoded, or rendered (`str`/`repr`/`ascii`/f-strings reject it
  via the Display allow-list, and `print` — otherwise permissive — rejects it
  explicitly). Because the raw context buffer stores the key (`key XOR opad`)
  inline, this is what stops an ordinary `bytes` operation (or `print(h)`) from
  reading the key back out.
- The four streaming-HMAC functions gain `seam_sigs.rs` rows
  (`hmac_new(hash_name, key)`, `hmac_update(h, data)`, `hmac_hexdigest(h)`,
  `hmac_digest(h)`), so the context argument binds by keyword and a misspelled
  keyword is rejected (D-0213) — and a forged value passed *by keyword* still
  reorders into the handle slot and is type-checked.

The fix is type-system only: lowering/runtime are unchanged (the handle value is
still the context pointer the runtime calls take). The key inevitably lives in
the context in memory (as it must, to compute the MAC, exactly like Python's
`hmac.HMAC`); the guarantee is that the *public surface* can neither forge a
context nor read the key out of the handle.

## Rationale

Two options were considered for making the handle safe:

1. **Opaque type at the checker (chosen).** A distinct, non-forgeable reference
   type rejects every misuse at compile time and is fully host-testable (no
   LLVM). It directly satisfies the issue's acceptance (reject each wrong
   argument type, positional and keyword; the handle is unusable where `bytes`
   is expected) and the `print` leak is closed by making the opaque handle
   non-renderable — stronger than Python, which prints `<hmac.HMAC object>`.
2. **Re-represent the handle at the IR/runtime level** (a new `ir_core::Ty`, a
   wrapper object rendered as `<hmac context>`). Rejected for this issue: it is a
   larger codegen/runtime change, validated only on the LLVM CI, for no
   additional *type-safety* guarantee — the opaque checker type already forbids
   every way to extract the key. An opaque *render* (vs. a compile error on
   `print(h)`) is a possible future nicety that belongs with the shared
   hash-handle mechanism (#1934), not here.

Rejecting `print(h)` rather than printing a placeholder is the conservative
security choice and keeps the fix in the checker; a handle is opaque, so "cannot
inspect it, including by printing" is consistent.

## Consequences

- A forged or mistyped HMAC context, and any attempt to read the key out of a
  handle, is now a compile error — the memory-safety over-read and the key
  disclosure in #1942 are both closed at the type level.
- The `CryptoCtxKind` seam means #1934 (streaming-hash handle, same root cause)
  is a one-kind extension (`CryptoCtxKind::Hash`) that reuses this exact
  mechanism; this PR deliberately does **not** touch the hash handle.
- `copy()` of a handle remains #1947; aliasing (`auto h2 = h`) is unchanged
  (both name the same context, as in Python).
- A handle cannot appear as a generic type argument (it does not bridge to an
  AST type); it is used through `auto` bindings and the HMAC functions, which
  need no AST form.
