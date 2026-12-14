---
title: a Python-parity `hmac` module (OpenSSL-backed streaming handle + compare_digest)
status: Accepted
issue: 1947
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# `hmac` module (epic #1940, PR 2)

Python's `hmac` surface, as a new compiler-known module distinct from the
self-contained `crypto.hmac_*` functions (#1942):

```
hmac.new(key, msg=None, digestmod) -> HMAC handle
hmac.digest(key, msg, digest) -> bytes
hmac.compare_digest(a, b) -> bool
h.update(data); h.digest() -> bytes; h.hexdigest() -> str; h.copy() -> handle
h.name -> str ("hmac-<algo>"); h.digest_size -> int; h.block_size -> int
```

## Decisions

### A new `hmac` module, not an extension of `crypto.hmac_*`

The existing `crypto.hmac_new(hash_name, key)` keeps the reverse of Python's
argument order and is limited to the self-contained SHA-1/SHA-2 core. A new
`hmac` module gives Python's exact spelling and argument order, so ported code
reads unchanged. The two coexist; the self-contained handle (`CryptoCtxKind::Hmac`)
and the `hmac` handle (`CryptoCtxKind::HmacEvp`) are **distinct opaque types** —
neither converts to the other, to `bytes`, or to a hash handle.

### The handle is OpenSSL EVP_MAC-backed, freed by a GC finalizer

Full `digestmod` parity (`md5`, `sha1`, `sha224`, `sha256`, `sha384`, `sha512`,
`sha3_256`, `sha512_256`, `blake2b`, plus ASCII case-folding so `"SHA256"`
resolves) requires OpenSSL, because the self-contained core has no SHA-3 /
BLAKE2 / SHA-512-256. Zap otherwise exposes OpenSSL streaming handles only
inside a `with` scope (so the `EVP_MD_CTX` is freed deterministically on exit);
a non-scoped `hmac.new()` handle would leak. The maintainer chose to back the
handle with an `EVP_MAC_CTX` freed by `zap_gc_register_finalizer` — the same
mechanism `ffi.on_finalize` uses, so no `with` block is required and the Python
shape is preserved. `digest`/`hexdigest`/`copy` duplicate the context
(`EVP_MAC_CTX_dup`), so finalize is non-destructive and `copy()` is independent.
The digest name is stored inline (never a heap `ZapStr`), so the GC-bytes handle
holds only the out-of-heap context pointer the collector skips.

### `compare_digest` is strict; `constant_time_eq` stays lenient

`hmac.compare_digest(a, b)` matches Python: both operands must be the same
category — both `str` or both bytes-like — else a mixed call is a compile-time
`ZAP4024` (Python's `TypeError`), and a `str` operand with a non-ASCII byte is a
runtime `TypeError`. The pre-existing `crypto.constant_time_eq` keeps its lenient
D-0131 behavior (mixed `str`/`bytes` accepted, compared as UTF-8 bytes) — the two
are deliberately different tools.

## Tests

`tests/golden/crypto_pr2_hmac.zap` (RFC 4231 + RFC 2202 vectors and a
Python-generated vector for every digestmod, one-shot and streaming, copy
independence, non-destructive finalize, handle attributes); kwarg binding in
`crates/sema/tests/seam_kwargs.rs`; the handle type-system contracts (methods,
read-only attributes, type distinctness) in
`crates/sema/tests/crypto_pr2_handles.rs`.
