//! #2600 / #2601 and the holes found next to them (#2611-#2618, #2635): sema, not
//! lowering, rejects a container element kind lowering cannot build and a bad
//! collection-method argument, each at a location.
//!
//! - #2600: `heap[fn(..)]` / `oset[fn(..)]` passed sema and lowering failed
//!   with an unlocated ZAP6001. A `heap` element must be orderable (#2517), a
//!   function value is not hashable (#2635), and an `oset` has no interface
//!   element (#2613).
//! - #2611: a constructor whose type argument is not a bare name
//!   (`list[list[int64]]()`, `set[(int64, str)]()`, `dict[str, fn(..)]()`)
//!   was typed with an `Unknown` element, which switched off every element
//!   check (the root cause of #2600's constructor form).
//! - #2612 / #2635: a function value is not hashable, bare or inside a tuple
//!   / `Optional` / struct key. `set[fn]` / `dict[fn, V]` used to compile and
//!   hash the closure record as a `str` (a run-time SIGSEGV).
//! - #2601: `dict.get(k, default)` checks the default by the element-store
//!   rule (`elem_store_ok`), as `setdefault` / `pop` do: a callable by
//!   signature, a bare payload into `Optional[V]`, an int into a float.
//! - #2614: a bare `None` default for a non-nullable value is ZAP4101.
//! - #2615: `list.count / index / remove` probe by the element-store rule.
//! - #2616: a lambda's parameter count is checked against its `fn` type.
//! - #2618: `tuple[A, B]` as a constructor type argument is the fixed tuple
//!   `(A, B)`, as in an annotation, not the variadic `tuple[A]`.
//!
//! ADR `decisions/lang/2600-collection-element-kinds.md`. Host-only.

use zapc_sema::check_str;

const PRELUDE: &str = "interface Shape:
    def area(self) -> float64

struct Sq:
    float64 s

    def area(self) -> float64:
        return self.s

struct Hook:
    int64 id
    fn(int64) -> int64 run

value struct VHook:
    int64 id
    fn(int64) -> int64 run

def inc(int64 x) -> int64:
    return x + 1

def fneg(float64 x) -> float64:
    return 0.0 - x

def two(int64 a, int64 b) -> int64:
    return a + b

def name() -> str:
    return \"n\"

";

/// The line `def main():` is on; body line `k` (1-based) is `MAIN_LINE + k`.
const MAIN_LINE: usize = 30;

fn prog(body: &str) -> String {
    format!("{PRELUDE}def main():\n    int64 k = 2\n{body}\n")
}

/// Every sema error as (code, line, col, message), 1-based line:col.
#[track_caller]
fn errors(src: &str) -> Vec<(String, usize, usize, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| {
            let off = e.span.start as usize;
            let before = &src[..off];
            let line = before.matches('\n').count() + 1;
            let col = off - before.rfind('\n').map_or(0, |i| i + 1) + 1;
            (e.code.to_string(), line, col, e.message)
        })
        .collect()
}

#[test]
fn prelude_line_count_is_pinned() {
    let src = prog("    pass");
    let main = src.lines().position(|l| l == "def main():").unwrap() + 1;
    assert_eq!(main, MAIN_LINE, "PRELUDE changed: update MAIN_LINE");
}

#[track_caller]
fn assert_ok(body: &str) {
    let src = prog(body);
    let errs = errors(&src);
    assert!(
        errs.is_empty(),
        "expected no errors for {body:?}, got {errs:?}"
    );
}

/// Exactly the errors `want` = (code, body line, col, message fragment), in
/// order. Body line 1 is the first line of `body` (after `int64 k = 2`).
#[track_caller]
fn assert_errs(body: &str, want: &[(&str, usize, usize, &str)]) {
    let src = prog(body);
    let errs = errors(&src);
    assert_eq!(
        errs.len(),
        want.len(),
        "error count for {body:?}: got {errs:?}"
    );
    for ((code, line, col, msg), (wc, wl, wcol, wm)) in errs.iter().zip(want) {
        assert_eq!(code, wc, "code for {body:?}: {errs:?}");
        assert_eq!(
            (*line, *col),
            (MAIN_LINE + 1 + wl, *wcol),
            "location for {body:?}: {errs:?}"
        );
        assert!(msg.contains(wm), "message {msg:?} lacks {wm:?}");
    }
}

