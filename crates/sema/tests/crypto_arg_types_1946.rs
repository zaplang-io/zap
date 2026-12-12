//! `crypto` argument type-checking — sema acceptance for zaplang-io/zap#1946
//! (decisions/stdlib/1940-crypto-parity-bugs.md).
//!
//! Host-only (parse + sema, no LLVM). Before #1946 the `crypto` facet mis-checked
//! argument types three ways:
//!   1. `random_bytes`/`token_hex` used `expect_argc`, which inferred but never
//!      checked the count — a `str`/`float` reached the `int64` runtime param.
//!   2. a literal `None` inferred `Unknown` and slipped through every check,
//!      crashing lowering with an unlocated `ZAP6001`.
//!   3. the mutable `bytearray` and a borrowed `bytesview` were rejected
//!      (`ZAP4024`) although Python accepts any bytes-like, and the unsigned
//!      integer types were rejected for counts although Python has one `int`.
//!
//! These checks are the walled garden: wrong types are a located `ZAP4024`;
//! `None` is accepted ONLY in the optional default slots and is otherwise a
//! `ZAP4024`; `bytearray`/`bytesview` are accepted wherever `bytes` is; and the
//! unsigned integer tower is accepted for counts.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

fn src(body: &str) -> String {
    format!("import crypto\n\ndef f():\n{body}\n")
}

