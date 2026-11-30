//! Tuple builtin-protocol lowering (#2172): membership (`in`), truthiness,
//! `len`, and iteration over a fixed tuple `(a, b, c)`.
//!
//! Before the fix, four tuple operations that sema accepted panicked AST→ZIR
//! lowering (a tuple's struct id has no `ctx.names` entry, so the generic
//! struct-dunder paths indexed out of bounds), and iteration was rejected
//! outright. These are host-only lowering checks (no LLVM): they lower a
//! program to ZIR and assert the tuple paths lower cleanly and to the intended
//! shape. End-to-end runtime *values* are covered by the CPython-differential
//! fixtures `tests/diff/tuple_{in,truthiness,len,iter}.zap`.

use zapc_ir::{lower_module, Inst, Module};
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

fn called_symbols(m: &Module) -> Vec<String> {
    let mut out = Vec::new();
    for f in &m.funcs {
        for b in &f.blocks {
            for inst in &b.insts {
                match inst {
                    Inst::Call { func, .. } | Inst::Invoke { func, .. } => out.push(func.clone()),
                    _ => {}
                }
            }
        }
    }
    out
}

fn has_inst(m: &Module, pred: impl Fn(&Inst) -> bool) -> bool {
    m.funcs
        .iter()
        .flat_map(|f| f.blocks.iter())
        .flat_map(|b| b.insts.iter())
        .any(pred)
}

// --- membership (`in`) -----------------------------------------------------

#[test]
fn tuple_membership_lowers_to_field_reads_and_or() {
    // `x in (a, b, c)` is the disjunction of per-field equalities: each field is
    // read with `FieldGet` and folded with a boolean `Or`. No `ctx.names` lookup
    // (which would panic on a tuple sid), no runtime membership call.
    let m = lower_ok(
        "def main():\n\
        \x20   auto c = (1, 2, 3)\n\
        \x20   print(str(2 in c))\n",
    );
    assert!(
        has_inst(&m, |i| matches!(i, Inst::FieldGet { .. })),
        "tuple membership must read fields via FieldGet"
    );
    assert!(
        has_inst(&m, |i| matches!(
            i,
            Inst::Bin {
                op: zapc_ir::BinOp::Or,
                ..
            }
        )),
        "tuple membership must OR the per-field equalities"
    );
}

#[test]
fn tuple_membership_variants_lower() {
    // Absent element, `not in`, empty tuple (constant false), single-element,
    // str elements, nested-tuple membership, and a cross-numeric probe.
    lower_ok("def main():\n    print(str(5 in (1, 2, 3)))\n");
    lower_ok("def main():\n    print(str(5 not in (1, 2, 3)))\n");
    lower_ok("def main():\n    print(str(1 in ()))\n");
    lower_ok("def main():\n    print(str(7 in (7,)))\n");
    lower_ok("def main():\n    print(str(\"b\" in (\"a\", \"b\")))\n");
    lower_ok("def main():\n    print(str((3, 4) in ((1, 2), (3, 4))))\n");
    lower_ok("def main():\n    print(str(2.0 in (1, 2, 3)))\n");
}

// --- truthiness ------------------------------------------------------------

#[test]
fn tuple_truthiness_lowers() {
    // Truthiness of a tuple is a compile-time constant (`len > 0`): it must lower
    // (no `__bool__`/`ctx.names` lookup). Non-empty, empty, and mixed-type.
    lower_ok("def main():\n    print(\"T\" if (1, 2, 3) else \"F\")\n");
    lower_ok("def main():\n    print(\"T\" if () else \"F\")\n");
    lower_ok("def main():\n    print(\"T\" if (1, \"a\", 3.0) else \"F\")\n");
    // In `and`/`or` and `not` contexts too.
    lower_ok("def main():\n    auto c = (1, 2)\n    print(str(c and True))\n");
    lower_ok("def main():\n    auto e = ()\n    if not e:\n        print(\"empty\")\n");
}

// --- len -------------------------------------------------------------------

