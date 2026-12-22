//! `xml._*` internal seam is not reachable from user code (#2166).
//!
//! The underscore-prefixed tokenizer/serializer primitives (`_lex_new`,
//! `_lex_next`, `_lex_name`, `_lex_value`, `_esc_text`, `_esc_attr`, `_join`) are
//! the internal seam the prelude DOM builders (`__xml_parse` / `__xml_build`) and
//! the `xml.dumps` serialize walk drive. They take a raw, unchecked cursor handle
//! and sidestep the public API's invariants; a hand-made "cursor" would make the
//! C tokenizer read memory it does not own (the retained-interior-pointer hazard
//! fixed in #2115 — the xml sibling of the json seam #1799). User code must
//! therefore not be able to name them — calling one is a plain "no such function"
//! compile error, exactly as if it did not exist (for user code, it does not).
//! The prelude keeps its access.
//!
//! Host-only (parse + sema, no LLVM): this pins the compile-time gate. The
//! runtime GC-safety of the (traced) cursor is pinned by the
//! `xml_cursor_gc_survive` golden on the full CI matrix.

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

/// Every underscore seam primitive is rejected from user code with the uniform
/// "no function" diagnostic (ZAP3003), regardless of the argument shape passed.
#[test]
fn every_underscore_primitive_is_unreachable_from_user_code() {
    // (method name, a call expression that would otherwise type-check its args)
    let calls = [
        ("_lex_new", "xml._lex_new(\"<a/>\")"),
        ("_lex_next", "xml._lex_next(b\"abc\")"),
        ("_lex_name", "xml._lex_name(b\"abc\")"),
        ("_lex_value", "xml._lex_value(b\"abc\")"),
        ("_esc_text", "xml._esc_text(\"a & b\")"),
        ("_esc_attr", "xml._esc_attr(\"a & b\")"),
        ("_valid_name", "xml._valid_name(\"name\")"),
        ("_lex_fail", "xml._lex_fail(b\"fake\", \"error\")"),
        ("_stream_new", "xml._stream_new()"),
        ("_stream_feed", "xml._stream_feed(b\"fake\", b\"<a/>\", 0)"),
        ("_stream_encoding", "xml._stream_encoding(b\"fake\", 1)"),
        ("_join", "xml._join(7)"),
    ];
    for (method, call) in calls {
        let src = format!("def main():\n    print({call})\n");
        let errs = sema_errors(&src);
        assert!(
            errs.iter().any(|(code, msg)| code == "ZAP3003"
                && msg.contains("xml")
                && msg.contains(method)),
            "expected ZAP3003 'no function {method}' for `{call}`, got: {errs:?}"
        );
    }
}

/// A seam call is rejected even inside a user-defined function: only the
/// prelude's own functions are trusted, never ordinary user code — no matter how
/// the function is named.
#[test]
fn seam_rejected_in_ordinary_user_function() {
    let errs = sema_errors(
        "def parse(str s) -> int64:\n    \
         auto c = xml._lex_new(s, 0)\n    \
         return xml._lex_next(c)\n",
    );
    assert!(
        errs.iter().filter(|(code, _)| code == "ZAP3003").count() >= 2,
        "expected both seam calls rejected, got: {errs:?}"
    );
}

/// A user function whose name merely *looks* internal (a leading underscore) is
/// still user code and gains no access to the seam.
#[test]
fn underscore_named_user_function_is_not_trusted() {
    let errs = sema_errors(
        "def _xml_build(str s) -> int64:\n    \
         auto c = xml._lex_new(s, 0)\n    \
         return xml._lex_next(c)\n",
    );
    assert!(
        errs.iter().filter(|(code, _)| code == "ZAP3003").count() >= 2,
        "expected both seam calls rejected in an underscore-named user fn, got: {errs:?}"
    );
}

/// The PUBLIC surface stays callable from user code: `parse`, `dumps`, `element`.
#[test]
fn public_xml_api_is_still_callable() {
    assert_ok(
        "def main():\n    \
         auto e = xml.parse(\"<r a=\\\"1\\\">hi</r>\")\n    \
         print(xml.dumps(e))\n    \
         print(xml.dumps(xml.element(\"x\")))\n",
    );
}

/// Driving the DOM builder from user code type-checks: `xml.parse` pulls in the
/// prelude `__xml_parse` / `__xml_build`, which legitimately call the `xml._lex_*`
/// seam. If the gate wrongly rejected prelude-origin bodies this program would
/// fail to type-check, so this is the regression guard that the prelude keeps its
/// access.
#[test]
fn prelude_parse_still_reaches_the_seam() {
    assert_ok("def main():\n    print(xml.parse(\"<a><b>x</b><c/></a>\").name)\n");
}

/// `xml.dumps` likewise drives the prelude serialize walk (`xml._esc_*` /
/// `xml._join`); it must type-check end to end from user code.
#[test]
fn prelude_dumps_still_reaches_the_seam() {
    assert_ok(
        "def main():\n    \
         auto e = xml.element(\"root\")\n    \
         print(xml.dumps(e))\n",
    );
}

#[test]
fn pull_parser_cursor_is_an_opaque_handle() {
    let errs = sema_errors(
        "def main():\n    auto p = xml.XMLPullParser()\n    p._cursor = b\"fake\"\n    print(p._cursor[0])\n",
    );
    assert!(
        errs.iter()
            .any(|(_, msg)| msg.contains("xml.Cursor") && msg.contains("bytes")),
        "expected cursor assignment to fail, got {errs:?}",
    );
    assert!(
        errs.iter()
            .any(|(_, msg)| msg.contains("cannot be indexed")),
        "expected cursor indexing to fail, got {errs:?}",
    );
}
