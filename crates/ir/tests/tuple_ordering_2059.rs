//! Tuple ordering + remaining-operation lowering (#2059, #1870).
//!
//! #2172 implemented tuple membership / truthiness / `len` / iteration / `sum`.
//! This follow-up covers the operations that still panicked AST→ZIR lowering (a
//! tuple's struct id has no `ctx.names` entry, so the generic struct-dunder /
//! struct-name paths indexed out of bounds):
//!
//!   * ordering (`<` `<=` `>` `>=`) — IMPLEMENTED lexicographically (#1870), and
//!   * method calls (`t.count(..)` / `t.index(..)` / `t.__len__()`), calling a
//!     tuple (`t()`), item assignment (`t[i] = v`), and `with t:` — each now a
//!     CLEAN lowering error (never a panic).
//!
//! These are host-only lowering checks (no LLVM): they lower a program to ZIR
//! and assert the tuple paths lower to the intended shape or reject cleanly.
//! End-to-end runtime *values* for ordering are covered by the
//! CPython-differential fixture `tests/diff/tuple_order.zap`.

use zapc_ir::{lower_module, CmpPred, Inst, Module};
use zapc_syntax::parser::parse_str;

/// Parse + lower `src`, asserting no lex/parse/lower errors, returning the ZIR.
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

/// Parse + lower `src`, asserting it produces a clean lowering error whose
/// message contains `needle` (never a panic).
fn lower_err(src: &str, needle: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_m, errs) = lower_module(&ast);
    assert!(
        errs.iter().any(|e| e.message.contains(needle)),
        "expected a clean error containing {needle:?}, got {errs:?}"
    );
}

fn has_inst(m: &Module, pred: impl Fn(&Inst) -> bool) -> bool {
    m.funcs
        .iter()
        .flat_map(|f| f.blocks.iter())
        .flat_map(|b| b.insts.iter())
        .any(pred)
}

// --- ordering: the #1870 repro and every operator ---------------------------

#[test]
fn two_tuple_ordering_lowers_the_1870_repro() {
    // The exact #1870 repro: `(1, 2) < (1, 3)`. It must lower (not panic) by
    // reading each field with `FieldGet` and comparing per element — no
    // `ctx.names[sid]` lookup (which panics on a tuple sid), no runtime call.
    let m = lower_ok("def main():\n    print((1, 2) < (1, 3))\n");
    assert!(
        has_inst(&m, |i| matches!(i, Inst::FieldGet { .. })),
        "tuple ordering must read fields via FieldGet"
    );
    assert!(
        has_inst(&m, |i| matches!(
            i,
            Inst::ICmp {
                pred: CmpPred::Lt,
                ..
            }
        )),
        "the `<` result must be an integer comparison of the 3-way sign"
    );
}

#[test]
fn all_four_ordering_operators_lower() {
    for op in ["<", "<=", ">", ">="] {
        lower_ok(&format!(
            "def main():\n    auto t = (1, 2)\n    print(t {op} t)\n"
        ));
    }
}

#[test]
fn ordering_variants_lower() {
    // 1-, 2- and 3+-element tuples, equal prefixes, nested tuples, str elements
    // and mixed element types — every shape #1870 lists.
    lower_ok("def main():\n    print((1,) < (2,))\n");
    lower_ok("def main():\n    print((1, 2, 3) <= (1, 2, 4))\n");
    lower_ok("def main():\n    print((1, 2) > (1, 2))\n"); // equal prefix, equal
    lower_ok("def main():\n    print((\"a\", \"b\") < (\"a\", \"c\"))\n");
    lower_ok("def main():\n    print((1, \"a\") < (2, \"b\"))\n"); // mixed elements
    lower_ok("def main():\n    print(((1, 2), (3, 4)) < ((1, 2), (3, 5)))\n"); // nested
}

#[test]
fn ordering_through_a_tuple_typed_parameter_lowers() {
    // The #1870 parameter form: `def lt((int64, int64) a, (int64, int64) b)`.
    lower_ok(
        "def lt((int64, int64) a, (int64, int64) b) -> bool:\n\
        \x20   return a < b\n\
        def main():\n\
        \x20   print(lt((1, 2), (1, 3)))\n",
    );
}

