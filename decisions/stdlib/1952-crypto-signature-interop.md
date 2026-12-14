---
title: crypto signature interop — RSA-PSS salt length, DER-encoded ECDSA, secp256k1 / Ed448 / SHA-224
status: Accepted
issue: 1952
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# crypto signature interop (epic #1940, PR 3 — part 2)

The signature-interop half of the final `crypto` parity PR. This is the
design-bearing issue; the maintainer's decisions are recorded here. It **amends
D-0126** (which chose never to expose DER) in one narrow way, below.

## Decisions (maintainer)

### RSA-PSS salt length — `salt_length` on sign, auto-detect on verify

- Signing keeps the JOSE **DIGEST** salt as the default (D-0133), so every
  existing 2-argument call and the goldens are unchanged. The three PSS signers
  (and the new SHA-224 one) gain an optional trailing `salt_length` argument:
  `crypto.rsa_pss_sha256_sign(pem_key, data, salt_length=crypto.PSS_SALT_DIGEST)`.
- The selector is a pair of module constants: `crypto.PSS_SALT_DIGEST` (= 0, the
  default) and `crypto.PSS_SALT_MAX` (= 1). These are stable Zap-level codes; the
  runtime maps them to `RSA_PSS_SALTLEN_DIGEST` / `RSA_PSS_SALTLEN_MAX`, so the
  OpenSSL sentinels never leak into the language ABI. Any other code raises
  `ValueError`.
- Verification now **auto-detects** the salt length (`RSA_PSS_SALTLEN_AUTO`),
  recovering it from the signature. This is strictly more permissive than the
  former DIGEST-only check — every existing JOSE signature still verifies, and a
  maximum-salt signature (as produced by the `cryptography` documentation
  examples and `openssl ... rsa_pss_saltlen:max`) now verifies too. Hash binding
  is unaffected: a signature made under one hash still does not verify under
  another.

### DER-encoded ECDSA — explicit converter helpers (D-0126 amended)

D-0126 chose never to expose DER on the sign/verify path. That path is
**unchanged**: `p256_sha256_*` and friends stay JOSE fixed-width `r||s`. DER is
surfaced only through two new explicit helpers, so interoperating with OpenSSL /
TLS / X.509 / WebAuthn signatures is opt-in and never changes the wire contract
of the signing functions:

- `crypto.ecdsa_der_to_rs(der, curve) -> bytes` — DER ECDSA-Sig-Value →
  fixed-width `r||s` (the DER must be fully consumed; a value too large for the
  curve raises).
- `crypto.ecdsa_rs_to_der(rs, curve) -> bytes` — the inverse.

`curve` is a name string, giving the coordinate width. **D-0126 is amended to:
"DER is never exposed on the sign/verify path; it is available only through the
explicit `ecdsa_*_der` conversion helpers and the DER key-loading functions."**
(Maintainer sign-off given in-session.)

### Additional curve / hash pairs — all three added

The maintainer chose to add all three gaps:

- **secp256k1** (ES256K, SHA-256): `secp256k1_sha256_sign` / `_verify`,
  `secp256k1_public_key_pem(x, y)`, `secp256k1_private_key_pem(d)`, and
  `ec_generate("secp256k1")`. JOSE 64-byte `r||s`, same validated path as the
  NIST curves.
- **Ed448**: `ed448_sign` / `_verify` (114-byte signatures),
  `ed448_public_key_pem(x)` / `ed448_private_key_pem(d)` (57-byte raw keys),
  `ed448_generate`.
- **SHA-224 for RSA**: `rsa_sha224_sign` / `_verify` (PKCS#1 v1.5) and
  `rsa_pss_sha224_sign` / `_verify` (PSS, with the same `salt_length`), completing
  the SHA-2 family for RSA signatures. (ECDSA over a SHA-224-paired curve such as
  P-224 is not added — P-224 is not a supported curve.)

### `key_info` now recognizes the new key families

So that generated / loaded secp256k1 and Ed448 keys are introspectable,
`key_info` reports secp256k1 as `kind == "EC"`, `curve == "secp256k1"`, and Ed448
as `kind == "Ed448"`. This is a deliberate behavior change: secp256k1 used to be
rejected by `key_info`'s validating gate (#1944), because no signer could use it;
now one can, so it is accepted. `crypto_key_loading_1944.zap` is updated to
reflect this (secp224r1, still unsupported, remains rejected).

## Errors

All signing / conversion failures (bad salt code, malformed DER, wrong-length
`r||s`, wrong-family key) raise the existing catchable `ValueError`; verifiers
return `false`, never raise. No new exception id.

## Verification

Interop is pinned by goldens that verify OpenSSL 3.5.0-produced vectors: a
maximum-salt PSS signature, DER ECDSA signatures for P-256 and secp256k1, an
Ed448 signature, and RSA SHA-224 / SHA-1 signatures — each independently
re-verified with the OpenSSL CLI before embedding.
