//! Argument-to-parameter binding is checked by sema (#2524, found under epic
//! #2058). A required parameter left unbound, or a parameter bound twice
//! (positionally and by keyword, or by the same keyword twice), is a located
//! ZAP4020 at the call. Before, sema only compared argument COUNTS, so
//! `g(timeout=2.0)` (one argument for one required parameter) and
//! `g(["x"], cmd=["y"])` passed sema and failed later in lowering with an
//! unlocated ZAP6001. These tests are a walled garden around the binding rules,
//! including the shapes that must stay accepted (defaults, variadics, `**`
//! collectors, keyword-only and positional-only parameters, methods).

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
fn assert_message(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}",
    );
}

fn count_message(src: &str, needle: &str) -> usize {
    sema_errors(src)
        .iter()
        .filter(|(_, m)| m.contains(needle))
        .count()
}

const G: &str = "def g(list[str] cmd, float64 timeout=1.0) -> int64:\n    return 1\n\n";

fn with_g(body: &str) -> String {
    format!("{G}def main():\n{body}\n")
}

#[test]
fn missing_required_argument_with_only_keywords() {
    assert_message(
        &with_g("    auto b = g(timeout=2.0)"),
        "ZAP4020",
        "missing required argument 'cmd' to 'g'",
    );
}

#[test]
fn duplicate_positional_and_keyword() {
    assert_message(
        &with_g("    auto a = g([\"x\"], cmd=[\"y\"])"),
        "ZAP4020",
        "'g' got multiple values for parameter 'cmd'",
    );
}

#[test]
fn duplicate_keyword() {
    assert_message(
        &with_g("    auto a = g([\"x\"], timeout=1.0, timeout=2.0)"),
        "ZAP4020",
        "'g' got multiple values for parameter 'timeout'",
    );
}

#[test]
fn missing_and_duplicate_in_one_call() {
    let src = "def h(int64 a, int64 b, int64 c, int64 d=0) -> int64:\n    return a\n\ndef main():\n    auto x = h(d=1, a=1, d=2, a=3)\n";
    assert_eq!(
        count_message(src, "got multiple values for parameter 'd'"),
        1
    );
    assert_eq!(
        count_message(src, "got multiple values for parameter 'a'"),
        1
    );
    assert_eq!(
        count_message(src, "missing required argument 'b' to 'h'"),
        1
    );
    assert_eq!(
        count_message(src, "missing required argument 'c' to 'h'"),
        1
    );
}

#[test]
fn too_few_reported_once_not_per_parameter() {
    // A plainly short call keeps the existing arity error and does not also
    // list every unbound parameter.
    let src = "def h(int64 a, int64 b) -> int64:\n    return a\n\ndef main():\n    auto x = h()\n";
    assert_message(src, "ZAP4020", "too few arguments to 'h'");
    assert_eq!(count_message(src, "missing required argument"), 0);
}

#[test]
fn well_formed_calls_stay_accepted() {
    for body in [
        "    auto a = g([\"x\"])",
        "    auto a = g([\"x\"], 2.0)",
        "    auto a = g([\"x\"], timeout=2.0)",
        "    auto a = g(cmd=[\"x\"])",
        "    auto a = g(timeout=2.0, cmd=[\"x\"])",
    ] {
        assert_ok(&with_g(body));
    }
}

#[test]
fn variadic_and_kwargs_collectors() {
    assert_ok(
        "def v(int64 first, int64... rest) -> int64:\n    return first\n\ndef main():\n    auto a = v(1, 2, 3)\n    auto b = v(1)\n",
    );
    assert_ok(
        "def k(int64 first, int64 **opts) -> int64:\n    return first\n\ndef main():\n    auto a = k(1, x=2, y=3)\n    auto b = k(first=1, x=2)\n",
    );
    assert_message(
        "def k(int64 first, int64 **opts) -> int64:\n    return first\n\ndef main():\n    auto a = k(x=2)\n",
        "ZAP4020",
        "missing required argument 'first' to 'k'",
    );
}

#[test]
fn keyword_only_and_positional_only_parameters() {
    assert_ok(
        "def ko(int64 a, *, int64 b) -> int64:\n    return a\n\ndef main():\n    auto x = ko(1, b=2)\n",
    );
    assert_message(
        "def ko(int64 a, *, int64 b) -> int64:\n    return a\n\ndef main():\n    auto x = ko(1, a=2, b=3)\n",
        "ZAP4020",
        "got multiple values for parameter 'a'",
    );
    assert_message(
        "def ko(int64 a, *, int64 b) -> int64:\n    return a\n\ndef main():\n    auto x = ko(1, a=1)\n",
        "ZAP4020",
        "missing required argument 'b' to 'ko'",
    );
    assert_ok(
        "def po(int64 a, /, int64 b=0) -> int64:\n    return a\n\ndef main():\n    auto x = po(1, b=2)\n    auto y = po(1)\n",
    );
}

#[test]
fn method_calls() {
    let s = "struct S:\n    int64 x\n\n    def m(self, int64 a, int64 b=0) -> int64:\n        return a\n\n";
    assert_ok(&format!(
        "{s}def main():\n    auto o = S(x=1)\n    auto r = o.m(1, b=2)\n    auto t = o.m(a=1)\n"
    ));
    assert_message(
        &format!("{s}def main():\n    auto o = S(x=1)\n    auto r = o.m(b=2)\n"),
        "ZAP4020",
        "missing required argument 'a'",
    );
    assert_message(
        &format!("{s}def main():\n    auto o = S(x=1)\n    auto r = o.m(1, a=2)\n"),
        "ZAP4020",
        "got multiple values for parameter 'a'",
    );
}

#[test]
fn prelude_factory_calls() {
    // A seam-rewritten prelude factory (`process.Popen` -> `__process_popen`)
    // binds the same way.
    assert_message(
        "import process\ndef main():\n    auto p = process.Popen(cwd=\"/\")\n",
        "ZAP4020",
        "missing required argument 'args'",
    );
    assert_message(
        "import process\ndef main():\n    auto p = process.Popen([\"x\"], args=[\"y\"])\n",
        "ZAP4020",
        "got multiple values for parameter 'args'",
    );
    assert_ok("import process\ndef main():\n    auto p = process.Popen(args=[\"x\"], cwd=\"/\")\n");
}
