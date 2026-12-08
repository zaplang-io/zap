use zapc_sema::check_str;

fn diagnostics(src: &str) -> Vec<String> {
    let (errors, parse, lex) = check_str(src);
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    errors.into_iter().map(|e| e.code.to_string()).collect()
}

#[test]
fn crypto_byte_results_fixture_type_checks() {
    let source = include_str!("../../../tests/golden/crypto_byte_results.zap");
    assert_eq!(diagnostics(source), Vec::<String>::new());
}

#[test]
fn digest_operations_require_a_hash_context() {
    for ty in [
        "bytes",
        "str",
        "int64",
        "bool",
        "float64",
        "bytearray",
        "pyobject",
    ] {
        for call in [
            "crypto.update(value, b\"\")",
            "crypto.update(data=b\"\", h=value)",
            "crypto.digest(value)",
            "crypto.digest(h=value)",
            "crypto.hexdigest(value)",
            "crypto.hexdigest(h=value)",
        ] {
            let src = format!("import crypto\ndef check({ty} value):\n    {call}\n");
            assert!(diagnostics(&src).contains(&"ZAP4024".into()), "{src}");
        }
        let src = format!(
            "import crypto\ndef check({ty} value):\n    auto h = crypto.sha256_new()\n    h = value\n"
        );
        assert!(diagnostics(&src).contains(&"ZAP4001".into()), "{src}");
    }
}

#[test]
fn context_families_and_byte_buffers_are_distinct() {
    let prefix = "import crypto\ndef check():\n    auto h = crypto.sha256_new()\n    auto mac = crypto.hmac_new(\"sha256\", b\"k\")\n";
    for stmt in [
        "crypto.update(mac, b\"\")",
        "crypto.update(h=mac, data=b\"\")",
        "crypto.digest(mac)",
        "crypto.digest(h=mac)",
        "crypto.hexdigest(mac)",
        "crypto.hexdigest(h=mac)",
        "crypto.hmac_update(h, b\"\")",
        "crypto.hmac_update(h=h, data=b\"\")",
        "crypto.hmac_digest(h)",
        "crypto.hmac_digest(h=h)",
        "crypto.hmac_hexdigest(h)",
        "crypto.hmac_hexdigest(h=h)",
        "bytes b = h",
        "auto b = bytes(h)",
        "auto b = h[0]",
        "auto b = h[:]",
        "h[0] = 1",
        "print(h)",
    ] {
        let src = format!("{prefix}    {stmt}\n");
        assert!(!diagnostics(&src).is_empty(), "{stmt}");
    }

    let legal = format!(
        "{prefix}    auto alias = h\n    crypto.update(h=alias, data=b\"abc\")\n    bytes b = crypto.digest(alias)\n    str s = crypto.hexdigest(h=h)\n    crypto.hmac_update(mac, b)\n    assert alias is h\n"
    );
    assert_eq!(diagnostics(&legal), Vec::<String>::new());
}

#[test]
fn earlier_type_errors_do_not_cascade_at_crypto_context_calls() {
    let src = r#"import crypto
def check():
    auto h = undefined_context
    crypto.update(h, b"")
    crypto.update(data=b"", h=h)
    auto hash_raw = crypto.digest(h)
    auto hash_hex = crypto.hexdigest(h=h)
    crypto.hmac_update(h, b"")
    crypto.hmac_update(data=b"", h=h)
    auto mac_raw = crypto.hmac_digest(h)
    auto mac_hex = crypto.hmac_hexdigest(h=h)
"#;
    assert_eq!(diagnostics(src), ["ZAP3001"]);
}
