//! `vars(obj) -> dict[str, Any]` — lowering (ZIR) shape for #1732 (ADR
//! `decisions/lang/1724-any-type.md` point 10, the final sub-issue of the `Any`
//! epic #1724).
//!
//! Host-only (parse + lower, no LLVM). Pins the lowered shape: `vars` walks the
//! `@reflect` type's statically-known field set, reading each field (`FieldGet`)
//! and boxing it as `Any` (`AnyMake`, #1725), then inserts it into a fresh dict
//! — one `zap_dict_new` and one string-keyed set (`zap_dict_set_str_ptr`) per
//! field. Unlike the #1731 name-matched accessors, `vars` enumerates the fields,
//! so it emits NO runtime name compare (`zap_str_eq`) and NO miss path
//! (`zap_attribute_error`). End-to-end behaviour (field snapshot / empty struct
//! / nested struct / independence) is the `vars_*_1732` goldens on CI.

use zapc_ir::{lower_module, Inst};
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

fn count_field_get(insts: &[Inst]) -> usize {
    insts
        .iter()
        .filter(|i| matches!(i, Inst::FieldGet { .. }))
        .count()
}

const POINT: &str = "@reflect\nstruct Point:\n    float64 x\n    float64 y\n    str label\n\n";

#[test]
fn vars_lowers_to_dict_new_plus_one_boxed_set_per_field() {
    // Three data fields → one `zap_dict_new`, three `AnyMake` (one box per
    // field), and three string-keyed sets. (The field-read count is not pinned
    // here: boxing an `Any` value into the dict's heap cell copies the two-word
    // `{desc, data}` pair field-by-field, inflating `FieldGet` past the three
    // field reads — `AnyMake` is the clean one-box-per-field signal.)
    let insts = lower_main(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
         dict[str, Any] d = vars(p)\n    print(len(d))\n"
    ));
    assert_eq!(
        count_calls(&insts, "zap_dict_new"),
        1,
        "exactly one fresh dict is built"
    );
    assert_eq!(count_any_make(&insts), 3, "one `Any` box per data field");
    assert_eq!(
        count_calls(&insts, "zap_dict_set_str_ptr"),
        3,
        "one string-keyed insert per data field"
    );
}

#[test]
fn vars_does_not_name_match_or_raise() {
    // `vars` enumerates the fields rather than matching a runtime name, so it
    // emits no `zap_str_eq` compare and no `AttributeError` miss path (both of
    // which the #1731 name-matched accessors do emit).
    let insts = lower_main(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
         dict[str, Any] d = vars(p)\n    print(len(d))\n"
    ));
    assert_eq!(
        count_calls(&insts, "zap_str_eq"),
        0,
        "vars does not compare the name against the field set"
    );
    assert_eq!(
        count_calls(&insts, "zap_attribute_error"),
        0,
        "vars has no miss path"
    );
}

#[test]
fn vars_on_empty_struct_builds_an_empty_dict() {
    // An empty `@reflect` struct → a `zap_dict_new` with no field reads, boxes,
    // or inserts.
    let insts = lower_main(
        "@reflect\nstruct Empty:\n    pass\n\ndef main():\n    \
         dict[str, Any] d = vars(Empty())\n    print(len(d))\n",
    );
    assert_eq!(count_calls(&insts, "zap_dict_new"), 1);
    assert_eq!(count_field_get(&insts), 0, "no fields to read");
    assert_eq!(count_any_make(&insts), 0, "nothing to box");
    assert_eq!(count_calls(&insts, "zap_dict_set_str_ptr"), 0, "no inserts");
}
