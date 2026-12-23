//! Containers of `char` and of `str` compare by value (#2559, a follow-up of
//! #2541; decisions/lang/2541-char-str-value-comparison.md).
//!
//! #2541 made a `char` compare as the one-codepoint `str` it renders to and
//! routed list/deque element pairs through that rule. Before #2559, `==` on a
//! `set`, `dict` (keys) or `oset` of `char` against the same container of
//! `str`, a set's subset ordering, and `==`/ordering of fixed tuples whose
//! layouts differ only in `char`/`str` fields, all failed to lower with an
//! UNLOCATED ZAP6001. Worse, three forms lowered silently wrong:
//! `Optional[set[char]] == Optional[set[str]]` folded to "both None",
//! `Optional[tuple[char, ...]] == tuple[str, ...]` reinterpreted one tuple
//! layout as the other, and `x in list[<nested collection>]` read the
//! element back as a `str` and folded to `False`.
//!
//! These host-side checks (no LLVM) pin:
//!
//! * every form in the `char_str_container_eq_2559` golden lowers;
//! * the SHAPE of each lowering: a hashed container re-keys the probe to the
//!   other side's key kind (`zap_char_to_str` into a `str` probe,
//!   `zap_str_as_char` into a `char` probe) instead of probing a word against
//!   a byte-hashed table; tuples compare field by field; nothing folds to a
//!   constant that Python would compute;
//! * the merge-queue-only traps: no `zap_char_to_str` takes a raw `_get_i64`
//!   word (it wants an `i32` codepoint), and no `i64`-keyed runtime probe takes
//!   a raw `zap_str_as_char` result (it wants an `i64` word).
//!
//! The printed values are pinned end to end by the golden on CI.

use std::collections::HashMap;

use zapc_ir::{lower_module, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

const GOLDEN: &str = include_str!("../../../tests/golden/char_str_container_eq_2559.zap");

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

#[track_caller]
fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no function `{name}` in the module"))
}

fn calls(f: &Func) -> Vec<String> {
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            if let Inst::Call { func, .. } | Inst::Invoke { func, .. } = inst {
                out.push(func.clone());
            }
        }
    }
    out
}

fn has_call(f: &Func, name: &str) -> bool {
    calls(f).iter().any(|c| c == name)
}

fn bconsts(f: &Func) -> Vec<bool> {
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            if let Inst::BConst { val, .. } = inst {
                out.push(*val);
            }
        }
    }
    out
}

/// Lower `def probe(<params>) -> bool: return <expr>` and return the module.
fn probe(params: &str, expr: &str) -> Module {
    lower_ok(&format!(
        "def probe({params}) -> bool:\n    return {expr}\n\ndef main():\n    print(1)\n"
    ))
}

/// Each runtime call whose first argument is defined directly by a call to
/// one of `sources`, as `"<fn>: <source> -> <callee>"`, for callees accepted
/// by `callee`.
fn fed_directly(
    m: &Module,
    sources: &dyn Fn(&str) -> bool,
    callee: &dyn Fn(&str) -> bool,
    arg: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    for f in &m.funcs {
        let mut defs = HashMap::new();
        for b in &f.blocks {
            for inst in &b.insts {
                if let Inst::Call {
                    dest: Some(d),
                    func,
                    ..
                }
                | Inst::Invoke {
                    dest: Some(d),
                    func,
                    ..
                } = inst
                {
                    defs.insert(*d, func.clone());
                }
            }
        }
        for b in &f.blocks {
            for inst in &b.insts {
                if let Inst::Call { func, args, .. } | Inst::Invoke { func, args, .. } = inst {
                    if !callee(func) {
                        continue;
                    }
                    if let Some(src) = args.get(arg).and_then(|a| defs.get(a)) {
                        if sources(src) {
                            out.push(format!("{}: {src} -> {func}", f.name));
                        }
                    }
                }
            }
        }
    }
    out
}

/// `zap_char_to_str` takes an `i32` codepoint: a raw `i64` collection read
/// must be narrowed first or the module is invalid LLVM (merge-queue only).
fn char_to_str_fed_raw_i64(m: &Module) -> Vec<String> {
    fed_directly(
        m,
        &|s| s.ends_with("_get_i64"),
        &|c| c == "zap_char_to_str",
        0,
    )
}

