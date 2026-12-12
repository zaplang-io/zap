---
title: crypto parity bug fixes — kwargs binding, argument types, count/length overflow, negative counts, key loading
status: Accepted
issue: 1941 1943 1944 1945 1946
pr:
date: 2026-12-12
domain: stdlib
supersedes:
superseded-by:
---

# crypto parity bug fixes (epic #1940, PR 1)

The five correctness / security bugs of the `crypto` parity epic #1940. All fix
the **existing** surface (no new functions); the parity additions follow in
later PRs.

## Decisions

### #1941 — keyword binding for the remaining functions

Every `crypto` function that lacked a `seam_sigs` row kept the positional-only
path: a keyword name was discarded and arguments bound by position, so a swap of
two same-typed arguments (key/msg, pem/data/sig, the eight RSA CRT components)
was silently accepted. Rows are added for the HMAC one-shots, the secrets
functions, every signature and key-management function, and the hex-codec
aliases. The names follow each function's own arity-error message and the Python
`hmac` / `secrets` / `cryptography` names. Two implementer choices (the issue
left these open):

- `random_bytes` / `token_hex` / `token_urlsafe` take **`nbytes`** (the Python
  `secrets` name), not `n`.
- `randbelow` takes **`exclusive_upper_bound`** (the Python `secrets` name).
- `unhex` / `b64url_encode` / `b64url_decode` take **`data`**, matching the
  existing `hex.encode` / `hex.decode` rows (one consistent name across the
  hex-codec surface) rather than the issue's loose `s` suggestion.

An unknown keyword is `ZAP4023`, as for every other seam function.

### #1946 — argument type checking

- `random_bytes` / `token_hex` now type-check their count (they used
  `expect_argc`, which inferred but never checked, so a `str` / `float` reached
  the `int64` runtime parameter).
- A literal `None` is detected on the AST (it infers `Unknown` and would
  otherwise slip through and crash lowering with an unlocated `ZAP6001`). In the
  optional trailing slots — `pbkdf2_hmac`/`scrypt` `dklen`, `hkdf` `salt`/`info`,
  AEAD `aad` — `None` means "use the default", matching Python; everywhere else
  it is a located `ZAP4024`.
- `bytearray` and `bytesview` are accepted wherever `bytes` is: sema broadens
  `expect_data` to the four bytes-like types, and lowering routes every data
  argument through `lower_digest_data`, which normalizes a `bytearray` /
  `bytesview` into the shared `ZapStr` byte layout (a no-op for `str` / `bytes`,
  so the IR for existing calls is byte-identical).
- The unsigned integer tower (`uint8`..`uint64`, `usize`) is accepted for
  counts. Lowering coerces to `i64`; a `uint64` above `INT64_MAX` reinterprets
  to a negative `i64` and is caught by the runtime range check (#1943), so a
  wrapped count can never silently weaken a key.

### #1943 — KDF counts and AEAD lengths range-checked before the `int` cast

PBKDF2 iteration / key-length counts, scrypt's `dklen`, and the AEAD
plaintext / ciphertext / AAD lengths were cast to a C `int` before OpenSSL, so a
value above `INT32_MAX` wrapped — silently weakening a derived key to its
low-order remainder, deriving only a prefix of a multi-gigabyte key (its tail
reading uninitialized memory), or dropping / de-authenticating AEAD bytes past
the wrap. A shared helper `zap_crypto_int_len` range-checks each such length
**before any allocation** and raises a catchable `ValueError` (Python raises
`OverflowError` / `ValueError`). A KDF / AEAD scratch-buffer allocation failure
is now a catchable `MemoryError` (`zap_crypto_kdf_oom`), aligning with
#1581 / #1600; it was a `ValueError`.

**Scope of the helper.** It guards the casts that can silently produce a
valid-but-different result: the KDF counts, the AEAD data lengths, and scrypt's
`dklen` (capped at `INT32_MAX`, matching CPython, even though OpenSSL's
`EVP_PBE_scrypt` takes a `size_t`). The following casts are deliberately left as
they are, with this reasoning:

- The RSA / EC **component** builders (`BN_bin2bn` on `n`/`e`/`x`/`y`/`d`) cap
  each component length against an explicit small maximum
  (`ZAP_CRYPTO_RSA_N_MAX` etc. / exactly 32-byte coordinates) *before* the cast,
  so they cannot truncate.
- The **PEM** length passed to `BIO_new_mem_buf` is fail-closed: a wrapped /
  negative `int` yields a NULL or malformed BIO, so the PEM parse fails — a
  loader (`key_info`, the signers) then raises its existing "could not parse"
  `ValueError`, and a verifier returns `false`. Truncation can never yield a
  valid-but-different key, so this cast cannot weaken anything, and leaving it
  preserves the D-0126 "a verifier never panics" contract (a raising guard on a
  verifier would convert a `false` into an exception). A >2 GiB PEM is not a
  reachable real input.

### #1944 — key loading never prompts; `key_info` rejects unsupported curves

- `rsa_sha1_sign` / `rsa_sha256_sign` (and `rsa_sha256_verify`) now install the
  zero-returning passphrase callback `zap_crypto_no_pw` on `PEM_read_bio_*`, as
  every other loader already does. The RSA signer used a NULL callback, so
  OpenSSL's default handler prompted on the terminal (or consumed stdin) for an
  encrypted key; an encrypted PKCS#8 or PKCS#1 key now fails immediately with a
  catchable `ValueError` (D-0126: key loading never prompts).
- `key_info` rejects any EC curve other than P-256 / P-384 / P-521 with a
  `ValueError`. `key_kind` (the validating gate `key_info` runs first) now
  checks the curve NID, so a `secp256k1` / `secp224r1` key — which no signer or
  verifier in the module can use — is reported as unsupported rather than as a
  usable EC key. `key_curve`'s fallback branch returns `""` rather than the
  OpenSSL short name, so an unsupported curve can never leak out. The stale doc
  comments (curve "P-256 only", "PEM/DER" input) are corrected: the curve is
  P-256 / P-384 / P-521, and the input is PEM only.

### #1945 — negative byte counts raise

`random_bytes` and `token_hex` clamped a negative count to 0, silently returning
an empty key / salt / token. They now raise a catchable `ValueError`, matching
`token_urlsafe` and Python's `secrets.token_bytes` / `token_hex`. `0` still
returns an empty value. `docs/PYTHON_DIFFERENCES.md` is updated.

## Consequences

- No new runtime extern symbols (the length / OOM helpers are `static`; the
  passphrase callback already existed), so no C-harness stubs or Windows-harness
  prototypes are needed.
- The sema `expect_data` / `expect_int` broadening and the lowering's
  `lower_digest_data` routing are reused by the parity PRs (#1947–#1952), which
  add functions over the same bytes-like / count surface.
- The parity additions in later PRs each add their own `seam_sigs` rows and
  `seam_kwargs` cases, building on the binding convention established here.