/// One error at the column of the LAST occurrence of `at` on body line
/// `line`; for a matrix where only the anchor varies.
#[track_caller]
fn assert_one_at(body: &str, line: usize, at: &str, code: &str, needle: &str) {
    let text = body.lines().nth(line - 1).expect("body line");
    let col = text
        .rfind(at)
        .unwrap_or_else(|| panic!("{at:?} not in {text:?}"))
        + 1;
    assert_errs(body, &[(code, line, col, needle)]);
}

const HEAP_FN: &str = "heap[fn(int64) -> int64] is not supported: a heap element must be orderable";
const FN_KEY: &str = "fn(int64) -> int64 cannot be a dict key or a set / oset element: a \
                      function value fn(int64) -> int64 is not hashable (it has no identity or \
                      hash yet)";

// --- #2600: the issue's repro, exactly ---------------------------------------

#[test]
fn issue_2600_repro_heap_and_oset_of_fn() {
    let body = "    auto h = heap[fn(int64) -> int64]([])
    h.push(inc)
    oset[fn(int64) -> int64] o = oset[fn(int64) -> int64]()
    o.add(inc)";
    assert_errs(
        body,
        &[
            ("ZAP4024", 1, 14, HEAP_FN),
            // The annotation and the constructor are each a written type.
            ("ZAP4024", 3, 34, FN_KEY),
            ("ZAP4024", 3, 5, FN_KEY),
        ],
    );
}

// --- #2600: heap element kinds ------------------------------------------------

#[test]
fn heap_of_any_callable_is_rejected_at_the_constructor() {
    let cases: &[(&str, &str)] = &[
        ("fn(int64) -> int64", "heap[fn(int64) -> int64]"),
        ("fn()", "heap[fn()]"),
        ("fn() -> str", "heap[fn() -> str]"),
        (
            "fn(int64, int64) -> int64",
            "heap[fn(int64, int64) -> int64]",
        ),
        (
            "Optional[fn(int64) -> int64]",
            "heap[Optional[fn(int64) -> int64]]",
        ),
        (
            "(int64, fn(int64) -> int64)",
            "heap[(int64, fn(int64) -> int64)]",
        ),
        ("list[fn(int64) -> int64]", "heap[list[fn(int64) -> int64]]"),
    ];
    for (elem, shown) in cases {
        for ctor in [
            format!("heap[{elem}]()"),
            format!("heap[{elem}]([])"),
            format!("heap[{elem}](cmp=\"max\")"),
        ] {
            let body = format!("    auto h = {ctor}");
            assert_one_at(
                &body,
                1,
                "heap[",
                "ZAP4024",
                &format!("{shown} is not supported"),
            );
        }
    }
}

#[test]
fn heap_of_fn_annotation_and_heapify_are_rejected() {
    // An annotated local: the annotation and the constructor both report.
    assert_errs(
        "    heap[fn(int64) -> int64] h = heap[fn(int64) -> int64]()",
        &[("ZAP4024", 1, 34, HEAP_FN), ("ZAP4024", 1, 5, HEAP_FN)],
    );
    // heapify from a list of callables.
    assert_errs(
        "    list[fn(int64) -> int64] xs = [inc]\n    auto h = heap[fn(int64) -> int64](xs)",
        &[("ZAP4024", 2, 14, HEAP_FN)],
    );
    // Nested inside another container's annotation.
    assert_errs(
        "    list[heap[fn(int64) -> int64]] hs = []",
        &[("ZAP4024", 1, 5, HEAP_FN)],
    );
    assert_errs(
        "    auto d = dict[str, heap[fn(int64) -> int64]]()",
        &[("ZAP4024", 1, 14, HEAP_FN)],
    );
}

// --- #2600 / #2613: oset element kinds ---------------------------------------

