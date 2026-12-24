//! #2480: the built-in `set[T]` has Python's mutation surface (`remove`,
//! `discard`, `pop`, `clear`) and the named set algebra (`union`,
//! `intersection`, `difference`, `symmetric_difference`, their `_update`
//! forms, `update`, `issubset`, `issuperset`, `isdisjoint`, `copy`). Every
//! method is typed precisely and its arguments are positional-only, as in
//! CPython (`set.add() takes no keyword arguments`). Built-in collection
//! methods are not seam functions, so there are no `seam_sigs.rs` rows for them.
//! Host-only.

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
    format!(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\ndef main():\n    set[int64] s = {{1, 2, 3}}\n    set[int64] o = {{3, 4}}\n{body}\n"
    )
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(&prog(
        "    s.discard(1)\n    s.remove(2)\n    print(s.pop())\n    s.clear()",
    ));
}

#[test]
fn every_method_has_its_python_result_type() {
    assert_ok(&prog(
        "    int64 a = s.pop()\n\
         \x20   set[int64] u = s.union(o)\n    set[int64] i = s.intersection(o)\n\
         \x20   set[int64] d = s.difference(o)\n    set[int64] x = s.symmetric_difference(o)\n\
         \x20   set[int64] c = s.copy()\n    bool b1 = s.issubset(o)\n    bool b2 = s.issuperset(o)\n\
         \x20   bool b3 = s.isdisjoint(o)\n    s.update(o)\n    s.intersection_update(o)\n\
         \x20   s.difference_update(o)\n    s.symmetric_difference_update(o)\n    s.reserve(10)\n\
         \x20   print(a, len(u) + len(i) + len(d) + len(x) + len(c), b1, b2, b3)",
    ));
}

#[test]
fn result_types_are_precise_enough_to_reject_misuse() {
    assert_code(&prog("    str p = s.pop()"), "ZAP4001", "int64");
    assert_code(
        &prog("    list[int64] u = s.union(o)"),
        "ZAP4001",
        "set[int64]",
    );
    assert_code(&prog("    int64 b = s.issubset(o)"), "ZAP4001", "bool");
    assert_code(&prog("    int64 c = s.clear()"), "ZAP4001", "");
}

#[test]
fn variadic_algebra_accepts_zero_one_or_many_operands() {
    assert_ok(&prog(
        "    print(len(s.union()))\n    print(len(s.union(o, {9}, [7, 8])))\n\
         \x20   print(len(s.intersection(o, o)))\n    print(len(s.difference(o, [1])))\n\
         \x20   s.update()\n    s.update(o, [5], range(3))\n    s.intersection_update(o, [3])\n\
         \x20   s.difference_update([1], {2})",
    ));
}

#[test]
fn any_iterable_operand_is_accepted() {
    assert_ok(&prog(
        "    print(s.issubset([1, 2, 3, 4]))\n    print(s.isdisjoint(range(10, 20)))\n\
         \x20   print(s.issubset([1.5]), s.issuperset({1.0}), s.isdisjoint([\"a\"]))\n\
         \x20   print(len(s.symmetric_difference(tuple([1, 9]))))\n    deque[int64] q = deque[int64]()\n\
         \x20   s.update(q)\n    dict[int64, str] m = {5: \"a\"}\n    s.update(m)",
    ));
}

#[test]
fn operand_element_type_is_checked() {
    assert_code(&prog("    s.update([\"a\"])"), "ZAP4024", "str");
    assert_code(&prog("    print(s.union({\"a\"}))"), "ZAP4024", "str");
    assert_code(
        &prog("    s.symmetric_difference_update([\"a\"])"),
        "ZAP4024",
        "str",
    );
}

#[test]
fn member_argument_type_is_checked() {
    assert_code(
        &prog("    s.remove(\"a\")"),
        "ZAP4024",
        "set[int64] element has type str",
    );
    assert_code(&prog("    s.discard(\"a\")"), "ZAP4024", "str");
    assert_code(&prog("    s.add(\"a\")"), "ZAP4024", "str");
}

#[test]
fn arity_is_checked() {
    assert_code(&prog("    s.remove()"), "ZAP4025", "remove(x)");
    assert_code(&prog("    s.discard(1, 2)"), "ZAP4025", "discard(x)");
    assert_code(&prog("    print(s.pop(1))"), "ZAP4025", "pop()");
    assert_code(&prog("    s.clear(1)"), "ZAP4025", "clear()");
    assert_code(&prog("    print(s.copy(o))"), "ZAP4025", "copy()");
    assert_code(
        &prog("    print(s.issubset())"),
        "ZAP4025",
        "issubset(other)",
    );
    assert_code(
        &prog("    print(s.isdisjoint(o, o))"),
        "ZAP4025",
        "isdisjoint(other)",
    );
    assert_code(
        &prog("    print(s.symmetric_difference(o, o))"),
        "ZAP4025",
        "symmetric_difference(other)",
    );
}

#[test]
fn keywords_are_rejected_positional_only() {
    for call in [
        "s.add(x=1)",
        "s.remove(x=1)",
        "s.discard(elem=1)",
        "s.update(other=o)",
        "print(s.union(other=o))",
        "print(s.issubset(other=o))",
    ] {
        assert_code(&prog(&format!("    {call}")), "ZAP4023", "positional-only");
    }
}

#[test]
fn unknown_method_lists_the_surface() {
    assert_code(
        &prog("    s.frobnicate()"),
        "ZAP4080",
        "symmetric_difference_update",
    );
    assert_code(
        &prog("    s.append(1)"),
        "ZAP4080",
        "set has no method 'append'",
    );
}

#[test]
fn struct_tuple_optional_and_exception_members() {
    assert_ok(
        "@derive(Hash, Eq)\nstruct P:\n    int64 x\n\n\
         def main():\n    set[P] ps = {P(1), P(2)}\n    ps.remove(P(1))\n    ps.discard(P(9))\n\
         \x20   P q = ps.pop()\n    print(q.x)\n    set[(int64, str)] ts = {(1, \"a\")}\n\
         \x20   ts.discard((1, \"a\"))\n    set[Optional[int64]] os = set[Optional[int64]]()\n    os.add(None)\n    os.discard(None)\n\
         \x20   set[ValueError] es = set[ValueError]()\n    ValueError e = ValueError(\"x\")\n\
         \x20   es.add(e)\n    es.remove(e)\n    print(len(ps.union([P(3)])))\n",
    );
}

#[test]
fn float_and_str_and_bool_members() {
    assert_ok(
        "def main():\n    set[float64] f = {1.5}\n    f.remove(1.5)\n    f.discard(2)\n\
         \x20   set[str] t = {\"a\"}\n    str x = t.pop()\n    set[bool] b = {True}\n    bool y = b.pop()\n    print(x, y)\n",
    );
}

#[test]
fn a_user_struct_method_named_like_a_set_method_is_untouched() {
    assert_ok(
        "struct Bag:\n    int64 n\n\n    def union(self, int64 k) -> int64:\n        return self.n + k\n\n\
         def main():\n    print(Bag(1).union(2))\n",
    );
}
