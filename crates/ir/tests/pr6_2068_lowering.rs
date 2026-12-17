//! Lowering for the #2068 PR 6 gaps (host-only: parse + mono + lower, no
//! LLVM). Each program below used to fail in lowering (or was rejected) and
//! now lowers; the IR shape checks pin the mechanism:
//!   * #2493 — a `*spread` into an `Optional` / float / interface element
//!     converts element by element;
//!   * #2490/#2491 — `key=` lambdas / builtins / `str.method` / `None` on
//!     `sorted` / `list.sort` / `min` / `max`;
//!   * #2492 — any iterable for `min`/`max`/`any`/`all`/`enumerate`/`zip`/
//!     `map`/`filter`/`str.join`, standalone `enumerate`/`zip` values,
//!     `filter(None, xs)`;
//!   * #2494 — dict `|` / `|=`;
//!   * #2495 — generic interface conformance and inference;
//!   * #2496 — `dict[Optional[K], V]` displays and bare-key probes, and
//!     `Counter[Optional[K]]` bare-key dunder calls.

use zapc_ir::lower_module;
use zapc_ir_core::{Func, Inst, Module};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors for\n{src}\n{errs:?}");
    module
}

fn main_fn(m: &Module) -> &Func {
    m.funcs.iter().find(|f| f.name == "main").expect("main")
}

fn calls(f: &Func) -> Vec<String> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => Some(func.clone()),
            _ => None,
        })
        .collect()
}

fn count(f: &Func, name: &str) -> usize {
    calls(f).iter().filter(|c| *c == name).count()
}

fn main_of(body: &str) -> String {
    format!("def main():\n{body}\n")
}

// --- #2493 ------------------------------------------------------------------

#[test]
fn spreads_convert_each_element() {
    let m = lower_ok(&main_of(
        "    list[int64] a = [1, 2]\n    set[int64] s = {1}\n    \
         list[Optional[int64]] b = [*a, None]\n    list[float64] f = [*a, 2.5]\n    \
         set[Optional[int64]] o = {*s, None}\n    print(len(b), len(f), len(o))",
    ));
    let f = main_fn(&m);
    // The float list pushes f64 words; the Optional list pushes struct words.
    assert!(count(f, "zap_list_push_f64") >= 2, "{:?}", calls(f));
    assert!(count(f, "zap_set_add_fn") >= 2, "{:?}", calls(f));
}

#[test]
fn comprehension_remedy_lowers() {
    lower_ok(&main_of(
        "    list[int64] a = [1]\n    list[Optional[int64]] b = [x for x in a]\n    \
         set[Optional[int64]] c = {x for x in a}\n    list[float64] d = [x for x in a]\n    \
         print(len(b), len(c), len(d))",
    ));
}

// --- #2490 / #2491 ----------------------------------------------------------

#[test]
fn every_key_form_lowers() {
    for (decl, key) in [
        ("list[int64] xs = [3, 1]", "lambda v: -v"),
        ("list[int64] xs = [3, -1]", "abs"),
        ("list[int64] xs = [3, 1]", "str"),
        ("list[str] xs = [\"bb\", \"a\"]", "len"),
        ("list[str] xs = [\"B\", \"a\"]", "str.lower"),
        ("list[str] xs = [\"2\", \"10\"]", "int"),
        ("list[char] xs = [char(98), char(97)]", "ord"),
        ("list[int64] xs = [3, 1]", "lambda v: (v % 2, -v)"),
    ] {
        lower_ok(&main_of(&format!(
            "    {decl}\n    xs.sort(key={key})\n    xs.sort(key={key}, reverse=True)\n    \
             print(sorted(xs, key={key}), min(xs, key={key}), max(xs, key={key}))"
        )));
    }
}

#[test]
fn key_none_and_set_dict_sources() {
    lower_ok(&main_of(
        "    list[int64] l = [3, 1]\n    l.sort(key=None)\n    \
         dict[str, int64] d = {\"bb\": 1, \"a\": 2}\n    set[int64] s = {3, 1}\n    \
         print(sorted(l, key=None), sorted(d, key=len), min(s, key=lambda v: -v), \
         max(d, key=len), min(l, key=None))",
    ));
}

#[test]
fn a_lambda_key_captures_a_local() {
    lower_ok(&main_of(
        "    int64 pivot = 2\n    list[int64] l = [3, 1, 2]\n    \
         print(sorted(l, key=lambda v: abs(v - pivot)))",
    ));
}

// --- #2492 ------------------------------------------------------------------

#[test]
fn issue_2492_repro_lowers() {
    let m = lower_ok(&main_of(
        "    set[int64] s = {3, 1, 2}\n    set[str] t = {\"a\", \"b\"}\n    \
         print(min(s), max(range(5)))\n    print(any(s), all(s))\n    \
         print(list(enumerate(s)), list(zip(s, s)))\n    \
         print(list(map(str, s)), list(filter(None, s)))\n    print(\",\".join(t))",
    ));
    assert!(count(main_fn(&m), "zap_str_join") == 1);
}

#[test]
fn every_builtin_over_every_iterable_kind() {
    for it in ["l", "s", "d", "(4, 7, 2)", "range(5)", "tuple[int64](l)"] {
        lower_ok(&main_of(&format!(
            "    list[int64] l = [3, 1]\n    set[int64] s = {{3, 1}}\n    \
             dict[int64, str] d = {{1: \"a\"}}\n    \
             print(min({it}), max({it}), any({it}), all({it}))\n    \
             print(list(enumerate({it})), list(enumerate({it}, 5)), list(zip({it}, l)))\n    \
             print(list(map(str, {it})), list(filter(None, {it})), \
             list(map(lambda v: v + 1, {it})), list(filter(lambda v: v > 1, {it})))\n    \
             for i, x in enumerate({it}):\n        print(i, x)\n    \
             for a, b in zip({it}, s):\n        print(a, b)"
        )));
    }
}