#[test]
fn oset_of_fn_is_rejected_at_every_written_type() {
    assert_errs(
        "    auto o = oset[fn(int64) -> int64]()\n    o.add(inc)",
        &[("ZAP4024", 1, 14, FN_KEY)],
    );
    assert_errs(
        "    auto o = oset[fn(int64) -> int64]([inc])",
        &[("ZAP4024", 1, 14, FN_KEY)],
    );
    assert_errs(
        "    auto o = oset[fn() -> str]()",
        &[(
            "ZAP4024",
            1,
            14,
            "fn() -> str cannot be a dict key or a set / oset element",
        )],
    );
    assert_errs(
        "    list[oset[fn(int64) -> int64]] os = []",
        &[("ZAP4024", 1, 5, FN_KEY)],
    );
    assert_errs(
        "    auto d = dict[str, oset[fn(int64) -> int64]]()",
        &[("ZAP4024", 1, 14, FN_KEY)],
    );
}

#[test]
fn oset_of_fn_rejects_lambda_and_closure_programs_at_the_type() {
    // The element kind is the error; a lambda / capturing closure added to
    // it is not reported again.
    assert_errs(
        "    auto o = oset[fn(int64) -> int64]()\n    o.add(lambda x: x + k)",
        &[("ZAP4024", 1, 14, FN_KEY)],
    );
    assert_errs(
        "    auto f = lambda x: x + k\n    oset[fn(int64) -> int64] o = oset[fn(int64) -> int64]()",
        &[("ZAP4024", 2, 34, FN_KEY), ("ZAP4024", 2, 5, FN_KEY)],
    );
}

#[test]
fn oset_of_interface_is_rejected() {
    let want = "oset[Shape] is not supported: an interface element has no ordered-set key path; use set[Hashable]";
    assert_errs("    auto o = oset[Shape]()", &[("ZAP4024", 1, 14, want)]);
    assert_errs(
        "    oset[Shape] o = oset[Shape]()",
        &[("ZAP4024", 1, 21, want), ("ZAP4024", 1, 5, want)],
    );
}

// --- #2635: a function value is not a key or set element ---------------------

#[test]
fn fn_as_a_bare_key_or_set_element_is_unhashable() {
    // The constructor, the annotation (and its constructor), a display.
    assert_errs(
        "    auto s = set[fn(int64) -> int64]()\n    s.add(inc)",
        &[("ZAP4024", 1, 14, FN_KEY)],
    );
    assert_errs(
        "    set[fn(int64) -> int64] s = set[fn(int64) -> int64]()",
        &[("ZAP4024", 1, 33, FN_KEY), ("ZAP4024", 1, 5, FN_KEY)],
    );
    assert_errs("    auto s = {inc}", &[("ZAP4024", 1, 14, FN_KEY)]);
    assert_errs(
        "    dict[fn(int64) -> int64, int64] d = {}\n    d[inc] = 1",
        &[("ZAP4024", 1, 5, FN_KEY)],
    );
    assert_errs(
        "    auto d = dict[fn(int64) -> int64, str]()",
        &[("ZAP4024", 1, 14, FN_KEY)],
    );
    assert_errs(
        "    auto s = set[fn(int64) -> int64]()\n    s.add(lambda x: x + k)",
        &[("ZAP4024", 1, 14, FN_KEY)],
    );
    // A function parameter of a set-of-fn type.
    assert_errs(
        "    pass\n\ndef take(set[fn() -> str] s) -> int64:\n    return len(s)",
        &[(
            "ZAP4024",
            3,
            10,
            "fn() -> str cannot be a dict key or a set / oset element",
        )],
    );
}

// --- #2612: a function value inside a structural key ------------------------

#[test]
fn fn_inside_a_structural_key_is_unhashable() {
    let why = "is not hashable (it has no identity or hash yet)";
    assert_one_at(
        "    auto s = set[(int64, fn(int64) -> int64)]()",
        1,
        "set[",
        "ZAP4024",
        why,
    );
    assert_one_at(
        "    auto o = oset[Optional[fn(int64) -> int64]]()",
        1,
        "oset[",
        "ZAP4024",
        why,
    );
    assert_one_at(
        "    dict[(int64, fn(int64) -> int64), int64] d = {}",
        1,
        "dict[",
        "ZAP4024",
        why,
    );
    assert_one_at(
        "    dict[Optional[fn(int64) -> int64], int64] d = {}",
        1,
        "dict[",
        "ZAP4024",
        why,
    );
    assert_one_at(
        "    auto d = dict[(str, fn()), int64]()",
        1,
        "dict[",
        "ZAP4024",
        why,
    );
    // A value struct derives its hash from its fields; a function field
    // makes it unhashable.
    let why = "VHook cannot be a dict key or a set / oset element: value struct 'VHook' \
               field 'run' is not hashable (a function value";
    assert_errs(
        "    set[VHook] s = set[VHook]()",
        &[("ZAP4024", 1, 20, why), ("ZAP4024", 1, 5, why)],
    );
    // A reference struct with a function field and no `__hash__` is
    // unhashable for the existing reason (#2516).
    assert_one_at(
        "    auto s = set[Hook]()",
        1,
        "set[",
        "ZAP4024",
        "'Hook' needs '__hash__' and '__eq__'",
    );
}