/// An `i64`-keyed probe takes an `i64` word: the `i32` `zap_str_as_char`
/// result must be widened first (merge-queue only).
fn i64_probe_fed_raw_char(m: &Module) -> Vec<String> {
    fed_directly(
        m,
        &|s| s == "zap_str_as_char",
        &|c| {
            c == "zap_set_contains_i64"
                || c == "zap_dict_contains_i64"
                || c.starts_with("zap_dict_get_i64_")
        },
        1,
    )
}

// ---- the golden ------------------------------------------------------------

#[test]
fn the_golden_lowers_without_error() {
    lower_ok(GOLDEN);
}

#[test]
fn the_golden_never_passes_a_raw_i64_read_to_zap_char_to_str() {
    assert_eq!(
        char_to_str_fed_raw_i64(&lower_ok(GOLDEN)),
        Vec::<String>::new()
    );
}

#[test]
fn the_golden_never_probes_an_i64_key_with_a_raw_char() {
    assert_eq!(
        i64_probe_fed_raw_char(&lower_ok(GOLDEN)),
        Vec::<String>::new()
    );
}

// ---- the issue's repro -----------------------------------------------------

#[test]
fn the_issue_repro_lowers() {
    lower_ok(
        "def main():\n    str s = \"ab\"\n    set[char] sc = {s[0]}\n    set[str] ss = {\"a\"}\n    print(sc == ss)\n    dict[char, int64] dc = {s[0]: 1}\n    dict[str, int64] ds = {\"a\": 1}\n    print(dc == ds)\n    oset[char] oc = oset[char]([s[0]])\n    oset[str] os = oset[str]([\"a\"])\n    print(oc == os)\n    tuple[char, int64] tc = (s[0], 1)\n    tuple[str, int64] ts = (\"a\", 1)\n    print(tc == ts)\n    print(tc < ts)\n",
    );
}

// ---- sets --------------------------------------------------------------------

#[test]
fn set_equality_re_keys_the_char_side_through_str() {
    for (params, expr) in [
        ("set[char] a, set[str] b", "a == b"),
        ("set[char] a, set[str] b", "a != b"),
        ("set[char] a, set[str] b", "b == a"),
        ("set[char] a, set[str] b", "b != a"),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        let cs = calls(f);
        assert!(
            has_call(f, "zap_set_len") && has_call(f, "zap_set_items"),
            "{params}: `{expr}` should compare sizes and walk members: {cs:?}"
        );
        // The walked side is the left operand of the dispatch; whichever kind
        // it is, its member is re-keyed to the probed side's kind.
        let char_walk = has_call(f, "zap_char_to_str") && has_call(f, "zap_set_contains_str");
        let str_walk = has_call(f, "zap_str_as_char") && has_call(f, "zap_set_contains_i64");
        assert!(
            char_walk || str_walk,
            "{params}: `{expr}` should re-key each probe: {cs:?}"
        );
        assert_eq!(char_to_str_fed_raw_i64(&m), Vec::<String>::new());
        assert_eq!(i64_probe_fed_raw_char(&m), Vec::<String>::new());
    }
}

#[test]
fn set_ordering_re_keys_both_subset_directions() {
    for (params, expr) in [
        ("set[char] a, set[str] b", "a < b"),
        ("set[char] a, set[str] b", "a <= b"),
        ("set[char] a, set[str] b", "a > b"),
        ("set[char] a, set[str] b", "a >= b"),
        ("set[str] a, set[char] b", "a < b"),
        ("set[str] a, set[char] b", "a <= b"),
        ("set[str] a, set[char] b", "a > b"),
        ("set[str] a, set[char] b", "a >= b"),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        let cs = calls(f);
        let to_str = has_call(f, "zap_char_to_str") && has_call(f, "zap_set_contains_str");
        let to_char = has_call(f, "zap_str_as_char") && has_call(f, "zap_set_contains_i64");
        assert!(
            to_str || to_char,
            "{params}: `{expr}` should re-key the subset probe: {cs:?}"
        );
        assert_eq!(char_to_str_fed_raw_i64(&m), Vec::<String>::new());
        assert_eq!(i64_probe_fed_raw_char(&m), Vec::<String>::new());
    }
}

