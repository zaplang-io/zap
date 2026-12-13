//! Sema-level walled garden for crypto PR2 (#1947/#1948/#1950): the `hmac`
//! handle's methods/attributes and its type distinctness, the `secrets` result
//! types, and the catchability of `crypto.InvalidTag`. The runtime behavior is
//! covered by the goldens; this pins the type-checking contracts that are
//! compile errors (and so cannot be golden-tested).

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

#[track_caller]
fn assert_ok(body: &str) {
    let src = format!("def f():\n{body}\n");
    let errs = sema_errors(&src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(body: &str, code: &str) {
    let src = format!("def f():\n{body}\n");
    let errs = sema_errors(&src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}",
    );
}

#[test]
fn hmac_handle_methods_and_attrs_typecheck() {
    assert_ok(
        "    auto h = hmac.new(b\"k\", b\"m\", \"sha256\")\n\
         \x20   h.update(b\"more\")\n\
         \x20   auto d = h.digest()\n\
         \x20   auto x = h.hexdigest()\n\
         \x20   auto c = h.copy()\n\
         \x20   auto n = h.name\n\
         \x20   auto ds = h.digest_size\n\
         \x20   auto bs = h.block_size\n",
    );
}

#[test]
fn hmac_handle_unknown_method_rejected() {
    assert_code(
        "    auto h = hmac.new(b\"k\", b\"m\", \"sha256\")\n\
         \x20   h.finalize()\n",
        "ZAP4080",
    );
}

#[test]
fn hmac_handle_unknown_attribute_rejected() {
    assert_code(
        "    auto h = hmac.new(b\"k\", b\"m\", \"sha256\")\n\
         \x20   auto z = h.secret\n",
        "ZAP4065",
    );
}

#[test]
fn hmac_handle_attributes_are_read_only() {
    assert_code(
        "    auto h = hmac.new(b\"k\", b\"m\", \"sha256\")\n\
         \x20   h.name = \"x\"\n",
        "ZAP4001",
    );
}

#[test]
fn hmac_handle_is_not_bytes() {
    // The opaque handle is not a bytes-like value: it cannot stand in where
    // bytes are expected (no slicing/printing of the key material).
    assert_code(
        "    auto h = hmac.new(b\"k\", b\"m\", \"sha256\")\n\
         \x20   auto bad = crypto.sha256(h)\n",
        "ZAP4024",
    );
}

#[test]
fn hmac_handle_distinct_from_self_contained_hmac() {
    // crypto.hmac_new returns the self-contained HMAC handle, which is a
    // different type from the hmac module's handle: it cannot be passed to the
    // hmac handle's methods, and vice versa.
    assert_code(
        "    auto h = crypto.hmac_new(\"sha256\", \"k\")\n\
         \x20   auto d = hmac.compare_digest(h, h)\n",
        "ZAP4024",
    );
}

#[test]
fn secrets_result_types() {
    // randbits / randbelow are bigint; token_bytes is bytes, token_hex/urlsafe
    // are str; choice yields the element type.
    assert_ok(
        "    bigint a = secrets.randbits(8)\n\
         \x20   bigint b = secrets.randbelow(10)\n\
         \x20   bytes tb = secrets.token_bytes(4)\n\
         \x20   str th = secrets.token_hex(4)\n\
         \x20   str tu = secrets.token_urlsafe(4)\n\
         \x20   int64 c = secrets.choice([1, 2, 3])\n\
         \x20   str cs = secrets.choice(\"abc\")\n",
    );
}

#[test]
fn secrets_choice_requires_a_sequence() {
    assert_code("    auto c = secrets.choice(42)\n", "ZAP4024");
}

#[test]
fn crypto_invalid_tag_is_catchable() {
    // `except crypto.InvalidTag` and the broader `except ValueError` both parse
    // and type-check as exception handlers.
    assert_ok(
        "    try:\n\
         \x20       auto p = crypto.aes256gcm_decrypt(b\"k\", b\"n\", b\"c\")\n\
         \x20   except crypto.InvalidTag:\n\
         \x20       auto a = 1\n\
         \x20   except ValueError:\n\
         \x20       auto b = 2\n",
    );
}
