//! `int ** <negative constant>` promotes to `f64` (#2177, CPython parity).
//!
//! CPython evaluates `2 ** -1` to the float `0.5`; Zap used to raise a
//! `ValueError` ("negative exponent not supported for integer **"). #2177 adopts
//! CPython's promotion for the statically-decidable case: when the exponent is a
//! compile-time-constant negative integer, an all-integer `**` is typed `f64`.
//! A non-negative constant exponent keeps the wrapping-int64 result (D-0019), and
//! a *runtime*-valued negative exponent cannot change the static type, so it
//! stays integer and raises at runtime (the residual, documented divergence —
//! see decisions/lang/2177-int-pow-negative-exponent.md). These front-end checks
//! pin the inferred type via assignability; the runtime values (`2 ** -1 == 0.5`,
//! `0 ** -1` -> ZeroDivisionError) are pinned by the CPython-diff corpus.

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
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}"
    );
}

// ---- the negative constant exponent is a float ------------------------------

#[test]
fn negative_constant_exponent_is_float() {
    // The result binds to an `f64` annotation (so it is typed `f64`, not `int`).
    assert_ok("def main():\n    f64 x = 2 ** -1\n    print(x)\n");
    assert_ok("def main():\n    f64 x = 2 ** -2\n    print(x)\n");
    // A parenthesized / nested-unary negative constant is still recognized.
    assert_ok("def main():\n    f64 x = (-2) ** (-1)\n    print(x)\n");
    // The same promotion holds for a narrow-width integer base.
    assert_ok("def main():\n    int8 b = 2\n    f64 x = b ** -1\n    print(x)\n");
}

#[test]
fn negative_constant_exponent_is_not_an_integer() {
    // The promoted `f64` is NOT assignable back to an integer annotation
    // (ZAP4001) — the old integer-typed behavior is gone.
    assert_code(
        "def main():\n    int64 x = 2 ** -1\n    print(x)\n",
        "ZAP4001",
    );
}

// ---- non-negative constant exponent stays integer ---------------------------

#[test]
fn nonnegative_constant_exponent_stays_int() {
    // `2 ** 3`, `2 ** 0` keep the wrapping-int64 result (D-0019).
    assert_ok("def main():\n    int64 x = 2 ** 3\n    print(x)\n");
    assert_ok("def main():\n    int64 x = 2 ** 0\n    print(x)\n");
}

// ---- runtime (non-constant) exponent cannot promote -------------------------

#[test]
fn runtime_negative_exponent_keeps_int_type() {
    // A runtime-valued exponent is not statically known to be negative, so the
    // result stays `int` (and raises `ValueError` at runtime, as before) rather
    // than silently retyping to `f64`. It is therefore assignable to `int64`.
    assert_ok("def main():\n    int64 e = -1\n    int64 x = 2 ** e\n    print(x)\n");
}

// ---- float base is unchanged ------------------------------------------------

#[test]
fn float_base_is_unchanged() {
    // `float ** int` was already `f64`; a negative exponent is fine (no raise).
    assert_ok("def main():\n    f64 x = 2.0 ** -1\n    print(x)\n");
}

// ---- augmented assignment cannot change the target type ---------------------

#[test]
fn aug_assign_pow_negative_on_int_is_rejected() {
    // `x **= -1` would make `x` a float, but an augmented assignment cannot
    // change the declared type of `x`, so on an integer target it is a compile
    // error (ZAP4002) rather than a runtime raise.
    assert_code(
        "def main():\n    int64 x = 2\n    x **= -1\n    print(x)\n",
        "ZAP4002",
    );
}

#[test]
fn aug_assign_pow_negative_on_float_is_ok() {
    // A float target already yields a float, so `**= -1` is fine.
    assert_ok("def main():\n    f64 x = 2.0\n    x **= -1\n    print(x)\n");
}