#[test]
fn set_equality_of_one_kind_is_unchanged() {
    for params in ["set[char] a, set[char] b", "set[str] a, set[str] b"] {
        let m = probe(params, "a == b");
        let f = func(&m, "probe");
        assert!(
            !has_call(f, "zap_char_to_str") && !has_call(f, "zap_str_as_char"),
            "{params}: a same-kind set compare must not re-key: {:?}",
            calls(f)
        );
    }
}

// ---- dicts ------------------------------------------------------------------

#[test]
fn dict_equality_re_keys_char_and_str_keys() {
    for (params, expr) in [
        ("dict[char, int64] a, dict[str, int64] b", "a == b"),
        ("dict[char, int64] a, dict[str, int64] b", "a != b"),
        ("dict[char, int64] a, dict[str, int64] b", "b == a"),
        ("dict[char, char] a, dict[str, str] b", "a == b"),
        ("dict[str, str] a, dict[char, char] b", "a == b"),
        ("dict[char, str] a, dict[str, char] b", "a != b"),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        let cs = calls(f);
        let to_str = has_call(f, "zap_char_to_str") && has_call(f, "zap_dict_contains_str");
        let to_char = has_call(f, "zap_str_as_char") && has_call(f, "zap_dict_contains_i64");
        assert!(
            to_str || to_char,
            "{params}: `{expr}` should re-key: {cs:?}"
        );
        assert!(
            bconsts(f).iter().all(|v| !v),
            "{params}: `{expr}` must not fold to a constant true: {:?}",
            bconsts(f)
        );
        assert_eq!(char_to_str_fed_raw_i64(&m), Vec::<String>::new());
        assert_eq!(i64_probe_fed_raw_char(&m), Vec::<String>::new());
    }
}

#[test]
fn dict_values_of_char_and_str_compare_by_value() {
    // Keys of one kind probe directly; the `char` value (read back as its
    // `i64` word) must still be narrowed and compared with the `str` value by
    // value. Before the fix it was folded to a constant `False` (the #2179
    // cross-type rule saw a bare word against a pointer).
    for (params, expr) in [
        ("dict[int64, char] a, dict[int64, str] b", "a == b"),
        ("dict[int64, str] a, dict[int64, char] b", "a == b"),
        ("dict[int64, char] a, dict[int64, str] b", "a != b"),
        ("dict[char, char] a, dict[str, str] b", "a == b"),
        ("dict[str, str] a, dict[char, char] b", "a == b"),
        (
            "dict[tuple[char, int64], char] a, dict[tuple[str, int64], str] b",
            "a == b",
        ),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        assert!(
            has_call(f, "zap_str_as_char"),
            "{params}: `{expr}` should compare the values by value: {:?}",
            calls(f)
        );
        assert_eq!(
            char_to_str_fed_raw_i64(&m),
            Vec::<String>::new(),
            "{params}"
        );
    }
    let m = probe("dict[int64, char] a, dict[int64, str] b", "a == b");
    let f = func(&m, "probe");
    assert!(
        !has_call(f, "zap_char_to_str"),
        "same-kind keys probe without re-keying: {:?}",
        calls(f)
    );
}

// ---- osets ------------------------------------------------------------------

#[test]
fn oset_equality_compares_elements_by_value() {
    for (params, expr) in [
        ("oset[char] a, oset[str] b", "a == b"),
        ("oset[char] a, oset[str] b", "a != b"),
        ("oset[str] a, oset[char] b", "a == b"),
        ("oset[str] a, oset[char] b", "a != b"),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        assert!(
            has_call(f, "zap_oset_len") && has_call(f, "zap_str_as_char"),
            "{params}: `{expr}` should walk both osets by value: {:?}",
            calls(f)
        );
    }
}

// ---- fixed tuples -----------------------------------------------------------

