//! `crypto` module — sema facet (ticket #105, D-0056).
//!
//! Hashing (`sha256`/`sha512`/`sha1`/`md5`), HMAC and secure random / secrets.
//! TLS is explicitly deferred (late-v1). Surface:
//!
//! One-shot hashing over `str`/`bytes`, returning the lowercase hex digest:
//!   `crypto.sha256(data) -> str`, and `sha512`/`sha1`/`md5` likewise.
//!
//! Streaming constructors return opaque hash handles. Updates feed more data;
//! digest and hexdigest finalize a copy of the current state.
//!
//! HMAC over (key, message), returning the lowercase hex digest:
//!   `crypto.hmac_sha256(key, msg) -> str` ; `crypto.hmac_sha512(key, msg) -> str`
//! The raw-bytes HMAC-SHA256 digest (for chaining, e.g. AWS SigV4, #153):
//!   `crypto.hmac_sha256_raw(key, msg) -> bytes`
//!
//! Constant-time byte comparison (#729, D-0131) — timing independent of the
//! byte *contents* for equal-length inputs; a length difference is observable:
//!   `crypto.constant_time_eq(a, b) -> bool`
//!
//! RSA PKCS#1 v1.5 signing over a PEM-encoded private key (PKCS#1 or PKCS#8),
//! returning the RAW signature bytes (for CloudFront signed URLs, #628):
//!   `crypto.rsa_sha1_sign(pem_key, data) -> bytes`
//!   `crypto.rsa_sha256_sign(pem_key, data) -> bytes`
//! Verification against a PEM-encoded public key:
//!   `crypto.rsa_sha256_verify(pem_pubkey, data, sig) -> bool`
//!
//! Secure random from the OS CSPRNG (getentropy / /dev/urandom):
//!   `crypto.random_bytes(n) -> bytes` ; `crypto.token_hex(n) -> str`
//!   `crypto.randbelow(n) -> int` (unbiased `[0, n)`) ;
//!   `crypto.choice(seq: list[T]) -> T` (element-generic uniform pick; an empty
//!     list raises `ValueError`)
//!
//! Validated asymmetric keys — metadata, JWK-component import, and P-256 ECDSA
//! (ES256) / Ed25519 sign+verify (#643, D-0126). All free functions over PEM /
//! raw components; no raw OpenSSL state is exposed:
//!   `crypto.key_info(pem) -> KeyInfo` — the built-in `KeyInfo` value struct
//!     `{ str kind; int64 bits; str curve; bool is_private }`. `kind` is
//!     `"RSA"`/`"EC"`/`"Ed25519"`; `bits` is the RSA modulus size (or the EC
//!     field size / 256 for Ed25519); `curve` is `"P-256"`, `"P-384"` or
//!     `"P-521"` for a supported EC key (else `""`). The input is PEM only.
//!     Raises `ValueError` on an unparseable / unsupported / encrypted key, and
//!     on any EC curve other than P-256 / P-384 / P-521 (#1944).
//!   `crypto.rsa_public_key_pem(n, e) -> bytes`,
//!   `crypto.p256_public_key_pem(x, y) -> bytes`,
//!   `crypto.ed25519_public_key_pem(x) -> bytes` — validated SubjectPublicKeyInfo
//!     PEM from JWK integer/octet components (P-256 coords are 32 bytes and must
//!     lie on the curve; Ed25519 keys are 32 bytes).
//!   `crypto.p256_sha256_sign(private_pem, msg) -> bytes` /
//!   `crypto.p256_sha256_verify(public_pem, msg, sig) -> bool` — ES256; the
//!     signature is the JOSE fixed-width 64-byte `r||s` (DER is never exposed).
//!   `crypto.ed25519_sign(private_pem, msg) -> bytes` /
//!   `crypto.ed25519_verify(public_pem, msg, sig) -> bool` — pure Ed25519 over
//!     the original message (RFC 8032); 64-byte signatures.
//! Signing requires a private key of the exact family (a public key / wrong
//! family / wrong curve raises `ValueError`); verification returns `false` on any
//! mismatch or tamper, never a panic.

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{Arg, Expr};
use zapc_syntax::seam_sigs::scoped_hash_evp_name;
use zapc_syntax::span::Span;

use super::{expect_argc, ModuleCheck, ModuleConst};
use crate::{expr_span, Checker, CryptoCtxKind, Ty};

/// A literal `None` argument (#1946). `None` infers to `Ty::Unknown`, which the
/// permissive assignability / inference checks below would otherwise accept —
/// letting a `None` reach lowering, where it crashed with an unlocated
/// `ZAP6001` ("not supported by codegen yet"). Detecting the AST literal lets a
/// non-optional slot reject it with a located `ZAP4024`, and an optional slot
/// (`salt`/`info`/`aad`/`dklen`) treat it as "use the default".
fn is_none_literal(arg: &Arg) -> bool {
    matches!(arg.value, Expr::None(_))
}

