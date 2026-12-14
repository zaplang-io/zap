---
title: crypto asymmetric key management — generation, public-key derivation, password/DER loading, JWK export
status: Accepted
issue: 1951
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# crypto asymmetric key management (epic #1940, PR 3 — part 1)

The key-management half of the final `crypto` parity PR. Before this, a program
could only consume keys that came from outside it: there was no way to generate
a key, derive a public key from a private one, load a password-protected or
DER-encoded key, or read a key's JWK components back out.

## Surface shape — PEM-in / PEM-out free functions (maintainer decision)

The maintainer chose to keep the module's existing **free-function, PEM-in /
PEM-out** style (D-0126) rather than introduce typed `PrivateKey` / `PublicKey`
objects. New functions therefore take and return PEM / raw-component `bytes`,
expose no raw OpenSSL state, and compose with the existing signers and
verifiers. No new reference type is added.

RSA-OAEP, ECDH and X25519 remain out of scope per #774 (confirmed).

## Decisions

### Generation — private PKCS#8 PEM out

- `crypto.rsa_generate(bits=2048) -> bytes` — public exponent fixed at 65537
  (the universal default); `bits` is bounded to `[512, 16384]` (a weaker key is
  rejected, a larger one is impractical), and an out-of-range value raises
  `ValueError`.
- `crypto.ec_generate(curve) -> bytes` — `curve` is a name string
  (`"P-256"`/`"P-384"`/`"P-521"`/`"secp256k1"`), matching the vocabulary
  `key_info().curve` already uses, and encodes the named curve (not explicit
  parameters) so the PEM is interoperable.
- `crypto.ed25519_generate() -> bytes`, `crypto.ed448_generate() -> bytes`.

### Public-key derivation / normalization

- `crypto.public_key_pem(pem) -> bytes` — one family-agnostic function: a private
  key yields its public SubjectPublicKeyInfo PEM; a public PEM is normalized.

### Password / DER loading — normalize to PEM

All loaders return the module's lingua franca (an unencrypted PKCS#8 PEM for
private keys, an SPKI PEM for public keys), so the result feeds straight into the
existing functions. Loading **never prompts**: an empty password uses the
zero-returning callback, and a supplied password is fed through a copying
callback.

- `crypto.load_pem_private_key(data, password="") -> bytes`
- `crypto.load_der_private_key(data, password="") -> bytes` (PKCS#8, possibly
  encrypted, or a traditional SEC1/PKCS#1 DER)
- `crypto.load_der_public_key(data) -> bytes` (SPKI DER)
- `crypto.encrypt_pem_private_key(private_pem, password) -> bytes` — the inverse,
  an AES-256-CBC-encrypted PKCS#8 PEM (non-empty password required), so a program
  can produce a protected key and round-trip it.

### JWK-component export — `list[bytes]` / `bytes`

Big-endian integer components, mirroring `cryptography`'s `public_numbers()` /
`private_numbers()`:

- `crypto.rsa_public_numbers(pem) -> list[bytes]` → `[n, e]`
- `crypto.rsa_private_numbers(pem) -> list[bytes]` → `[n, e, d, p, q, dp, dq, qi]`
  (private key required)
- `crypto.ec_public_numbers(pem) -> list[bytes]` → `[x, y]` (fixed width per
  curve)
- `crypto.ec_private_value(pem) -> bytes` → `d` (private key required)
- `crypto.ed_public_bytes(pem) -> bytes`, `crypto.ed_private_bytes(pem) -> bytes`
  (raw Ed25519 / Ed448 key; private required for the seed)

The list results lower as a typed `list[bytes]`, so an element reads back as
`bytes` under subscript; each export round-trips through the matching
`*_key_pem` builder in the golden suite.

### Missing builders / verifier filled in

- `crypto.p384_private_key_pem(d)`, `crypto.p521_private_key_pem(d)` — the
  private-key builders that were `ZAP3003`, now built on a generic EC
  private-key helper (the parameterized form of the existing P-256 builder).
- `crypto.rsa_sha1_verify(pem_pubkey, data, sig) -> bool` — the verifier
  counterpart to the existing legacy `rsa_sha1_sign`.

## Errors

Every generation / loading / export / builder failure (bad key, wrong password,
inconsistent components, unsupported curve) raises the existing catchable
`ValueError`; no new exception id is introduced. The runtime additions live in
`crypto_jose.inc.c` (OpenSSL-backed) and reuse its established helpers.
