//! Cross-type `==` / `!=` lowering (#2179, epic #2171; spec #1211 scope-point 1).
//!
//! Zap matches CPython: heterogeneous equality is permitted and NEVER raises.
//! Before this fix, lowering rejected any pair whose erased representations did
//! not already share a dedicated arm — a scalar vs a reference produced a late
//! `codegen error: unsupported operation on a reference type`, and a collection
//! vs a non-collection produced "a list/dict/set compares only with ...". Now a
//! provably-unequal pair folds to a constant (`==` -> `false`, `!=` -> `true`)
//! and an `Optional[T]` compares by its payload (or equal to `None` only when it
//! holds `None`).
//!
//! These are host-only lowering checks (no LLVM): they pin that every pair in
//! the issue's int/float/bool/str/bytes/bytearray/list/dict/set/None/Optional
//! matrix *lowers* (no reject) for both `==` and `!=`. The exact runtime *values*
//! (`1 == 1.0` is `True`, `7 == "ab"` is `False`, `Optional[int] None == None`
//! is `True`, …) are pinned against CPython by the `cross_type_eq` differential
//! fixture (`tests/diff/cross_type_eq.zap`), which executes on CI.

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

/// Parse + lower `src`, asserting no lex/parse/lower errors.
#[track_caller]
fn lower_ok(src: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
}

/// Lower a `main` whose body is `body` (each line already indented).
#[track_caller]
fn lower_main(body: &str) {
    lower_ok(&format!("def main():\n{body}"));
}

// ----- numeric cross-type pairs lower (compared by value) -----

#[test]
fn numeric_int_float_bool_pairs_lower() {
    for expr in [
        "1 == 1.0",
        "1 != 1.0",
        "1 == True",
        "True == 1",
        "True != 1",
        "2 == 2.0",
        "1 == 2.0",
        "0 == False",
        "1.5 == 1",
    ] {
        lower_main(&format!("    print({expr})\n"));
    }
}

// ----- scalar vs reference: the former "unsupported operation on a reference
// type" reject is gone; it folds to a constant -----

#[test]
fn int_vs_str_lowers_both_directions_both_ops() {
    lower_main(
        "    int64 a = 7\n    str b = \"ab\"\n\
         \x20   print(a == b)\n    print(a != b)\n\
         \x20   print(b == a)\n    print(b != a)\n",
    );
}

#[test]
fn float_and_bool_vs_str_lower() {
    lower_main(
        "    f64 f = 1.0\n    bool t = True\n    str s = \"x\"\n\
         \x20   print(f == s)\n    print(t == s)\n    print(s != f)\n",
    );
}

#[test]
fn int_vs_bytes_and_list_lower() {
    lower_main(
        "    int64 a = 7\n    bytes b = b\"ab\"\n    list[int64] xs = [1]\n\
         \x20   print(a == b)\n    print(a == xs)\n    print(xs == a)\n\
         \x20   print(a != b)\n    print(xs != a)\n",
    );
}

// ----- reference vs a *different* reference kind folds to a constant -----

#[test]
fn str_vs_bytes_and_list_lower() {
    lower_main(
        "    str s = \"a\"\n    bytes b = b\"a\"\n    list[int64] xs = [1]\n\
         \x20   print(s == b)\n    print(s != b)\n    print(s == xs)\n\
         \x20   print(b == xs)\n",
    );
}

#[test]
fn collection_vs_scalar_or_other_collection_lower() {
    lower_main(
        "    list[int64] xs = [1]\n    dict[str, int64] d = {}\n    set[int64] st = {1}\n\
         \x20   print(xs == 1)\n    print(d == 1)\n    print(st == \"x\")\n\
         \x20   print(xs == d)\n    print(d == st)\n    print(xs != d)\n",
    );
}

// ----- same-kind pairs keep their structural / by-value equality -----

#[test]
fn same_kind_pairs_still_structural() {
    lower_main(
        "    print(\"ab\" == \"ab\")\n    print(b\"ab\" == b\"ac\")\n\
         \x20   print([1] == [1])\n    print([1, 2] != [1, 2])\n\
         \x20   print({\"x\": 1} == {\"x\": 1})\n    print({1} == {1})\n",
    );
}