#[test]
fn ordering_a_tuple_variable_and_a_program_with_other_structs_lower() {
    // A local tuple variable, and a program that also declares a user struct
    // (so tuple ids are offset past the declared structs) — #1870 notes only the
    // numbers in the panic message changed, i.e. the OOB index tracked the sid.
    lower_ok(
        "struct P:\n    int64 x\n\n\
        def main():\n\
        \x20   auto p = P(x=1)\n\
        \x20   auto a = (1, 2)\n\
        \x20   auto b = (1, 3)\n\
        \x20   print(a < b)\n\
        \x20   print(p.x)\n",
    );
}

// --- remaining operations: clean rejections, never a panic ------------------

#[test]
fn tuple_method_call_is_a_clean_error() {
    // `.count` / `.index` / `.__len__` (and any other method) on a fixed tuple
    // are rejected cleanly by the lowering safety net (sema reports a located
    // ZAP4065 first in the real pipeline). Never the `ctx.names[sid]` panic.
    lower_err(
        "def main():\n    auto t = (1, 2)\n    print(t.count(1))\n",
        "tuple",
    );
    lower_err(
        "def main():\n    auto t = (1, 2)\n    print(t.index(2))\n",
        "tuple",
    );
    lower_err(
        "def main():\n    auto t = (1, 2)\n    print(t.__len__())\n",
        "tuple",
    );
}

#[test]
fn calling_a_tuple_is_a_clean_error() {
    // `t()` — a tuple is not callable (CPython raises `TypeError`).
    lower_err("def main():\n    auto t = (1, 2)\n    t()\n", "tuple");
}

#[test]
fn tuple_item_assignment_is_a_clean_error() {
    // `t[0] = 3` — a tuple is immutable (CPython raises `TypeError`).
    lower_err("def main():\n    auto t = (1, 2)\n    t[0] = 3\n", "tuple");
}

#[test]
fn with_a_tuple_manager_is_a_clean_error() {
    // `with t:` — a tuple is not a context manager (CPython raises `TypeError`).
    lower_err(
        "def main():\n    auto t = (1, 2)\n    with t:\n        print(1)\n",
        "context-manager",
    );
}

#[test]
fn ordering_a_scalar_against_a_tuple_is_a_clean_error() {
    // Ordering a tuple on the RIGHT against a non-tuple left (`5 < t`) must be a
    // clean error, never a panic (it hit the reflected-dunder `ctx.names[sid]`
    // lookup before the hardening) and never a silent scalar/pointer compare.
    // CPython raises `TypeError` for `5 < (1, 2)`.
    lower_err(
        "def main():\n    auto t = (1, 2)\n    print(5 < t)\n",
        "tuple",
    );
    lower_err(
        "def main():\n    auto t = (1, 2)\n    print(5 >= t)\n",
        "tuple",
    );
    // The mirror form `t < 5` is rejected inside `tuple_order_cmp`.
    lower_err(
        "def main():\n    auto t = (1, 2)\n    print(t < 5)\n",
        "tuple",
    );
}

#[test]
fn equality_of_a_scalar_and_a_tuple_lowers_to_cross_type_inequality() {
    // Unlike ordering, `==` / `!=` between a tuple and a non-tuple is NOT an
    // error: they are simply unequal (CPython `5 == (1, 2)` is `False`). The
    // cross-type equality path (#2179) lowers it cleanly — must not panic and
    // must not be rerouted to the tuple error by the ordering guard.
    lower_ok("def main():\n    auto t = (1, 2)\n    print(5 == t)\n");
    lower_ok("def main():\n    auto t = (1, 2)\n    print(5 != t)\n");
}

// --- the implemented operations still lower (regression guard for #2172) ----

#[test]
fn equality_and_the_2172_operations_still_lower() {
    // `==` / `!=`, membership, truthiness, `len`, `sum` must keep lowering — the
    // ordering interception must not disturb the equality interception beside it.
    lower_ok("def main():\n    print((1, 2) == (1, 2))\n");
    lower_ok("def main():\n    print((1, 2) != (1, 3))\n");
    lower_ok("def main():\n    auto t = (1, 2, 3)\n    print(str(2 in t))\n");
    lower_ok("def main():\n    print(\"T\" if (1, 2) else \"F\")\n");
    lower_ok("def main():\n    print(len((1, 2, 3)))\n");
    lower_ok("def main():\n    print(sum((1, 2, 3)))\n");
}