const HASH_CTX: Ty = Ty::CryptoCtx(CryptoCtxKind::Hash);
pub(crate) const SCOPED_HASH_CTX: Ty = Ty::CryptoCtx(CryptoCtxKind::ScopedHash);
pub(crate) const HASH_SCOPE: Ty = Ty::CryptoCtx(CryptoCtxKind::HashScope);

pub(crate) fn is_hash(ty: &Ty) -> bool {
    matches!(
        ty,
        Ty::CryptoCtx(CryptoCtxKind::Hash | CryptoCtxKind::ScopedHash)
    )
}

/// The opaque streaming-HMAC context handle type `crypto.hmac_new` returns and
/// `hmac_update` / `hmac_digest` / `hmac_hexdigest` consume (#1942).
const HMAC_CTX: Ty = Ty::CryptoCtx(CryptoCtxKind::Hmac);

pub(super) const MODULE: ModuleCheck = ModuleCheck {
    name: "crypto",
    check,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "crypto",
    const_ty: |name| match name {
        "algorithms_guaranteed" | "algorithms_available" => Some(Ty::Set(Box::new(Ty::Str))),
        // RSA-PSS salt-length codes (#1952): crypto.PSS_SALT_DIGEST / PSS_SALT_MAX.
        _ => zapc_syntax::seam_sigs::crypto_const_value(name).map(|_| Ty::Int64),
    },
};

fn expect_text(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if t != Ty::Str {
        checker.error(
            ErrorCode::ZAP4024,
            format!("crypto.{func}() expects str, found {}", t.display()),
            expr_span(&arg.value),
        );
    }
}

/// A bytes-like value is required for data/key/message arguments. Accepts every
/// type that shares (or normalizes into) the `ZapStr` byte layout the runtime
/// reads: `str`, `bytes`, the mutable `bytearray`, and a borrowed `bytesview`
/// (#1946 — `bytearray`/`bytesview` were previously rejected as `ZAP4024`
/// although Python accepts any bytes-like). Lowering routes these through
/// `lower_zapstr_data`, which converts a `bytearray`/`bytesview` to the shared
/// layout. A literal `None` is rejected here with a located `ZAP4024` (it would
/// otherwise infer `Unknown`, slip past the checks, and crash lowering). Infers
/// the argument so it is still type-checked.
fn expect_data(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if is_none_literal(arg) || !matches!(t, Ty::Str | Ty::Bytes | Ty::ByteArray | Ty::BytesView) {
        // `Unknown` (an upstream error, or an erased value) is tolerated so no
        // cascade appears — but a literal `None` is always the real argument and
        // is rejected even though it infers `Unknown`.
        if is_none_literal(arg) || (t != Ty::Unknown || checker.errors.is_empty()) {
            checker.error(
                ErrorCode::ZAP4024,
                format!(
                    "{func}() expects a str, bytes, bytearray or bytesview argument, found {}",
                    if is_none_literal(arg) {
                        "None".to_string()
                    } else {
                        t.display()
                    }
                ),
                expr_span(&arg.value),
            );
        }
    }
}

/// Hash inputs include mutable buffers and borrowed byte windows.
pub(super) fn expect_digest_data(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    if !matches!(t, Ty::Str | Ty::Bytes | Ty::ByteArray | Ty::BytesView) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "{func}() expects str, bytes, bytearray or bytesview, found {}",
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

/// An integer-valued argument (counts: iterations / dklen / length / nbytes).
/// Accepts the whole signed tower and — new in #1946 — the unsigned tower:
/// Python has one `int`, so a `uintN` count is a valid argument. Lowering
/// coerces to `i64` (a `uint64` above `INT64_MAX` reinterprets to a negative
/// `i64` and is caught by the runtime's range check, #1943, so a truncated or
/// wrapped count can never silently weaken a key). A literal `None` is rejected
/// with a located `ZAP4024` (it infers `Unknown` and would otherwise crash
/// lowering). Infers the argument so it is still type-checked.
fn expect_int(checker: &mut Checker, func: &str, arg: &Arg) {
    let t = checker.infer(&arg.value);
    let ok = !is_none_literal(arg)
        && matches!(
            t,
            Ty::Int8
                | Ty::Int16
                | Ty::Int32
                | Ty::Int64
                | Ty::Uint8
                | Ty::Uint16
                | Ty::Uint32
                | Ty::Uint64
                | Ty::Usize
                | Ty::UntypedInt
                | Ty::Unknown
        );
    if !ok {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "{func}() expects an int argument, found {}",
                if is_none_literal(arg) {
                    "None".to_string()
                } else {
                    t.display()
                }
            ),
            expr_span(&arg.value),
        );
    }
}

