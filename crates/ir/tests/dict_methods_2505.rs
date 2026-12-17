//! #2505 — lowering of `dict.update / pop / popitem / setdefault / clear`.
//!
//! Host-only (no LLVM): pins which runtime entry points each method reaches,
//! for every key kind (int, str, float, struct, tuple, `Optional`). The golden
//! `concurrent_pr7_2068` (case `dict_methods_2505`) checks the results against
//! CPython under LLVM on both collectors.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

/// Every runtime call (plain or `invoke`) in `main`.
fn main_calls(src: &str) -> Vec<String> {
    let m = lower_ok(src);
    let f = m.funcs.iter().find(|f| f.name == "main").expect("main");
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => Some(func.clone()),
            _ => None,
        })
        .collect()
}

#[track_caller]
fn has(calls: &[String], f: &str) {
    assert!(calls.iter().any(|c| c == f), "missing {f} in {calls:?}");
}

#[test]
fn clear_drops_the_table() {
    let c = main_calls("def main():\n    dict[str, int64] d = {\"a\": 1}\n    d.clear()\n");
    has(&c, "zap_dict_clear");
}

#[test]
fn popitem_reads_the_slot_then_removes_it() {
    let c = main_calls(
        "def main():\n    dict[str, int64] d = {\"a\": 1}\n    auto p = d.popitem()\n    print(p)\n",
    );
    for f in [
        "zap_dict_popitem_slot",
        "zap_dict_slot_key_ptr",
        "zap_dict_slot_val_i64",
        "zap_dict_remove_slot",
    ] {
        has(&c, f);
    }
    let order: Vec<&String> = c
        .iter()
        .filter(|f| f.starts_with("zap_dict_slot") || *f == "zap_dict_remove_slot")
        .collect();
    assert_eq!(
        order.last().map(|s| s.as_str()),
        Some("zap_dict_remove_slot"),
        "the slot is read before it is tombstoned: {order:?}"
    );
}

#[test]
fn popitem_of_float_keys_and_values_reads_float_words() {
    let c = main_calls(
        "def main():\n    dict[float64, float64] d = {0.5: 1.5}\n    print(d.popitem())\n",
    );
    has(&c, "zap_dict_slot_key_f64");
    has(&c, "zap_dict_slot_val_f64");
}

#[test]
fn pop_without_default_reads_with_keyerror_then_deletes() {
    let c =
        main_calls("def main():\n    dict[str, int64] d = {\"a\": 1}\n    print(d.pop(\"a\"))\n");
    has(&c, "zap_dict_index_str_i64");
    has(&c, "zap_dict_del_str");
}

#[test]
fn pop_with_default_probes_presence() {
    let c = main_calls(
        "def main():\n    dict[int64, str] d = {1: \"a\"}\n    print(d.pop(2, \"z\"))\n",
    );
    has(&c, "zap_dict_contains_i64");
    has(&c, "zap_dict_index_i64_ptr");
    has(&c, "zap_dict_del_i64");
}

#[test]
fn setdefault_probes_then_inserts() {
    let c =
        main_calls("def main():\n    dict[str, int64] d = {}\n    print(d.setdefault(\"a\", 1))\n");
    has(&c, "zap_dict_contains_str");
    has(&c, "zap_dict_set_str_i64");
}

#[test]
fn setdefault_one_arg_inserts_none_for_optional_values() {
    lower_ok(
        "def main():\n    dict[str, Optional[int64]] d = {}\n    print(d.setdefault(\"k\"))\n",
    );
}

#[test]
fn update_merges_dicts_pairs_and_keywords() {
    let c = main_calls(
        "def main():\n    dict[str, int64] d = {}\n    d.update({\"b\": 2})\n    \
         d.update([(\"c\", 3)])\n    d.update(x=1)\n    d.update()\n    d.update([])\n",
    );
    has(&c, "zap_dict_set_str_i64");
}

#[test]
fn struct_tuple_and_optional_keys_use_the_fn_key_path() {
    let c = main_calls(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\ndef main():\n    dict[P, int64] d = {}\n    \
         print(d.setdefault(P(1), 2), d.pop(P(1), 0))\n    dict[(int64, str), int64] t = {}\n    \
         print(t.setdefault((1, \"a\"), 3), t.popitem())\n    dict[Optional[int64], str] o = {}\n    \
         print(o.setdefault(None, \"n\"), o.setdefault(2, \"t\"), o.pop(2), o.pop(None))\n",
    );
    has(&c, "zap_dict_contains_fn");
    has(&c, "zap_dict_set_fn_i64");
    has(&c, "zap_dict_del_fn");
}

#[test]
fn methods_work_on_a_dict_field_and_a_call_result() {
    lower_ok(
        "struct H:\n    dict[str, int64] d\n\ndef mk() -> dict[str, int64]:\n    return {\"a\": 1}\n\n\
         def main():\n    H h = H(d={})\n    h.d.update(a=1)\n    print(h.d.pop(\"a\"), mk().popitem())\n    \
         h.d.clear()\n",
    );
}
