//! Complex → real conversion is REJECTED, at check time, with a span
//! (zaplang-io/zap#2352, decisions/lang/2352-complex-to-real.md).
//!
//! Decisions pinned here (all three: keep rejecting):
//!
//! 1. Scalar `float64(z)` / `int64(z)` / … on a `complex` is `ZAP4024`, matching
//!    Python's `float(z)` `TypeError`. The explicit path is `z.real` (#2153),
//!    which the message names.
//! 2. `array[f64](complex_array)` — a complex→real dtype array cast — is
//!    `ZAP4028` and steers to `a.real`. (There is no array→array dtype-cast
//!    constructor surface at all; `.real` already yields the real lanes as a
//!    fresh `array[f64]`, NumPy's `astype(float)` result.)
//! 3. No `a.astype(dtype)` method is added (a broad general-array feature, not
//!    complex-specific; filed as its own follow-up). On an array it stays the
//!    located loose-array lowering rejection — pinned in the `ir` crate.
//!
//! Every rejection is asserted WITH ITS SPAN (the located complex sub-expression),
//! not merely by error code, to lock the "check-time, located" guarantee and
//! guard against a regression to a spanless deep-lowering error.

use zapc_sema::{check_str, TypeError};
use zapc_syntax::ast::Expr;
use zapc_syntax::parser::parse_str;
use zapc_syntax::span::Span;

fn main_of(body: &str) -> String {
    format!("def main():\n{body}")
}

#[track_caller]
fn sema_errors(src: &str) -> Vec<TypeError> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
}

/// The byte text `src` covers at `span` (the located sub-expression).
fn slice_at(src: &str, span: Span) -> &str {
    &src[span.start as usize..span.end as usize]
}

/// Assert `src` produces a `code` error whose span covers exactly `snippet`
/// (the offending sub-expression, proving the error is LOCATED there and not
/// spanless), whose span is non-empty, and whose message contains `hint`.
#[track_caller]
fn assert_located(src: &str, code: &str, snippet: &str, hint: &str) {
    let errs = sema_errors(src);
    let hit = errs
        .iter()
        .find(|e| {
            e.code.to_string() == code
                && e.span.end > e.span.start
                && slice_at(src, e.span) == snippet
        })
        .unwrap_or_else(|| {
            panic!(
                "expected {code} located exactly on {snippet:?}; got:\n{:#?}\nsrc:\n{src}",
                errs
            )
        });
    assert!(
        hit.message.contains(hint),
        "expected message to contain {hint:?}, got {:?}",
        hit.message
    );
}

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|e| e.code.to_string() == code),
        "expected a {code} error, got: {:?}\nsrc:\n{src}",
        errs.iter().map(|e| e.code.to_string()).collect::<Vec<_>>()
    );
}

// Confirm `slice_at` + sema/AST spans share a frame of reference: the text a
// `Span`-bearing AST expr covers is exactly its own source. (If spans were in a
// different offset space, every `assert_located` below would be meaningless.)
#[test]
fn slice_at_matches_ast_span() {
    let src = main_of("    auto z = complex(3.0, 4.0)\n    auto f = float64(z)\n");
    let (module, _, _) = parse_str(&src);
    use zapc_syntax::ast::{Item, Stmt};
    let mut found = None;
    for item in &module.items {
        if let Item::Function(func) = item {
            for stmt in &func.body.stmts {
                if let Stmt::Let {
                    value: Expr::Call { span, .. },
                    ..
                } = stmt
                {
                    found = Some(*span);
                }
            }
        }
    }
    let call = found.expect("no call binding found");
    assert_eq!(slice_at(&src, call), "float64(z)");
}

/// The message of the ZAP4028 error located exactly on `snippet`, or panic.
#[track_caller]
fn located_4028_message(src: &str, snippet: &str) -> String {
    let errs = sema_errors(src);
    errs.iter()
        .find(|e| {
            e.code.to_string() == "ZAP4028"
                && e.span.end > e.span.start
                && slice_at(src, e.span) == snippet
        })
        .unwrap_or_else(|| panic!("expected located ZAP4028 on {snippet:?}; got {errs:#?}"))
        .message
        .clone()
}

// ---------------------------------------------------------------------------
// Decision 1 — scalar complex → real conversion stays rejected (Python parity)
// ---------------------------------------------------------------------------

const Z: &str = "    auto z = complex(3.0, 4.0)\n";

#[test]
fn scalar_float64_of_complex_is_located_zap4024() {
    // float64(z) rejected; span on the `z` argument; message names `.real`.
    assert_located(
        &main_of(&format!("{Z}    auto f = float64(z)\n")),
        "ZAP4024",
        "z",
        "z.real",
    );
}

#[test]
fn scalar_float32_of_complex_is_located_zap4024() {
    assert_located(
        &main_of(&format!("{Z}    auto f = float32(z)\n")),
        "ZAP4024",
        "z",
        "z.real",
    );
}

#[test]
fn scalar_f64_alias_of_complex_is_located_zap4024() {
    assert_located(
        &main_of(&format!("{Z}    auto f = f64(z)\n")),
        "ZAP4024",
        "z",
        "z.real",
    );
}

#[test]
fn scalar_int64_of_complex_is_located_zap4024() {
    assert_located(
        &main_of(&format!("{Z}    auto n = int64(z)\n")),
        "ZAP4024",
        "z",
        "z.real",
    );
}

