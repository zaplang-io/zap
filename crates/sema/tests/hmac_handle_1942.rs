//! `crypto` streaming-HMAC handle is a distinct opaque type (#1942).
//!
//! `crypto.hmac_new` used to return the raw context typed as `bytes`, so any
//! value was accepted where an HMAC context was expected (a runtime over-read)
//! and the handle exposed the key (ordinary `bytes` operations read it back
//! out). These host-only sema tests pin the new contract: the handle is a
//! non-forgeable, opaque type — a forged value is a compile error (positional
//! *and* keyword), and the handle has no `bytes`/text surface.
//!
//! The reproductions from the issue, which all passed sema + lowering before,
//! must now be rejected; the legitimate streaming flow must still type-check.

use zapc_sema::check_str;

/// Sema error codes (parse/lex asserted empty) for a program body.
#[track_caller]
fn codes(body: &str) -> Vec<String> {
    let src = format!("import crypto\n\ndef f():\n{body}\n");
    let (terrs, perrs, lerrs) = check_str(&src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs.into_iter().map(|e| e.code.to_string()).collect()
}

#[track_caller]
fn assert_ok(body: &str) {
    let errs = codes(body);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_rejected(body: &str) {
    let errs = codes(body);
    assert!(
        errs.iter().any(|c| c == "ZAP4024"),
        "expected a ZAP4024 type error, got: {errs:?}",
    );
}

/// Rejected with *some* type error (the specific code is incidental — e.g. an
/// operator mismatch is `ZAP4012`, not `ZAP4024`); the point is that the misuse
/// does not compile.
#[track_caller]
fn assert_any_error(body: &str) {
    let errs = codes(body);
    assert!(!errs.is_empty(), "expected a sema error, got none");
}

// ---------------------------------------------------------------------------
// The legitimate streaming flow still type-checks.
// ---------------------------------------------------------------------------

#[test]
fn streaming_flow_accepted() {
    assert_ok(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   crypto.hmac_update(h, \"msg\")\n\
         \x20   auto hex = crypto.hmac_hexdigest(h)\n\
         \x20   auto raw = crypto.hmac_digest(h)\n",
    );
}

#[test]
fn handle_binds_by_keyword() {
    // With the seam rows added, the context argument binds by name.
    assert_ok(
        "    auto h = crypto.hmac_new(hash_name=\"sha256\", key=\"key\")\n\
         \x20   crypto.hmac_update(h=h, data=\"msg\")\n\
         \x20   auto hex = crypto.hmac_hexdigest(h=h)\n\
         \x20   auto raw = crypto.hmac_digest(h=h)\n",
    );
}

// ---------------------------------------------------------------------------
// Reproduction 1 — an arbitrary value is no longer accepted as a context.
// Exhaustive over {int, str, bytes, float, bool, hash handle} × {update,
// hexdigest, digest} × {positional, keyword}.
// ---------------------------------------------------------------------------

#[test]
fn forged_int_rejected_positional() {
    assert_rejected("    crypto.hmac_update(42, \"x\")\n");
    assert_rejected("    auto _ = crypto.hmac_hexdigest(42)\n");
    assert_rejected("    auto _ = crypto.hmac_digest(42)\n");
}

#[test]
fn forged_str_rejected_positional() {
    assert_rejected("    crypto.hmac_update(\"abc\", \"x\")\n");
    assert_rejected("    auto _ = crypto.hmac_hexdigest(\"abc\")\n");
    assert_rejected("    auto _ = crypto.hmac_digest(\"abc\")\n");
}

#[test]
fn forged_bytes_rejected_positional() {
    assert_rejected("    crypto.hmac_update(b\"abc\", \"x\")\n");
    assert_rejected("    auto _ = crypto.hmac_hexdigest(b\"abc\")\n");
    assert_rejected("    auto _ = crypto.hmac_digest(b\"abc\")\n");
}

#[test]
fn forged_float_and_bool_rejected_positional() {
    assert_rejected("    crypto.hmac_update(1.5, \"x\")\n");
    assert_rejected("    auto _ = crypto.hmac_hexdigest(True)\n");
}

#[test]
fn hash_handle_rejected_as_hmac_context_positional() {
    // A streaming-hash handle (crypto.sha256_new -> bytes) is not an HMAC
    // context; it must not stand in for one (issue reproduction 1, case 3).
    assert_rejected("    auto _ = crypto.hmac_hexdigest(crypto.sha256_new())\n");
    assert_rejected("    crypto.hmac_update(crypto.sha256_new(), \"x\")\n");
    assert_rejected("    auto _ = crypto.hmac_digest(crypto.sha256_new())\n");
}

#[test]
fn forged_value_rejected_by_keyword() {
    // A forged value passed as the `h=` keyword still reorders into the handle
    // slot and is type-checked against the opaque handle type.
    assert_rejected("    crypto.hmac_update(h=42, data=\"x\")\n");
    assert_rejected("    crypto.hmac_update(data=\"x\", h=\"abc\")\n");
    assert_rejected("    auto _ = crypto.hmac_hexdigest(h=42)\n");
    assert_rejected("    auto _ = crypto.hmac_digest(h=b\"abc\")\n");
    assert_rejected("    auto _ = crypto.hmac_hexdigest(h=crypto.sha256_new())\n");
}

// ---------------------------------------------------------------------------
// Reproduction 2 — the handle has no `bytes`/text surface, so the key material
// cannot be read back out of it.
// ---------------------------------------------------------------------------

#[test]
fn handle_not_usable_where_bytes_expected() {
    // As a str/bytes data argument to another crypto function.
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = crypto.sha256(h)\n",
    );
    // As the key of a one-shot HMAC.
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = crypto.hmac_sha256(h, \"msg\")\n",
    );
    // Explicit bytes() conversion.
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = bytes(h)\n",
    );
}

#[test]
fn handle_cannot_be_indexed_or_sliced() {
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = h[0]\n",
    );
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = h[0:4]\n",
    );
}

#[test]
fn handle_cannot_be_rendered() {
    // str()/repr()/an f-string reject the opaque handle (Display allow-list),
    // and print — otherwise permissive — rejects it too, so the raw context
    // buffer (and the key inside it) is never written to stdout.
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   print(h)\n",
    );
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = str(h)\n",
    );
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = repr(h)\n",
    );
    assert_rejected(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = f\"{h}\"\n",
    );
}

#[test]
fn handle_cannot_be_concatenated_with_bytes() {
    assert_any_error(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto _ = h + b\"x\"\n",
    );
}

// ---------------------------------------------------------------------------
// The finalized digest is still ordinary bytes/str — only the *handle* is
// opaque. Guards against over-tightening (the walled garden).
// ---------------------------------------------------------------------------

#[test]
fn digest_results_are_ordinary_values() {
    assert_ok(
        "    auto h = crypto.hmac_new(\"sha256\", \"key\")\n\
         \x20   auto raw = crypto.hmac_digest(h)\n\
         \x20   auto n = len(raw)\n\
         \x20   auto eq = raw == crypto.hmac_sha256_raw(\"key\", \"msg\")\n\
         \x20   print(crypto.hmac_hexdigest(h))\n",
    );
}