#[test]
fn tuple_equality_compares_char_and_str_fields_by_value() {
    for (params, expr) in [
        ("tuple[char, int64] a, tuple[str, int64] b", "a == b"),
        ("tuple[char, int64] a, tuple[str, int64] b", "a != b"),
        ("tuple[str, int64] a, tuple[char, int64] b", "a == b"),
        (
            "tuple[char, str, char] a, tuple[str, char, str] b",
            "a == b",
        ),
        (
            "tuple[tuple[char, int64], str] a, tuple[tuple[str, int64], char] b",
            "a == b",
        ),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        assert!(
            has_call(f, "zap_str_as_char"),
            "{params}: `{expr}` should narrow the str field: {:?}",
            calls(f)
        );
        assert!(
            bconsts(f).iter().all(|v| *v),
            "{params}: `{expr}` must not fold to false: {:?}",
            bconsts(f)
        );
    }
}

#[test]
fn tuple_ordering_compares_char_and_str_fields_by_value() {
    for (params, expr) in [
        ("tuple[char, int64] a, tuple[str, int64] b", "a < b"),
        ("tuple[char, int64] a, tuple[str, int64] b", "a <= b"),
        ("tuple[char, int64] a, tuple[str, int64] b", "a > b"),
        ("tuple[char, int64] a, tuple[str, int64] b", "a >= b"),
        ("tuple[str, int64] a, tuple[char, int64] b", "a < b"),
        ("tuple[str, int64] a, tuple[char, int64] b", "a >= b"),
    ] {
        let m = probe(params, expr);
        assert_eq!(
            char_to_str_fed_raw_i64(&m),
            Vec::<String>::new(),
            "{params}: `{expr}`"
        );
    }
}

#[test]
fn tuples_of_different_layouts_compare_field_wise() {
    // Python: (1, 2) == (1.0, 2) is True; (1, 2) == ("a", 2) is False;
    // (1, 2) == (1, 2, 3) is False; (1, 2) < (1, 2, 3) is True.
    for (params, expr) in [
        ("tuple[int64, int64] a, tuple[float64, int64] b", "a == b"),
        ("tuple[int64, int64] a, tuple[float64, int64] b", "a < b"),
        ("tuple[int64, int64] a, tuple[str, int64] b", "a == b"),
        (
            "tuple[int64, int64] a, tuple[int64, int64, int64] b",
            "a == b",
        ),
        (
            "tuple[int64, int64] a, tuple[int64, int64, int64] b",
            "a != b",
        ),
        (
            "tuple[int64, int64] a, tuple[int64, int64, int64] b",
            "a < b",
        ),
        (
            "tuple[int64, int64, int64] a, tuple[int64, int64] b",
            "a >= b",
        ),
    ] {
        probe(params, expr);
    }
}

#[test]
fn tuple_arity_mismatch_equality_folds_to_a_constant() {
    for (expr, want) in [("a == b", false), ("a != b", true)] {
        let m = probe("tuple[int64, int64] a, tuple[int64, int64, int64] b", expr);
        let f = func(&m, "probe");
        assert_eq!(bconsts(f), vec![want], "`{expr}`");
    }
}

// ---- nested containers -----------------------------------------------------

#[test]
fn nested_containers_recurse_into_the_by_value_rule() {
    for (params, expr) in [
        ("list[set[char]] a, list[set[str]] b", "a == b"),
        (
            "list[tuple[char, str]] a, list[tuple[str, char]] b",
            "a == b",
        ),
        (
            "set[tuple[char, int64]] a, set[tuple[str, int64]] b",
            "a == b",
        ),
        (
            "set[tuple[str, int64]] a, set[tuple[char, int64]] b",
            "a <= b",
        ),
        (
            "dict[tuple[char, int64], char] a, dict[tuple[str, int64], str] b",
            "a == b",
        ),
        ("dict[str, set[char]] a, dict[str, set[str]] b", "a == b"),
    ] {
        let m = probe(params, expr);
        assert_eq!(
            char_to_str_fed_raw_i64(&m),
            Vec::<String>::new(),
            "{params}"
        );
        assert_eq!(i64_probe_fed_raw_char(&m), Vec::<String>::new(), "{params}");
    }
}

// ---- Optional --------------------------------------------------------------

