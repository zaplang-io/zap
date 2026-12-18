//! `str.encode(encoding="utf-8", errors="strict") -> bytes` and
//! `bytes(source, encoding, errors)` / `bytearray(source, encoding, errors)`
//! (#2519), CPython's signatures. Before #2519 `str.encode()` returned
//! `list[int64]`, took no arguments, and `bytes(s, "utf-8")` was rejected.
//!
//! Host-only (parse + sema). The runtime behaviour (codecs, error handlers,
//! `UnicodeEncodeError` / `LookupError`) is pinned by the
//! `str_encode_2519` golden.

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
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_err(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}"
    );
}

fn prog(body: &str) -> String {
    format!("def f(str s):\n{body}\n")
}

// ---------------------------------------------------------------------------
// str.encode
// ---------------------------------------------------------------------------

#[test]
fn encode_returns_bytes_in_every_argument_shape() {
    for call in [
        "s.encode()",
        "s.encode(\"utf-8\")",
        "s.encode(\"ascii\", \"replace\")",
        "s.encode(encoding=\"latin-1\")",
        "s.encode(errors=\"ignore\")",
        "s.encode(errors=\"xmlcharrefreplace\", encoding=\"ascii\")",
        "s.encode(\"ascii\", errors=\"backslashreplace\")",
        "\"literal\".encode()",
        "(s + \"x\").encode(\"UTF8\")",
    ] {
        assert_ok(&prog(&format!("    bytes b = {call}\n")));
    }
    // Names that are runtime values are fine: the codec is looked up at run time.
    assert_ok(&prog(
        "    str enc = \"ascii\"\n    str err = \"strict\"\n    bytes b = s.encode(enc, err)\n",
    ));
}

#[test]
fn encode_result_is_bytes_not_a_list() {
    // The old `list[int64]` result no longer type-checks ...
    let errs = sema_errors(&prog("    list[int64] l = s.encode()\n"));
    assert!(
        !errs.is_empty(),
        "str.encode() must no longer produce list[int64]"
    );
    // ... while the bytes surface does: len, indexing, bytes ops, decode back.
    assert_ok(&prog(
        "    auto b = s.encode()\n    int64 n = len(b)\n    auto first = b[0]\n    \
         bytes joined = b + b\"!\"\n    str back = str(b, \"utf-8\")\n",
    ));
    // Feeding the result to bytes-taking APIs (the #2509 hint).
    assert_ok(
        "import io\n\ndef f(str s):\n    auto raw = io.BytesIO()\n    \
         raw.write(s.encode())\n    raw.write(json.dumps([1]).encode())\n",
    );
    // `bytes(s.encode())` (the pre-#2519 workaround) still type-checks.
    assert_ok(&prog("    bytes b = bytes(s.encode())\n"));
}

#[test]
fn encode_rejects_bad_arguments() {
    assert_err(
        &prog("    auto b = s.encode(1)\n"),
        "ZAP4024",
        "str.encode() encoding must be a str",
    );
    assert_err(
        &prog("    auto b = s.encode(\"ascii\", True)\n"),
        "ZAP4024",
        "str.encode() errors must be a str",
    );
    assert_err(
        &prog("    auto b = s.encode(errors=b\"strict\")\n"),
        "ZAP4024",
        "str.encode() errors must be a str",
    );
    assert_err(
        &prog("    auto b = s.encode(\"a\", \"b\", \"c\")\n"),
        "ZAP4025",
        "str.encode() takes at most 2 arguments",
    );
    assert_err(
        &prog("    auto b = s.encode(codec=\"utf-8\")\n"),
        "ZAP4023",
        "'str.encode' has no parameter named 'codec'",
    );
    assert_err(
        &prog("    auto b = s.encode(\"utf-8\", encoding=\"ascii\")\n"),
        "ZAP4023",
        "got multiple values for parameter 'encoding'",
    );
    assert_err(
        &prog("    auto b = s.encode(encoding=\"ascii\", \"strict\")\n"),
        "ZAP4023",
        "positional argument follows keyword argument",
    );
}

// ---------------------------------------------------------------------------
// bytes(source, encoding, errors) / bytearray(...)
// ---------------------------------------------------------------------------

