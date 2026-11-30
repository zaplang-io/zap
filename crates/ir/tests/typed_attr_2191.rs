//! Typed `getattr`/`setattr`/`hasattr` by a compile-time-constant name —
//! lowering (ZIR) shape for #2191 (ADR `decisions/lang/2191-getattr-const-name.md`).
//!
//! Host-only (parse + lower, no LLVM). When the name is a constant literal and
//! the receiver is a plain (non-`@reflect`) struct, the accessors lower to the
//! SAME zero-cost ZIR as a literal-name field access — NONE of the dynamic
//! `@reflect` dispatch machinery (#1731):
//!
//! * `getattr(p, "f")` → a bare `FieldGet`, the field's real type, NO `AnyMake`
//!   (not boxed), NO `zap_str_eq` name compares, NO `zap_attribute_error` miss.
//! * `setattr(p, "f", v)` → a bare `FieldSet`, NO `AnyGetDesc` checked unbox, NO
//!   name compares, NO miss raise.
//! * `hasattr(p, "f")` → a folded constant (`const_bool`), NO `zap_str_eq`, NO
//!   `Bin::Or` dispatch fold.
//!
//! The dynamic `@reflect` path (runtime name OR `@reflect` receiver) is pinned
//! unchanged by `reflect_attr_1731.rs`; the regression tests below re-assert it
//! still emits the dispatch machinery. End-to-end behaviour (the typed read /
//! store and the `hasattr` True/False fold) is the `typed_attr_2191*` goldens.

use zapc_ir::{lower_module_opts_with_types, BinOp, Inst};
use zapc_syntax::parser::parse_str;

/// Lower `main`'s instructions on the REAL compile path: thread sema's
/// `analyze_types` output (the `TypeMap`) into lowering exactly as the driver
/// does, so the `hasattr` compile-time `bool` fold (`const_bools`, #2191) is
/// present — a bare `lower_module` records no facts and could not fold.
#[track_caller]
fn lower_main(src: &str) -> Vec<Inst> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (terrs, _perrs, types) = zapc_sema::analyze_types(&ast);
    assert!(terrs.is_empty(), "unexpected sema errors: {terrs:?}");
    let (module, errs) = lower_module_opts_with_types(&ast, false, &types);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    let main = module
        .funcs
        .iter()
        .find(|f| f.is_main)
        .expect("a lowered program has a `main`");
    main.blocks.iter().flat_map(|b| b.insts.clone()).collect()
}

fn count_calls(insts: &[Inst], name: &str) -> usize {
    insts
        .iter()
        .filter(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => func == name,
            _ => false,
        })
        .count()
}

fn count_field_get(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::FieldGet { .. }))
        .count()
}

fn count_field_set(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::FieldSet { .. }))
        .count()
}

fn count_any_make(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::AnyMake { .. }))
        .count()
}

fn count_any_get_desc(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::AnyGetDesc { .. }))
        .count()
}

fn count_or(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::Bin { op: BinOp::Or, .. }))
        .count()
}

// A plain reference struct: two scalar fields, no `@reflect`.
const P: &str = "struct P:\n    int64 x\n    int64 y\n\n";
// A value struct (inline).
const V: &str = "value struct V:\n    int64 x\n    int64 y\n\n";
// An `@reflect` struct — the dynamic-path receiver (#1731).
const RP: &str = "@reflect\nstruct RP:\n    float64 x\n    str label\n\n";

// ---- typed getattr: a bare FieldGet, no dynamic machinery ------------------

#[test]
fn typed_getattr_is_a_bare_field_get() {
    // The only field read in `main` is the getattr: exactly one `FieldGet`, and
    // NONE of the dynamic dispatch (no name compares, no boxing, no miss raise).
    let insts = lower_main(&format!(
        "{P}def main():\n    P p = P(1, 2)\n    int64 a = getattr(p, \"x\")\n    print(a)\n"
    ));
    assert_eq!(count_field_get(&insts), 1, "one direct field read");
    assert_eq!(
        count_any_make(&insts),
        0,
        "the result is NOT boxed as `Any`"
    );
    assert_eq!(
        count_calls(&insts, "zap_str_eq"),
        0,
        "no runtime name compares"
    );
    assert_eq!(
        count_calls(&insts, "zap_attribute_error"),
        0,
        "a constant name has no runtime miss path"
    );
}

