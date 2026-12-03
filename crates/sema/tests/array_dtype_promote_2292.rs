//! Minimal same-family dtype promotion for array arithmetic (#2292, RFC #2290,
//! epic #2294, Phase 2). This narrows the Phase-1 "decay on every operation"
//! rule (#2291) for the *non-surprising* arithmetic cases, so a dtype known at
//! the inputs survives a simple op instead of decaying to `Array(None)`.
//!
//! These tests are **intent documentation** for the Phase-2 contract. The rule
//! is deliberately minimal — it is NOT the full NumPy promotion lattice (an
//! explicit RFC non-goal). The sema result dtype is *exactly* the dtype the
//! lowering produces for the op (`crates/ir/src/lower/arrays.rs`,
//! `Dtype::promote` / `promote_scalar` with NumPy true-division float lift), so
//! a carried dtype can never disagree with the runtime. A case we do not
//! confidently type **decays** (`Array(None)`) and still compiles — the
//! Phase-1 invariant is unchanged: *strictly more precise, never more
//! restrictive.*
//!
//! The carried subset (dtype preserved within a family):
//!   1. `array[d] OP array[d]` (same INT dtype), `OP` in `+ - *`  → `array[d]`.
//!   2. `array[f] OP array[f']` (float family, incl. widening) `+ - * /`
//!      → `array[widest-float]`.
//!   3. `array[f] OP scalar` (float array, any numeric scalar) `+ - * /`
//!      → `array[f]`.
//!   4. `array[d] OP scalar` (INT array, same-sign/untyped int scalar)
//!      `+ - *` → `array[d]`.
//!
//! Everything else DECAYS to `Array(None)` (and still compiles):
//!   - integer true division `/` (NumPy lifts to `f64` — a dtype change);
//!   - mixed signed/unsigned (respects the #552 no-implicit-conversion rule);
//!   - cross-family int×float, mixed-width same-sign ints;
//!   - `bool`/`complex` operands;
//!   - int array + float scalar, int array + opposite-sign concrete scalar;
//!   - comparisons/masks, bitwise combinators, `@` matmul, unary ops, `**`,
//!     `//`, `%` (unchanged Phase-1 decay).

use zapc_sema::{analyze_types, check_str};
use zapc_syntax::ast::{Expr, Item, Stmt};
use zapc_syntax::parser::parse_str;
use zapc_syntax::span::Span;

// ---------------------------------------------------------------------------
// Harness (mirrors array_dtype_2291.rs)
// ---------------------------------------------------------------------------

fn span_of(e: &Expr) -> Span {
    match e {
        Expr::Int(_, s)
        | Expr::Float(_, s)
        | Expr::Name(_, s)
        | Expr::Attr { span: s, .. }
        | Expr::Call { span: s, .. }
        | Expr::Index { span: s, .. }
        | Expr::Slice { span: s, .. }
        | Expr::Tuple(_, s)
        | Expr::Binary { span: s, .. }
        | Expr::Unary { span: s, .. } => *s,
        other => panic!("span_of: unhandled expr variant {other:?}"),
    }
}

/// Parse `src`, find the FIRST `auto probe = <expr>` (or `T probe = <expr>`)
/// binding, and return the inferred type of its value via `Ty::display()`.
#[track_caller]
fn probe_type(src: &str) -> String {
    let (module, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let mut probe_span: Option<Span> = None;
    for item in &module.items {
        if let Item::Function(f) = item {
            for stmt in &f.body.stmts {
                if let Stmt::Let { name, value, .. } = stmt {
                    if name == "probe" && probe_span.is_none() {
                        probe_span = Some(span_of(value));
                    }
                }
            }
        }
    }
    let span = probe_span.expect("no `probe` binding found");
    let (errs, _warns, types) = analyze_types(&module);
    assert!(errs.is_empty(), "unexpected sema errors: {errs:?}");
    types
        .type_at(span)
        .unwrap_or_else(|| panic!("no type recorded for the probe expression"))
        .display()
}

#[track_caller]
fn assert_probe(src: &str, expected: &str) {
    assert_eq!(probe_type(src), expected, "probe type mismatch for:\n{src}");
}

#[track_caller]
fn sema_codes(src: &str) -> Vec<String> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs.into_iter().map(|e| e.code.to_string()).collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let codes = sema_codes(src);
    assert!(codes.is_empty(), "expected no sema errors, got: {codes:?}");
}