// --- #2611: compound constructor type arguments are no longer erased ---------

#[test]
fn compound_constructor_element_is_checked_on_store() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "    auto l = list[list[int64]]()\n    l.append(\"x\")",
            "\"x\"",
            "ZAP4024",
            "list[list[int64]] element has type str",
        ),
        (
            "    auto s = set[(int64, str)]()\n    s.add(\"x\")",
            "\"x\"",
            "ZAP4024",
            "set[(int64, str)] element has type str",
        ),
        (
            "    auto q = deque[list[int64]]()\n    q.append(\"x\")",
            "\"x\"",
            "ZAP4024",
            "deque[list[int64]] element has type str",
        ),
        (
            "    auto d = dict[str, list[int64]]()\n    d[\"a\"] = \"x\"",
            "\"x\"",
            "ZAP4001",
            "str to an element of type list[int64]",
        ),
        (
            "    auto d = dict[str, fn(int64) -> int64]()\n    d[\"a\"] = fneg",
            "fneg",
            "ZAP4001",
            "(parameter 1 is float64, but int64 is expected)",
        ),
        (
            "    auto l = list[fn(int64) -> int64]()\n    l.append(fneg)",
            "fneg",
            "ZAP4024",
            "(parameter 1 is float64, but int64 is expected)",
        ),
        (
            "    auto q = deque[fn(int64) -> int64]()\n    q.append(fneg)",
            "fneg",
            "ZAP4024",
            "deque[fn(int64) -> int64] element has type fn(float64) -> float64",
        ),
        (
            "    auto s = set[Optional[int64]]()\n    s.add(\"x\")",
            "\"x\"",
            "ZAP4024",
            "set[Optional[int64]] element has type str",
        ),
        (
            "    auto o = oset[(int64, str)]()\n    o.add(1)",
            "1)",
            "ZAP4024",
            "element has type int",
        ),
    ];
    for (body, at, code, needle) in cases {
        assert_one_at(body, 2, at, code, needle);
    }
}

