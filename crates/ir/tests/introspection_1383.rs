//! Compile-time introspection complements — lowering (ZIR) shape for #1383.
//!
//! Host-only (parse + lower, no LLVM). Pins the lowered IR of the two static
//! introspection builtins:
//!
//! * `dir(...)` allocates a fresh `list[str]` (`zap_list_new`) and pushes one
//!   interned member-name constant (`StrConst` + `zap_list_push_ptr`) per data
//!   field / variant, in declaration order — no runtime reflection graph.
//! * static-receiver `isinstance(x, T)` folds the receiver's type to its
//!   canonical descriptor (`AnyDescOf`) instead of reading it from a box
//!   (`AnyGetDesc`, the `Any`-receiver path), then compares the two descriptors
//!   (`ICmp` Eq) — the same compare the `Any` form uses, decided from the static
//!   type. The runtime list contents / descriptor identity are pinned
//!   end-to-end by CI goldens (native codegen only).

use zapc_ir::{lower_module, Inst};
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

/// The `StrConst` byte-strings emitted, in order, as `String`s.
fn str_consts(insts: &[Inst]) -> Vec<String> {
    insts
        .iter()
        .filter_map(|i| match i {
            Inst::StrConst { bytes, .. } => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        })
        .collect()
}

const POINT: &str = "struct Point:\n    int64 x\n    int64 y\n\n";
const COLOR: &str = "enum Color:\n    Red\n    Green\n    Blue\n\n";

// ---- dir(...) -> a freshly-built list[str] of member names ----------------

#[test]
fn dir_of_a_struct_type_name_builds_a_list_of_field_names() {
    let insts = lower_main_insts(&format!("{POINT}def main():\n    auto d = dir(Point)\n"));
    assert_eq!(
        calls_to(&insts, "zap_list_new"),
        1,
        "dir() allocates exactly one list"
    );
    assert_eq!(
        calls_to(&insts, "zap_list_push_ptr"),
        2,
        "Point has two data fields, so two names are pushed"
    );
    let names = str_consts(&insts);
    assert!(
        names.iter().any(|s| s == "x") && names.iter().any(|s| s == "y"),
        "the field names x, y are interned as string constants, got {names:?}"
    );
}

#[test]
fn dir_of_a_struct_value_builds_the_same_field_name_list() {
    let insts = lower_main_insts(&format!(
        "{POINT}def main():\n    Point p = Point(1, 2)\n    auto d = dir(p)\n"
    ));
    assert_eq!(calls_to(&insts, "zap_list_new"), 1);
    assert_eq!(calls_to(&insts, "zap_list_push_ptr"), 2);
    let names = str_consts(&insts);
    assert!(names.iter().any(|s| s == "x") && names.iter().any(|s| s == "y"));
}

#[test]
fn dir_of_an_enum_type_name_builds_a_list_of_variant_names() {
    let insts = lower_main_insts(&format!("{COLOR}def main():\n    auto d = dir(Color)\n"));
    assert_eq!(calls_to(&insts, "zap_list_new"), 1);
    assert_eq!(
        calls_to(&insts, "zap_list_push_ptr"),
        3,
        "Color has three variants"
    );
    let names = str_consts(&insts);
    for v in ["Red", "Green", "Blue"] {
        assert!(
            names.iter().any(|s| s == v),
            "variant {v} should be interned, got {names:?}"
        );
    }
}

// ---- static-receiver isinstance folds to a descriptor-identity compare ----

#[test]
fn isinstance_static_receiver_uses_anydescof_not_anygetdesc() {
    let insts = lower_main_insts(&format!(
        "{POINT}def main():\n    Point p = Point(1, 2)\n    bool b = isinstance(p, Point)\n"
    ));
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })),
        0,
        "a static receiver reads no runtime descriptor off a box"
    );
    assert_eq!(
        count(&insts, |i| matches!(i, Inst::AnyDescOf { .. })),
        2,
        "both the receiver's and the target's descriptors fold to AnyDescOf"
    );
    assert_eq!(
        count(&insts, |i| matches!(
            i,
            Inst::ICmp {
                pred: zapc_ir::CmpPred::Eq,
                ..
            }
        )),
        1,
        "isinstance is a single descriptor-identity compare"
    );
}

#[test]
fn isinstance_any_receiver_still_reads_the_box_descriptor() {
    // The #1727 path is unchanged: an `Any` receiver reads its descriptor at run
    // time (AnyGetDesc) and folds only the target (AnyDescOf).
    let insts =
        lower_main_insts("def main():\n    Any a = Any(42)\n    bool b = isinstance(a, int64)\n");
    assert_eq!(count(&insts, |i| matches!(i, Inst::AnyGetDesc { .. })), 1);
    assert_eq!(count(&insts, |i| matches!(i, Inst::AnyDescOf { .. })), 1);
}