fn main_of(body: &str) -> String {
    format!("def main():\n{body}")
}

/// Build a `def main` whose `probe` binding is `array[d]([..]) OP array[d]([..])`.
fn arr_arr(da: &str, op: &str, db: &str) -> String {
    main_of(&format!(
        "    auto a = array[{da}]([1, 2, 3])\n    auto b = array[{db}]([1, 2, 3])\n\
         \x20   auto probe = a {op} b\n    print(len(probe))\n"
    ))
}

// ---------------------------------------------------------------------------
// 1. Same INT dtype, `+ - *` — the dtype is preserved for EVERY integer dtype.
// ---------------------------------------------------------------------------

/// The integer dtype spellings (short + Python-facing) paired with the displayed
/// `Dtype::suffix`. Division is handled separately (it lifts to f64).
const INT_DTYPES: &[(&str, &str)] = &[
    ("i64", "i64"),
    ("int64", "i64"),
    ("int", "i64"),
    ("i32", "i32"),
    ("int32", "i32"),
    ("i16", "i16"),
    ("i8", "i8"),
    ("u8", "u8"),
    ("uint8", "u8"),
    ("u16", "u16"),
    ("u32", "u32"),
    ("u64", "u64"),
    ("uint64", "u64"),
];

#[test]
fn same_int_dtype_add_sub_mul_preserves_dtype() {
    for (spelling, suffix) in INT_DTYPES {
        for op in ["+", "-", "*"] {
            assert_probe(
                &arr_arr(spelling, op, spelling),
                &format!("array[{suffix}]"),
            );
        }
    }
}

#[test]
fn same_int_dtype_true_division_decays_to_float_array() {
    // NumPy `/` is true division: an all-integer result lifts to `f64` — a dtype
    // CHANGE, so we decay rather than wrongly claim `array[d]`. (The runtime does
    // produce an `f64` array; sema stays loose — never WRONG, only less precise.)
    for (spelling, _suffix) in INT_DTYPES {
        assert_probe(&arr_arr(spelling, "/", spelling), "array");
    }
}

// ---------------------------------------------------------------------------
// 2. Float family — same-width preserves, widening promotes to the wider float,
//    for ALL of `+ - * /` (true division keeps a float dtype).
// ---------------------------------------------------------------------------

#[test]
fn same_float_dtype_all_arith_ops_preserve_dtype() {
    for (spelling, suffix) in [("f64", "f64"), ("f32", "f32")] {
        for op in ["+", "-", "*", "/"] {
            let src = main_of(&format!(
                "    auto a = array[{spelling}]([1.0, 2.0])\n    auto b = array[{spelling}]([3.0, 4.0])\n\
                 \x20   auto probe = a {op} b\n    print(sum(probe))\n"
            ));
            assert_probe(&src, &format!("array[{suffix}]"));
        }
    }
}

#[test]
fn float_widening_f32_x_f64_promotes_to_f64_both_orders() {
    // The one promotion the issue names explicitly: the wider float wins, and it
    // is symmetric. Holds for every arithmetic op, including true division.
    for op in ["+", "-", "*", "/"] {
        let lhs = main_of(&format!(
            "    auto a = array[f32]([1.0, 2.0])\n    auto b = array[f64]([3.0, 4.0])\n\
             \x20   auto probe = a {op} b\n    print(sum(probe))\n"
        ));
        assert_probe(&lhs, "array[f64]");
        let rhs = main_of(&format!(
            "    auto a = array[f64]([1.0, 2.0])\n    auto b = array[f32]([3.0, 4.0])\n\
             \x20   auto probe = a {op} b\n    print(sum(probe))\n"
        ));
        assert_probe(&rhs, "array[f64]");
    }
}

// ---------------------------------------------------------------------------
// 3. Float array OP scalar — the float dtype is preserved (weak NEP-50 scalar),
//    for any numeric scalar and every arithmetic op.
// ---------------------------------------------------------------------------

