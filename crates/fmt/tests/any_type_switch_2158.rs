//! `zap fmt` rendering of the `Any` type-switch arm `case T binding:` (#2158).
//! New/edited `.zap` fixtures must be `zap fmt`-canonical (a CI gate), so the
//! formatter must render the type pattern and reach a fixed point.

use zapc_fmt::format_source;

fn fmt(s: &str) -> String {
    format_source(s).unwrap_or_else(|e| panic!("format error for {s:?}: {e}"))
}

#[track_caller]
fn check(input: &str, want: &str) {
    let got = fmt(input);
    assert_eq!(
        got, want,
        "\n--- input ---\n{input}\n--- got ---\n{got}\n--- want ---\n{want}"
    );
    let again = fmt(want);
    assert_eq!(again, want, "not idempotent:\n{again}");
}

const CIRCLE: &str = "struct Circle:\n    int64 r\n\n";

#[test]
fn type_pattern_with_binding_renders() {
    let src = format!(
        "{CIRCLE}def main():\n    Any x = Any(Circle(1))\n    match x:\n        case Circle c:\n            pass\n        case _:\n            pass\n",
    );
    check(&src, &src);
}

#[test]
fn underscore_binding_renders() {
    let src = "def main():\n    Any x = Any(1)\n    match x:\n        case str _:\n            pass\n        case _:\n            pass\n";
    check(src, src);
}

#[test]
fn scalar_type_pattern_renders() {
    let src = "def main():\n    Any x = Any(7)\n    match x:\n        case int64 n:\n            pass\n        case _:\n            pass\n";
    check(src, src);
}
