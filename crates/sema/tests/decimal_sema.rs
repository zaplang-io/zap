//! `decimal` module — sema (type-check) behaviour (#981, #981).
//!
//! Host-only (parse + sema, no LLVM). Locks the type surface of the exact
//! base-10 `Decimal`: construction from `str`/`int`, the rejection of a `float`
//! argument (the core correctness guarantee — a silent float hop would reinstate
//! the binary-rounding hazard the type removes), the explicit `from_float`
//! opt-in, and the prelude-struct method surface (`+ - * /`, `quantize`, `div`,
//! comparisons, `to_int`, keyword/default arguments, `list[Decimal]`).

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

const IMP: &str = "import decimal\n";

// --- construction from str / int type-checks to a Decimal value ----------

#[test]
fn construct_from_str_and_int() {
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    return decimal.Decimal(\"1.50\")\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    return decimal.Decimal(42)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    return decimal.Decimal(-7)\n"
    ));
    // the result is a `Decimal` usable where a `Decimal` is expected
    ok(&format!(
        "{IMP}def g(Decimal d) -> Decimal:\n    return d\n\ndef f() -> Decimal:\n    return g(decimal.Decimal(\"1\"))\n"
    ));
}

// --- the headline guarantee: a float argument is a compile error ----------

#[test]
fn float_argument_is_rejected() {
    code(
        &format!("{IMP}def f():\n    auto a = decimal.Decimal(1.5)\n"),
        "ZAP4024",
    );
    // a typed float64 variable is rejected too, not just a literal
    code(
        &format!("{IMP}def f():\n    float64 x = 1.5\n    auto a = decimal.Decimal(x)\n"),
        "ZAP4024",
    );
}

#[test]
fn float_rejection_message_points_to_from_float() {
    let e = errors(&format!(
        "{IMP}def f():\n    auto a = decimal.Decimal(1.5)\n"
    ));
    assert!(
        e.iter()
            .any(|(_, m)| m.contains("from_float") && m.contains("float")),
        "message should steer to decimal.from_float, got: {e:?}",
    );
}

// --- from_float is the explicit opt-in; it wants a float -------------------

#[test]
fn from_float_accepts_floats_and_integers_only() {
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    return decimal.from_float(1.25)\n"
    ));
    code(
        &format!("{IMP}def f():\n    auto a = decimal.from_float(\"1.25\")\n"),
        "ZAP4024",
    );
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    return decimal.from_float(1)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    return Decimal.from_float(f=bigint(12))\n"
    ));
}

// --- arity ----------------------------------------------------------------

#[test]
fn arity_is_enforced() {
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    return decimal.Decimal()\n"
    ));
    code(
        &format!("{IMP}def f():\n    auto a = decimal.Decimal(\"1\", \"2\")\n"),
        "ZAP4025",
    );
    code(
        &format!("{IMP}def f():\n    auto a = decimal.from_float()\n"),
        "ZAP4025",
    );
}

// --- prelude-struct method + operator surface type-checks ------------------

#[test]
fn arithmetic_and_comparison_operators() {
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    auto a = decimal.Decimal(\"0.1\")\n    auto b = decimal.Decimal(\"0.2\")\n    return a + b - a * b\n"
    ));
    ok(&format!(
        "{IMP}def f() -> bool:\n    auto a = decimal.Decimal(\"0.1\")\n    auto b = decimal.Decimal(\"0.3\")\n    return a < b and a <= b and b > a and b >= a and a == a and a != b\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    return decimal.Decimal(\"1\") / decimal.Decimal(\"3\")\n"
    ));
}