#[test]
fn bytes_vs_bytearray_share_a_kind_and_lower() {
    // `bytes` and `bytearray` compare by content with each other (CPython
    // `b"a" == bytearray(b"a")` is True), so they share one equality kind and
    // fall through to the existing content-compare arm rather than folding.
    lower_main(
        "    bytes a = b\"a\"\n    bytearray b = bytearray(b\"a\")\n\
         \x20   print(a == b)\n    print(a != b)\n    print(b == a)\n",
    );
}

// ----- None on a nullable operand is total -----

#[test]
fn none_literal_on_nullable_operand_lowers() {
    // `== None` against a nullable operand (str/list/Optional) reflects
    // emptiness; `None == None` folds to True. A statically never-None operand
    // (`int64 == None`) is the separate, deliberate ZAP4074 sema error
    // (#374/B3), not a lowering concern, so it is not exercised here.
    lower_main(
        "    str s = \"x\"\n    list[int64] xs = [1]\n\
         \x20   print(s == None)\n    print(None == s)\n\
         \x20   print(xs == None)\n    print(None == None)\n    print(s != None)\n\
         \x20   print(None != s)\n",
    );
}

// ----- Optional[T]: by payload, or equal to None only when it holds None -----

#[test]
fn optional_vs_payload_both_directions_lower() {
    lower_main(
        "    Optional[int64] a = 5\n    int64 b = 5\n\
         \x20   print(a == b)\n    print(b == a)\n    print(a != b)\n\
         \x20   print(a == 5)\n    print(a == 6)\n",
    );
}

#[test]
fn optional_holding_none_vs_payload_lowers() {
    lower_main(
        "    Optional[int64] a = None\n    int64 b = 5\n\
         \x20   print(a == b)\n    print(b == a)\n    print(a == None)\n\
         \x20   print(a != None)\n",
    );
}

#[test]
fn optional_vs_differently_typed_value_lowers() {
    // int-or-None vs str, and str-or-None vs int: never equal, both directions.
    lower_main(
        "    Optional[int64] a = 5\n    str s = \"x\"\n    Optional[str] q = \"x\"\n\
         \x20   print(a == s)\n    print(s == a)\n    print(q == 5)\n\
         \x20   print(a != s)\n",
    );
}

#[test]
fn two_differently_typed_optionals_lower() {
    // Equal only when both are None; otherwise constant. All payload states.
    lower_main(
        "    Optional[int64] si = 5\n    Optional[int64] ni = None\n\
         \x20   Optional[str] ss = \"x\"\n    Optional[str] ns = None\n\
         \x20   print(si == ss)\n    print(ni == ss)\n    print(si == ns)\n\
         \x20   print(ni == ns)\n    print(ni != ns)\n    print(si != ss)\n",
    );
}

#[test]
fn same_optional_type_still_structural() {
    lower_main(
        "    Optional[int64] a = 5\n    Optional[int64] b = 5\n\
         \x20   Optional[int64] c = None\n\
         \x20   print(a == b)\n    print(a == c)\n    print(c == c)\n    print(a != c)\n",
    );
}

// ----- a borrowed strview/bytesview keeps its own equality arm (#1082) -----

#[test]
fn borrowed_views_keep_their_equality_arm() {
    // A `strview`/`bytesview` is backed by a tuple layout, so it must NOT be
    // classified as a tuple and folded against a `str`/`bytes` operand — it has
    // its own content-compare arm (`view == str`/`bytes`/`view`). Regression for
    // the golden `strview_basic` / `bytesview_basic` fixtures.
    lower_main(
        "    str s = \"hello\"\n    strview v = s.view(0, 5)\n\
         \x20   print(v == \"hello\")\n    print(v != \"world\")\n\
         \x20   bytes b = b\"abc\"\n    bytesview bv = b.view(0, 3)\n\
         \x20   print(bv == b\"abc\")\n    print(bv != b\"xyz\")\n",
    );
}

// ----- a user struct's own `__eq__` / `__req__` still governs (D-0047) -----

#[test]
fn user_struct_eq_dunder_unaffected() {
    // A user struct with `__eq__` compares via the dunder, not a constant fold;
    // the cross-type path defers whenever a dunder could apply.
    lower_ok(
        "struct P:\n\
        \x20   int64 x\n\
        \x20   def __eq__(self, P other) -> bool:\n\
        \x20       return self.x == other.x\n\
        def main():\n\
        \x20   auto a = P(1)\n\
        \x20   auto b = P(1)\n\
        \x20   print(a == b)\n\
        \x20   print(a != b)\n",
    );
}
