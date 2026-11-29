//! `zap fmt` rendering of the `Any` boundary cast `expr as T` (#1727). New /
//! edited `.zap` fixtures must be `zap fmt`-canonical (a CI gate), so the
//! formatter must render the cast and reach a fixed point with the parser's
//! precedence (tighter than binary, looser than unary).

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

#[test]
fn bare_cast_renders_canonically() {
    check(
        "def main():\n    Any a = Any(1)\n    int64 n = a as int64\n",
        "def main():\n    Any a = Any(1)\n    int64 n = a as int64\n",
    );
}

#[test]
fn widen_to_any_renders() {
    check(
        "def main():\n    int64 n = 7\n    Any a = n as Any\n",
        "def main():\n    int64 n = 7\n    Any a = n as Any\n",
    );
}

#[test]
fn cast_in_a_binary_expression_needs_no_parens() {
    // `(x as int64) + 1` round-trips without parentheses: the cast binds tighter
    // than `+`.
    check(
        "def main():\n    Any a = Any(1)\n    int64 n = a as int64 + 1\n",
        "def main():\n    Any a = Any(1)\n    int64 n = a as int64 + 1\n",
    );
}

#[test]
fn a_looser_operand_is_parenthesized_under_the_cast() {
    // `(a + b) as Any`: the cast operand binds looser, so the parens stay.
    check(
        "def main():\n    int64 a = 1\n    int64 b = 2\n    Any v = (a + b) as Any\n",
        "def main():\n    int64 a = 1\n    int64 b = 2\n    Any v = (a + b) as Any\n",
    );
}
