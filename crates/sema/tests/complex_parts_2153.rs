//! Reading complex parts back as `float64` — scalar `complex` and
//! `array[complex]` (zaplang-io/zap#2153, decisions/lang/2153-complex-parts.md).
//!
//! Intent documentation for the accessor surface and its typing:
//!
//! * scalar `complex`: `.real` / `.imag` → `float64`; `.conjugate()` and the
//!   `.conj()` alias → `complex`; `abs(z)` → `float64`; `.angle(deg=False)` →
//!   `float64`.
//! * `array[complex]`: `.real` / `.imag` / `.angle()` type-check (the array
//!   dtype stays loose per #24; the precise `array[f64]` result is pinned by the
//!   lowering test + golden, not here). `.conjugate()` is accepted (alias of the
//!   existing `.conj()`).
//! * unsupported use is a check-time error WITH A SPAN: `.real`/`.imag` on a
//!   non-complex scalar is `ZAP4065`; `.angle()`/`.conjugate()` on a non-complex
//!   scalar is `ZAP4080`; an unknown attribute/method on a `complex` is
//!   `ZAP4065`/`ZAP4080` naming the supported surface.

use zapc_sema::{analyze_types, check_str};
use zapc_syntax::ast::{Expr, Item, Stmt};
use zapc_syntax::parser::parse_str;
use zapc_syntax::span::Span;

fn span_of(e: &Expr) -> Span {
    match e {
        Expr::Int(_, s)
        | Expr::Float(_, s)
        | Expr::Name(_, s)
        | Expr::Attr { span: s, .. }
        | Expr::Call { span: s, .. }
        | Expr::Index { span: s, .. }
        | Expr::Binary { span: s, .. }
        | Expr::Unary { span: s, .. } => *s,
        other => panic!("span_of: unhandled expr variant {other:?}"),
    }
}

/// Infer the type (`Ty::display`) of the FIRST `auto probe = <expr>` binding,
/// asserting the program is otherwise error-free.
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

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let codes = sema_codes(src);
    assert!(
        codes.iter().any(|c| c == code),
        "expected a {code} error, got: {codes:?}\nsrc:\n{src}"
    );
}

fn main_of(body: &str) -> String {
    format!("def main():\n{body}")
}

// ---------------------------------------------------------------------------
// Scalar complex accessors — typed precisely
// ---------------------------------------------------------------------------

const C: &str = "    auto c = complex(3.0, 4.0)\n";

#[test]
fn scalar_real_is_float64() {
    assert_probe(
        &main_of(&format!("{C}    auto probe = c.real\n")),
        "float64",
    );
}

#[test]
fn scalar_imag_is_float64() {
    assert_probe(
        &main_of(&format!("{C}    auto probe = c.imag\n")),
        "float64",
    );
}

#[test]
fn scalar_conjugate_is_complex() {
    assert_probe(
        &main_of(&format!("{C}    auto probe = c.conjugate()\n")),
        "complex",
    );
}

#[test]
fn scalar_conj_alias_is_complex() {
    assert_probe(
        &main_of(&format!("{C}    auto probe = c.conj()\n")),
        "complex",
    );
}

#[test]
fn scalar_abs_is_float64() {
    assert_probe(
        &main_of(&format!("{C}    auto probe = abs(c)\n")),
        "float64",
    );
}

#[test]
fn scalar_angle_is_float64() {
    assert_probe(
        &main_of(&format!("{C}    auto probe = c.angle()\n")),
        "float64",
    );
}

#[test]
fn scalar_angle_deg_kwarg_is_float64() {
    assert_probe(
        &main_of(&format!("{C}    auto probe = c.angle(deg=True)\n")),
        "float64",
    );
}

#[test]
fn scalar_parts_flow_as_float64() {
    // The parts flow into ordinary float arithmetic (the consumer need).
    assert_ok(&main_of(&format!(
        "{C}    float64 r = c.real\n    float64 m = abs(c) + c.imag\n    print(str(r + m))\n"
    )));
}

// ---------------------------------------------------------------------------
// array[complex] accessors — accepted (dtype stays loose, #24)
// ---------------------------------------------------------------------------

const A: &str = "    auto a = array[complex]([complex(1.0, 2.0), complex(3.0, -4.0)])\n";

#[test]
fn array_real_imag_angle_typecheck() {
    assert_ok(&main_of(&format!(
        "{A}    auto re = a.real\n    auto im = a.imag\n    auto ph = a.angle()\n    \
         auto phd = a.angle(deg=True)\n    print(str(re[0]), str(im[1]), str(ph[0]), str(phd[0]))\n"
    )));
}

#[test]
fn array_conjugate_alias_typechecks() {
    assert_ok(&main_of(&format!(
        "{A}    auto cj = a.conjugate()\n    print(str(cj[0]))\n"
    )));
}

#[test]
fn real_array_real_imag_typecheck() {
    // `.real`/`.imag` on a real-dtype array are NumPy-valid.
    assert_ok(&main_of(
        "    auto a = array[f64]([1.0, -2.0, 3.0])\n    auto re = a.real\n    \
         auto im = a.imag\n    auto ph = a.angle()\n    print(str(re[0]), str(im[0]), str(ph[1]))\n",
    ));
}

// ---------------------------------------------------------------------------
// Unsupported use — check-time error WITH A SPAN
// ---------------------------------------------------------------------------

#[test]
fn real_on_int_scalar_is_zap4065() {
    assert_code(&main_of("    auto x = (5).real\n"), "ZAP4065");
}

#[test]
fn imag_on_float_scalar_is_zap4065() {
    assert_code(
        &main_of("    float64 f = 1.5\n    auto x = f.imag\n"),
        "ZAP4065",
    );
}

#[test]
fn angle_on_float_scalar_is_zap4080() {
    assert_code(
        &main_of("    float64 f = 1.5\n    auto x = f.angle()\n"),
        "ZAP4080",
    );
}

#[test]
fn conjugate_on_int_scalar_is_zap4080() {
    assert_code(
        &main_of("    int64 n = 3\n    auto x = n.conjugate()\n"),
        "ZAP4080",
    );
}

#[test]
fn unknown_attribute_on_complex_is_zap4065() {
    assert_code(
        &main_of(&format!("{C}    auto x = c.magnitude\n")),
        "ZAP4065",
    );
}

#[test]
fn unknown_method_on_complex_is_zap4080() {
    assert_code(&main_of(&format!("{C}    auto x = c.sqrt()\n")), "ZAP4080");
}

#[test]
fn angle_rejects_unknown_kwarg() {
    assert_code(
        &main_of(&format!("{C}    auto x = c.angle(radians=True)\n")),
        "ZAP4023",
    );
}