/// Require the exact context family. Suppress a follow-up error for an unknown
/// argument only when an earlier error already prevents compilation.
fn expect_context(checker: &mut Checker, func: &str, arg: &Arg, expected: &Ty) {
    let t = checker.infer(&arg.value);
    let valid = &t == expected || (*expected == HASH_CTX && is_hash(&t));
    if !valid && (t != Ty::Unknown || checker.errors.is_empty()) {
        checker.error(
            ErrorCode::ZAP4024,
            format!(
                "{func}() expects a {}, found {}",
                expected.display(),
                t.display()
            ),
            expr_span(&arg.value),
        );
    }
}

pub(crate) fn hash_attr(name: &str) -> Option<Ty> {
    match name {
        "name" => Some(Ty::Str),
        "digest_size" | "block_size" => Some(Ty::Int64),
        _ => None,
    }
}

fn require_hash_scope(checker: &mut Checker, span: Span) -> Ty {
    if checker.with_head != Some(span) {
        checker.error(
            ErrorCode::ZAP5128,
            "a scoped hash must be opened directly in a with statement",
            span,
        );
    } else if checker.in_generator {
        checker.error(
            ErrorCode::ZAP5128,
            "a generator can be abandoned at a yield and cannot own a scoped hash",
            span,
        );
    }
    HASH_SCOPE
}