#[test]
fn methods_with_keyword_and_default_arguments() {
    // div: prec + rounding both defaulted, partially given, fully given + reordered
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    auto a = decimal.Decimal(\"1\")\n    auto b = decimal.Decimal(\"3\")\n    return a.div(b)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    auto a = decimal.Decimal(\"1\")\n    auto b = decimal.Decimal(\"3\")\n    return a.div(b, prec=10)\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    auto a = decimal.Decimal(\"1\")\n    auto b = decimal.Decimal(\"3\")\n    return a.div(b, rounding=\"ROUND_DOWN\", prec=5)\n"
    ));
    // quantize: exemplar + optional rounding
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    auto a = decimal.Decimal(\"1.005\")\n    return a.quantize(decimal.Decimal(\"0.01\"))\n"
    ));
    ok(&format!(
        "{IMP}def f() -> Decimal:\n    auto a = decimal.Decimal(\"1.005\")\n    return a.quantize(decimal.Decimal(\"0.01\"), rounding=\"ROUND_HALF_UP\")\n"
    ));
}

#[test]
fn conversions_and_introspection() {
    ok(&format!(
        "{IMP}def f() -> int64:\n    return decimal.Decimal(\"1.9\").to_int()\n"
    ));
    ok(&format!(
        "{IMP}def f() -> int64:\n    return decimal.Decimal(\"1.50\").exponent()\n"
    ));
    ok(&format!(
        "{IMP}def f() -> bool:\n    return decimal.Decimal(\"0\").is_zero()\n"
    ));
    ok(&format!(
        "{IMP}def f() -> str:\n    return str(decimal.Decimal(\"1.50\"))\n"
    ));
}

// --- the money use case: a list of line items totalled exactly -------------

#[test]
fn list_of_decimals_totals() {
    ok(&format!(
        "{IMP}def total(list[Decimal] xs) -> Decimal:\n    Decimal acc = decimal.Decimal(0)\n    for x in xs:\n        acc = acc + x\n    return acc\n"
    ));
}

#[test]
fn constructor_accepts_all_exact_integer_types_and_decimal() {
    for ty in [
        "int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64", "usize",
        "bigint", "Decimal",
    ] {
        ok(&format!(
            "{IMP}def f({ty} value) -> Decimal:\n    return decimal.Decimal(value=value)\n"
        ));
    }
    for ty in ["bool", "char", "complex", "list[int64]"] {
        code(
            &format!(
                "{IMP}def f({ty} value) -> Decimal:\n    return decimal.Decimal(value=value)\n"
            ),
            "ZAP4024",
        );
    }
}

#[test]
fn decimal_remaining_operators_have_decimal_results() {
    ok(&format!("{IMP}def f(Decimal a, Decimal b) -> Decimal:\n    a //= b\n    a %= b\n    a **= b\n    return +abs(a) + a.remainder_near(other=b)\n"));
    ok(&format!(
        "{IMP}def f(Decimal a, Decimal b) -> (Decimal, Decimal):\n    return divmod(a, b)\n"
    ));
    for op in ["//", "%", "**"] {
        code(
            &format!("{IMP}def f(Decimal a):\n    auto bad = a {op} \"2\"\n"),
            "ZAP4071",
        );
    }
}

#[test]
fn integer_decimals_mix_without_general_coercion() {
    for ty in [
        "int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64", "usize", "bigint",
    ] {
        for op in [
            "+", "-", "*", "/", "//", "%", "**", "==", "!=", "<", "<=", ">", ">=",
        ] {
            ok(&format!(
                "{IMP}def f(Decimal a, {ty} b):\n    print(a {op} b, b {op} a)\n"
            ));
        }
        for op in ["+=", "-=", "*=", "/=", "//=", "%=", "**="] {
            ok(&format!("{IMP}def f(Decimal a, {ty} b):\n    a {op} b\n"));
        }
    }
    for ty in ["float64", "str", "bool", "char"] {
        for op in ["+", "**", "<"] {
            code(
                &format!("{IMP}def f(Decimal a, {ty} b):\n    print(a {op} b)\n"),
                "ZAP4071",
            );
            let e = errors(&format!(
                "{IMP}def f(Decimal a, {ty} b):\n    print(b {op} a)\n"
            ));
            assert!(!e.is_empty(), "{ty} {op} Decimal must be rejected");
        }
    }
    code(
        &format!("{IMP}def f() -> Decimal:\n    return 1\n"),
        "ZAP4003",
    );
}