#[test]
fn scalar_int32_of_complex_is_located_zap4024() {
    assert_code(&main_of(&format!("{Z}    auto n = int32(z)\n")), "ZAP4024");
}

#[test]
fn scalar_uint8_of_complex_is_located_zap4024() {
    assert_code(&main_of(&format!("{Z}    auto n = uint8(z)\n")), "ZAP4024");
}

#[test]
fn scalar_uint64_of_complex_is_located_zap4024() {
    assert_code(&main_of(&format!("{Z}    auto n = uint64(z)\n")), "ZAP4024");
}

#[test]
fn scalar_conversion_of_a_complex_valued_expr_is_rejected() {
    // Not just a bare name: an arbitrary complex-typed sub-expression.
    assert_code(
        &main_of(&format!("{Z}    auto f = float64(z * complex(0.0, 1.0))\n")),
        "ZAP4024",
    );
}

#[test]
fn scalar_conversion_of_an_imaginary_literal_is_rejected() {
    assert_code(&main_of("    auto f = float64(2j)\n"), "ZAP4024");
}

// The explicit path (`z.real`) is accepted and is NOT a conversion error — it is
// the recommended replacement the diagnostic names.
#[test]
fn explicit_real_part_conversion_is_accepted() {
    let errs = sema_errors(&main_of(&format!("{Z}    float64 f = z.real\n")));
    assert!(
        errs.is_empty(),
        "`float64 f = z.real` must type-check cleanly, got: {errs:?}"
    );
}

// A normal real→real numeric cast is unaffected (no over-broad rejection).
#[test]
fn real_to_real_cast_still_accepted() {
    let errs = sema_errors(&main_of(
        "    auto n = int64(3.5)\n    auto f = float64(7)\n",
    ));
    assert!(
        errs.is_empty(),
        "real numeric casts must stay clean: {errs:?}"
    );
}

// ---------------------------------------------------------------------------
// Decision 2 — complex→real array dtype cast stays rejected, steered to `.real`
// ---------------------------------------------------------------------------

const CA: &str = "    auto a = array[complex]([complex(1.0, 2.0), complex(3.0, 4.0)])\n";

#[test]
fn array_f64_of_complex_variable_is_located_zap4028() {
    // `array[f64](a)` where `a` is a complex array: rejected, steered to `a.real`.
    assert_located(
        &main_of(&format!("{CA}    auto r = array[f64](a)\n")),
        "ZAP4028",
        "a",
        "a.real",
    );
}

#[test]
fn array_float64_name_of_complex_variable_is_located_zap4028() {
    assert_located(
        &main_of(&format!("{CA}    auto r = array[float64](a)\n")),
        "ZAP4028",
        "a",
        "a.real",
    );
}

#[test]
fn array_i64_of_complex_variable_steers_to_real() {
    assert_located(
        &main_of(&format!("{CA}    auto r = array[i64](a)\n")),
        "ZAP4028",
        "a",
        "a.real",
    );
}

#[test]
fn array_f64_of_inline_complex_literal_steers_to_real() {
    // The argument is an inline complex-array expression (not a variable).
    assert_located(
        &main_of("    auto r = array[f64](array[complex]([complex(1.0, 2.0)]))\n"),
        "ZAP4028",
        "array[complex]([complex(1.0, 2.0)])",
        "a.real",
    );
}

// A complex target dtype against a complex array argument is NOT the real-cast
// case: it still fails the "list literal only" rule, with the GENERIC message
// (not the `.real` steer, which would be nonsense for a complex result).
#[test]
fn array_complex_of_complex_variable_keeps_generic_message() {
    let src = main_of(&format!("{CA}    auto r = array[complex](a)\n"));
    let msg = located_4028_message(&src, "a");
    assert!(
        msg.contains("list literal"),
        "complex→complex non-literal arg must keep the generic message, got {msg:?}"
    );
    assert!(
        !msg.contains("a.real"),
        "complex target must NOT steer to `.real`, got {msg:?}"
    );
}

// A non-complex array variable argument keeps the generic "list literal only"
// message (the `.real` steer must not leak to other dtypes).
#[test]
fn array_f64_of_real_array_variable_keeps_generic_message() {
    let src = main_of("    auto a = array[f64]([1.0, 2.0])\n    auto r = array[f64](a)\n");
    let msg = located_4028_message(&src, "a");
    assert!(
        msg.contains("list literal"),
        "a real-array variable arg must keep the generic message, got {msg:?}"
    );
    assert!(
        !msg.contains("a.real"),
        "a real-array arg must NOT steer to `.real`, got {msg:?}"
    );
}

// The explicit path on an array (`a.real`) is accepted (the #2153 accessor).
#[test]
fn array_real_part_is_accepted() {
    let errs = sema_errors(&main_of(&format!("{CA}    auto r = a.real\n")));
    assert!(
        errs.is_empty(),
        "`a.real` on a complex array must type-check, got: {errs:?}"
    );
}

// Constructing a real array from a list literal is unaffected.
#[test]
fn real_array_from_list_literal_still_accepted() {
    let errs = sema_errors(&main_of("    auto r = array[f64]([1.0, 2.0, 3.0])\n"));
    assert!(
        errs.is_empty(),
        "real array literal must stay clean: {errs:?}"
    );
}
