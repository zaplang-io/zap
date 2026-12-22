//! `char` vs `str` comparison lowering (#2541,
//! decisions/lang/2541-char-str-value-comparison.md).
//!
//! Before #2541 the #2179 cross-type `==` rule classed a `char` as a number, so
//! `ch == "/"` lowered to a constant `false`; ordering, `ch in "abc"`, set
//! membership and `ch in dict[str, _]` failed to lower at all (ZAP6001 /
//! a representation-mismatch ZAP4001). A `char` now compares as the
//! one-codepoint `str` it renders to. These host-side checks (no LLVM) pin:
//!
//! * every form in the `char_str_compare_2541` golden lowers without error;
//! * the SHAPE of each lowering — a one-codepoint literal folds to a codepoint
//!   `icmp` (no runtime call, no allocation), a multi-codepoint literal folds to
//!   a constant, a non-literal `str` is narrowed with `zap_str_as_char` (no
//!   allocation) for equality and set/dict probes, and ordering / substring
//!   tests widen the `char` with `zap_char_to_str`;
//! * a `char` against an integer keeps its C-style codepoint `icmp`.
//!
//! The printed values are pinned end to end by the golden on CI.

use zapc_ir::{lower_module, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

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

fn iconsts(f: &Func) -> Vec<i64> {
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            if let Inst::IConst { val, .. } = inst {
                out.push(*val);
            }
        }
    }
    out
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

fn icmps(f: &Func) -> usize {
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i, Inst::ICmp { .. }))
        .count()
}

/// Lower `def probe(<params>) -> bool: return <expr>` and return the module.
fn probe(params: &str, expr: &str) -> Module {
    lower_ok(&format!(
        "def probe({params}) -> bool:\n    return {expr}\n\ndef main():\n    print(1)\n"
    ))
}

#[test]
fn the_golden_lowers_without_error() {
    lower_ok(include_str!(
        "../../../tests/golden/char_str_compare_2541.zap"
    ));
}

// ---- one-codepoint literal: folded codepoint compare ---------------------

#[test]
fn eq_one_codepoint_literal_folds_to_a_codepoint_icmp() {
    for (expr, cp) in [
        ("c == \"/\"", 47),
        ("\"/\" == c", 47),
        ("c != \"/\"", 47),
        ("c == \"é\"", 0xE9),
        ("c == \"😀\"", 0x1F600),
        ("c < \"z\"", 122),
        ("\"a\" <= c", 97),
        ("c >= \"é\"", 0xE9),
    ] {
        let m = probe("char c", expr);
        let f = func(&m, "probe");
        assert!(
            calls(f).is_empty(),
            "`{expr}` must not call the runtime: {:?}",
            calls(f)
        );
        assert!(
            iconsts(f).contains(&cp),
            "`{expr}` must compare against codepoint {cp}: {:?}",
            iconsts(f)
        );
        assert!(icmps(f) >= 1, "`{expr}` must lower to an icmp");
    }
}

#[test]
fn eq_with_a_non_one_codepoint_literal_folds_to_a_constant() {
    for (expr, want) in [
        ("c == \"ab\"", false),
        ("c == \"\"", false),
        ("\"ab\" == c", false),
        ("c != \"ab\"", true),
        ("c != \"\"", true),
    ] {
        let m = probe("char c", expr);
        let f = func(&m, "probe");
        assert!(calls(f).is_empty(), "`{expr}`: {:?}", calls(f));
        assert!(
            bconsts(f).contains(&want),
            "`{expr}` must fold to {want}: {:?}",
            bconsts(f)
        );
    }
}

// ---- non-literal str ------------------------------------------------------

#[test]
fn eq_with_a_non_literal_str_narrows_the_str_without_allocating() {
    for expr in ["c == t", "t == c", "c != t", "t != c"] {
        let m = probe("char c, str t", expr);
        let cs = calls(func(&m, "probe"));
        assert!(
            cs.iter().any(|s| s == "zap_str_as_char"),
            "`{expr}` must narrow with zap_str_as_char: {cs:?}"
        );
        assert!(
            !cs.iter().any(|s| s == "zap_char_to_str"),
            "`{expr}` must not allocate a str: {cs:?}"
        );
    }
}

