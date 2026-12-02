//! `math` module — sema shape/arity/type checks for the #973 scalar additions
//! (D-0234).
//!
//! Exhaustive type-checking for the new surface: the integer-math group returns
//! `int` (and rejects a float argument); the angle / hyperbolic / accurate /
//! special functions and the compose forms return `float64`; `isfinite` and
//! `isclose` return `bool`; `modf`/`frexp` return the right tuple shapes; and
//! the reductions are element-typed (`prod`/`sumprod`) or float (`fsum`/`dist`).
//! Also the argument type/arity diagnostics. Host-only (parse + sema), no LLVM.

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
        "expected a {code} error, got: {errs:?}",
    );
}

/// Assert the program produces at least one sema error (code-agnostic), used for
/// the return-type negatives where a float result is assigned to an `int` slot.
#[track_caller]
fn assert_any_err(src: &str) {
    let errs = sema_errors(src);
    assert!(!errs.is_empty(), "expected a sema error, got none");
}

fn prog(body: &str) -> String {
    format!("def f():\n{body}\n")
}

// ---------------------------------------------------------------------------
// Integer math -> int. An annotated `int` local forces the return-type check.
// ---------------------------------------------------------------------------

#[test]
fn integer_math_returns_int() {
    assert_ok(&prog("    int g = math.gcd(12, 8)\n"));
    assert_ok(&prog("    int l = math.lcm(4, 6)\n"));
    assert_ok(&prog("    int fa = math.factorial(6)\n"));
    assert_ok(&prog("    int c = math.comb(5, 2)\n"));
    assert_ok(&prog("    int p = math.perm(5, 2)\n"));
    assert_ok(&prog("    int s = math.isqrt(17)\n"));
}

#[test]
fn integer_math_rejects_float_argument() {
    assert_code(&prog("    auto g = math.gcd(12.0, 8.0)\n"), "ZAP4024");
    assert_code(&prog("    auto fa = math.factorial(6.5)\n"), "ZAP4024");
    assert_code(&prog("    auto c = math.comb(5.0, 2)\n"), "ZAP4024");
    assert_code(&prog("    auto s = math.isqrt(17.0)\n"), "ZAP4024");
}

#[test]
fn integer_math_arity() {
    // gcd / lcm are variadic (0+ args, #1775): single- and multi-argument forms
    // are valid now (gcd(12) == 12, lcm(1,2,3) == 6).
    assert_ok(&prog("    int g = math.gcd(12)\n"));
    assert_ok(&prog("    int l = math.lcm(1, 2, 3)\n"));
    assert_ok(&prog("    int g0 = math.gcd()\n"));
    // factorial takes exactly 1, comb exactly 2.
    assert_code(&prog("    auto fa = math.factorial(1, 2)\n"), "ZAP4025");
    assert_code(&prog("    auto c = math.comb(5)\n"), "ZAP4025");
}

// #1771: a bigint argument to the integer-math group is rejected (no
// arbitrary-precision path; the 64-bit domain only).
#[test]
fn integer_math_rejects_bigint() {
    assert_code(
        &prog("    bigint a = bigint(12)\n    auto g = math.gcd(a, a)\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    bigint a = bigint(5)\n    auto f = math.factorial(a)\n"),
        "ZAP4024",
    );
}

// #1770: non-numeric arguments to real-valued functions are rejected.
#[test]
fn real_functions_reject_non_numeric() {
    assert_code(&prog("    auto v = math.sqrt(\"abc\")\n"), "ZAP4024");
    assert_code(&prog("    auto v = math.hypot(\"a\", 1.0)\n"), "ZAP4024");
    assert_code(&prog("    auto v = math.fabs((1.0, 2.0))\n"), "ZAP4024");
    assert_code(&prog("    auto v = math.ldexp(1.0, 2.7)\n"), "ZAP4024");
    assert_code(&prog("    bool b = math.isnan([1.0])\n"), "ZAP4024");
}

// ---------------------------------------------------------------------------
// Unary / binary float additions -> float64.
// ---------------------------------------------------------------------------

#[test]
fn unary_float_additions_return_float() {
    for f in [
        "degrees", "radians", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh", "expm1", "log1p",
        "exp2", "cbrt", "gamma", "lgamma", "erf", "erfc",
    ] {
        assert_ok(&prog(&format!("    float v = math.{f}(1.0)\n")));
        assert_code(
            &prog(&format!("    auto v = math.{f}(1.0, 2.0)\n")),
            "ZAP4025",
        );
    }
}

#[test]
fn binary_float_additions_return_float() {
    assert_ok(&prog("    float v = math.copysign(1.0, -2.0)\n"));
    assert_ok(&prog("    float v = math.nextafter(1.0, 2.0)\n"));
    assert_ok(&prog("    float v = math.remainder(7.0, 3.0)\n"));
    assert_ok(&prog("    float v = math.ldexp(1.5, 3)\n"));
    assert_code(&prog("    auto v = math.copysign(1.0)\n"), "ZAP4025");
    assert_code(&prog("    auto v = math.ldexp(1.5)\n"), "ZAP4025");
}

// An integer argument widens to the float slot (as for `sqrt(16)`), so a mixed
// int/float call still type-checks.
#[test]
fn float_additions_accept_int_argument() {
    assert_ok(&prog("    float v = math.cbrt(27)\n"));
    assert_ok(&prog("    float v = math.ldexp(2, 3)\n"));
}

// ---------------------------------------------------------------------------
// Classification / compare -> bool.
// ---------------------------------------------------------------------------

#[test]
fn isfinite_returns_bool() {
    assert_ok(&prog("    bool b = math.isfinite(1.0)\n"));
    assert_code(&prog("    auto b = math.isfinite(1.0, 2.0)\n"), "ZAP4025");
}