pub(crate) fn check_hash_method(
    checker: &mut Checker,
    receiver: &Ty,
    name: &str,
    args: &[Arg],
    span: Span,
) -> Ty {
    match name {
        "update" => {
            let params = zapc_syntax::seam_sigs::seam_method_params("Hash", name)
                .expect("Hash.update signature");
            let args = super::bind_seam_args(checker, "Hash", name, params, args, span, false);
            if let [data] = args.as_slice() {
                expect_digest_data(checker, "Hash.update", data);
            } else {
                expect_argc(checker, "Hash", name, &args, 1, span);
            }
            Ty::Unit
        }
        "digest" | "hexdigest" | "copy" => {
            expect_argc(checker, "Hash", name, args, 0, span);
            match name {
                "digest" => Ty::Bytes,
                "hexdigest" => Ty::Str,
                "copy" if *receiver == SCOPED_HASH_CTX => require_hash_scope(checker, span),
                _ => HASH_CTX,
            }
        }
        _ => {
            for arg in args {
                checker.infer(&arg.value);
            }
            checker.error(
                ErrorCode::ZAP4080,
                format!("Hash has no method '{name}'"),
                span,
            );
            Ty::Unknown
        }
    }
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let scoped_hash = scoped_hash_evp_name(method).is_some();
    match method {
        // One-shot hashing: crypto.<algo>(data: str|bytes) -> str (hex digest).
        // sha384/sha224 (#765) complete the SHA-2 family (truncated SHA-512/256);
        // sha3_256/sha3_512/blake2b/blake2s (#770) are the OpenSSL-backed SHA-3
        // and BLAKE2 families.
        "sha256" | "sha512" | "sha1" | "md5" | "sha384" | "sha224" | "sha3_256" | "sha3_512"
        | "sha3_224" | "sha3_384" | "blake2b" | "blake2s" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(data) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
            } else {
                expect_digest_data(checker, method, &args[0]);
            }
            Some(Ty::Str)
        }
        "shake_128" | "shake_256" => {
            if let [data, length] = args {
                expect_digest_data(checker, method, data);
                expect_int(checker, method, length);
            } else {
                expect_argc(checker, "crypto", method, args, 2, span);
            }
            Some(Ty::Str)
        }
        "new" => {
            match args {
                [name] | [name, _] => {
                    expect_text(checker, method, name);
                    if let Some(data) = args.get(1) {
                        expect_digest_data(checker, method, data);
                    }
                }
                _ => super::expect_argc_range(checker, "crypto", method, args, 1, 2, span),
            }
            Some(HASH_CTX)
        }
        "file_digest" => {
            if let [path, digest] = args {
                expect_text(checker, method, path);
                expect_text(checker, method, digest);
            } else {
                expect_argc(checker, "crypto", method, args, 2, span);
            }
            Some(HASH_CTX)
        }
        // Streaming: crypto.<algo>_new() -> an opaque hash context.
        name if scoped_hash
            || matches!(
                name,
                "sha256_new" | "sha512_new" | "sha1_new" | "md5_new" | "sha384_new" | "sha224_new"
            ) =>
        {
            if let [data] = args {
                expect_digest_data(checker, method, data);
            } else {
                super::expect_argc_range(checker, "crypto", method, args, 0, 1, span);
            }
            Some(if scoped_hash {
                require_hash_scope(checker, span)
            } else {
                HASH_CTX
            })
        }
        // crypto.update(handle, data): feed more input into a streaming handle.
        "update" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.update(h, data) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_context(checker, method, &args[0], &HASH_CTX);
                expect_digest_data(checker, method, &args[1]);
            }
            Some(Ty::Unit)
        }
        "hexdigest" | "digest" => {
            if let [handle] = args {
                expect_context(checker, method, handle, &HASH_CTX);
            } else {
                expect_argc(checker, "crypto", method, args, 1, span);
            }
            Some(if method == "digest" {
                Ty::Bytes
            } else {
                Ty::Str
            })
        }
        // HMAC: crypto.hmac_<algo>(key, msg) -> str (hex digest).
        "hmac_sha256" | "hmac_sha512" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(key, msg) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(Ty::Str)
        }
        // Raw-bytes HMAC-SHA256: crypto.hmac_sha256_raw(key, msg) -> bytes (the
        // 32-byte digest). Lets a digest be fed as the next step's key without a
        // lossy hex round-trip (AWS SigV4 signing-key derivation, #153).
        "hmac_sha256_raw" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(key, msg) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(Ty::Bytes)
        }
        // crypto.constant_time_eq(a, b) -> bool (#729, D-0131): true iff the two
        // byte sequences are equal, compared in time independent of their byte
        // contents (OpenSSL CRYPTO_memcmp) for equal-length inputs. A length
        // difference returns false and is observable; no branch is taken on byte
        // contents. Both args are str|bytes; empty inputs are valid.
        "constant_time_eq" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(a, b) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(Ty::Bool)
        }
        // RSA PKCS#1 v1.5 signing: crypto.rsa_<hash>_sign(pem_key, data) -> bytes
        // (the raw signature over the hash of `data`). The PEM private key may be
        // PKCS#1 (`BEGIN RSA PRIVATE KEY`) or PKCS#8 (`BEGIN PRIVATE KEY`). The
        // CloudFront base64 variant is applied by the caller, not here (#628).
        // Added (#768): RSA PKCS#1 v1.5 SHA-384/512 (RS384/RS512) and RSA-PSS
        // (PS256/384/512) signing — all (pem_key, data) -> bytes.
        "rsa_sha1_sign" | "rsa_sha256_sign" | "rsa_sha224_sign" | "rsa_sha384_sign"
        | "rsa_sha512_sign" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(pem_key, data) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(Ty::Bytes)
        }
        // RSA-PSS signing: crypto.rsa_pss_<hash>_sign(pem_key, data,
        // salt_length=crypto.PSS_SALT_DIGEST) -> bytes (#1952). `salt_length` is
        // an optional int code (PSS_SALT_DIGEST = 0, the JOSE default, or
        // PSS_SALT_MAX = 1). An omitted / None salt_length uses the DIGEST
        // default, so existing 2-argument calls are unchanged.
        "rsa_pss_sha256_sign"
        | "rsa_pss_sha384_sign"
        | "rsa_pss_sha512_sign"
        | "rsa_pss_sha224_sign" => {
            if args.len() != 2 && args.len() != 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(pem_key, data, salt_length=crypto.PSS_SALT_DIGEST) takes 2 or 3 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
                if let Some(salt) = args.get(2) {
                    if !is_none_literal(salt) {
                        expect_int(checker, method, salt);
                    }
                }
            }
            Some(Ty::Bytes)
        }
        // crypto.rsa_sha256_verify(pem_pubkey, data, sig) -> bool: true iff `sig`
        // is a valid RSA-SHA256 PKCS#1 v1.5 signature over `data` (#628).
        // Added (#768): matching RSA SHA-384/512 and RSA-PSS verifiers —
        // (pem_pubkey, data, sig) -> bool.
        "rsa_sha1_verify"
        | "rsa_sha256_verify"
        | "rsa_sha224_verify"
        | "rsa_sha384_verify"
        | "rsa_sha512_verify"
        | "rsa_pss_sha256_verify"
        | "rsa_pss_sha384_verify"
        | "rsa_pss_sha512_verify"
        | "rsa_pss_sha224_verify" => {
            if args.len() != 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(pem_pubkey, data, sig) takes 3 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
                expect_data(checker, method, &args[2]);
            }
            Some(Ty::Bool)
        }
        // crypto.key_info(pem) -> KeyInfo (#643, D-0126): validated metadata for a
        // supported PEM asymmetric key (PEM only — the runtime does not parse
        // DER). Raises ValueError on an unparseable, unsupported, or encrypted
        // key, or an unsupported EC curve (#1944).
        "key_info" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.key_info(pem) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
            }
            Some(Ty::Named("KeyInfo".to_string(), vec![]))
        }
        // crypto.rsa_public_key_pem(n_bytes, e_bytes) -> bytes (#643): build a
        // validated SPKI PEM public key from the RSA JWK integer components.
        // crypto.p256_public_key_pem(x_bytes, y_bytes) -> bytes: P-256 affine
        // coordinates (32 bytes each), validated to lie on the curve.
        "rsa_public_key_pem"
        | "p256_public_key_pem"
        | "p384_public_key_pem"
        | "p521_public_key_pem"
        | "secp256k1_public_key_pem" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(a, b) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(Ty::Bytes)
        }
        // crypto.ed25519_public_key_pem(x_bytes) -> bytes (#643): build a
        // validated SPKI PEM public key from the 32-byte Ed25519 public key.
        "ed25519_public_key_pem" | "ed448_public_key_pem" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(x_bytes) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
            }
            Some(Ty::Bytes)
        }
        // crypto.rsa_private_key_pem(n, e, d, p, q, dp, dq, qi) -> bytes (#778,
        // D-0136): build a validated PKCS#8 PEM private key from the RSA CRT JWK
        // components. All eight are str|bytes big-endian integers; OpenSSL's
        // RSA_check_key rejects an inconsistent set with a catchable ValueError.
        "rsa_private_key_pem" => {
            if args.len() != 8 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(n, e, d, p, q, dp, dq, qi) takes 8 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                for a in args {
                    expect_data(checker, method, a);
                }
            }
            Some(Ty::Bytes)
        }
        // crypto.p256_private_key_pem(d) / crypto.ed25519_private_key_pem(d)
        // -> bytes (#778, D-0136): PKCS#8 PEM private key from the 32-byte P-256
        // scalar / Ed25519 seed. The runtime derives the public key and validates
        // (out-of-range / invalid → catchable ValueError).
        "p256_private_key_pem"
        | "ed25519_private_key_pem"
        | "p384_private_key_pem"
        | "p521_private_key_pem"
        | "secp256k1_private_key_pem"
        | "ed448_private_key_pem" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("crypto.{method}(d) takes 1 argument, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
            }
            Some(Ty::Bytes)
        }
        // crypto.p256_sha256_sign(private_pem, msg) -> bytes (#643, ES256): the
        // 64-byte JOSE r||s signature. crypto.ed25519_sign(private_pem, msg) ->
        // bytes: the 64-byte pure-Ed25519 signature over the original message.
        "p256_sha256_sign"
        | "ed25519_sign"
        | "p384_sha384_sign"
        | "p521_sha512_sign"
        | "secp256k1_sha256_sign"
        | "ed448_sign" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(private_pem, msg) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(Ty::Bytes)
        }
        // crypto.p256_sha256_verify(public_pem, msg, sig) -> bool (#643): true iff
        // `sig` is a valid 64-byte JOSE ES256 signature. crypto.ed25519_verify
        // (public_pem, msg, sig) -> bool: pure-Ed25519 verification. A bad key or
        // any verification failure is a plain `false`, never a panic.
        "p256_sha256_verify"
        | "ed25519_verify"
        | "p384_sha384_verify"
        | "p521_sha512_verify"
        | "secp256k1_sha256_verify"
        | "ed448_verify" => {
            if args.len() != 3 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(public_pem, msg, sig) takes 3 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
                expect_data(checker, method, &args[2]);
            }
            Some(Ty::Bool)
        }
        // crypto.pbkdf2_hmac(hash_name, password, salt, iterations, dklen=0)
        // -> bytes (#762): PBKDF2-HMAC password-based key derivation, matching
        // Python hashlib.pbkdf2_hmac. `dklen` is optional (0 ⇒ native digest
        // length). hash_name is a str; password/salt are str|bytes; iterations
        // and dklen are ints. The runtime raises ValueError on bad arguments or
        // an unknown hash_name.
        "pbkdf2_hmac" => {
            if args.len() != 4 && args.len() != 5 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(hash_name, password, salt, iterations, dklen=0) takes 4 or 5 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
                expect_data(checker, method, &args[2]);
                expect_int(checker, method, &args[3]);
                // `dklen=None` means "use the default" (#1946), matching
                // Python's `pbkdf2_hmac(dklen=None)`; otherwise it is an int.
                if let Some(dklen) = args.get(4) {
                    if !is_none_literal(dklen) {
                        expect_int(checker, method, dklen);
                    }
                }
            }
            Some(Ty::Bytes)
        }
        // crypto.scrypt(password, salt, n, r, p, dklen=64) -> bytes (#775,
        // D-0134): scrypt password-based KDF (RFC 7914), mirroring Python
        // hashlib.scrypt. password/salt are str|bytes; n/r/p/dklen are ints
        // (dklen optional, defaults to 64). The runtime raises ValueError on a
        // bad parameter (n not a power of two > 1, non-positive r/p/dklen) or a
        // derivation failure.
        "scrypt" => {
            if !(5..=7).contains(&args.len()) {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(password, salt, n, r, p, dklen=64, maxmem=0) takes 5 to 7 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
                expect_int(checker, method, &args[2]);
                expect_int(checker, method, &args[3]);
                expect_int(checker, method, &args[4]);
                // `dklen=None` means "use the default" (#1946); `maxmem=None`
                // means "use OpenSSL's default cap" (#1949).
                if let Some(dklen) = args.get(5) {
                    if !is_none_literal(dklen) {
                        expect_int(checker, method, dklen);
                    }
                }
                if let Some(maxmem) = args.get(6) {
                    if !is_none_literal(maxmem) {
                        expect_int(checker, method, maxmem);
                    }
                }
            }
            Some(Ty::Bytes)
        }
        // crypto.hkdf_expand(hash_name, prk, length, info="") -> bytes (#1949,
        // RFC 5869 expand-only, mirroring `cryptography`'s HKDFExpand). hash_name
        // is a str; prk/info are str|bytes (info optional); length is an int.
        // The runtime raises ValueError on a bad length / unknown hash_name.
        "hkdf_expand" => {
            if !(3..=4).contains(&args.len()) {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(hash_name, prk, length, info=\"\") takes 3 or 4 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
                expect_int(checker, method, &args[2]);
                if let Some(info) = args.get(3) {
                    if !is_none_literal(info) {
                        expect_data(checker, method, info);
                    }
                }
            }
            Some(Ty::Bytes)
        }
        // crypto.aesgcm_generate_key(bit_length) -> bytes (#1950): a fresh
        // 128/192/256-bit AES key from the OS CSPRNG (cryptography
        // AESGCM.generate_key). Runtime raises ValueError on a bad bit_length.
        "aesgcm_generate_key" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.aesgcm_generate_key(bit_length) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_int(checker, method, &args[0]);
            }
            Some(Ty::Bytes)
        }
        // crypto.chacha20poly1305_generate_key() -> bytes (#1950): a fresh 32-byte
        // key from the OS CSPRNG (cryptography ChaCha20Poly1305.generate_key).
        "chacha20poly1305_generate_key" => {
            expect_argc(checker, "crypto", method, args, 0, span);
            Some(Ty::Bytes)
        }
        // AEAD symmetric encryption (#772, D-0135): AES-256-GCM and
        // ChaCha20-Poly1305. crypto.<alg>_encrypt(key, nonce, plaintext, aad="")
        // -> bytes (ciphertext||tag); crypto.<alg>_decrypt(key, nonce,
        // ciphertext, aad="") -> bytes (raises ValueError on a bad key/nonce
        // length or an authentication failure). Key is 32 bytes, nonce 12, tag
        // 16; all data args are str|bytes, aad optional.
        "aes256gcm_encrypt"
        | "aes256gcm_decrypt"
        | "chacha20poly1305_encrypt"
        | "chacha20poly1305_decrypt" => {
            if args.len() != 3 && args.len() != 4 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(key, nonce, data, aad=\"\") takes 3 or 4 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
                expect_data(checker, method, &args[2]);
                // `aad=None` means "no associated data" (#1946), matching
                // Python's `AESGCM.encrypt(nonce, data, None)`.
                if let Some(aad) = args.get(3) {
                    if !is_none_literal(aad) {
                        expect_data(checker, method, aad);
                    }
                }
            }
            Some(Ty::Bytes)
        }
        // crypto.hkdf(hash_name, ikm, length, salt="", info="") -> bytes (#763,
        // RFC 5869 extract-and-expand). hash_name is a str; ikm/salt/info are
        // str|bytes (salt and info optional); length is an int. The runtime
        // raises ValueError on length <= 0, length > 255*HashLen, or an unknown
        // hash_name.
        "hkdf" => {
            if !(3..=5).contains(&args.len()) {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(hash_name, ikm, length, salt=\"\", info=\"\") takes 3 to 5 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
                expect_int(checker, method, &args[2]);
                // `salt=None` / `info=None` mean "use the default" (#1946),
                // matching Python's `HKDF(salt=None, info=None)`.
                if let Some(salt) = args.get(3) {
                    if !is_none_literal(salt) {
                        expect_data(checker, method, salt);
                    }
                }
                if let Some(info) = args.get(4) {
                    if !is_none_literal(info) {
                        expect_data(checker, method, info);
                    }
                }
            }
            Some(Ty::Bytes)
        }
        // crypto.token_urlsafe(nbytes) -> str (#764): nbytes of CSPRNG randomness,
        // base64url-encoded without padding (mirrors Python secrets.token_urlsafe).
        // The runtime raises ValueError on a negative nbytes.
        "token_urlsafe" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.token_urlsafe(nbytes) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_int(checker, method, &args[0]);
            }
            Some(Ty::Str)
        }
        // Hex aliases use the same signatures and input types as the hex module.
        "hex" => Some(super::hex::check_encode(checker, "crypto.hex", args, span)),
        "unhex" => Some(super::hex::check_decode(
            checker,
            "crypto.unhex",
            args,
            span,
        )),
        "b64url_decode" => {
            expect_argc(checker, "crypto", method, args, 1, span);
            if let Some(a) = args.first() {
                expect_data(checker, method, a);
            }
            Some(Ty::Bytes)
        }
        "b64url_encode" => {
            expect_argc(checker, "crypto", method, args, 1, span);
            if let Some(a) = args.first() {
                expect_data(checker, method, a);
            }
            Some(Ty::Str)
        }
        // Streaming HMAC (#766), mirroring the streaming-hash handle surface.
        // crypto.hmac_new(hash_name, key) -> an opaque, non-forgeable HMAC
        // context handle (#1942). The handle is a distinct reference type, not
        // `bytes`: no other value converts to it (so a stray value can no longer
        // be read as a context) and it exposes no `bytes` operations (so the
        // key it wraps cannot be sliced, decoded, or printed back out).
        "hmac_new" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.hmac_new(hash_name, key) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(HMAC_CTX)
        }
        // crypto.hmac_update(handle, data): feed more input into a streaming
        // HMAC. The handle must be an `hmac_new` context (#1942) — previously
        // its type was inferred but never checked, so any value was accepted.
        "hmac_update" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.hmac_update(h, data) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_context(checker, method, &args[0], &HMAC_CTX);
                expect_data(checker, "hmac_update", &args[1]);
            }
            Some(Ty::Unit)
        }
        // crypto.hmac_hexdigest(handle) -> str / crypto.hmac_digest(handle) ->
        // bytes. The handle must be an `hmac_new` context (#1942) — previously
        // only the argument count was checked, so any value (an `int`, a `str`,
        // a hash handle) was read as a context and over-read in the runtime.
        "hmac_hexdigest" | "hmac_digest" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("crypto.{method}(h) takes 1 argument, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_context(checker, method, &args[0], &HMAC_CTX);
            }
            Some(if method == "hmac_hexdigest" {
                Ty::Str
            } else {
                Ty::Bytes
            })
        }
        // crypto.randbelow(n) -> int (#767): uniform in [0, n); n must be int.
        "randbelow" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!("crypto.randbelow(n) takes 1 argument, found {}", args.len()),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_int(checker, method, &args[0]);
            }
            Some(Ty::Int64)
        }
        // crypto.choice(seq) -> a uniformly random element of the list (#767),
        // drawn from the OS CSPRNG (mirrors Python secrets.choice, and the
        // surface of random.choice). Element-generic: yields the list's element
        // type `T`. An empty list raises a catchable ValueError at runtime.
        "choice" => {
            let ty = require_list(checker, "choice", args, span);
            Some(ty)
        }
        // crypto.random_bytes(nbytes) -> bytes: nbytes cryptographically secure
        // random bytes. The count is type-checked (#1946): `expect_argc` inferred
        // but never checked the argument, so a `str`/`float` reached the `int64`
        // runtime parameter. A negative count raises a catchable ValueError in
        // the runtime (#1945).
        "random_bytes" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.random_bytes(nbytes) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_int(checker, method, &args[0]);
            }
            Some(Ty::Bytes)
        }
        // crypto.token_hex(nbytes) -> str: nbytes secure random bytes as 2*nbytes
        // lowercase hex chars. The count is type-checked (#1946); a negative count
        // raises a catchable ValueError in the runtime (#1945).
        "token_hex" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.token_hex(nbytes) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_int(checker, method, &args[0]);
            }
            Some(Ty::Str)
        }
        // ---- asymmetric key management (#1951) ----
        // crypto.rsa_generate(bits=2048) -> bytes: a fresh RSA private key
        // (PKCS#8 PEM), public exponent 65537. `bits` is an optional int
        // (omitted / None -> 2048). The runtime raises ValueError on a bits value
        // outside [512, 16384] or a generation failure.
        "rsa_generate" => {
            match args {
                [] => {}
                [bits] => {
                    if !is_none_literal(bits) {
                        expect_int(checker, method, bits);
                    }
                }
                _ => super::expect_argc_range(checker, "crypto", method, args, 0, 1, span),
            }
            Some(Ty::Bytes)
        }
        // crypto.ec_generate(curve) -> bytes: a fresh EC private key (PKCS#8 PEM)
        // on the named curve ("P-256"/"P-384"/"P-521"/"secp256k1"). The runtime
        // raises ValueError on an unsupported curve.
        "ec_generate" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.ec_generate(curve) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
            }
            Some(Ty::Bytes)
        }
        // crypto.ed25519_generate() / crypto.ed448_generate() -> bytes: a fresh
        // EdDSA private key (PKCS#8 PEM).
        "ed25519_generate" | "ed448_generate" => {
            expect_argc(checker, "crypto", method, args, 0, span);
            Some(Ty::Bytes)
        }
        // crypto.public_key_pem(private_pem) -> bytes: the SubjectPublicKeyInfo
        // PEM for the key (a private key yields its public half; a public PEM is
        // normalized). Raises ValueError on an unparseable key.
        "public_key_pem"
        | "load_der_public_key"
        | "ec_private_value"
        | "ed_public_bytes"
        | "ed_private_bytes" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(pem) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
            }
            Some(Ty::Bytes)
        }
        // crypto.load_pem_private_key(data, password="") /
        // crypto.load_der_private_key(data, password="") -> bytes: load a
        // (possibly password-encrypted) private key and return an unencrypted
        // PKCS#8 PEM. `password` is optional (str|bytes); None / omitted means no
        // password (never prompts). Raises ValueError on a wrong password or an
        // unsupported key (#1951).
        "load_pem_private_key" | "load_der_private_key" => {
            match args {
                [data] => expect_data(checker, method, data),
                [data, password] => {
                    expect_data(checker, method, data);
                    if !is_none_literal(password) {
                        expect_data(checker, method, password);
                    }
                }
                _ => super::expect_argc_range(checker, "crypto", method, args, 1, 2, span),
            }
            Some(Ty::Bytes)
        }
        // crypto.encrypt_pem_private_key(private_pem, password) -> bytes: re-emit a
        // private key as a password-encrypted PKCS#8 PEM (AES-256-CBC). The
        // password must not be empty (ValueError otherwise) (#1951).
        "encrypt_pem_private_key" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.encrypt_pem_private_key(private_pem, password) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(Ty::Bytes)
        }
        // JWK-component export (#1951): crypto.rsa_public_numbers(pem) -> [n, e];
        // rsa_private_numbers(pem) -> [n, e, d, p, q, dp, dq, qi];
        // ec_public_numbers(pem) -> [x, y]. Each component is big-endian bytes.
        // Raises ValueError on a wrong family or (for the private exports) a
        // public key.
        "rsa_public_numbers" | "rsa_private_numbers" | "ec_public_numbers" => {
            if args.len() != 1 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(pem) takes 1 argument, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
            }
            Some(Ty::List(Box::new(Ty::Bytes)))
        }
        // ---- signature interop (#1952) ----
        // ECDSA r||s <-> DER conversion helpers (D-0126 amended: DER is surfaced
        // only through these explicit helpers). crypto.ecdsa_rs_to_der(rs, curve)
        // / crypto.ecdsa_der_to_rs(der, curve) -> bytes; `curve` names the curve
        // for the coordinate width. Raises ValueError on a bad length or
        // malformed DER.
        "ecdsa_rs_to_der" | "ecdsa_der_to_rs" => {
            if args.len() != 2 {
                checker.error(
                    ErrorCode::ZAP4025,
                    format!(
                        "crypto.{method}(sig, curve) takes 2 arguments, found {}",
                        args.len()
                    ),
                    span,
                );
                for a in args {
                    checker.infer(&a.value);
                }
            } else {
                expect_data(checker, method, &args[0]);
                expect_data(checker, method, &args[1]);
            }
            Some(Ty::Bytes)
        }
        _ => None,
    }
}

/// Require a single `list[T]` argument, returning its element type `T` (or
/// `Unknown` on error). Backs `crypto.choice`, which yields `T` (an element
/// drawn with the CSPRNG). Mirrors the `random.choice` checker.
fn require_list(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Ty {
    if args.len() != 1 {
        checker.error(
            ErrorCode::ZAP4025,
            format!(
                "crypto.{method}(seq) takes 1 argument, found {}",
                args.len()
            ),
            span,
        );
        for a in args {
            checker.infer(&a.value);
        }
        return Ty::Unknown;
    }
    match checker.infer(&args[0].value) {
        Ty::List(elem) => *elem,
        Ty::Unknown => Ty::Unknown,
        other => {
            checker.error(
                ErrorCode::ZAP4024,
                format!("crypto.{method} expects a list, found {}", other.display()),
                expr_span(&args[0].value),
            );
            Ty::Unknown
        }
    }
}