#[test]
fn tuple_len_is_a_static_constant() {
    // `len(tuple)` is the static arity: a constant, with no runtime length call.
    let m = lower_ok("def main():\n    print(len((1, 2, 3)))\n");
    assert!(
        !called_symbols(&m).iter().any(|s| s.contains("_len")),
        "len(tuple) must be a compile-time constant, not a runtime length call"
    );
    // Empty, single, mixed-type, and nested tuples all have a defined length.
    lower_ok("def main():\n    print(len(()))\n");
    lower_ok("def main():\n    print(len((7,)))\n");
    lower_ok("def main():\n    print(len((1, \"a\", 3.0)))\n");
    lower_ok("def main():\n    print(len(((1, 2), (3, 4))))\n");
}

// --- iteration -------------------------------------------------------------

#[test]
fn homogeneous_tuple_iteration_materializes_a_list() {
    // A homogeneous tuple iterates by materializing its fields into a `list[T]`
    // (reads each field, pushes it) and walking that list.
    let m = lower_ok(
        "def main():\n\
        \x20   auto s = 0\n\
        \x20   for x in (1, 2, 3):\n\
        \x20       s = s + x\n\
        \x20   print(s)\n",
    );
    assert!(
        called_symbols(&m).iter().any(|s| s == "zap_list_new"),
        "tuple iteration must materialize a list"
    );
    assert!(
        called_symbols(&m)
            .iter()
            .any(|s| s.starts_with("zap_list_push_")),
        "tuple iteration must push each field into the list"
    );
    assert!(
        has_inst(&m, |i| matches!(i, Inst::FieldGet { .. })),
        "tuple iteration must read each field via FieldGet"
    );
}

#[test]
fn tuple_iteration_variants_lower() {
    // str elements, the empty tuple (zero iterations), a single-element tuple,
    // nested-tuple iteration with unpacking, and `break`/`continue` in the body.
    lower_ok("def main():\n    for w in (\"a\", \"b\"):\n        print(w)\n");
    lower_ok("def main():\n    for x in ():\n        print(x)\n");
    lower_ok("def main():\n    for x in (42,):\n        print(x)\n");
    lower_ok(
        "def main():\n\
        \x20   for a, b in ((1, 2), (3, 4)):\n\
        \x20       print(a + b)\n",
    );
    lower_ok(
        "def main():\n\
        \x20   for x in (1, 2, 3, 4):\n\
        \x20       if x == 2:\n\
        \x20           continue\n\
        \x20       if x == 4:\n\
        \x20           break\n\
        \x20       print(x)\n",
    );
}

#[test]
fn mixed_type_tuple_iteration_is_a_clean_error() {
    // A deliberate decision (#2172): a mixed-type tuple is not iterable — a clean
    // lowering error (sema reports it first in the real pipeline), never a panic.
    lower_err(
        "def main():\n    for x in (1, \"a\"):\n        print(str(x))\n",
        "share one type",
    );
    lower_err(
        "def main():\n    for x in (1, 2.0):\n        print(str(x))\n",
        "share one type",
    );
}

// --- iteration consumers that the shared iterable protocol now admits -------

#[test]
fn tuple_iteration_consumers_lower() {
    // Enabling tuple iteration (#2172) flows through the shared D-0048 protocol,
    // so every consumer that iterates reaches the tuple path: a comprehension,
    // `sum`, `list(...)`, `set(...)`, `sorted(...)`, `iter(...)`, a `*t` splat,
    // and `dict(pairs)`. All must lower cleanly (not panic).
    lower_ok("def main():\n    print(str([x * x for x in (1, 2, 3)]))\n");
    lower_ok("def main():\n    print(sum((1, 2, 3)))\n");
    lower_ok("def main():\n    print(str(list((1, 2, 3))))\n");
    lower_ok("def main():\n    print(str(set((1, 2, 3))))\n");
    lower_ok("def main():\n    print(str(sorted((3, 1, 2))))\n");
    lower_ok("def main():\n    auto it = iter((1, 2, 3))\n    print(next(it))\n");
    lower_ok("def main():\n    print(str([*(1, 2, 3)]))\n");
    lower_ok("def main():\n    print(str(dict(((1, 2), (3, 4)))))\n");
}