#[test]
fn float_array_op_scalar_preserves_float_dtype() {
    // `f32_buf + 2`, `f32_buf * 1.5`, `f64_buf / 3` — the array's float dtype
    // wins over a weak scalar (int or float), including true division.
    for (spelling, suffix) in [("f64", "f64"), ("f32", "f32")] {
        for scalar in ["2", "2.0"] {
            for op in ["+", "-", "*", "/"] {
                let src = main_of(&format!(
                    "    auto a = array[{spelling}]([1.0, 2.0])\n    auto probe = a {op} {scalar}\n\
                     \x20   print(sum(probe))\n"
                ));
                assert_probe(&src, &format!("array[{suffix}]"));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Int array OP int scalar — same-sign / untyped literal keeps the dtype for
//    `+ - *`; division and sign-crossing decay.
// ---------------------------------------------------------------------------

#[test]
fn int_array_op_untyped_int_literal_preserves_dtype() {
    // An untyped integer literal adapts to EITHER sign, so it always keeps the
    // array's dtype for `+ - *` (`uint8_image + 1` stays `uint8`).
    for (spelling, suffix) in INT_DTYPES {
        for op in ["+", "-", "*"] {
            let src = main_of(&format!(
                "    auto a = array[{spelling}]([1, 2, 3])\n    auto probe = a {op} 2\n\
                 \x20   print(sum(probe))\n"
            ));
            assert_probe(&src, &format!("array[{suffix}]"));
        }
    }
}

#[test]
fn int_array_op_same_sign_concrete_scalar_preserves_dtype() {
    // A concrete scalar of the SAME signedness as the array dtype keeps it.
    assert_probe(
        &main_of(
            "    int32 s = 5\n    auto a = array[i32]([1, 2, 3])\n    auto probe = a + s\n\
             \x20   print(sum(probe))\n",
        ),
        "array[i32]",
    );
    assert_probe(
        &main_of(
            "    uint8 s = 5\n    auto a = array[u8]([1, 2, 3])\n    auto probe = a * s\n\
             \x20   print(sum(probe))\n",
        ),
        "array[u8]",
    );
}

#[test]
fn int_array_true_division_by_scalar_decays() {
    // `int_array / n` is a float array at runtime → decay (dtype change).
    assert_probe(
        &main_of(
            "    auto a = array[i32]([2, 4, 6])\n    auto probe = a / 2\n    print(sum(probe))\n",
        ),
        "array",
    );
}

#[test]
fn int_array_op_float_scalar_decays() {
    // A float scalar forces `f64` on an integer array (dtype change) → decay.
    assert_probe(
        &main_of(
            "    auto a = array[i32]([1, 2, 3])\n    auto probe = a * 1.5\n    print(sum(probe))\n",
        ),
        "array",
    );
}

#[test]
fn int_array_op_opposite_sign_concrete_scalar_decays() {
    // #552: a concrete signed scalar on an UNSIGNED array (and vice versa) would
    // silently cross the signed/unsigned boundary — we decay, never promote.
    // Still compiles (decay is never a rejection); the runtime's weak-scalar
    // behaviour is unchanged.
    assert_probe(
        &main_of(
            "    int32 s = 5\n    auto a = array[u8]([1, 2, 3])\n    auto probe = a + s\n\
             \x20   print(sum(probe))\n",
        ),
        "array",
    );
    assert_probe(
        &main_of(
            "    uint32 s = 5\n    auto a = array[i32]([1, 2, 3])\n    auto probe = a + s\n\
             \x20   print(sum(probe))\n",
        ),
        "array",
    );
}

// ---------------------------------------------------------------------------
// 5. The decay set — ambiguous / cross-family array⊗array combinations. Every
//    one DECAYS to `Array(None)` and still type-checks. The critical safety set.
// ---------------------------------------------------------------------------

/// A spread of dtype spellings grouped by family, for exhaustive pairing.
const SIGNED: &[&str] = &["i8", "i16", "i32", "i64"];
const UNSIGNED: &[&str] = &["u8", "u16", "u32", "u64"];
const FLOATS: &[&str] = &["f32", "f64"];

#[test]
fn mixed_signed_unsigned_array_array_decays_exhaustively() {
    // EVERY signed×unsigned pairing decays (respects #552), in BOTH orders, for
    // every arithmetic op — and never raises a diagnostic.
    for s in SIGNED {
        for u in UNSIGNED {
            for op in ["+", "-", "*", "/"] {
                assert_probe(&arr_arr(s, op, u), "array");
                assert_probe(&arr_arr(u, op, s), "array");
            }
        }
    }
}

#[test]
fn mixed_width_same_sign_int_array_array_decays() {
    // Same-sign but DIFFERENT width (e.g. `i32 + i64`) is not the minimal
    // same-dtype case, so it decays (deliberately not the full promotion
    // lattice). Both signed and unsigned towers, both orders.
    for tower in [SIGNED, UNSIGNED] {
        for i in 0..tower.len() {
            for j in 0..tower.len() {
                if i == j {
                    continue;
                }
                for op in ["+", "-", "*"] {
                    assert_probe(&arr_arr(tower[i], op, tower[j]), "array");
                }
            }
        }
    }
}

#[test]
fn cross_family_int_x_float_array_array_decays() {
    // int×float is cross-family (a dtype change to a float), not float *widening*
    // — it decays. Covers the Phase-1 `mixed_dtype_op_decays_no_promotion` case
    // and generalizes it across every int/float pairing and op.
    for i in SIGNED.iter().chain(UNSIGNED.iter()) {
        for f in FLOATS {
            for op in ["+", "-", "*", "/"] {
                assert_probe(&arr_arr(i, op, f), "array");
                assert_probe(&arr_arr(f, op, i), "array");
            }
        }
    }
}

#[test]
fn bool_operand_array_array_decays() {
    // `bool` arithmetic is surprising (`bool + bool -> uint8`, `bool + other ->
    // other`), so any `bool` operand decays rather than guess.
    for op in ["+", "-", "*", "/"] {
        assert_probe(&arr_arr("bool", op, "bool"), "array");
        assert_probe(&arr_arr("bool", op, "i32"), "array");
        assert_probe(&arr_arr("i32", op, "bool"), "array");
        assert_probe(&arr_arr("bool", op, "f64"), "array");
    }
}

#[test]
fn complex_operand_array_array_decays() {
    // `complex` dominates every real dtype and routes through dedicated runtime
    // helpers; we do not type it in this minimal phase → decay.
    for op in ["+", "-", "*", "/"] {
        assert_probe(&arr_arr("complex", op, "complex"), "array");
        assert_probe(&arr_arr("complex", op, "f64"), "array");
        assert_probe(&arr_arr("f64", op, "complex"), "array");
    }
}

#[test]
fn one_operand_dtype_unknown_decays() {
    // If EITHER array operand is already dtype-unknown (`Array(None)`), the
    // result cannot be typed → decay. A bare `array` parameter is `Array(None)`.
    assert_probe(
        "def f(array a) -> int64:\n    auto b = array[f64]([1.0, 2.0])\n    auto probe = a + b\n\
         \x20   return len(probe)\n",
        "array",
    );
}

// ---------------------------------------------------------------------------
// 6. Non-arithmetic ops on arrays still decay (Phase-1 behaviour unchanged).
// ---------------------------------------------------------------------------

#[test]
fn comparison_mask_still_decays() {
    // An element-wise comparison is a boolean MASK, not an `array[d]` — it must
    // keep decaying so `& | ~` combine it.
    for op in ["==", "!=", "<", "<=", ">", ">="] {
        let src = main_of(&format!(
            "    auto a = array[i64]([1, 2, 3])\n    auto b = array[i64]([3, 2, 1])\n\
             \x20   auto probe = a {op} b\n    print(sum(probe))\n"
        ));
        assert_probe(&src, "array");
        let scal = main_of(&format!(
            "    auto a = array[i64]([1, 2, 3])\n    auto probe = a {op} 2\n    print(sum(probe))\n"
        ));
        assert_probe(&scal, "array");
    }
}

#[test]
fn bitwise_and_matmul_still_decay() {
    // Bitwise mask combinators and `@` matmul are not element-wise arithmetic in
    // the carried subset → decay.
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3, 4, 5])\n\
             \x20   auto probe = (a > 2) & (a < 5)\n    print(sum(probe))\n",
        ),
        "array",
    );
    assert_probe(
        &main_of(
            "    auto a = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n    auto b = array[f64]([[1.0, 0.0], [0.0, 1.0]])\n\
             \x20   auto probe = a @ b\n    print(sum(probe))\n",
        ),
        "array",
    );
}

