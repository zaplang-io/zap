//! Lowering's side of the capability table's CAP-4 rows (#2644, Discussion
//! #2637, epic #2645): iteration and collection element support.
//!
//! Lowering repeats sema's lookup on its concrete ZIR type, then emits the
//! strategy the cell names. Both iteration dispatchers — the statement `for`
//! (`lower_for`) and the comprehension / builtin one (`iterate_value`) — read
//! the same row, so these host-side checks (no LLVM, no sema) pin, for every
//! `Lower` cell, the runtime entry points each dispatcher emits, and that a
//! `Reject` cell is a located error naming the source type (never a panic,
//! #2664). `elem_kind` reads the element row: its rejections are pinned here
//! too. The front-end cells are pinned by `crates/sema/tests/cap_table_2644.rs`;
//! byte-identical `zap ir` for the corpus was checked when the rows landed.

use zapc_ir::{lower_module, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

fn parse(src: &str) -> zapc_syntax::ast::Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}\n{src}");
    ast
}

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (module, errs) = lower_module(&parse(src));
    assert!(errs.is_empty(), "lower errors: {errs:?}\n{src}");
    module
}

#[track_caller]
fn lower_err(src: &str) -> zapc_ir::LowerError {
    let (_, errs) = zapc_ir::without_backstop_assertions(|| lower_module(&parse(src)));
    assert!(!errs.is_empty(), "expected a lowering error\n{src}");
    errs.into_iter().next().unwrap()
}

#[track_caller]
fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no function `{name}` in the module"))
}

/// Every call in `f`, by callee name.
fn callees(f: &Func) -> Vec<String> {
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                Inst::Call { func, .. } | Inst::Invoke { func, .. } => out.push(func.clone()),
                _ => {}
            }
        }
    }
    out
}

#[track_caller]
fn calls_all(m: &Module, f: &str, want: &[&str]) {
    let got = callees(func(m, f));
    for w in want {
        assert!(
            got.iter().any(|g| g == w || g.starts_with(w)),
            "`{f}` should call `{w}`; it calls {got:?}"
        );
    }
}

/// A program whose `main` declares `decl` and whose two functions iterate
/// `it` — `stmt` with a statement `for`, `comp` with a list comprehension —
/// so both dispatchers are pinned on the same iterable.
fn both(prelude: &str, decl: &str, it: &str) -> String {
    format!(
        "{prelude}def stmt():\n    {decl}\n    for x in {it}:\n        print(x)\n\n\
         def comp():\n    {decl}\n    print([x for x in {it}])\n\n\
         def main():\n    stmt()\n    comp()\n"
    )
}

#[track_caller]
fn both_call(prelude: &str, decl: &str, it: &str, want: &[&str]) {
    let m = lower_ok(&both(prelude, decl, it));
    calls_all(&m, "stmt", want);
    calls_all(&m, "comp", want);
}

// --- every Lower cell, on both dispatchers ---------------------------------

#[test]
fn a_list_and_a_variadic_tuple_walk_by_index() {
    both_call(
        "",
        "list[int64] a = [1, 2]",
        "a",
        &["zap_list_len", "zap_list_get_"],
    );
    both_call(
        "",
        "tuple[int64, ...] a = (1, 2)",
        "a",
        &["zap_list_len", "zap_list_get_"],
    );
}

#[test]
fn set_deque_and_oset_walk_a_snapshot() {
    both_call("", "set[int64] a = {1}", "a", &["zap_set_items"]);
    both_call(
        "",
        "deque[int64] a = deque[int64]()",
        "a",
        &["zap_deque_items"],
    );
    both_call(
        "",
        "oset[int64] a = oset[int64]()",
        "a",
        &["zap_oset_items"],
    );
}

#[test]
fn a_dict_walks_its_keys() {
    both_call(
        "",
        "dict[str, int64] a = {\"k\": 1}",
        "a",
        &["zap_dict_keys_"],
    );
}

#[test]
fn a_range_value_walks_by_index() {
    both_call(
        "",
        "auto a = range(3)",
        "a",
        &["zap_range_len", "zap_range_get"],
    );
}

