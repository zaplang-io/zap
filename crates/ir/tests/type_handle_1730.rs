//! `type(x)` -> first-class `Type` handle — lowering (ZIR) shape for #1730
//! (ADR `decisions/lang/1724-any-type.md` #6).
//!
//! Host-only (parse + lower, no LLVM): pins the lowered IR of `type(x)`, the
//! `.name` read, the identity `==` / `!=`, and `isinstance(x, t)` with a handle
//! second operand. `type(x)` wraps the receiver's descriptor — read from the
//! `Any` with `AnyGetDesc`, or folded to the canonical `AnyDescOf` for a static
//! receiver — in the one-field `$type` struct (`StructNew` + `FieldSet`).
//! `t.name` reads the field (`FieldGet`) and calls `zap_type_name`; `==` reads
//! both descriptors and compares them (`ICmp`); `isinstance(x, t)` compares the
//! receiver's live descriptor against the handle's. The exact names / booleans
//! and the end-to-end behaviour are pinned by the `type_handle_*` goldens (both
//! GC builds) on CI, since they only run under native codegen.

use zapc_ir::{lower_module, AnyDesc, CmpPred, Inst};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_main_insts(src: &str) -> Vec<Inst> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    let main = module
        .funcs
        .iter()
        .find(|f| f.is_main)
        .expect("a lowered program has a `main`");
    main.blocks.iter().flat_map(|b| b.insts.clone()).collect()
}

fn count<F: Fn(&Inst) -> bool>(insts: &[Inst], pred: F) -> usize {
    insts.iter().filter(|i| pred(i)).count()
}

fn calls_to(insts: &[Inst], func: &str) -> usize {
    count(
        insts,
        |i| matches!(i, Inst::Call { func: f, .. } if f == func),
    )
}

/// The `$type` handle is built with a `StructNew`, which the non-escaping
/// stack-promotion pass (#1081) may rewrite to a `StackStruct`. Count either so
/// the test pins "a handle is constructed" without depending on the promotion.
fn handle_builds(insts: &[Inst]) -> usize {
    count(insts, |i| {
        matches!(i, Inst::StructNew { .. } | Inst::StackStruct { .. })
    })
}

// ---- `type(x)` on an `Any` receiver reads the live descriptor -------------

#[test]
fn type_of_any_wraps_the_runtime_descriptor() {
    let insts = lower_main_insts("def main():\n    Any a = Any(42)\n    Type t = type(a)\n");
    // One `AnyGetDesc` for the `type(a)` read (the `Any(42)` box itself emits an
    // `AnyMake`, not an `AnyGetDesc`).
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })),
        1,
        "type(any) reads the boxed value's descriptor word",
    );
    // No `AnyDescOf` — the descriptor is dynamic, not a folded static one.
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyDescOf { .. })),
        0,
        "type(any) does not materialize a static descriptor",
    );
    // The handle is built: a `StructNew` + a `FieldSet` of the descriptor.
    assert_eq!(
        handle_builds(&insts),
        1,
        "the $type handle is allocated once",
    );
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::FieldSet { idx: 0, .. })),
        1,
        "the descriptor is stored into the handle's field",
    );
}

// ---- `type(x)` on a static receiver folds to the canonical descriptor -----

#[test]
fn type_of_static_scalar_folds_to_descof() {
    let insts = lower_main_insts("def main():\n    Type t = type(42)\n");
    assert!(
        matches!(
            insts.iter().find(|i| matches!(i, Inst::AnyDescOf { .. })),
            Some(Inst::AnyDescOf {
                desc: AnyDesc::I64,
                ..
            }),
        ),
        "type(42) folds to the int64 descriptor, got: {insts:?}",
    );
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })),
        0,
        "a static receiver does not read a runtime descriptor",
    );
    assert_eq!(handle_builds(&insts), 1,);
}