#[test]
fn isclose_returns_bool_and_arity_range() {
    assert_ok(&prog("    bool b = math.isclose(1.0, 1.0)\n"));
    assert_ok(&prog("    bool b = math.isclose(1.0, 1.1, rel_tol=0.2)\n"));
    assert_ok(&prog("    bool b = math.isclose(1.0, 1.1, 0.2, 0.0)\n"));
    // Below the minimum (2) and above the maximum (4) argument count.
    assert_code(&prog("    auto b = math.isclose(1.0)\n"), "ZAP4025");
    assert_code(
        &prog("    auto b = math.isclose(1.0, 1.0, 0.1, 0.2, 0.3)\n"),
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// modf -> (float, float); frexp -> (float, int). Unpack + annotate each slot.
// ---------------------------------------------------------------------------

#[test]
fn modf_returns_float_pair() {
    assert_ok(&prog(
        "    auto frac, ip = math.modf(3.5)\n    float a = frac\n    float b = ip\n",
    ));
}

#[test]
fn frexp_returns_float_int_pair() {
    assert_ok(&prog(
        "    auto m, e = math.frexp(8.0)\n    float a = m\n    int b = e\n",
    ));
    // The exponent is an int, not a float: assigning it to a float widens (ok),
    // but the mantissa assigned to an int must fail.
    assert_any_err(&prog("    auto m, e = math.frexp(8.0)\n    int bad = m\n"));
}

// ---------------------------------------------------------------------------
// Reductions. prod/sumprod are element-typed; fsum/dist are float.
// ---------------------------------------------------------------------------

#[test]
fn prod_is_element_typed() {
    assert_ok(&prog(
        "    auto xs = [1, 2, 3]\n    int p = math.prod(xs)\n",
    ));
    assert_ok(&prog(
        "    auto xs = [1.0, 2.0, 3.0]\n    float p = math.prod(xs)\n",
    ));
}

#[test]
fn sumprod_is_element_typed() {
    assert_ok(&prog(
        "    auto xs = [1, 2, 3]\n    auto ys = [4, 5, 6]\n    int s = math.sumprod(xs, ys)\n",
    ));
    assert_ok(&prog(
        "    auto xs = [1.0, 2.0]\n    auto ys = [3.0, 4.0]\n    float s = math.sumprod(xs, ys)\n",
    ));
}

#[test]
fn fsum_and_dist_return_float() {
    assert_ok(&prog(
        "    auto xs = [0.1, 0.2, 0.3]\n    float s = math.fsum(xs)\n",
    ));
    assert_ok(&prog(
        "    auto p = [1.0, 2.0]\n    auto q = [4.0, 6.0]\n    float d = math.dist(p, q)\n",
    ));
}

/// The golden fixtures must at least parse + sema-check cleanly on the host (the
/// runtime values are verified by the golden runner on CI).
#[test]
fn golden_fixture_sema_checks() {
    for name in [
        "math_scalar_fns",
        "math_domain_range",
        "math_reductions",
        "math_new_surface",
        "math_integer_unsigned",
    ] {
        let path = format!(
            "{}/../../tests/golden/{name}.zap",
            env!("CARGO_MANIFEST_DIR")
        );
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|_| panic!("golden fixture {name} should exist"));
        let errs = sema_errors(&src);
        assert!(errs.is_empty(), "golden {name} has sema errors: {errs:?}");
    }
}

#[test]
fn reductions_reject_bad_arguments() {
    // A non-iterable argument is rejected.
    assert_code(&prog("    auto p = math.prod(5)\n"), "ZAP4024");
    assert_code(&prog("    auto s = math.fsum(5)\n"), "ZAP4024");
    // An iterable of a non-numeric element is rejected.
    assert_code(
        &prog("    auto xs = [\"a\", \"b\"]\n    auto s = math.fsum(xs)\n"),
        "ZAP4024",
    );
    // prod's `start` must be a real number, not a list.
    assert_code(
        &prog("    auto xs = [1.0]\n    auto s = math.prod(xs, xs)\n"),
        "ZAP4024",
    );
    // Arity: dist takes two iterables.
    assert_code(
        &prog("    auto xs = [1.0]\n    auto d = math.dist(xs)\n"),
        "ZAP4025",
    );
}

// #1774: the reductions accept integer lists, other iterables, and empty
// literals; `fsum`/`dist` return float64, `prod` is element-typed,
// `sumprod` accepts mixed int/float.
#[test]
fn reductions_accept_int_lists_and_iterables() {
    // fsum / dist over an INT list -> float64.
    assert_ok(&prog(
        "    auto xs = [1, 2, 3]\n    float s = math.fsum(xs)\n",
    ));
    assert_ok(&prog("    float d = math.dist([0, 0], [3, 4])\n"));
    // Tuples, sets, ranges, generator expressions.
    assert_ok(&prog("    float s = math.fsum((1.0, 2.0, 3.0))\n"));
    assert_ok(&prog("    int p = math.prod({1, 2, 3})\n"));
    assert_ok(&prog("    int p = math.prod(range(1, 5))\n"));
    assert_ok(&prog(
        "    float s = math.fsum(x * 0.1 for x in range(10))\n",
    ));
    // Empty literals.
    assert_ok(&prog("    float s = math.fsum([])\n"));
    assert_ok(&prog("    int p = math.prod([])\n"));
    // prod with keyword-only start.
    assert_ok(&prog(
        "    auto xs = [1, 2]\n    int p = math.prod(xs, start=10)\n",
    ));
    // sumprod with mixed int / float inputs -> float64.
    assert_ok(&prog(
        "    auto a = [1, 2, 3]\n    auto b = [0.5, 0.5, 0.5]\n    float s = math.sumprod(a, b)\n",
    ));
}