#[test]
fn ordering_with_a_non_literal_str_widens_the_char() {
    for expr in ["c < t", "t < c", "c <= t", "t >= c", "c > t", "c < \"ab\""] {
        let m = probe("char c, str t", expr);
        let cs = calls(func(&m, "probe"));
        assert!(
            cs.iter().any(|s| s == "zap_char_to_str") && cs.iter().any(|s| s == "zap_str_cmp"),
            "`{expr}` must compare as strings: {cs:?}"
        );
    }
}

// ---- membership -----------------------------------------------------------

#[test]
fn char_in_str_is_a_substring_test() {
    for expr in ["c in t", "c not in t", "c in \"abc\""] {
        let m = probe("char c, str t", expr);
        let cs = calls(func(&m, "probe"));
        assert!(
            cs.iter().any(|s| s == "zap_char_to_str") && cs.iter().any(|s| s == "zap_str_contains"),
            "`{expr}`: {cs:?}"
        );
    }
}

#[test]
fn str_in_char_is_a_substring_test_too() {
    let m = probe("char c, str t", "t in c");
    let cs = calls(func(&m, "probe"));
    assert!(cs.iter().any(|s| s == "zap_str_contains"), "{cs:?}");
    let m = probe("char c, char d", "c in d");
    assert!(icmps(func(&m, "probe")) >= 1);
}

#[test]
fn char_in_str_keyed_set_and_dict_widens_the_probe() {
    for (params, expr, entry) in [
        ("char c, set[str] s", "c in s", "zap_set_contains_str"),
        ("char c, set[str] s", "c not in s", "zap_set_contains_str"),
        (
            "char c, dict[str, int64] d",
            "c in d",
            "zap_dict_contains_str",
        ),
    ] {
        let m = probe(params, expr);
        let cs = calls(func(&m, "probe"));
        assert!(
            cs.iter().any(|s| s == "zap_char_to_str") && cs.iter().any(|s| s == entry),
            "`{expr}` must probe {entry} with a widened str: {cs:?}"
        );
    }
}

#[test]
fn str_in_char_keyed_set_and_dict_narrows_the_probe() {
    for (params, expr, entry) in [
        ("str t, set[char] s", "t in s", "zap_set_contains_i64"),
        (
            "str t, dict[char, int64] d",
            "t in d",
            "zap_dict_contains_i64",
        ),
    ] {
        let m = probe(params, expr);
        let cs = calls(func(&m, "probe"));
        assert!(
            cs.iter().any(|s| s == "zap_str_as_char") && cs.iter().any(|s| s == entry),
            "`{expr}` must probe {entry} with a narrowed char: {cs:?}"
        );
    }
}

#[test]
fn list_membership_compares_by_value_both_ways() {
    let m = probe("char c, list[str] xs", "c in xs");
    let cs = calls(func(&m, "probe"));
    assert!(cs.iter().any(|s| s == "zap_char_to_str"), "{cs:?}");
    assert!(cs.iter().any(|s| s == "zap_str_eq"), "{cs:?}");
    let m = probe("str t, list[char] xs", "t in xs");
    let cs = calls(func(&m, "probe"));
    assert!(cs.iter().any(|s| s == "zap_str_as_char"), "{cs:?}");
}

// ---- Optional and match ---------------------------------------------------

#[test]
fn optional_char_against_str_compares_the_payload() {
    for (params, expr) in [
        ("Optional[char] o, str t", "o == t"),
        ("Optional[char] o, str t", "t != o"),
        ("Optional[str] o, char c", "o == c"),
        ("Optional[str] o, char c", "c != o"),
        ("Optional[char] o, Optional[str] p", "o == p"),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        // A payload comparison, not the #2179 constant: some runtime narrowing
        // or widening call appears.
        let cs = calls(f);
        assert!(
            cs.iter()
                .any(|s| s == "zap_str_as_char" || s == "zap_char_to_str"),
            "`{expr}` must compare the payload: {cs:?}"
        );
    }
}

