//! #2505: the built-in `dict[K, V]` has Python's mutation methods —
//! `update`, `pop`, `popitem`, `setdefault`, `clear` — typed as in CPython.
//! Their arguments are positional-only (CPython: "takes no keyword
//! arguments"), except `update(key=value, ...)`, which sets `str` keys as
//! `dict.update(**kwargs)` does and so needs a `str`-keyed dict. Built-in
//! collection methods are not seam functions, so there are no `seam_sigs.rs`
//! rows for them; these tests pin the keyword rules instead. Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}"
    );
}

fn prog(body: &str) -> String {
    format!("def main():\n    dict[str, int64] d = {{\"a\": 1}}\n{body}\n")
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(&prog(
        "    d.update({\"b\": 2})\n    d.update([(\"c\", 3)])\n    \
         print(d.pop(\"a\"), d.pop(\"zz\", 0), d.setdefault(\"e\", 5), d.popitem())\n    \
         d.clear()\n    print(len(d))",
    ));
}

#[test]
fn every_method_has_its_python_result_type() {
    assert_ok(&prog(
        "    int64 a = d.pop(\"a\")\n    int64 b = d.pop(\"b\", 0)\n    \
         int64 c = d.setdefault(\"c\", 3)\n    (str, int64) p = d.popitem()\n    \
         d.update(d)\n    d.clear()\n    print(a, b, c, p)",
    ));
}

#[test]
fn auto_bindings_infer_the_result_types() {
    assert_ok(&prog(
        "    auto a = d.pop(\"a\")\n    auto p = d.popitem()\n    auto s = d.setdefault(\"x\", 1)\n    \
         int64 n = a + p[1] + s\n    str k = p[0]\n    print(n, k)",
    ));
}

#[test]
fn clear_and_update_return_none() {
    assert_code(&prog("    int64 x = d.clear()"), "ZAP4001", "");
}

#[test]
fn update_accepts_a_dict_pairs_and_any_iterable_of_pairs() {
    assert_ok(&prog(
        "    dict[str, int64] o = {\"z\": 9}\n    list[(str, int64)] l = [(\"q\", 1)]\n    \
         set[(str, int64)] s = {(\"r\", 2)}\n    d.update(o)\n    d.update(l)\n    d.update(s)\n    \
         d.update({})\n    d.update([])\n    d.update()\n    d.update(zip([\"m\"], [4]))",
    ));
}

#[test]
fn update_keywords_set_str_keys() {
    assert_ok(&prog(
        "    d.update(x=1, y=2)\n    d.update({\"z\": 3}, w=4)",
    ));
}

#[test]
fn update_keyword_value_is_checked() {
    assert_code(&prog("    d.update(x=\"s\")"), "ZAP4024", "keyword `x`");
}

#[test]
fn update_keywords_need_a_str_keyed_dict() {
    assert_code(
        "def main():\n    dict[int64, int64] d = {}\n    d.update(x=1)\n",
        "ZAP4023",
        "sets `str` keys",
    );
}

#[test]
fn update_rejects_a_wrong_operand() {
    assert_code(
        &prog("    d.update(3)"),
        "ZAP4024",
        "dict.update() needs a dict",
    );
    assert_code(
        &prog("    dict[int64, int64] o = {}\n    d.update(o)"),
        "ZAP4024",
        "dict.update() needs a dict",
    );
    assert_code(
        &prog("    d.update([(1, 2)])"),
        "ZAP4024",
        "dict.update() needs a dict",
    );
    assert_code(
        &prog("    d.update([1, 2])"),
        "ZAP4024",
        "dict.update() needs a dict",
    );
}

#[test]
fn update_rejects_a_reinterpreting_dict() {
    // A `dict[str, int64]` stored into a `dict[str, float64]` would reinterpret
    // the value words (#2493): `|=` rejects it, and so does `update`.
    assert_code(
        "def main():\n    dict[str, float64] f = {}\n    dict[str, int64] i = {\"a\": 1}\n    \
         f.update(i)\n",
        "ZAP4024",
        "dict.update() needs a dict",
    );
}

#[test]
fn update_takes_at_most_one_positional() {
    assert_code(
        &prog("    d.update(d, d)"),
        "ZAP4025",
        "dict.update([other]) takes 0 to 1",
    );
}

#[test]
fn pop_arity_and_types() {
    assert_code(&prog("    d.pop()"), "ZAP4025", "dict.pop(key[, default])");
    assert_code(
        &prog("    d.pop(\"a\", 1, 2)"),
        "ZAP4025",
        "dict.pop(key[, default])",
    );
    assert_code(&prog("    d.pop(1)"), "ZAP4024", "dict.pop() key has type");
    assert_code(
        &prog("    d.pop(\"a\", \"x\")"),
        "ZAP4024",
        "dict.pop() default has type",
    );
}

#[test]
fn setdefault_arity_and_types() {
    assert_code(
        &prog("    d.setdefault()"),
        "ZAP4025",
        "setdefault(key[, default])",
    );
    assert_code(
        &prog("    d.setdefault(1, 2)"),
        "ZAP4024",
        "dict.setdefault() key has type",
    );
    assert_code(
        &prog("    d.setdefault(\"a\", \"x\")"),
        "ZAP4024",
        "dict.setdefault() default has type",
    );
}

#[test]
fn setdefault_one_arg_needs_an_optional_value() {
    assert_code(&prog("    d.setdefault(\"a\")"), "ZAP4025", "inserts None");
    assert_ok(
        "def main():\n    dict[str, Optional[int64]] d = {}\n    Optional[int64] v = d.setdefault(\"k\")\n    \
         print(v)\n",
    );
}

#[test]
fn popitem_and_clear_take_no_arguments() {
    assert_code(
        &prog("    d.popitem(1)"),
        "ZAP4025",
        "dict.popitem() takes no arguments",
    );
    assert_code(
        &prog("    d.clear(1)"),
        "ZAP4025",
        "dict.clear() takes no arguments",
    );
}

#[test]
fn positional_only_methods_reject_keywords() {
    for call in [
        "d.pop(\"a\", default=0)",
        "d.pop(key=\"a\")",
        "d.setdefault(\"a\", default=1)",
        "d.popitem(last=True)",
        "d.clear(x=1)",
    ] {
        assert_code(
            &prog(&format!("    {call}")),
            "ZAP4023",
            "takes no keyword arguments (its arguments are positional-only)",
        );
    }
}

#[test]
fn optional_key_dict_probes_lift_a_bare_key() {
    // #2496: a bare `K` and a bare `None` both probe a `dict[Optional[K], V]`.
    assert_ok(
        "def main():\n    dict[Optional[int64], str] d = {}\n    print(d.setdefault(None, \"n\"), \
         d.setdefault(2, \"t\"), d.pop(2), d.pop(None, \"x\"), d.popitem())\n",
    );
}

#[test]
fn unknown_method_lists_the_new_methods() {
    assert_code(
        &prog("    d.fromkeys([1])"),
        "ZAP4080",
        "update, pop, popitem, setdefault, clear",
    );
}

#[test]
fn struct_and_tuple_keys_type_check() {
    assert_ok(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\ndef main():\n    dict[P, int64] d = {}\n    \
         dict[(int64, str), int64] t = {}\n    print(d.setdefault(P(1), 2), d.pop(P(1)), \
         t.setdefault((1, \"a\"), 3), t.popitem())\n",
    );
}
