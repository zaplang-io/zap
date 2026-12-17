//! `json._*` internal seam is not reachable from user code (#1799).
//!
//! The underscore-prefixed tokenizer/serializer primitives (`_lex_new`,
//! `_lex_next`, `_lex_int`, `_lex_float`, `_lex_num`, `_lex_str`, `_escape`, `_i64_str`,
//! `_f64_str`, `_obj_keys`, `_join`) are the internal seam the prelude DOM
//! builders and `JsonScanner` drive. They take raw, unchecked cursor/handle/list
//! values; a hand-made "cursor" would make the C tokenizer read memory it does
//! not own. User code must therefore not be able to name them — calling one is a
//! plain "no such function" compile error, exactly as if it did not exist (for
//! user code, it does not). The prelude keeps its access.
//!
//! Host-only (parse + sema, no LLVM): this pins the compile-time gate. The
//! runtime GC-safety of the (now traced) cursor is pinned by the
//! `json_scan_gc_*` / `json_loads_gc_*` / `yaml_load_gc_*` goldens on the full
//! CI matrix.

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
        ("_lex_new", "json._lex_new(\"[]\")"),
        ("_lex_next", "json._lex_next(b\"abc\")"),
        ("_lex_int", "json._lex_int(b\"abc\")"),
        ("_lex_float", "json._lex_float(b\"abc\")"),
        ("_lex_num", "json._lex_num(b\"abc\")"),
        ("_lex_str", "json._lex_str(b\"\")"),
        ("_escape", "json._escape(5)"),
        ("_i64_str", "json._i64_str(5)"),
        ("_f64_str", "json._f64_str(5.0)"),
        ("_obj_keys", "json._obj_keys(7)"),
        ("_join", "json._join(7)"),
        // Prefix decoding and formatted escaping (#1813, #1808).
        ("_lex_prefix", "json._lex_prefix(\"1\", 0)"),
        ("_lex_end", "json._lex_end(b\"abc\")"),
        ("_escape_fmt", "json._escape_fmt(\"a\", True)"),
    ];
    for (method, call) in calls {
        let src = format!("def main():\n    print({call})\n");
        let errs = sema_errors(&src);
        assert!(
            errs.iter().any(|(code, msg)| code == "ZAP3003"
                && msg.contains("json")
                && msg.contains(method)),
            "expected ZAP3003 'no function {method}' for `{call}`, got: {errs:?}"
        );
    }
}

/// A seam call is rejected even inside a user-defined function whose name merely
/// looks internal but is genuinely user code is not special-cased here — only
/// the prelude's own functions are trusted. (A normally-named user function is
/// the common case.)
#[test]
fn seam_rejected_in_ordinary_user_function() {
    let errs = sema_errors(
        "def parse(str s) -> int64:\n    \
         auto c = json._lex_new(s)\n    \
         return json._lex_next(c)\n",
    );
    assert!(
        errs.iter().filter(|(code, _)| code == "ZAP3003").count() >= 2,
        "expected both seam calls rejected, got: {errs:?}"
    );
}

/// The PUBLIC surface stays callable from user code: `loads`, `dumps`, `scan`.
#[test]
fn public_json_api_is_still_callable() {
    assert_ok("def main():\n    auto v = json.loads(\"[1, 2, 3]\")\n    print(json.dumps(v))\n");
}

/// Driving the scanner from user code type-checks: `for t in json.scan(src)`
/// pulls in the prelude `JsonScanner`, whose `__next__` legitimately calls the
/// `json._lex_*` seam. If the gate wrongly rejected prelude-origin bodies this
/// program would fail to type-check, so this is the regression guard that the
/// prelude keeps its access.
#[test]
fn prelude_scanner_still_reaches_the_seam() {
    assert_ok(
        "def main():\n    \
         auto n = 0\n    \
         for t in json.scan(\"[1, 2, 3]\"):\n        \
         n = n + 1\n    \
         print(n)\n",
    );
}

/// `json.loads` likewise drives the prelude DOM builders (`__json_loads` →
/// `__json_value` → `_lex_*`); it must type-check end to end from user code.
#[test]
fn prelude_loads_still_reaches_the_seam() {
    assert_ok("def main():\n    print(json.loads(\"{\\\"k\\\": [1, true, null]}\"))\n");
}