#[test]
fn str_iterables() {
    lower_ok(&main_of(
        "    print(\",\".join(\"abc\"), min(\"zy\"), list(enumerate(\"ab\")), \
         list(zip(\"ab\", \"cd\")), any(\"\"), list(map(ord, \"ab\")))",
    ));
}

#[test]
fn map_with_several_iterables() {
    lower_ok(&main_of(
        "    list[int64] l = [3, 1]\n    set[int64] s = {4, 5}\n    \
         print(list(map(lambda a, b: a * b, l, s)), list(map(lambda a, b, c: a + b + c, l, l, range(9))))",
    ));
}

#[test]
fn standalone_zip_and_enumerate_values() {
    let m = lower_ok(&main_of(
        "    list[int64] l = [3, 1]\n    list[(int64, int64)] e = list(enumerate(l))\n    \
         list[(int64, str, bool)] z = list(zip(l, [\"a\"], [True, False]))\n    \
         print(e[0], z[0], len(zip(l, l)))",
    ));
    assert!(count(main_fn(&m), "zap_list_len") >= 3);
}

// --- #2494 ------------------------------------------------------------------

#[test]
fn dict_merge_operators_lower() {
    let m = lower_ok(&main_of(
        "    dict[str, int64] a = {\"a\": 1}\n    dict[str, int64] b = {\"a\": 9}\n    \
         print(a | {\"b\": 2}, a | b)\n    a |= {\"c\": 3}\n    a |= [(\"d\", 4)]\n    \
         a |= ((\"e\", 5),)\n    print(a)",
    ));
    let f = main_fn(&m);
    assert_eq!(count(f, "zap_dict_copy"), 2, "{:?}", calls(f));
}

#[test]
fn dict_merge_on_struct_keys_and_values() {
    lower_ok(
        "struct P:\n    int64 x\n\n\
         def main():\n    dict[(int64, str), P] a = {(1, \"a\"): P(1)}\n    \
         dict[(int64, str), P] b = a | {(2, \"b\"): P(2)}\n    b |= a\n    print(len(b))\n",
    );
}

// --- #2495 ------------------------------------------------------------------

#[test]
fn issue_2495_repro_lowers() {
    lower_ok(
        "interface Source[E]:\n    def get(self) -> E\n\n\
         interface Bag[E]: Source[E]\n    def size(self) -> int64\n\n\
         interface Sink[E]:\n    def put(self, E v) -> int64\n\n\
         struct Box[T]:\n    T item\n\n    def get(self) -> T:\n        return self.item\n\n\
         struct IB:\n    int64 v\n\n    def get(self) -> int64:\n        return self.v\n\n    \
         def size(self) -> int64:\n        return 1\n\n\
         struct IntSink:\n    def put(self, int64 v) -> int64:\n        return v\n\n\
         def feed[E](Sink[E] s, E v) -> int64:\n    return s.put(v)\n\n\
         def main():\n    Source[str] a = Box[str](\"x\")\n    Bag[int64] b = IB(4)\n    \
         Sink[int64] s = IntSink()\n    print(feed(s, 9), a.get(), b.get(), b.size())\n",
    );
}

// --- #2496 ------------------------------------------------------------------

#[test]
fn issue_2496_repro_lowers() {
    lower_ok(&main_of(
        "    dict[Optional[int64], int64] a = {None: 1, 2: 3}\n    \
         dict[Optional[int64], int64] d = {}\n    d[None] = 1\n    d[2] = 3\n    \
         print(2 in d, d[2], d.get(2), d.get(9, 0), None in d, 5 not in d, a)\n    del d[2]\n    \
         dict[Optional[str], int64] e = {\"k\": 1, None: 2}\n    print(e[\"k\"], \"k\" in e)",
    ));
}

#[test]
fn counter_with_optional_keys_takes_bare_keys() {
    lower_ok(
        "import collections\n\ndef main():\n    \
         collections.Counter[Optional[int64]] c = collections.Counter[Optional[int64]]()\n    \
         c[2] += 1\n    print(c[2], 2 in c, c[3])\n",
    );
}

#[test]
fn extend_reads_the_source_kind_and_converts() {
    let m = lower_ok(&main_of(
        "    list[int64] a = [1, 2]\n    list[float64] f = [0.5]\n    f.extend(a)\n    \
         f.extend({3})\n    f.extend(range(2))\n    a.extend(a)\n    \
         list[Optional[int64]] o = [None]\n    o.extend(a)\n    print(f, a, o)",
    ));
    let f = main_fn(&m);
    // The int64 source is read as i64 (never `get_f64` on an int list), and
    // `a.extend(a)` snapshots `a` first.
    assert!(count(f, "zap_list_copy") >= 1, "{:?}", calls(f));
    assert!(count(f, "zap_list_get_i64") >= 3, "{:?}", calls(f));
}

#[test]
fn optional_none_probe_keys_lower() {
    lower_ok(&main_of(
        "    dict[Optional[int64], int64] d = {None: 1}\n    \
         print(d.get(None), d.get(None, 5), None in d, d[None])",
    ));
}

#[test]
fn dict_merge_display_operands_take_the_other_side_types() {
    lower_ok(&main_of(
        "    dict[str, float64] a = {\"a\": 1.5}\n    print(a | {}, {} | a, a | {\"b\": 2.5})\n    \
         a |= {}\n    a |= {\"c\": 0.5}\n    print(a)",
    ));
}