#[test]
fn compound_constructor_elements_keep_working() {
    assert_ok(
        "    auto l = list[list[int64]]()
    l.append([1, 2])
    auto s = set[(int64, str)]()
    s.add((1, \"a\"))
    auto q = deque[list[int64]]()
    q.append([1])
    auto d = dict[str, list[int64]]()
    d[\"a\"] = [1]
    auto o = oset[(int64, str)]()
    o.add((1, \"a\"))
    auto so = set[Optional[int64]]()
    so.add(1)
    so.add(None)
    auto h = heap[(int64, str)]()
    h.push((1, \"a\"))
    auto t = tuple[list[int64]]()
    print(len(l), len(s), len(q), len(d), len(o), len(so), len(h), len(t))",
    );
}

// --- #2600: the callable forms that do work ----------------------------------

#[test]
fn callable_elements_in_supported_positions_compile() {
    assert_ok(
        "    list[fn(int64) -> int64] l = [inc, lambda x: x - k]
    l.append(inc)
    l.append(lambda y: y)
    auto l2 = list[fn(int64) -> int64]()
    l2.append(inc)
    dict[str, fn(int64) -> int64] dv = {}
    dv[\"a\"] = inc
    dv[\"b\"] = lambda x: x + k
    auto dv2 = dict[str, fn(int64) -> int64]()
    dv2[\"a\"] = inc
    auto q = deque[fn(int64) -> int64]()
    q.append(inc)
    q.appendleft(lambda x: x)
    auto c = channel[fn(int64) -> int64](1)
    list[list[fn(int64) -> int64]] ll = [[inc]]
    dict[str, list[fn(int64) -> int64]] dl = {\"a\": [inc]}
    set[Optional[int64]] so = {1, None}
    print(len(l), len(dv), len(q), len(ll), len(dl), len(so))",
    );
}

// --- #2601: dict.get default -------------------------------------------------

#[test]
fn issue_2601_repro() {
    let body = "    dict[str, fn(int64) -> int64] d = {}
    auto f = d.get(\"k\", fneg)
    dict[str, Optional[int64]] o = {}
    auto v = o.get(\"k\", 1)";
    assert_errs(
        body,
        &[(
            "ZAP4024",
            2,
            25,
            "dict.get() default has type fn(float64) -> float64, but this dict has values of \
             type fn(int64) -> int64 (parameter 1 is float64, but int64 is expected)",
        )],
    );
}

#[test]
fn get_default_rejects_a_mismatched_callable() {
    let cases: &[(&str, &str)] = &[
        ("fneg", "(parameter 1 is float64, but int64 is expected)"),
        (
            "two",
            "(it takes 2 argument(s), but 1 argument(s) are expected)",
        ),
        (
            "name",
            "(it takes 0 argument(s), but 1 argument(s) are expected)",
        ),
    ];
    for (default, why) in cases {
        let body = format!(
            "    dict[str, fn(int64) -> int64] d = {{}}\n    auto f = d.get(\"k\", {default})"
        );
        assert_one_at(&body, 2, default, "ZAP4024", why);
    }
    // A wrong return type.
    let body = "    dict[str, fn() -> int64] d = {}\n    auto f = d.get(\"k\", name)";
    assert_one_at(
        body,
        2,
        "name",
        "ZAP4024",
        "(its return type str is not int64)",
    );
}

#[test]
fn get_default_rejects_a_lambda_of_the_wrong_arity() {
    assert_errs(
        "    dict[str, fn(int64) -> int64] d = {}\n    auto f = d.get(\"k\", lambda: 1)",
        &[(
            "ZAP4001",
            2,
            25,
            "this lambda takes 0 parameter(s), but its expected type fn(int64) -> int64 takes 1",
        )],
    );
    assert_errs(
        "    dict[str, fn(int64) -> int64] d = {}\n    auto f = d.get(\"k\", lambda a, b: a)",
        &[("ZAP4001", 2, 25, "this lambda takes 2 parameter(s)")],
    );
}

#[test]
fn get_default_rejects_other_mismatches() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "int64",
            "1.5",
            "dict.get() default has type float, but this dict has values of type int64",
        ),
        ("int64", "\"x\"", "default has type str"),
        ("int32", "k", "default has type int64"),
        ("str", "1", "default has type int"),
        ("Optional[int64]", "\"x\"", "default has type str"),
        ("list[int64]", "[\"x\"]", "default has type list[str]"),
    ];
    for (v, default, needle) in cases {
        let body = format!("    dict[str, {v}] d = {{}}\n    auto r = d.get(\"k\", {default})");
        assert_one_at(&body, 2, default, "ZAP4024", needle);
    }
}

#[test]
fn get_default_none_for_a_non_nullable_value_is_zap4101() {
    for v in ["int64", "float64", "bool", "char"] {
        let body = format!("    dict[str, {v}] d = {{}}\n    auto r = d.get(\"k\", None)");
        assert_one_at(
            &body,
            2,
            "None",
            "ZAP4101",
            &format!("`{v}` cannot be None"),
        );
    }
}

#[test]
fn get_default_accepts_every_store_conversion() {
    assert_ok(
        "    dict[str, fn(int64) -> int64] d = {}
    auto f = d.get(\"k\", inc)
    auto g = d.get(\"k\", lambda x: x * k)
    print(f(1) + g(1))
    dict[str, Optional[int64]] o = {}
    auto a = o.get(\"k\", 1)
    auto b = o.get(\"k\", None)
    auto c = o.get(\"k\", k)
    Optional[int64] e = o.get(\"k\", 5)
    dict[str, Optional[fn(int64) -> int64]] of = {}
    auto h = of.get(\"k\", inc)
    auto i = of.get(\"k\", None)
    dict[str, float64] fl = {}
    auto w = fl.get(\"k\", 1)
    auto x = fl.get(\"k\", k)
    float64 y = fl.get(\"k\", 2)
    dict[str, int64] it = {}
    int32 m = 3
    auto z = it.get(\"k\", m)
    dict[str, str] st = {}
    auto s = st.get(\"k\", \"d\")
    dict[str, Shape] sh = {}
    auto q = sh.get(\"k\", Sq(s=1.0))
    dict[str, list[int64]] dl = {}
    auto r = dl.get(\"k\", [])
    auto r2 = dl.get(\"k\", [1, 2])",
    );
}

#[test]
fn get_default_on_a_generic_dict_value() {
    assert_ok(
        "    pass

def pick[V](dict[str, V] d, V dflt) -> V:
    return d.get(\"k\", dflt)

def pick_opt[V](dict[str, Optional[V]] d, V dflt) -> Optional[V]:
    return d.get(\"k\", dflt)

def use():
    dict[str, int64] d = {\"k\": 1}
    print(pick(d, 2))
    dict[str, Optional[int64]] o = {}
    print(pick_opt(o, 3))",
    );
}

// --- #2614: None defaults of setdefault / pop --------------------------------

#[test]
fn setdefault_and_pop_none_default_for_a_non_nullable_value() {
    for m in ["setdefault", "pop"] {
        let body = format!("    dict[str, int64] d = {{}}\n    auto r = d.{m}(\"k\", None)");
        assert_one_at(&body, 2, "None", "ZAP4101", "`int64` cannot be None");
    }
    assert_ok(
        "    dict[str, Optional[int64]] d = {}
    auto a = d.setdefault(\"k\", None)
    auto b = d.pop(\"k\", None)
    auto c = d.setdefault(\"j\", 1)
    auto e = d.pop(\"j\", 2)
    dict[str, str] s = {}
    auto f = s.pop(\"k\", \"x\")",
    );
}

#[test]
fn setdefault_and_pop_check_a_lambda_default() {
    for m in ["setdefault", "pop"] {
        let body = format!(
            "    dict[str, fn(int64) -> int64] d = {{}}\n    auto r = d.{m}(\"k\", lambda: 1)"
        );
        assert_one_at(
            &body,
            2,
            "lambda",
            "ZAP4001",
            "this lambda takes 0 parameter(s)",
        );
        let ok = format!(
            "    dict[str, fn(int64) -> int64] d = {{}}\n    auto r = d.{m}(\"k\", lambda x: x)"
        );
        assert_ok(&ok);
    }
}

// --- #2615: list / deque probes ----------------------------------------------

#[test]
fn list_probes_accept_an_optional_payload_and_none() {
    assert_ok(
        "    list[Optional[int64]] l = [1, None]
    print(l.count(1))
    print(l.count(None))
    print(l.index(None))
    print(l.index(1, 0))
    l.remove(None)
    l.remove(k)
    auto q = deque[Optional[int64]]()
    q.append(None)
    print(q.count(None))
    print(q.index(None))
    q.remove(None)
    list[float64] fl = [1.0]
    print(fl.count(1))
    print(fl.index(k))
    list[Shape] sh = [Sq(s=1.0)]
    print(sh.count(Sq(s=1.0)))",
    );
}

#[test]
fn list_probes_reject_none_on_a_scalar_list() {
    for m in ["count", "index", "remove"] {
        let body = format!("    list[int64] l = [1]\n    l.{m}(None)");
        assert_one_at(&body, 2, "None", "ZAP4101", "`int64` cannot be None");
        let body = format!("    auto q = deque[int64]()\n    q.{m}(None)");
        assert_one_at(&body, 2, "None", "ZAP4101", "`int64` cannot be None");
    }
}

#[test]
fn list_probes_still_reject_a_mismatch() {
    let cases: &[(&str, &str, &str)] = &[
        ("int64", "\"x\"", "list[int64] element has type str"),
        ("int64", "1.5", "list[int64] element has type float"),
        ("str", "1", "list[str] element has type int"),
        (
            "Optional[int64]",
            "\"x\"",
            "list[Optional[int64]] element has type str",
        ),
        (
            "fn(int64) -> int64",
            "fneg",
            "(parameter 1 is float64, but int64 is expected)",
        ),
    ];
    for (elem, probe, needle) in cases {
        for m in ["count", "index", "remove"] {
            let body = format!("    list[{elem}] l = []\n    l.{m}({probe})");
            assert_one_at(&body, 2, probe, "ZAP4024", needle);
        }
    }
}

#[test]
fn list_probe_lambda_is_checked_against_the_element() {
    assert_one_at(
        "    list[fn(int64) -> int64] l = [inc]\n    print(l.count(lambda: 1))",
        2,
        "lambda",
        "ZAP4001",
        "this lambda takes 0 parameter(s)",
    );
}

// --- #2616: lambda arity at every typed position -----------------------------

#[test]
fn lambda_arity_is_checked_at_every_typed_position() {
    let msg = "this lambda takes 0 parameter(s), but its expected type fn(int64) -> int64 takes 1";
    assert_errs(
        "    fn(int64) -> int64 h = lambda: 2",
        &[("ZAP4001", 1, 28, msg)],
    );
    assert_errs(
        "    Optional[fn(int64) -> int64] h = lambda: 2",
        &[("ZAP4001", 1, 38, msg)],
    );
    assert_errs(
        "    list[fn(int64) -> int64] l = []\n    l.append(lambda: 1)",
        &[("ZAP4001", 2, 14, msg)],
    );
    assert_errs(
        "    list[fn(int64) -> int64] l = [lambda: 1]",
        &[("ZAP4001", 1, 35, msg)],
    );
    assert_errs(
        "    dict[str, fn(int64) -> int64] d = {}\n    d[\"a\"] = lambda: 1",
        &[("ZAP4001", 2, 14, msg)],
    );
    assert_errs(
        "    auto q = deque[fn(int64) -> int64]()\n    q.append(lambda a, b: a)",
        &[(
            "ZAP4001",
            2,
            14,
            "this lambda takes 2 parameter(s), but its expected type fn(int64) -> int64 takes 1",
        )],
    );
    assert_errs(
        "    run(lambda: 1)\n\ndef run(fn(int64) -> int64 f) -> int64:\n    return f(1)",
        &[("ZAP4001", 1, 9, msg)],
    );
}

#[test]
fn lambda_of_the_right_arity_is_accepted_everywhere() {
    assert_ok(
        "    fn(int64) -> int64 h = lambda x: x
    Optional[fn(int64) -> int64] oh = lambda x: x
    fn() -> int64 z = lambda: k
    fn(int64, int64) -> int64 p = lambda a, b: a + b
    list[fn(int64) -> int64] l = [lambda x: x]
    l.append(lambda y: y + k)
    dict[str, fn(int64) -> int64] d = {\"a\": lambda x: x}
    d[\"b\"] = lambda x: x
    auto q = deque[fn(int64) -> int64]()
    q.append(lambda x: x)
    print(run(lambda x: x * 2))
    print(h(1), z(), p(1, 2), len(l), len(d), len(q))

def run(fn(int64) -> int64 f) -> int64:
    return f(1)",
    );
}

// --- #2618: tuple[A, B] as a constructor type argument -----------------------

#[test]
fn tuple_of_two_or_more_in_a_constructor_is_the_fixed_tuple() {
    assert_ok(
        "    auto l = list[tuple[str, int64]]()
    l.append((\"a\", 1))
    auto s = set[tuple[str, int64]]()
    s.add((\"a\", 1))
    auto d = dict[tuple[str, int64], tuple[int64, int64, int64]]()
    d[(\"a\", 1)] = (1, 2, 3)
    list[(str, int64)] same = l
    print(len(l), len(s), len(d), len(same))",
    );
    assert_one_at(
        "    auto l = list[tuple[str, int64]]()\n    l.append((1, \"a\"))",
        2,
        "(1",
        "ZAP4024",
        "list[(str, int64)] element has type (int64, str)",
    );
    // One argument stays the variadic tuple.
    assert_ok("    auto l = list[tuple[int64]]()\n    l.append(tuple[int64]())");
}
