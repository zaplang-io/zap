---
title: KDF parity — dklen=None default (reject 0), added digest names, scrypt maxmem, HKDFExpand
status: Accepted
issue: 1949
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# key-derivation parity (epic #1940, PR 2)

Closes the `pbkdf2_hmac` / `scrypt` / HKDF gaps against Python's `hashlib` and
`cryptography`.

## Decisions

### `dklen`: `None`/omitted = native length; `0` is a `ValueError`

`crypto.pbkdf2_hmac(..., dklen=None)` (or an omitted `dklen`) derives the backing
hash's native digest length; an explicit `dklen == 0` raises `ValueError` ("key
length must be greater than 0"), matching CPython. This **supersedes the D-0132
`dklen == 0` ⇒ native sentinel**. Implementation: the lowering passes `i64::MIN`
as the "default" sentinel (a value no real byte length can take), so an explicit
`0` and the omitted default are distinguishable in the runtime without colliding
with a user-supplied negative length (which stays a `ValueError`).

### Added KDF digest names

`pbkdf2_hmac` and `hkdf` (and the new `hkdf_expand`) accept the full Python set:
`md5`, `sha1`, `sha224`, `sha256`, `sha384`, `sha512`, `sha3_256`, `sha512_256`,
`blake2b`, with ASCII case-folding (`"SHA256"` resolves as `sha256`). `md5` is
permitted because Python's `hashlib.pbkdf2_hmac` / HKDF accept it — a caller
choosing a KDF digest already owns that choice; it is documented, not blocked.

### `scrypt` gains a `maxmem` keyword

`crypto.scrypt(password, salt, n, r, p, dklen=64, maxmem=0)` mirrors
`hashlib.scrypt`. `maxmem` is the memory-cost ceiling in bytes: `0` selects
OpenSSL's default (~32 MiB); a positive value raises or lowers it. A cost over
the cap, or a negative `maxmem`, raises `ValueError`. Because `maxmem` follows
`dklen`, `dklen` became an interior optional and carries a `SeamDefault` of 64 so
`scrypt(pw, s, n, r, p, maxmem=...)` still binds.

### `HKDFExpand` as `crypto.hkdf_expand`

`crypto.hkdf_expand(hash_name, prk, length, info="")` runs only the RFC 5869
expand step from an already-extracted PRK, mirroring `cryptography`'s
`HKDFExpand` (vs `crypto.hkdf`, which extracts-and-expands). `length` must be in
`1..=255*HashLen`.

## Tests

`tests/golden/crypto_pr2_kdf.zap` (RFC 5869 expand cases 1 and 3; CPython
`pbkdf2_hmac` KATs for the added digests; RFC 7914 scrypt Test Vector 2 via
`maxmem`; the too-small/negative `maxmem` errors). The `dklen == 0` `ValueError`
and the `None` default are in the `crypto_pbkdf2` case of `tests/golden/crypto.zap`.
