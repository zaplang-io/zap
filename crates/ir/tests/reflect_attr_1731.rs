//! Runtime-name attribute access over an `@reflect` type — lowering (ZIR) shape
//! for #1731 (ADR `decisions/lang/1724-any-type.md` point 10).
//!
//! Host-only (parse + lower, no LLVM). Pins the lowered shape of the three
//! accessors, which dispatch over the `@reflect` type's statically-known field
//! set:
//!
//! * `getattr(obj, name)` — a chain of runtime name compares (`zap_str_eq`), each
//!   hit reading the field (`FieldGet`) and boxing it as `Any` (`AnyMake`); a
//!   miss raises a catchable `AttributeError` via a THROWING call
//!   (`zap_attribute_error`), so an active `try`/`except` catches it. The result
//!   is an `Any`.
//! * `hasattr(obj, name)` — an OR-fold (`Bin::Or`) of the name compares, no raise.
//! * `setattr(obj, name, value)` — the matched field is set from the `Any` value
//!   unboxed through its type (`AnyGetDesc`/`AnyDescOf`/`AnyGetData`, the #1727
//!   checked downcast, raising `zap_any_cast_fail` → `TypeError` on a mismatch).
//!
//! End-to-end behaviour (hit / `AttributeError` miss / `TypeError` mismatch) is
//! the `reflect_*_1731` goldens on CI.

use zapc_ir::{lower_module, BinOp, Inst};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_main(src: &str) -> Vec<Inst> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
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

fn count_any_make(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::AnyMake { .. }))
        .count()
}

const POINT: &str = "@reflect\nstruct Point:\n    float64 x\n    float64 y\n    str label\n\n";

#[test]
fn getattr_lowers_to_name_compares_boxing_and_a_throwing_miss() {
    // One `zap_str_eq` per field (3), one `AnyMake` per field (the per-branch
    // box), and the miss raised through a THROWING call to `zap_attribute_error`
    // (an `Invoke` here, because it is inside a `try`), so `except` can catch it.
    let insts = lower_main(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    str f = \"x\"\n    \
         try:\n        Any v = getattr(p, f)\n        print(v as float64)\n    \
         except AttributeError:\n        print(\"miss\")\n"
    ));
    assert_eq!(
        count_calls(&insts, "zap_str_eq"),
        3,
        "one compare per field"
    );
    assert_eq!(count_any_make(&insts), 3, "one box per field branch");
    // The miss is a throwing call (invoke) so it is catchable.
    assert!(
        insts.iter().any(|i| matches!(
            i,
            Inst::Invoke { func, .. } if func == "zap_attribute_error"
        )),
        "the getattr miss must raise via a throwing call (invoke): {insts:?}"
    );
}

#[test]
fn getattr_miss_outside_try_is_a_plain_call() {
    // With no active `try`, the raise is a plain `Call` (still terminates via the
    // top-level handler when uncaught) — never silently dropped.
    let insts = lower_main(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
         Any v = getattr(p, \"x\")\n    print(v as float64)\n"
    ));
    assert_eq!(count_calls(&insts, "zap_attribute_error"), 1);
}

#[test]
fn hasattr_lowers_to_an_or_fold_with_no_raise() {
    let insts = lower_main(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    str f = \"y\"\n    \
         print(hasattr(p, f))\n"
    ));
    assert_eq!(
        count_calls(&insts, "zap_str_eq"),
        3,
        "one compare per field"
    );
    assert!(
        insts
            .iter()
            .any(|i| matches!(i, Inst::Bin { op: BinOp::Or, .. })),
        "hasattr folds the compares with Bin::Or: {insts:?}"
    );
    assert_eq!(
        count_calls(&insts, "zap_attribute_error"),
        0,
        "hasattr never raises"
    );
    assert_eq!(count_any_make(&insts), 0, "hasattr boxes nothing");
}

#[test]
fn setattr_lowers_to_checked_unbox_then_fieldset() {
    // The matched field is set from the `Any` value unboxed through its type: the
    // #1727 checked downcast (`AnyGetData`) with a `zap_any_cast_fail` →
    // `TypeError` on a mismatch; a field miss still raises `AttributeError`.
    let insts = lower_main(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    str f = \"x\"\n    \
         setattr(p, f, Any(10.0))\n"
    ));
    assert_eq!(
        count_calls(&insts, "zap_str_eq"),
        3,
        "one compare per field"
    );
    assert!(
        insts.iter().any(|i| matches!(i, Inst::AnyGetData { .. })),
        "setattr unboxes the Any value per matched field: {insts:?}"
    );
    assert!(
        count_calls(&insts, "zap_any_cast_fail") >= 1,
        "a type mismatch raises TypeError via zap_any_cast_fail"
    );
    assert!(
        insts.iter().any(|i| matches!(i, Inst::FieldSet { .. })),
        "setattr writes the field via FieldSet"
    );
    assert_eq!(
        count_calls(&insts, "zap_attribute_error"),
        1,
        "a field miss raises AttributeError"
    );
}
