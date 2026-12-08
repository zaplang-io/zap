//! `Any` type-switch — lowering (ZIR) shape for #2158
//! (ADR `decisions/lang/2158-any-type-switch.md`).
//!
//! Host-only (parse + lower, no LLVM): pins that a `case T binding:` arm lowers
//! onto the #1727 unbox primitives — a descriptor compare (`AnyGetDesc` ==
//! `AnyDescOf`) per arm, and an `AnyGetData` unbox for each bound arm — with no
//! new runtime fn and no `zap_any_cast_fail` raise (a no-match falls through,
//! it does not raise `TypeError` the way `x as T` does). The bound VALUES and
//! the end-to-end dispatch are pinned by the `any_type_switch*` goldens (both
//! GC builds) on CI.

use zapc_ir::{lower_module, AnyDesc, Inst};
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

const CIRCLE: &str = "struct Circle:\n    int64 r\n\n";

#[test]
fn each_arm_is_a_descriptor_compare() {
    // Two type-pattern arms → two descriptor loads + two canonical descriptors
    // + two equality compares; no raise (`zap_any_cast_fail`) at all.
    let insts = lower_main_insts(concat!(
        "struct Circle:\n    int64 r\n\n",
        "struct Square:\n    int64 s\n\n",
        "def main():\n    Any x = Any(Circle(1))\n",
        "    match x:\n        case Circle c:\n            pass\n        case Square s:\n            pass\n        case _:\n            pass\n",
    ));
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })),
        2,
        "one descriptor load per type-pattern arm",
    );
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyDescOf { .. })),
        2,
        "one canonical arm-type descriptor per type-pattern arm",
    );
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::ICmp { .. })),
        2,
        "one equality compare per type-pattern arm",
    );
    assert_eq!(
        count(
            &insts,
            |i| matches!(i, Inst::Call { func, .. } | Inst::Invoke { func, .. } if func == "zap_any_cast_fail"),
        ),
        0,
        "a type-switch never raises TypeError — a no-match falls through",
    );
}

#[test]
fn a_bound_arm_unboxes_the_payload() {
    let insts = lower_main_insts(&format!(
        "{CIRCLE}def main():\n    Any x = Any(Circle(1))\n    match x:\n        case Circle c:\n            int64 n = c.r\n        case _:\n            pass\n",
    ));
    assert!(
        matches!(
            insts.iter().find(|i| matches!(i, Inst::AnyGetData { .. })),
            Some(Inst::AnyGetData {
                desc: AnyDesc::Struct(_),
                ..
            }),
        ),
        "the bound arm unboxes the payload with the Circle struct descriptor",
    );
}

#[test]
fn an_underscore_binding_does_not_unbox() {
    // `case str _:` tests the descriptor but binds nothing, so there is no
    // `AnyGetData` for that arm.
    let insts = lower_main_insts(concat!(
        "def main():\n    Any x = Any(1)\n",
        "    match x:\n        case str _:\n            pass\n        case _:\n            pass\n",
    ));
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })),
        1,
        "the `str _` arm still compares the descriptor",
    );
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyGetData { .. })),
        0,
        "`_` binds nothing, so the payload is never unboxed",
    );
}

#[test]
fn scalar_arm_materializes_the_scalar_descriptor() {
    let insts = lower_main_insts(concat!(
        "def main():\n    Any x = Any(7)\n",
        "    match x:\n        case int64 n:\n            pass\n        case _:\n            pass\n",
    ));
    assert!(
        matches!(
            insts.iter().find(|i| matches!(i, Inst::AnyDescOf { .. })),
            Some(Inst::AnyDescOf {
                desc: AnyDesc::I64,
                ..
            }),
        ),
        "the int64 arm materializes the I64 descriptor",
    );
}