#[test]
fn unsupported_arith_ops_still_decay() {
    // `**`, `//`, `%` are not element-wise array ops the lowering implements; sema
    // keeps typing them loosely (`Array(None)`) exactly as Phase 1 did (the
    // lowering, not sema, is where they are diagnosed).
    for op in ["**", "//", "%"] {
        assert_probe(&arr_arr("i32", op, "i32"), "array");
    }
}

#[test]
fn unary_ops_on_array_still_decay() {
    // `-a` (negate) and `~m` (mask invert) are unchanged Phase-1 decay.
    assert_probe(
        &main_of(
            "    auto a = array[f64]([1.0, 2.0])\n    auto probe = -a\n    print(sum(probe))\n",
        ),
        "array",
    );
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3])\n    auto m = a > 1\n    auto probe = ~m\n\
             \x20   print(sum(probe))\n",
        ),
        "array",
    );
}

// ---------------------------------------------------------------------------
// 7. No-regression & the sanctioned diagnostic.
// ---------------------------------------------------------------------------

#[test]
fn promoted_leaf_assigns_freely_into_bare_array_and_matching_leaf() {
    // A now-known arithmetic leaf flows into a bare `array` slot (decay widening)
    // and into a MATCHING annotated leaf — never a new rejection.
    assert_ok(&main_of(
        "    auto a = array[i32]([1, 2, 3])\n    array r = a + a\n    print(len(r))\n",
    ));
    assert_ok(&main_of(
        "    auto a = array[i32]([1, 2, 3])\n    array[i32] r = a + a\n    print(len(r))\n",
    ));
    assert_ok(&main_of(
        "    auto a = array[f32]([1.0])\n    auto b = array[f64]([2.0])\n\
         \x20   array[f64] r = a + b\n    print(len(r))\n",
    ));
}

