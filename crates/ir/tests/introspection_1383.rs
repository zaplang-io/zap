//! Compile-time introspection complements — lowering (ZIR) shape for #1383.
//!
//! Host-only (parse + lower, no LLVM). Pins the lowered IR of the two static
//! introspection builtins:
//!
//! * `dir(...)` allocates a fresh `list[str]` (`zap_list_new`) and pushes one
//!   interned member-name constant (`StrConst` + `zap_list_push_ptr`) per
//!   member, in declaration order — a struct's data fields then its methods, an
//!   enum's variants then its methods, or an interface's required methods (own
//!   then the de-duplicated refining-supertype closure, #2188) — no runtime
//!   reflection graph.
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

/// The member names `dir(...)` actually pushes into its list, in order: for each
/// `zap_list_push_ptr(list, s)` call, the `StrConst` bound to the pushed value
/// `s`. This isolates the `dir` names from every other string constant `main`
/// emits (e.g. function-value signature labels), so the order and membership of
/// the built list can be asserted exactly.
fn dir_pushed_names(insts: &[Inst]) -> Vec<String> {
    use std::collections::HashMap;
    let mut by_val: HashMap<_, String> = HashMap::new();
    for i in insts {
        if let Inst::StrConst { dest, bytes } = i {
            by_val.insert(*dest, String::from_utf8_lossy(bytes).into_owned());
        }
    }
    insts
        .iter()
        .filter_map(|i| match i {
            Inst::Call { func, args, .. } if func == "zap_list_push_ptr" => {
                args.get(1).and_then(|v| by_val.get(v)).cloned()
            }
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

#[test]
fn dir_of_a_tier1_enum_value_builds_the_variant_name_list() {
    // #2190: an enum VALUE yields the same variant-name list as the type name.
    // A tier-1 enum's value carries a bare-discriminant ZIR type (`Enum(id)`),
    // from which lowering recovers the enum name via the registry — no runtime
    // type recovery, so this works on the bare host-lowering path (empty map).
    let insts = lower_main_insts(&format!(
        "{COLOR}def main():\n    Color c = Color.Green\n    auto d = dir(c)\n"
    ));
    assert_eq!(calls_to(&insts, "zap_list_new"), 1);
    assert_eq!(
        calls_to(&insts, "zap_list_push_ptr"),
        3,
        "Color has three variants"
    );
    assert_eq!(dir_pushed_names(&insts), vec!["Red", "Green", "Blue"]);
}

#[test]
fn dir_of_a_tier3_enum_value_builds_the_variant_name_list() {
    // #2190: a tier-3 (data-carrying) enum value is a tagged-struct pointer whose
    // `sid` maps back to the enum (not the synthetic struct fields) via the
    // registry, so `dir` lists the variant names.
    let src = "enum Shape:\n    Dot\n    Box(int64 w)\n\n\
        def main():\n    Shape s = Shape.Dot\n    auto d = dir(s)\n";
    let insts = lower_main_insts(src);
    assert_eq!(calls_to(&insts, "zap_list_new"), 1);
    assert_eq!(calls_to(&insts, "zap_list_push_ptr"), 2);
    assert_eq!(dir_pushed_names(&insts), vec!["Dot", "Box"]);
}

#[test]
fn dir_of_a_data_carrying_tier3_enum_value_still_lists_variants() {
    // The payload-carrying variant constructor yields the same tier-3 ZIR type,
    // so the recovered member list is identical.
    let src = "enum Shape:\n    Dot\n    Box(int64 w)\n\n\
        def main():\n    Shape s = Shape.Box(7)\n    auto d = dir(s)\n";
    let insts = lower_main_insts(src);
    assert_eq!(dir_pushed_names(&insts), vec!["Dot", "Box"]);
}

#[test]
fn dir_of_an_enum_value_lists_variants_then_methods() {
    // #2190 + #2188: the value form lists variants then method names, matching
    // the type-name form.
    let src = "enum Dir:\n    North\n    South\n    \
        def flip(self) -> int64:\n        return 0\n\n\
        def main():\n    Dir d = Dir.North\n    auto names = dir(d)\n";
    let insts = lower_main_insts(src);
    assert_eq!(calls_to(&insts, "zap_list_push_ptr"), 3);
    assert_eq!(dir_pushed_names(&insts), vec!["North", "South", "flip"]);
}

#[test]
fn dir_of_a_struct_lists_fields_then_methods_in_order() {
    // #2188: a struct's data fields (declaration order) then its method names
    // (declaration order).
    let src = "struct Point:\n    int64 x\n    int64 y\n    \
        def norm(self) -> int64:\n        return self.x\n    \
        def scale(self, int64 k) -> int64:\n        return self.x * k\n\n\
        def main():\n    auto d = dir(Point)\n";
    let insts = lower_main_insts(src);
    assert_eq!(calls_to(&insts, "zap_list_new"), 1);
    assert_eq!(
        calls_to(&insts, "zap_list_push_ptr"),
        4,
        "two fields + two methods"
    );
    assert_eq!(
        dir_pushed_names(&insts),
        vec!["x", "y", "norm", "scale"],
        "fields precede methods, each in declaration order"
    );
}

#[test]
fn dir_of_a_struct_value_lists_fields_then_methods() {
    // #2188: a struct *value* yields the same fields-then-methods list.
    let src = "struct Point:\n    int64 x\n    int64 y\n    \
        def norm(self) -> int64:\n        return self.x\n\n\
        def main():\n    Point p = Point(1, 2)\n    auto d = dir(p)\n";
    let insts = lower_main_insts(src);
    assert_eq!(calls_to(&insts, "zap_list_push_ptr"), 3);
    assert_eq!(dir_pushed_names(&insts), vec!["x", "y", "norm"]);
}

#[test]
fn dir_of_an_enum_lists_variants_then_methods() {
    // #2188: an enum's variant names (declaration order) then its method names.
    let src = "enum Dir:\n    North\n    South\n    \
        def flip(self) -> int64:\n        return 0\n\n\
        def main():\n    auto d = dir(Dir)\n";
    let insts = lower_main_insts(src);
    assert_eq!(calls_to(&insts, "zap_list_push_ptr"), 3);
    assert_eq!(dir_pushed_names(&insts), vec!["North", "South", "flip"]);
}

#[test]
fn dir_of_an_interface_lists_its_required_methods() {
    // #2188: an interface type name lists its required-method names.
    let src = "interface Shape:\n    def area(self) -> int64\n    def perimeter(self) -> int64\n\n\
        def main():\n    auto d = dir(Shape)\n";
    let insts = lower_main_insts(src);
    assert_eq!(calls_to(&insts, "zap_list_push_ptr"), 2);
    assert_eq!(dir_pushed_names(&insts), vec!["area", "perimeter"]);
}

#[test]
fn dir_of_a_refining_interface_includes_the_supertype_closure() {
    // #2188: own methods (declaration order) then the refined supertype's
    // effective methods (D-0139), de-duplicated.
    let src = "interface Shape:\n    def area(self) -> int64\n\n\
        interface Solid: Shape\n    def volume(self) -> int64\n\n\
        def main():\n    auto d = dir(Solid)\n";
    let insts = lower_main_insts(src);
    assert_eq!(
        dir_pushed_names(&insts),
        vec!["volume", "area"],
        "own method first, then the inherited supertype method"
    );
}

#[test]
fn dir_of_a_refining_interface_dedups_a_redeclared_method() {
    // #2188: a method re-declared in a refining interface keeps its own slot and
    // appears exactly once.
    let src = "interface A:\n    def f(self) -> int64\n\n\
        interface B: A\n    def f(self) -> int64\n    def g(self) -> int64\n\n\
        def main():\n    auto d = dir(B)\n";
    let insts = lower_main_insts(src);
    let names = dir_pushed_names(&insts);
    assert_eq!(
        names,
        vec!["f", "g"],
        "the redeclared `f` appears once, before the inherited closure"
    );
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
