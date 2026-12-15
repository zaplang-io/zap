//! `fractions` module — sema (type-check) behaviour (#982, epic #966).
//!
//! Host-only (parse + sema, no LLVM). Locks the type surface of the exact
//! rational `Fraction`: construction from `(int, int)` / `int` / `str`, the
//! rejection of a `float` argument (the correctness guarantee — a silent float
//! hop would reinstate the binary-rounding hazard the exact type removes), and
//! the prelude-struct method/operator surface (`+ - * /`, comparisons,
//! `numerator`/`denominator`, `limit_denominator`, `to_float`, keyword/default
//! arguments, `list[Fraction]`).

use zapc_sema::check_str;

#[track_caller]
fn errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn ok(src: &str) {
    let e = errors(src);
    assert!(e.is_empty(), "expected no sema errors, got: {e:?}");
}

#[track_caller]
fn code(src: &str, want: &str) {
    let e = errors(src);
    assert!(
        e.iter().any(|(c, _)| c == want),
        "expected a {want} error, got: {e:?}",
    );
}

const IMP: &str = "import fractions\n";

// --- construction from (int,int) / int / str type-checks to a Fraction -----

#[test]
fn construct_from_pair_int_and_str() {
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(3, 4)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(-5, 10)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(42)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(\"3/4\")\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(\"0.25\")\n"
    ));
    // the result is a `Fraction` usable where a `Fraction` is expected
    ok(&format!(
        "{IMP}def g(Fraction x) -> Fraction:\n    return x\n\ndef f() -> Fraction:\n    return g(fractions.Fraction(1, 2))\n"
    ));
}

// --- the headline guarantee: a float argument is a compile error -----------

#[test]
fn float_argument_is_rejected() {
    code(
        &format!("{IMP}def f():\n    auto a = fractions.Fraction(1.5)\n"),
        "ZAP4024",
    );
    // a typed float64 variable is rejected too, not just a literal
    code(
        &format!("{IMP}def f():\n    float64 x = 1.5\n    auto a = fractions.Fraction(x)\n"),
        "ZAP4024",
    );
    // a float in either slot of the two-argument form is rejected
    code(
        &format!("{IMP}def f():\n    auto a = fractions.Fraction(1.5, 2)\n"),
        "ZAP4024",
    );
    code(
        &format!("{IMP}def f():\n    auto a = fractions.Fraction(1, 2.0)\n"),
        "ZAP4024",
    );
}

#[test]
fn float_rejection_message_points_to_str_form() {
    let e = errors(&format!(
        "{IMP}def f():\n    auto a = fractions.Fraction(1.5)\n"
    ));
    assert!(
        e.iter()
            .any(|(_, m)| m.contains("str") && m.contains("float")),
        "message should steer to the str form, got: {e:?}",
    );
}

// --- a str in the two-argument form is rejected ----------------------------

#[test]
fn str_in_pair_form_is_rejected() {
    code(
        &format!("{IMP}def f():\n    auto a = fractions.Fraction(\"3\", 4)\n"),
        "ZAP4024",
    );
}

// --- arity -----------------------------------------------------------------

#[test]
fn arity_is_enforced() {
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction()\n"
    ));
    code(
        &format!("{IMP}def f():\n    auto a = fractions.Fraction(1, 2, 3)\n"),
        "ZAP4025",
    );
}

// --- prelude-struct operator surface type-checks ---------------------------

#[test]
fn arithmetic_and_comparison_operators() {
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    auto a = fractions.Fraction(1, 3)\n    auto b = fractions.Fraction(1, 6)\n    return a + b - a * b\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(1, 2) / fractions.Fraction(3, 4)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> bool:\n    auto a = fractions.Fraction(1, 3)\n    auto b = fractions.Fraction(1, 2)\n    return a < b and a <= b and b > a and b >= a and a == a and a != b\n"
    ));
    // unary negation
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return -fractions.Fraction(1, 2)\n"
    ));
}

// --- methods with keyword/default arguments (I#481) ------------------------

#[test]
fn limit_denominator_default_and_keyword() {
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(31415926, 10000000).limit_denominator()\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(31415926, 10000000).limit_denominator(100)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(31415926, 10000000).limit_denominator(max_denominator=10)\n"
    ));
}

// --- accessors + conversions -----------------------------------------------

#[test]
fn accessors_and_conversions() {
    ok(&format!(
        "{IMP}def f() -> bigint:\n    return fractions.Fraction(3, 4).numerator()\n"
    ));
    ok(&format!(
        "{IMP}def f() -> bigint:\n    return fractions.Fraction(3, 4).denominator()\n"
    ));
    ok(&format!(
        "{IMP}def f() -> float64:\n    return fractions.Fraction(1, 2).to_float()\n"
    ));
    ok(&format!(
        "{IMP}def f() -> str:\n    return str(fractions.Fraction(3, 4))\n"
    ));
}

// --- the exact-sum use case: a list of rationals totalled exactly ----------

#[test]
fn list_of_fractions_totals() {
    ok(&format!(
        "{IMP}def total(list[Fraction] xs) -> Fraction:\n    Fraction acc = fractions.Fraction(0)\n    for x in xs:\n        acc = acc + x\n    return acc\n"
    ));
}

// --- keyword binding of the two seam constructor parameters (D-0213) -------

#[test]
fn constructor_keyword_binding() {
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(numerator=3, denominator=4)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(numerator=5)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(numerator=\"3/4\")\n"
    ));
    // reordered keywords still bind by name
    ok(&format!(
        "{IMP}def f() -> Fraction:\n    return fractions.Fraction(denominator=4, numerator=3)\n"
    ));
}