#[test]
fn decimal_equality_rejects_float_operands_in_either_order() {
    for float in ["single", "double", "2.0"] {
        for op in ["==", "!="] {
            for (left, right) in [("d", float), (float, "d")] {
                code(
                    &format!(
                        "{IMP}def f(Decimal d, float32 single, float64 double) -> bool:\n    return {left} {op} {right}\n"
                    ),
                    "ZAP4071",
                );
            }
        }
    }
}

#[test]
fn decimal_conversion_builtin_types_and_rejections() {
    for (result, call) in [
        ("bigint", "int(d)"),
        ("bigint", "round(d)"),
        ("float64", "float(d)"),
        ("bool", "bool(d)"),
        ("Decimal", "round(d, 2)"),
        ("Decimal", "round(d, uint64(2))"),
        ("Decimal", "round(d, bigint(2))"),
        ("bigint", "d.to_bigint()"),
    ] {
        ok(&format!(
            "{IMP}def f(Decimal d) -> {result}:\n    return {call}\n"
        ));
    }
    for call in ["int(d, 10)", "round(d, 1.0)", "round(d, True)"] {
        code(
            &format!("{IMP}def f(Decimal d):\n    print({call})\n"),
            "ZAP4024",
        );
    }
}

#[test]
fn decimal_is_hashable_but_its_representation_is_read_only() {
    ok(&format!("{IMP}def f(Decimal d) -> int64:\n    dict[Decimal, int64] values = {{d: 1}}\n    set[Decimal] keys = {{d}}\n    return values[d] + len(keys)\n"));
    for stmt in [
        "d.coeff = bigint(9)",
        "d.exp = 3",
        "d.exp += 1",
        "d.negative = True",
        "setattr(d, \"special\", \"NaN\")",
        "setattr(d, \"exp\", 1)",
        "d.exp = d.exp = 0",
    ] {
        code(&format!("{IMP}def f(Decimal d):\n    {stmt}\n"), "ZAP4001");
    }
    code(
        &format!("{IMP}def f():\n    print(Decimal(coeff=bigint(5), exp=0))\n"),
        "ZAP4025",
    );
    code(
        &format!("{IMP}def f():\n    print(Decimal(bigint(5), 0))\n"),
        "ZAP4025",
    );
}

#[test]
fn rounding_constants_are_strings_and_unknown_constants_fail() {
    ok("import decimal as dec\ndef choose() -> str:\n    return dec.ROUND_HALF_EVEN\n");
    code(
        "import decimal\ndef f():\n    print(decimal.ROUND_UNKNOWN)\n",
        "ZAP3003",
    );
}

#[test]
fn decimal_reductions_have_decimal_type_and_reject_float_start() {
    for expr in [
        "sum(xs)",
        "sum(xs, 2)",
        "sum([], d)",
        "min(d, d)",
        "max(xs, default=d)",
        "min([], default=d)",
    ] {
        ok(&format!(
            "{IMP}def f(list[Decimal] xs, Decimal d) -> Decimal:\n    return {expr}\n"
        ));
    }
    code(
        &format!("{IMP}def f(list[Decimal] xs):\n    print(sum(xs, 1.5))\n"),
        "ZAP4024",
    );
}

#[test]
fn decimal_numeric_format_specs_type_check() {
    for spec in [
        ".2f", ",.2F", ".3e", ".3E", ".3g", ".3G", ".2n", ".1%", "*^14.2f",
    ] {
        ok(&format!(
            "{IMP}def f(Decimal d) -> str:\n    return format(d, \"{spec}\")\n"
        ));
    }
    for spec in ["x", "d", "s", "#.2f", "_.2f"] {
        code(
            &format!("{IMP}def f(Decimal d) -> str:\n    return format(d, \"{spec}\")\n"),
            "ZAP4026",
        );
    }
    for (value, spec) in [("1", ".2%"), ("1000", ",d"), ("1234.5", ",.2f")] {
        code(
            &format!("def f() -> str:\n    return format({value}, \"{spec}\")\n"),
            "ZAP4026",
        );
    }
}
