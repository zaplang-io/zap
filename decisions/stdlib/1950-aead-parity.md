---
title: AEAD parity — AES-128/192-GCM, wide GCM nonces, generate_key, and crypto.InvalidTag
status: Accepted
issue: 1950
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# AEAD parity (epic #1940, PR 2)

Widens the GCM surface against `cryptography`'s `AESGCM` / `ChaCha20Poly1305`.
D-0135 fixed 32-byte keys and 12-byte nonces; this brings the remaining rows
into scope (the maintainer's decision; AESCCM / AESGCMSIV / AESSIV / Fernet stay
out of scope).

## Decisions

### AES-GCM accepts 128/192/256-bit keys and 8..128-byte nonces

`crypto.aes256gcm_encrypt` / `_decrypt` select AES-128/192/256-GCM from the key
length (16/24/32 bytes) and accept any nonce in the 8..128-byte range
`cryptography` allows (the nonce length is passed to `EVP_CTRL_AEAD_SET_IVLEN`).
The function name keeps its `aes256gcm` spelling for source compatibility; it is
the generic AES-GCM entry point. `ChaCha20Poly1305` stays strict at a 32-byte
key and 12-byte nonce (as `cryptography` fixes it). A bad key or nonce length is
a plain `ValueError`.

### `generate_key` as free functions

Python's classmethods become `crypto.aesgcm_generate_key(bit_length)` (128/192/256
→ a 16/24/32-byte CSPRNG key; a bad `bit_length` is a `ValueError`) and
`crypto.chacha20poly1305_generate_key()` (a 32-byte key). Zap has no `AESGCM`
class to hang a classmethod on, so free functions in `crypto` are the natural
spelling.

### A distinct `crypto.InvalidTag` exception

An AEAD **authentication failure** (tampered ciphertext/AAD/nonce, or a wrong
key) raises `crypto.InvalidTag`, a subclass of `ValueError` — so a pre-existing
`except ValueError` keeps catching a decrypt failure, while `except
crypto.InvalidTag` distinguishes it from a bad key/nonce **length**, which stays
a plain `ValueError`. This mirrors `cryptography.exceptions.InvalidTag` (which is
a bare `Exception` there; Zap groups it under `ValueError` like the other
module-qualified value faults `linalg.LinAlgError` / `RegexError`). Runtime id 47,
spelled `crypto.InvalidTag` in source.

## Compatibility note

The `crypto_aead` golden's "bad nonce" negative case used a 10-byte nonce, which
is now **valid** under the 8..128-byte range; it was changed to a 7-byte nonce
(just below the minimum). All positive KAT round-trips (32-byte key, 12-byte
nonce) are unchanged. Authentication-failure cases catch `ValueError`, which
still catches the new `crypto.InvalidTag`.

## Tests

`tests/golden/crypto_pr2_aead.zap` (McGrew/NIST GCM zero tags for 128/192/256,
the McGrew AES-128-GCM Test Case 4 and its round-trip, wide-nonce round-trips, an
8-byte-nonce KAT, key/nonce length `ValueError`s, `generate_key`, and the
`crypto.InvalidTag`-vs-`ValueError` distinction) — vectors generated with
OpenSSL's EVP (the runtime's backend). The `except crypto.InvalidTag` handler is
also type-checked in `crates/sema/tests/crypto_pr2_handles.rs`.