#[test]
fn optional_containers_compare_their_payloads_by_value() {
    for (params, expr) in [
        ("Optional[set[char]] a, Optional[set[str]] b", "a == b"),
        ("Optional[set[char]] a, Optional[set[str]] b", "a != b"),
        ("Optional[list[char]] a, Optional[list[str]] b", "a == b"),
        (
            "Optional[dict[char, int64]] a, Optional[dict[str, int64]] b",
            "a == b",
        ),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        assert!(
            calls(f)
                .iter()
                .any(|c| c.ends_with("_len") && c.starts_with("zap_")),
            "{params}: `{expr}` must compare the payloads, not only None-ness: {:?}",
            calls(f)
        );
    }
}

#[test]
fn optional_tuple_against_a_bare_tuple_of_the_other_text_type() {
    for (params, expr) in [
        (
            "Optional[tuple[char, int64]] a, tuple[str, int64] b",
            "a == b",
        ),
        (
            "Optional[tuple[char, int64]] a, tuple[str, int64] b",
            "b == a",
        ),
        (
            "Optional[tuple[char, int64]] a, tuple[str, int64] b",
            "a != b",
        ),
        (
            "Optional[tuple[str, int64]] a, tuple[char, int64] b",
            "a == b",
        ),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        // A str field against a char field narrows the str by value; before
        // #2559 the bare tuple was reinterpreted as the payload layout and its
        // str POINTER compared against the char codepoint.
        assert!(
            has_call(f, "zap_str_as_char"),
            "{params}: `{expr}` should compare the text fields by value: {:?}",
            calls(f)
        );
    }
}

// ---- membership ------------------------------------------------------------

#[test]
fn membership_in_a_list_of_nested_collections_compares_by_value() {
    for (params, expr) in [
        ("list[list[int64]] a, list[int64] b", "b in a"),
        ("list[set[char]] a, set[str] b", "b in a"),
        ("list[set[char]] a, set[str] b", "b not in a"),
        ("list[dict[str, int64]] a, dict[str, int64] b", "b in a"),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        // The element is read back at its real nested type, so the compare
        // walks it; before #2559 it was read as a `str` and folded to false.
        let lens = calls(f)
            .iter()
            .filter(|c| c.starts_with("zap_") && c.ends_with("_len"))
            .count();
        assert!(
            lens >= 2,
            "{params}: `{expr}` should compare each element structurally: {:?}",
            calls(f)
        );
    }
}

#[test]
fn list_methods_compare_nested_elements_by_value() {
    for stmt in ["a.index(b)", "a.count(b)"] {
        let m = lower_ok(&format!(
            "def probe(list[list[int64]] a, list[int64] b) -> int64:\n    return {stmt}\n\ndef main():\n    print(1)\n"
        ));
        let f = func(&m, "probe");
        assert!(
            calls(f).iter().filter(|c| *c == "zap_list_len").count() >= 2,
            "`{stmt}` should compare each nested element structurally: {:?}",
            calls(f)
        );
    }
    let m = lower_ok(
        "def probe(list[list[int64]] a, list[int64] b):\n    a.remove(b)\n\ndef main():\n    print(1)\n",
    );
    let f = func(&m, "probe");
    assert!(
        calls(f).iter().filter(|c| *c == "zap_list_len").count() >= 2,
        "`a.remove(b)` should compare each nested element structurally: {:?}",
        calls(f)
    );
}

#[test]
fn tuple_membership_re_keys_the_probe_tuple() {
    for (params, expr) in [
        ("list[tuple[char, int64]] a, tuple[str, int64] b", "b in a"),
        ("set[tuple[char, int64]] a, tuple[str, int64] b", "b in a"),
        (
            "set[tuple[char, int64]] a, tuple[str, int64] b",
            "b not in a",
        ),
        ("set[tuple[str, int64]] a, tuple[char, int64] b", "b in a"),
        (
            "dict[tuple[char, int64], int64] a, tuple[str, int64] b",
            "b in a",
        ),
    ] {
        let m = probe(params, expr);
        assert_eq!(
            char_to_str_fed_raw_i64(&m),
            Vec::<String>::new(),
            "{params}"
        );
    }
}