#[test]
fn a_homogeneous_tuple_is_materialized_into_a_list() {
    both_call(
        "",
        "auto a = (1, 2, 3)",
        "a",
        &["zap_list_new", "zap_list_push_"],
    );
}

#[test]
fn str_bytes_bytearray_and_heap_iterate() {
    for (decl, it) in [
        ("str a = \"héllo\"", "a"),
        ("bytes a = b\"ab\"", "a"),
        ("bytearray a = bytearray(b\"ab\")", "a"),
        ("heap[int64] a = heap[int64]()", "a"),
    ] {
        lower_ok(&both("", decl, it));
    }
}

const PROTO: &str = "\
struct Count:
    int64 i
    def __next__(self) -> (int64, bool):
        if self.i >= 3:
            return (0, False)
        self.i += 1
        return (self.i, True)

struct Bag:
    list[str] items
    def __iter__(self) -> BagIter:
        return BagIter(items=self.items, i=0)

struct BagIter:
    list[str] items
    int64 i
    def __next__(self) -> str:
        if self.i >= len(self.items):
            raise StopIteration()
        self.i += 1
        return self.items[self.i - 1]

def gen():
    yield 1
    yield 2

";

#[test]
fn the_iteration_protocol_calls_iter_and_next() {
    both_call(PROTO, "Count c = Count(i=0)", "c", &["Count____next__"]);
    both_call(
        PROTO,
        "Bag b = Bag(items=[\"a\"])",
        "b",
        &["Bag____iter__", "BagIter____next__"],
    );
}

#[test]
fn a_generator_and_a_generator_expression_iterate() {
    lower_ok(&both(PROTO, "int64 n = 0", "gen()"));
    lower_ok(&both(PROTO, "int64 n = 0", "(y * 2 for y in gen())"));
}

#[test]
fn every_builtin_consumer_iterates_a_set() {
    let src = "def main():\n    set[int64] a = {1, 2}\n    print(sum(a))\n    \
               print(sorted(a))\n    print(list(a))\n    print(min(a), max(a))\n";
    let m = lower_ok(src);
    calls_all(&m, "main", &["zap_set_items"]);
}

// --- Reject cells: located, named, never a panic ---------------------------

#[track_caller]
fn assert_rejected(prelude: &str, decl: &str, it: &str, needles: &[&str]) {
    for body in [
        format!("for x in {it}:\n        print(1)"),
        format!("print([x for x in {it}])"),
    ] {
        let src = format!("{prelude}def main():\n    {decl}\n    {body}\n");
        let e = lower_err(&src);
        for n in needles {
            assert!(e.message.contains(n), "`{n}` not in: {}\n{src}", e.message);
        }
        assert!(e.span.is_some(), "unlocated: {}\n{src}", e.message);
        assert!(!e.message.contains('$'), "mangled name: {}", e.message);
    }
}

#[test]
fn an_optional_iterable_is_a_located_rejection() {
    assert_rejected(
        "",
        "Optional[list[int64]] a = [1]",
        "a",
        &["is not iterable", "unwrap it first"],
    );
}

#[test]
fn a_struct_without_the_protocol_is_a_located_rejection() {
    assert_rejected(
        "struct P:\n    int64 x\n\n",
        "P p = P(x=1)",
        "p",
        &["type 'P' is not iterable", "'__iter__'"],
    );
}

#[test]
fn an_exception_is_a_located_rejection_not_a_panic() {
    // #2664: `setup_iter` indexed past the struct names and panicked.
    let src = "def main():\n    try:\n        raise ValueError(\"x\")\n    \
               except ValueError as e:\n        for c in e:\n            print(c)\n";
    let e = lower_err(src);
    assert!(
        e.message.contains("'ValueError' is not iterable") && e.message.contains("not a container"),
        "{}",
        e.message
    );
    assert!(e.span.is_some());
    let src = "def main():\n    try:\n        raise ValueError(\"x\")\n    \
               except ValueError as e:\n        print([c for c in e])\n";
    assert!(lower_err(src).message.contains("is not iterable"));
}