#[test]
fn mismatched_annotated_binding_on_promoted_leaf_fires_once() {
    // Phase 2 makes `a + a` a KNOWN leaf (`array[i32]`); assigning it into a
    // differently-typed annotated binding is the RFC's sanctioned "one new
    // diagnostic" — a dtype mismatch between two known leaves (ZAP4001), fired
    // exactly once. (Phase 1 decayed this result, so it silently widened.)
    let codes = sema_codes(&main_of(
        "    auto a = array[i32]([1, 2, 3])\n    array[f64] r = a + a\n    print(len(r))\n",
    ));
    assert_eq!(
        codes.iter().filter(|c| *c == "ZAP4001").count(),
        1,
        "expected exactly one ZAP4001, got: {codes:?}"
    );
}

#[test]
fn decayed_arithmetic_result_still_assigns_into_any_leaf() {
    // Results that DECAY (int true division, cross-family, mixed sign) stay
    // `Array(None)` and so still widen freely into ANY annotated array binding —
    // the Phase-1 no-regression guarantee is preserved for every decayed case.
    assert_ok(&main_of(
        "    auto a = array[i32]([2, 4, 6])\n    array[f64] r = a / a\n    print(len(r))\n",
    ));
    assert_ok(&main_of(
        "    auto a = array[i32]([1, 2, 3])\n    auto b = array[f64]([1.0, 2.0, 3.0])\n\
         \x20   array[i16] r = a * b\n    print(len(r))\n",
    ));
    assert_ok(&main_of(
        "    auto a = array[i32]([1, 2, 3])\n    auto b = array[u32]([1, 2, 3])\n\
         \x20   array[f64] r = a + b\n    print(len(r))\n",
    ));
}

#[test]
fn array_arithmetic_corpus_still_type_checks() {
    // A compact tour of the operations the array goldens exercise, now with some
    // results carrying a dtype — none may be newly rejected.
    assert_ok(&main_of(
        "    auto a = array[f64]([1.0, 2.0, 3.0, 4.0, 5.0])\n\
         \x20   auto b = array[f64]([5.0, 4.0, 3.0, 2.0, 1.0])\n\
         \x20   print(sum(a + b), sum(a * b), sum(a - b), sum(a / b))\n\
         \x20   print(sum(a * 2.0), sum(a + 1), sum(a / 2.0))\n\
         \x20   auto c = array[i32]([1, 2, 3])\n    print(sum(c + c), sum(c * 2), sum(c / c))\n\
         \x20   auto m = a > 3.0\n    print(sum(m), sum(~m), sum((a > 1.0) & (a < 5.0)))\n\
         \x20   auto total = 0.0\n    for x in (a + b):\n        total = total + x\n    print(total)\n",
    ));
}