#[test]
fn match_char_with_str_literal_arms_compares_codepoints() {
    let m = lower_ok(
        "def probe(char c) -> int64:\n    match c:\n        case \"/\":\n            return 1\n        \
         case \"[\" | \"]\":\n            return 2\n        case \"😀\":\n            return 3\n        \
         case _:\n            return 0\n\ndef main():\n    print(1)\n",
    );
    let f = func(&m, "probe");
    let ks = iconsts(f);
    for cp in [47, 91, 93, 0x1F600] {
        assert!(ks.contains(&cp), "arm codepoint {cp} missing: {ks:?}");
    }
    assert!(calls(f).is_empty(), "{:?}", calls(f));
}

// ---- char vs int stays C-style ---------------------------------------------

#[test]
fn char_against_an_integer_is_a_codepoint_icmp() {
    for expr in ["c == 47", "47 == c", "c < 100", "c != 48"] {
        let m = probe("char c", expr);
        let f = func(&m, "probe");
        assert!(calls(f).is_empty(), "`{expr}`: {:?}", calls(f));
        assert!(icmps(f) >= 1, "`{expr}` must be an icmp");
        assert!(
            !bconsts(f).iter().any(|_| true),
            "`{expr}` must not fold to a constant"
        );
    }
}

// ---- collection ordering: element re-reads keep the char narrowing --------

/// Every `zap_char_to_str` argument defined directly by a physical `i64`
/// collection read (`zap_list_get_i64`, `zap_deque_get_i64`, ...). The
/// runtime takes an `i32` codepoint, so such a value must pass through the
/// `i64 -> char` truncation first; otherwise the module is invalid LLVM
/// ("Call parameter type does not match function signature"), which only the
/// LLVM merge-queue legs report. The ordering compares read each element
/// twice (once for `<`, again for `>`), and the second read once skipped the
/// narrowing (#2541 merge-queue failure).
fn char_to_str_fed_raw_i64(m: &Module) -> Vec<String> {
    let mut out = Vec::new();
    for f in &m.funcs {
        let mut defs = std::collections::HashMap::new();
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
                    if func == "zap_char_to_str" {
                        if let Some(src) = args.first().and_then(|a| defs.get(a)) {
                            if src.ends_with("_get_i64") {
                                out.push(format!("{}: {src} -> zap_char_to_str", f.name));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn the_golden_never_passes_a_raw_i64_read_to_zap_char_to_str() {
    let m = lower_ok(include_str!(
        "../../../tests/golden/char_str_compare_2541.zap"
    ));
    assert_eq!(char_to_str_fed_raw_i64(&m), Vec::<String>::new());
}

#[test]
fn list_and_deque_ordering_narrow_both_element_reads() {
    for (params, expr) in [
        ("list[char] a, list[str] b", "a < b"),
        ("list[char] a, list[str] b", "a > b"),
        ("list[char] a, list[str] b", "a <= b"),
        ("list[char] a, list[str] b", "a >= b"),
        ("list[str] a, list[char] b", "a < b"),
        ("list[str] a, list[char] b", "a >= b"),
        ("deque[char] a, deque[str] b", "a < b"),
        ("deque[char] a, deque[str] b", "a > b"),
        ("deque[str] a, deque[char] b", "a <= b"),
        ("deque[str] a, deque[char] b", "a >= b"),
    ] {
        let m = probe(params, expr);
        let f = func(&m, "probe");
        assert!(
            calls(f).iter().any(|c| c == "zap_char_to_str"),
            "{params}: `{expr}` should widen the char elements: {:?}",
            calls(f)
        );
        assert_eq!(
            char_to_str_fed_raw_i64(&m),
            Vec::<String>::new(),
            "{params}: `{expr}`"
        );
    }
}