#[test]
fn type_of_static_str_folds_to_str_descriptor() {
    let insts = lower_main_insts("def main():\n    Type t = type(\"hi\")\n");
    assert!(
        matches!(
            insts.iter().find(|i| matches!(i, Inst::AnyDescOf { .. })),
            Some(Inst::AnyDescOf {
                desc: AnyDesc::Str,
                ..
            }),
        ),
        "type(\"hi\") folds to the str descriptor, got: {insts:?}",
    );
}

// ---- `.name` reads the field + calls the runtime helper -------------------

#[test]
fn name_reads_the_field_and_calls_zap_type_name() {
    let insts = lower_main_insts("def main():\n    Any a = Any(42)\n    str n = type(a).name\n");
    assert_eq!(
        calls_to(&insts, "zap_type_name"),
        1,
        "t.name calls zap_type_name once, got: {insts:?}",
    );
    // A `FieldGet` of the descriptor feeds the call.
    assert!(
        count(&insts, |i| matches!(i, Inst::FieldGet { idx: 0, .. })) >= 1,
        "t.name reads the handle's descriptor field",
    );
}

// ---- `type(x) == type(y)` — descriptor identity ---------------------------

#[test]
fn handle_equality_is_a_descriptor_icmp() {
    let insts = lower_main_insts("def main():\n    bool b = type(1) == type(\"x\")\n");
    // Two handles built (two `type(...)`), each wrapping a folded descriptor.
    assert_eq!(handle_builds(&insts), 2);
    // Both descriptor fields are read back out and compared for equality.
    assert!(
        count(&insts, |i| matches!(i, Inst::FieldGet { idx: 0, .. })) >= 2,
        "both handles' descriptors are read",
    );
    assert_eq!(
        count(&insts, |i| matches!(
            i,
            Inst::ICmp {
                pred: CmpPred::Eq,
                ..
            }
        )),
        1,
        "equality is a single descriptor pointer compare, got: {insts:?}",
    );
    // No runtime structural-equality call — it is a pure pointer compare.
    assert_eq!(calls_to(&insts, "zap_type_name"), 0);
}

#[test]
fn handle_inequality_is_a_ne_icmp() {
    let insts = lower_main_insts("def main():\n    bool b = type(1) != type(2)\n");
    assert_eq!(
        count(&insts, |i| matches!(
            i,
            Inst::ICmp {
                pred: CmpPred::Ne,
                ..
            }
        )),
        1,
        "inequality is a single `Ne` descriptor compare, got: {insts:?}",
    );
}

// ---- `isinstance(x, t)` — handle second operand ---------------------------

#[test]
fn isinstance_with_handle_compares_live_against_stored_descriptor() {
    let insts = lower_main_insts(concat!(
        "def main():\n    Any a = Any(42)\n    Type t = type(a)\n",
        "    bool b = isinstance(a, t)\n",
    ));
    // The receiver's live descriptor is read (once for `type(a)`, once for the
    // `isinstance` left operand).
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })),
        2,
        "isinstance reads the receiver's descriptor, got: {insts:?}",
    );
    // The expected descriptor comes from the handle's field, not an `AnyDescOf`.
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyDescOf { .. })),
        0,
        "a handle second operand uses the stored descriptor, not a folded one",
    );
    assert_eq!(
        count(&insts, |i| matches!(
            i,
            Inst::ICmp {
                pred: CmpPred::Eq,
                ..
            }
        )),
        1,
        "isinstance is a single descriptor compare",
    );
}

#[test]
fn isinstance_with_type_name_still_uses_descof() {
    // The #1727 type-name form is unchanged: it folds to an `AnyDescOf`.
    let insts =
        lower_main_insts("def main():\n    Any a = Any(42)\n    bool b = isinstance(a, int64)\n");
    assert!(
        matches!(
            insts.iter().find(|i| matches!(i, Inst::AnyDescOf { .. })),
            Some(Inst::AnyDescOf {
                desc: AnyDesc::I64,
                ..
            }),
        ),
        "isinstance(x, int64) still folds the int64 descriptor",
    );
}