#[test]
fn bytes_and_bytearray_take_an_encoding() {
    for ctor in ["bytes", "bytearray"] {
        let ty = ctor;
        for args in [
            "s, \"utf-8\"",
            "s, \"ascii\", \"replace\"",
            "s, encoding=\"latin-1\"",
            "s, \"ascii\", errors=\"ignore\"",
            "source=s, encoding=\"utf-8\"",
            "encoding=\"utf-8\", source=s",
            "errors=\"strict\", source=s, encoding=\"ascii\"",
            "\"lit\", \"utf8\"",
        ] {
            assert_ok(&prog(&format!("    {ty} b = {ctor}({args})\n")));
        }
        // The one-argument forms are unchanged, including `source=`.
        assert_ok(&prog(&format!("    {ty} b = {ctor}(s)\n")));
        assert_ok(&prog(&format!("    {ty} b = {ctor}(source=s)\n")));
        assert_ok(&prog(&format!("    {ty} b = {ctor}([1, 2])\n")));
        assert_ok(&prog(&format!("    {ty} b = {ctor}(3)\n")));
    }
}

#[test]
fn bytes_and_bytearray_reject_bad_encoding_calls() {
    for ctor in ["bytes", "bytearray"] {
        // An encoding needs a str source, as in CPython ("encoding without a
        // string argument").
        assert_err(
            &prog(&format!("    auto b = {ctor}(b\"x\", \"utf-8\")\n")),
            "ZAP4024",
            "with an encoding requires a str source",
        );
        assert_err(
            &prog(&format!("    auto b = {ctor}([1], \"utf-8\")\n")),
            "ZAP4024",
            "with an encoding requires a str source",
        );
        assert_err(
            &prog(&format!("    auto b = {ctor}(3, encoding=\"utf-8\")\n")),
            "ZAP4024",
            "with an encoding requires a str source",
        );
        // errors needs an encoding ("string argument without an encoding").
        assert_err(
            &prog(&format!("    auto b = {ctor}(s, errors=\"strict\")\n")),
            "ZAP4025",
            "errors requires an encoding",
        );
        // An encoding needs a source.
        assert_err(
            &prog(&format!("    auto b = {ctor}(encoding=\"utf-8\")\n")),
            "ZAP4025",
            "encoding requires a str source",
        );
        assert_err(
            &prog(&format!("    auto b = {ctor}(s, 8)\n")),
            "ZAP4024",
            "encoding must be a str",
        );
        assert_err(
            &prog(&format!("    auto b = {ctor}(s, \"ascii\", 0)\n")),
            "ZAP4024",
            "errors must be a str",
        );
        assert_err(
            &prog(&format!("    auto b = {ctor}(s, \"a\", \"b\", \"c\")\n")),
            "ZAP4025",
            "takes at most 3 arguments",
        );
        assert_err(
            &prog(&format!("    auto b = {ctor}(s, codec=\"utf-8\")\n")),
            "ZAP4023",
            "has no parameter named 'codec'",
        );
        assert_err(
            &prog(&format!(
                "    auto b = {ctor}(s, \"utf-8\", encoding=\"ascii\")\n"
            )),
            "ZAP4023",
            "got multiple values for parameter 'encoding'",
        );
        assert_err(
            &prog(&format!("    auto b = {ctor}(source=s, \"utf-8\")\n")),
            "ZAP4023",
            "positional argument follows keyword argument",
        );
        // A non-convertible one-argument source keeps its old diagnostic.
        assert_err(
            &prog(&format!("    auto b = {ctor}(source=1.5)\n")),
            "ZAP4024",
            "expects an int count",
        );
    }
    // The result types stay distinct.
    assert!(!sema_errors(&prog("    bytearray b = bytes(s, \"utf-8\")\n")).is_empty());
}

// ---------------------------------------------------------------------------
// UnicodeEncodeError
// ---------------------------------------------------------------------------

#[test]
fn unicode_encode_error_is_a_catchable_value_error() {
    assert_ok(&prog(
        "    try:\n        auto b = s.encode(\"ascii\")\n    \
         except UnicodeEncodeError as e:\n        print(str(e))\n",
    ));
    assert_ok(&prog(
        "    try:\n        auto b = s.encode(\"ascii\")\n    \
         except ValueError:\n        pass\n    \
         except LookupError:\n        pass\n",
    ));
    assert_ok("def main():\n    raise UnicodeEncodeError(\"boom\")\n");
}