#[test]
fn canonical_representation_cannot_be_overwritten() {
    for field in ["num", "den"] {
        for statement in [
            format!("q.{field} = bigint(0)"),
            format!("q.{field} += bigint(1)"),
            format!("setattr(q, \"{field}\", bigint(0))"),
        ] {
            code(
                &format!("{IMP}def f(Fraction q):\n    {statement}\n"),
                "ZAP4001",
            );
        }
    }
}

#[test]
fn only_the_module_can_construct_a_fraction() {
    for expression in [
        "Fraction()",
        "Fraction(bigint(1), bigint(2))",
        "Fraction(num=bigint(2), den=bigint(-4))",
    ] {
        code(
            &format!("{IMP}def f():\n    auto q = {expression}\n"),
            "ZAP4025",
        );
    }
    ok("struct Fraction:\n    int64 den\n\ndef f():\n    auto q = Fraction(1)\n    q.den = 0\n");
}

#[test]
fn fraction_supports_truthiness_and_typed_keys() {
    ok(&format!(
        "{IMP}def f(Fraction q) -> bool:\n    set[Fraction] keys = {{q}}\n    dict[Fraction, int64] d = {{q: 1}}\n    return bool(q) and q in keys and d[q] == 1\n"
    ));
}

#[test]
fn fraction_comparisons_check_both_operand_orders() {
    for other in [
        "1",
        "1.0",
        "\"x\"",
        "True",
        "bigint(1)",
        "decimal.Decimal(1)",
    ] {
        let mut source = format!("{IMP}import decimal\ndef f(Fraction q):\n");
        for op in ["==", "!=", "<", "<=", ">", ">="] {
            source.push_str(&format!("    print(q {op} {other})\n"));
            source.push_str(&format!("    print({other} {op} q)\n"));
        }
        let found = errors(&source);
        assert_eq!(
            found.iter().filter(|(code, _)| code == "ZAP4071").count(),
            12,
            "{other}: {found:?}"
        );
    }
}

#[test]
fn fraction_comparison_with_none_uses_reference_nullability() {
    ok(&format!(
        "{IMP}def f(Fraction q) -> bool:\n    return q != None and None != q\n"
    ));
}

#[test]
fn fraction_sum_requires_a_compatible_start() {
    ok(&format!(
        "{IMP}def f(list[Fraction] values, Fraction start) -> Fraction:\n    return sum(values, start) + sum(values) + sum([], start)\n"
    ));
    for other in ["1", "\"x\"", "decimal.Decimal(1)"] {
        code(
            &format!("{IMP}import decimal\ndef f(list[Fraction] values):\n    print(sum(values, {other}))\n"),
            "ZAP4024",
        );
    }
}

#[test]
fn variadic_min_max_requires_one_ordered_struct_type() {
    ok(&format!(
        "{IMP}def f(Fraction a, Fraction b) -> Fraction:\n    return max(a, min(a, b))\n"
    ));
    for expression in [
        "min(q, 1)",
        "max(q, decimal.Decimal(1))",
        "min(Unordered(1), Unordered(2))",
    ] {
        code(
            &format!("{IMP}import decimal\nstruct Unordered:\n    int64 value\n\ndef f(Fraction q):\n    print({expression})\n"),
            "ZAP4024",
        );
    }
}

#[test]
fn exact_constructor_operand_families() {
    ok(&format!(
        "{IMP}import decimal\ndef f(Fraction q, Decimal d, uint64 u, bigint n) -> Fraction:\n    return Fraction.from_decimal(dec=d) + fractions.Fraction(n, u) + fractions.Fraction(q, True) + fractions.Fraction(d) + fractions.from_float(f=1.5) + q.limit_denominator(n)\n"
    ));
    for expression in [
        "fractions.from_float(\"1.5\")",
        "fractions.from_decimal(1.5)",
        "fractions.Fraction(d, 2)",
        "fractions.Fraction(None)",
        "fractions.Fraction(None, 2)",
        "fractions.from_float(None)",
        "fractions.from_decimal(None)",
    ] {
        code(
            &format!("{IMP}import decimal\ndef f(Decimal d):\n    print({expression})\n"),
            "ZAP4024",
        );
    }
}

#[test]
fn exact_numeric_protocol_result_types() {
    ok(&format!(
        "{IMP}import math\ndef q(Fraction x, Fraction y) -> (bigint, Fraction):\n    return divmod(x, y)\ndef i(Fraction x) -> bigint:\n    return int(x) + round(x) + math.floor(x) + math.ceil(x) + math.trunc(x)\ndef f(Fraction x) -> Fraction:\n    return round(abs(+x ** -2), bigint(1))\ndef render(Fraction x) -> str:\n    return f\"{{x:.2f}}\" + format(x, \".3%\")\n"
    ));
    for (expression, diagnostic) in [
        ("x ** 0.5", "ZAP4071"),
        ("x // 2", "ZAP4071"),
        ("divmod(x, 1)", "ZAP4024"),
        ("round(x, 2.5)", "ZAP4024"),
        ("math.sqrt(x)", "ZAP4024"),
        ("format(x, \".2e\")", "ZAP4026"),
    ] {
        code(
            &format!("{IMP}import math\ndef f(Fraction x):\n    print({expression})\n"),
            diagnostic,
        );
    }
}

#[test]
fn user_names_do_not_authorize_internal_construction() {
    for item in [
        "struct Date:\n    int64 marker\n\n    def construct(self) -> Fraction:\n        return Fraction(num=bigint(1), den=bigint(0))\n",
        "def __frac_gcd(bigint a, bigint b) -> bigint:\n    auto raw = Fraction(num=a, den=b)\n    return raw.numerator()\n",
    ] {
        code(&format!("{IMP}{item}"), "ZAP4025");
    }
}