#[track_caller]
fn assert_ok(body: &str) {
    let errs = sema_errors(&src(body));
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_4024(body: &str) {
    let errs = sema_errors(&src(body));
    assert!(
        errs.iter().any(|(c, _)| c == "ZAP4024"),
        "expected a ZAP4024 argument-type error, got: {errs:?}"
    );
}

// ---------------------------------------------------------------------------
// 1. Non-int sizes are rejected (they used to pass `expect_argc` unchecked).
// ---------------------------------------------------------------------------

#[test]
fn non_int_count_rejected() {
    assert_4024("    print(crypto.token_hex(\"16\"))\n");
    assert_4024("    print(crypto.random_bytes(1.5))\n");
    assert_4024("    print(crypto.token_hex(1.5))\n");
    assert_4024("    print(crypto.random_bytes(\"16\"))\n");
    assert_4024("    print(crypto.token_urlsafe(\"16\"))\n");
    assert_4024("    print(crypto.randbelow(\"10\"))\n");
    // KDF counts likewise.
    assert_4024("    print(crypto.pbkdf2_hmac(\"sha256\", \"p\", \"s\", \"x\"))\n");
    assert_4024("    print(crypto.hkdf(\"sha256\", \"k\", \"x\"))\n");
    assert_4024("    print(crypto.scrypt(\"p\", \"s\", \"x\", 8, 1))\n");
}

#[test]
fn non_data_argument_rejected() {
    assert_4024("    print(crypto.hmac_sha256(42, \"m\"))\n");
    assert_4024("    print(crypto.constant_time_eq(1, b\"a\"))\n");
    assert_4024("    print(crypto.aes256gcm_encrypt(b\"k\", b\"n\", 3.0))\n");
}

// ---------------------------------------------------------------------------
// 2. `None` is accepted only in the optional default slots.
// ---------------------------------------------------------------------------

#[test]
fn none_accepted_as_default_in_optional_slots() {
    // pbkdf2 dklen=None / scrypt dklen=None.
    assert_ok("    print(crypto.pbkdf2_hmac(\"sha256\", \"p\", \"s\", 1, None))\n");
    assert_ok("    print(crypto.scrypt(\"p\", \"s\", 2, 8, 1, None))\n");
    // hkdf salt=None and info=None.
    assert_ok("    print(crypto.hkdf(\"sha256\", \"k\", 32, None))\n");
    assert_ok("    print(crypto.hkdf(\"sha256\", \"k\", 32, None, None))\n");
    assert_ok("    print(crypto.hkdf(\"sha256\", \"k\", 32, b\"salt\", None))\n");
    // AEAD aad=None (both ciphers, encrypt and decrypt).
    assert_ok("    print(crypto.aes256gcm_encrypt(b\"k\", b\"n\", b\"d\", None))\n");
    assert_ok("    print(crypto.aes256gcm_decrypt(b\"k\", b\"n\", b\"d\", None))\n");
    assert_ok("    print(crypto.chacha20poly1305_encrypt(b\"k\", b\"n\", b\"d\", None))\n");
    assert_ok("    print(crypto.chacha20poly1305_decrypt(b\"k\", b\"n\", b\"d\", None))\n");
    // Keyword form of the optional None.
    assert_ok("    print(crypto.hkdf(\"sha256\", \"k\", 32, salt=None, info=None))\n");
    assert_ok("    print(crypto.pbkdf2_hmac(\"sha256\", \"p\", \"s\", 1, dklen=None))\n");
}

#[test]
fn none_rejected_in_required_slots() {
    // Required data slots.
    assert_4024("    print(crypto.hmac_sha256(b\"k\", None))\n");
    assert_4024("    print(crypto.hmac_sha256(None, \"m\"))\n");
    assert_4024("    print(crypto.aes256gcm_encrypt(None, b\"n\", b\"d\"))\n");
    assert_4024("    print(crypto.aes256gcm_encrypt(b\"k\", b\"n\", None))\n");
    assert_4024("    print(crypto.pbkdf2_hmac(None, \"p\", \"s\", 1))\n");
    assert_4024("    print(crypto.hkdf(\"sha256\", None, 32))\n");
    assert_4024("    print(crypto.rsa_sha256_sign(b\"PEM\", None))\n");
    assert_4024("    print(crypto.key_info(None))\n");
    // Required count slots — a function whose size is NOT optional rejects None
    // (the default-size parity for token_hex() is #1948, not here).
    assert_4024("    print(crypto.token_hex(None))\n");
    assert_4024("    print(crypto.random_bytes(None))\n");
    assert_4024("    print(crypto.pbkdf2_hmac(\"sha256\", \"p\", \"s\", None))\n");
    assert_4024("    print(crypto.hkdf(\"sha256\", \"k\", None))\n");
}

// ---------------------------------------------------------------------------
// 3a. `bytearray` / `bytesview` accepted wherever `bytes` is.
// ---------------------------------------------------------------------------

#[test]
fn bytes_like_accepted_everywhere_bytes_is() {
    assert_ok("    print(crypto.hmac_sha256(bytearray(b\"k\"), \"m\"))\n");
    assert_ok("    print(crypto.hmac_sha256(b\"abcde\".view(1, 3), \"m\"))\n");
    assert_ok("    print(crypto.hmac_sha512(\"k\", bytearray(b\"m\")))\n");
    assert_ok("    print(crypto.hmac_sha256_raw(bytearray(b\"k\"), bytearray(b\"m\")))\n");
    assert_ok("    print(crypto.aes256gcm_encrypt(bytearray(32), bytes(12), \"x\"))\n");
    assert_ok("    print(crypto.constant_time_eq(bytearray(b\"a\"), b\"a\"))\n");
    assert_ok("    print(crypto.constant_time_eq(b\"abc\".view(0, 1), b\"a\"))\n");
    assert_ok(
        "    print(crypto.pbkdf2_hmac(\"sha256\", bytearray(b\"p\"), bytearray(b\"s\"), 1))\n",
    );
    assert_ok("    print(crypto.hkdf(\"sha256\", bytearray(b\"k\"), 32, bytearray(b\"s\"), bytearray(b\"i\")))\n");
    assert_ok("    print(crypto.rsa_sha256_sign(bytearray(b\"PEM\"), b\"d\"))\n");
    assert_ok(
        "    print(crypto.rsa_sha256_verify(bytearray(b\"PEM\"), b\"d\", bytearray(b\"s\")))\n",
    );
    assert_ok("    print(crypto.key_info(bytearray(b\"PEM\")))\n");
    assert_ok("    print(crypto.ed25519_public_key_pem(bytearray(b\"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\")))\n");
    assert_ok("    print(crypto.b64url_encode(bytearray(b\"abc\")))\n");
    assert_ok("    auto h = crypto.hmac_new(\"sha256\", bytearray(b\"k\"))\n    crypto.hmac_update(h, bytearray(b\"m\"))\n");
}

// ---------------------------------------------------------------------------
// 3b. The unsigned integer tower is accepted for counts.
// ---------------------------------------------------------------------------

#[test]
fn unsigned_integer_counts_accepted() {
    assert_ok("    uint32 it = 5\n    print(crypto.pbkdf2_hmac(\"sha256\", \"p\", \"s\", it))\n");
    assert_ok(
        "    uint32 dk = 64\n    print(crypto.pbkdf2_hmac(\"sha256\", \"p\", \"s\", 1, dk))\n",
    );
    assert_ok("    uint64 n = 1024\n    print(crypto.hkdf(\"sha256\", \"k\", n))\n");
    assert_ok("    uint8 x = 16\n    print(crypto.random_bytes(x))\n");
    assert_ok("    uint16 y = 32\n    print(crypto.token_hex(y))\n");
    assert_ok("    uint64 b = 100\n    print(crypto.randbelow(b))\n");
    assert_ok("    uint32 nn = 16\n    print(crypto.scrypt(\"p\", \"s\", 2, 8, 1, nn))\n");
}

// ---------------------------------------------------------------------------
// Well-typed baseline calls still pass (no regression).
// ---------------------------------------------------------------------------

#[test]
fn well_typed_calls_still_ok() {
    assert_ok("    print(crypto.random_bytes(16))\n");
    assert_ok("    print(crypto.token_hex(16))\n");
    assert_ok("    print(crypto.pbkdf2_hmac(\"sha256\", \"p\", \"s\", 1000, 32))\n");
    assert_ok("    print(crypto.hkdf(\"sha256\", \"k\", 32, \"salt\", \"info\"))\n");
    assert_ok("    print(crypto.aes256gcm_encrypt(b\"k\", b\"n\", b\"d\", b\"aad\"))\n");
    assert_ok("    print(crypto.hmac_sha256(b\"k\", b\"m\"))\n");
}