#[test]
fn typed_getattr_on_a_value_struct_is_a_bare_field_get() {
    let insts = lower_main(&format!(
        "{V}def main():\n    V v = V(1, 2)\n    int64 a = getattr(v, \"y\")\n    print(a)\n"
    ));
    assert_eq!(count_field_get(&insts), 1);
    assert_eq!(count_any_make(&insts), 0);
    assert_eq!(count_calls(&insts, "zap_str_eq"), 0);
}

// ---- typed setattr: a bare FieldSet, no dynamic machinery ------------------

#[test]
fn typed_setattr_is_a_bare_field_set() {
    // Two `FieldSet` from the constructor plus one from the setattr store = 3,
    // and NONE of the dynamic dispatch (no checked unbox, no compares, no miss).
    let insts = lower_main(&format!(
        "{P}def main():\n    P p = P(1, 2)\n    setattr(p, \"x\", 5)\n    print(p.x)\n"
    ));
    assert_eq!(
        count_field_set(&insts),
        3,
        "2 constructor stores + 1 setattr store"
    );
    assert_eq!(
        count_any_get_desc(&insts),
        0,
        "no `Any` checked unbox — the value is stored directly"
    );
    assert_eq!(count_calls(&insts, "zap_str_eq"), 0);
    assert_eq!(count_calls(&insts, "zap_attribute_error"), 0);
}

// ---- typed hasattr: a folded constant --------------------------------------

#[test]
fn typed_hasattr_is_folded_no_dispatch() {
    // No runtime name compares and no OR-fold — the value is the checker's
    // constant.
    let insts = lower_main(&format!(
        "{P}def main():\n    P p = P(1, 2)\n    print(hasattr(p, \"x\"))\n"
    ));
    assert_eq!(count_calls(&insts, "zap_str_eq"), 0, "no name compares");
    assert_eq!(count_or(&insts), 0, "no OR-fold dispatch");
    assert_eq!(count_calls(&insts, "zap_attribute_error"), 0);
}

#[test]
fn typed_hasattr_missing_field_is_still_folded() {
    // A missing name folds (to `False`) — still no dispatch, never a miss raise.
    let insts = lower_main(&format!(
        "{P}def main():\n    P p = P(1, 2)\n    print(hasattr(p, \"nope\"))\n"
    ));
    assert_eq!(count_calls(&insts, "zap_str_eq"), 0);
    assert_eq!(count_or(&insts), 0);
}

// ---- regression: the dynamic `@reflect` path (#1731) is unchanged -----------

#[test]
fn dynamic_getattr_still_dispatches_and_boxes() {
    // An `@reflect` receiver with a (here literal) name keeps the dynamic path:
    // one `zap_str_eq` per field, boxing (`AnyMake`), and a miss raise.
    let insts = lower_main(&format!(
        "{RP}def main():\n    RP r = RP(1.0, \"o\")\n    print(getattr(r, \"x\") as float64)\n"
    ));
    assert_eq!(
        count_calls(&insts, "zap_str_eq"),
        2,
        "one name compare per `@reflect` field"
    );
    assert!(count_any_make(&insts) >= 1, "the matched field is boxed");
    assert_eq!(
        count_calls(&insts, "zap_attribute_error"),
        1,
        "the miss raise"
    );
}

#[test]
fn dynamic_getattr_with_a_runtime_name_dispatches() {
    // A RUNTIME name on an `@reflect` receiver is the dynamic path too.
    let insts = lower_main(&format!(
        "{RP}def main():\n    RP r = RP(1.0, \"o\")\n    str f = \"x\"\n    print(getattr(r, f) as float64)\n"
    ));
    assert_eq!(count_calls(&insts, "zap_str_eq"), 2);
    assert!(count_any_make(&insts) >= 1);
}

#[test]
fn dynamic_setattr_still_checked_unboxes() {
    // An `@reflect` `setattr` unboxes the `Any` value through the field type (a
    // checked downcast: `AnyGetDesc`), unlike the typed store.
    let insts = lower_main(&format!(
        "{RP}def main():\n    RP r = RP(1.0, \"o\")\n    setattr(r, \"x\", Any(2.0))\n"
    ));
    assert!(
        count_any_get_desc(&insts) >= 1,
        "the dynamic store checked-unboxes the `Any` value"
    );
    assert_eq!(count_calls(&insts, "zap_str_eq"), 2);
}