#[test]
fn a_view_iterates_in_place() {
    // A located rejection until #2676 (cap_table_views_2668 covers it).
    let src = "def main():\n    str s = \"hello\"\n    auto v = s.view(1, 3)\n    \
               for c in v:\n        print(c)\n";
    let (_, errs) = lower_module(&parse(src));
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn a_scalar_and_a_channel_are_located_rejections() {
    assert_rejected("", "int64 n = 3", "n", &["'int64' is not iterable"]);
    assert_rejected(
        "",
        "auto ch = channel[int64](2)",
        "ch",
        &["is not iterable"],
    );
}

#[test]
fn an_array_reports_the_undecided_cell() {
    // #2627: the probes stay allowlisted with this message.
    assert_rejected(
        "",
        "auto a = array[f64]([1.0, 2.0])",
        "a",
        &["iterating an array is not supported yet (undecided, #2627)"],
    );
}

// --- the element row in elem_kind ------------------------------------------

#[track_caller]
fn elem_rejected(decl: &str, needle: &str) {
    let src = format!("def main():\n    {decl}\n    print(len(xs))\n");
    let e = lower_err(&src);
    assert!(
        e.message.contains(needle),
        "`{needle}` not in: {}",
        e.message
    );
}

#[test]
fn elem_kind_reads_the_element_row() {
    elem_rejected(
        "list[uint8] xs = []",
        "uint8 is not supported as a collection element yet",
    );
    elem_rejected(
        "list[uint64] xs = []",
        "uint64 is not supported as a collection element yet",
    );
    elem_rejected(
        "list[float32] xs = []",
        "'f32'/'float32' is not supported as a collection element yet",
    );
    elem_rejected(
        "list[bigint] xs = []",
        "bigint is not supported as a collection element",
    );
    elem_rejected(
        "set[complex] xs = set[complex]()",
        "bigint is not supported as a collection element",
    );
    elem_rejected(
        "list[cptr[cvoid]] xs = []",
        "a raw C pointer (cptr) cannot be stored in a Zap collection",
    );
}

#[test]
fn elem_kind_admits_every_supported_element() {
    for decl in [
        "list[int64] xs = []",
        "list[bool] xs = []",
        "list[char] xs = []",
        "list[float64] xs = []",
        "list[str] xs = []",
        "list[bytes] xs = []",
        "list[bytearray] xs = []",
        "list[list[int64]] xs = []",
        "list[tuple[int64, ...]] xs = []",
        "list[complex] xs = []",
        "list[None] xs = [None]",
        "dict[str, complex] xs = {}",
        "set[float64] xs = set[float64]()",
        "list[(uint8, int64)] xs = []",
    ] {
        lower_ok(&format!("def main():\n    {decl}\n    print(len(xs))\n"));
    }
}

#[test]
fn sum_reads_the_iteration_row() {
    // #2674: `sum` had its own dispatch and failed on `next_form` with a
    // mangled name, unlocated.
    for (prelude, decl) in [
        ("struct P:\n    int64 x\n\n", "P a = P(x=1)"),
        ("", "Optional[list[int64]] a = [1]"),
        ("", "auto a = channel[int64](1)"),
    ] {
        let src = format!("{prelude}def main():\n    {decl}\n    print(sum(a))\n");
        let e = lower_err(&src);
        assert!(
            e.message.contains("is not iterable"),
            "{}\n{src}",
            e.message
        );
        assert!(e.span.is_some(), "unlocated: {}", e.message);
        assert!(!e.message.contains('$'), "mangled: {}", e.message);
    }
    // Every iterable shape still sums.
    for decl in [
        "list[int64] a = [1, 2]",
        "set[int64] a = {1, 2}",
        "auto a = (1, 2)",
        "bytes a = b\"ab\"",
        "dict[int64, str] a = {1: \"a\"}",
    ] {
        lower_ok(&format!("def main():\n    {decl}\n    print(sum(a))\n"));
    }
}
