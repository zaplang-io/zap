//! #2558: a value stored into a built-in collection is checked by sema at the
//! value, with Zap type names, by one element-store rule: the value must
//! convert to the element type by a conversion lowering builds (`coercible`:
//! integer widening, int into float, `T` into `Optional[T]`, a conformer into
//! an interface, an exception upcast, a signature-compatible callable), and an
//! existing collection value keeps its element representation (#2493).
//!
//! Before, `list.append` was unchecked, an indexed / sliced store checked only
//! callables, and set / oset / dict mutators let a mismatched callable through,
//! so `ls.append(ch)` with a `char` into a `list[str]` passed sema and failed
//! in lowering with an unlocated ZAP6001. `x in s` on a set / oset was not
//! checked at all. Typed list methods stay typed (ADR
//! `decisions/lang/2541-char-str-value-comparison.md`, Consequences); a `char`
//! is not stored into a `list[str]`. ADR
//! `decisions/lang/2558-collection-element-store.md`. Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, usize)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start as usize))
        .collect()
}

const PRELUDE: &str = "interface Shape:
    def area(self) -> int64

struct Sq:
    int64 s

    def area(self) -> int64:
        return self.s

struct NotShape:
    int64 s

struct Grid:
    list[str] cells

    def __getitem__(self, int64 i) -> str:
        return self.cells[i]

    def __setitem__(self, int64 i, int64 v):
        self.cells[i] = str(v)

def inc(int64 x) -> int64:
    return x + 1

def fneg(float64 x) -> float64:
    return 0.0 - x

";

/// A program whose `main` declares the fixtures below, then runs `body`.
fn prog(body: &str) -> String {
    format!(
        "{PRELUDE}def main():\n    str s0 = \"g/b\"\n    auto c = s0[1]\n    \
         int64 n = 3\n    int32 m = 4\n    Optional[int64] on = 5\n    \
         list[int64] li = [1]\n    list[char] lc = [c]\n{body}\n"
    )
}

#[track_caller]
fn assert_ok(body: &str) {
    let src = prog(body);
    let errs = sema_errors(&src);
    assert!(
        errs.is_empty(),
        "expected no sema errors for {body:?}, got: {errs:?}"
    );
}

/// Exactly one sema error in the whole program: `code`, with `needle` in its
/// message, located at the last occurrence of `at` inside the (unique)
/// statement `stmt`.
#[track_caller]
fn assert_one(body: &str, stmt: &str, at: &str, code: &str, needle: &str) {
    let src = prog(body);
    let errs = sema_errors(&src);
    assert_eq!(
        errs.len(),
        1,
        "expected exactly one error for {body:?}, got: {errs:?}"
    );
    let (c, msg, start) = &errs[0];
    assert_eq!(c, code, "wrong code for {body:?}: {errs:?}");
    assert!(msg.contains(needle), "message {msg:?} lacks {needle:?}");
    assert_eq!(
        src.matches(stmt).count(),
        1,
        "statement {stmt:?} is not unique"
    );
    let s = src.find(stmt).unwrap();
    // The LAST occurrence, so `n` in `xs.append(n)` is the argument.
    let off = stmt
        .rfind(at)
        .unwrap_or_else(|| panic!("{at:?} not in {stmt:?}"));
    assert_eq!(
        *start,
        s + off,
        "error not located at {at:?} in {stmt:?}: {errs:?}"
    );
}

// --- list.append: the issue's repro and every mismatched pair ----------------

#[test]
fn issue_repro_char_appended_to_str_list() {
    let body = "    list[str] ls = [\"/\"]\n    ls.append(c)";
    assert_one(
        body,
        "ls.append(c)",
        "c)",
        "ZAP4024",
        "list[str] element has type char",
    );
}

#[test]
fn append_rejects_each_representation_changing_pair() {
    // (element type, value, message fragment)
    let cases: &[(&str, &str, &str)] = &[
        ("char", "\"a\"", "list[char] element has type str"),
        ("int64", "1.5", "list[int64] element has type float"),
        ("int64", "True", "list[int64] element has type bool"),
        ("bool", "1", "list[bool] element has type int"),
        ("bytes", "\"x\"", "list[bytes] element has type str"),
        ("str", "b\"x\"", "list[str] element has type bytes"),
        ("str", "1", "list[str] element has type int"),
        (
            "int64",
            "on",
            "list[int64] element has type Optional[int64]",
        ),
        ("int32", "n", "list[int32] element has type int64"),
        ("Sq", "1", "list[Sq] element has type int"),
        ("Shape", "NotShape(2)", "missing method 'area'"),
        (
            "fn(int64) -> int64",
            "fneg",
            "parameter 1 is float64, but int64 is expected",
        ),
        (
            "list[int64]",
            "[1.5]",
            "list[list[int64]] element has type list[float]",
        ),
        (
            "list[str]",
            "lc",
            "list[list[str]] element has type list[char]",
        ),
    ];
    for (et, v, needle) in cases {
        let stmt = format!("xs.append({v})");
        let body = format!("    list[{et}] xs = []\n    {stmt}");
        assert_one(&body, &stmt, v, "ZAP4024", needle);
    }
}

#[test]
fn append_rejects_an_existing_list_of_another_representation() {
    // `coercible` admits `list[int64]` into `list[float64]` element-wise, but
    // the existing list keeps its int words (#2493): a located ZAP4001.
    let body = "    list[list[float64]] xs = []\n    xs.append(li)";
    assert_one(body, "xs.append(li)", "li)", "ZAP4001", "#2493");
}

#[test]
fn append_arity_is_checked_at_the_call() {
    let body = "    list[str] xs = []\n    xs.append()";
    assert_one(
        body,
        "xs.append()",
        "xs.append()",
        "ZAP4025",
        "takes one argument, got 0",
    );
    let body = "    list[str] xs = []\n    xs.append(\"a\", \"b\")";
    assert_one(
        body,
        "xs.append(\"a\", \"b\")",
        "xs.append(",
        "ZAP4025",
        "takes one argument, got 2",
    );
}

#[test]
fn append_reports_once_and_checks_inside_the_argument() {
    // An error inside the argument is reported once, not as a second mismatch.
    let body = "    list[int64] xs = []\n    xs.append(undefined_name)";
    let errs = sema_errors(&prog(body));
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_ne!(errs[0].0, "ZAP4024", "{errs:?}");
}

#[test]
fn append_accepts_every_conversion_lowering_builds() {
    for (et, v) in [
        ("float64", "1"),
        ("float64", "n"),
        ("float64", "m"),
        ("int64", "m"),
        ("int64", "n"),
        ("str", "s0"),
        ("char", "c"),
        ("Optional[int64]", "1"),
        ("Optional[int64]", "None"),
        ("Optional[int64]", "on"),
        ("Shape", "Sq(2)"),
        ("Sq", "Sq(2)"),
        ("fn(int64) -> int64", "inc"),
        ("list[int64]", "[]"),
        ("list[int64]", "li"),
        ("list[float64]", "[1]"),
        ("list[Optional[int64]]", "[None, 1]"),
        ("Exception", "ValueError(\"x\")"),
        ("bytes", "b\"x\""),
    ] {
        assert_ok(&format!("    list[{et}] xs = []\n    xs.append({v})"));
    }
}

#[test]
fn append_to_an_untyped_literal_list_takes_its_default_type() {
    // `auto xs = [0]` holds int64 words; a typed int64 is stored as is.
    assert_ok("    auto xs = [0]\n    xs.append(n)\n    xs.append(1)\n    xs.append(m)");
    assert_ok("    auto xs = [0.5]\n    xs.append(n)\n    xs.append(1.5)");
    assert_ok(
        "    auto xs = [0]\n    xs.insert(0, n)\n    xs.remove(n)\n    \
         auto k = xs.count(n)\n    auto i = xs.index(n)",
    );
    let body = "    auto xs = [0]\n    xs.append(\"a\")";
    assert_one(
        body,
        "xs.append(\"a\")",
        "\"a\"",
        "ZAP4024",
        "element has type str",
    );
}

#[test]
fn append_on_an_erased_list_is_unchecked() {
    // An erased receiver / argument stays loose (left to lowering).
    assert_ok("    auto xs = []\n    xs.append(1)");
}

// --- list.insert: the same store rule ---------------------------------------

#[test]
fn insert_uses_the_store_rule() {
    let body = "    list[str] xs = []\n    xs.insert(0, c)";
    assert_one(
        body,
        "xs.insert(0, c)",
        "c)",
        "ZAP4024",
        "list[str] element has type char",
    );
    let body = "    list[list[float64]] xs = []\n    xs.insert(0, li)";
    assert_one(body, "xs.insert(0, li)", "li)", "ZAP4001", "#2493");
    // A bare payload into an Optional element and a conformer into an
    // interface element convert exactly as `append` does.
    assert_ok("    list[Optional[int64]] xs = []\n    xs.insert(0, 1)");
    assert_ok("    list[Shape] xs = []\n    xs.insert(0, Sq(2))");
    assert_ok("    list[float64] xs = []\n    xs.insert(0, n)");
}

#[test]
fn list_probes_keep_their_existing_rule() {
    // `remove` / `count` / `index` compare by value; they are unchanged.
    let body = "    list[str] xs = []\n    xs.remove(c)";
    assert_one(
        body,
        "xs.remove(c)",
        "c)",
        "ZAP4024",
        "list[str] element has type char",
    );
    assert_ok("    list[float64] xs = []\n    xs.remove(1)\n    auto k = xs.count(n)");
}

// --- indexed and sliced stores ----------------------------------------------

#[test]
fn indexed_store_rejects_each_mismatched_pair() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "list[str] xs = [\"a\"]",
            "xs[0] = c",
            "c",
            "char to an element of type str",
        ),
        (
            "list[char] xs = [c]",
            "xs[0] = \"a\"",
            "\"a\"",
            "str to an element of type char",
        ),
        (
            "list[int64] xs = [1]",
            "xs[0] = 1.5",
            "1.5",
            "float to an element of type int64",
        ),
        (
            "list[int64] xs = [1]",
            "xs[0] = True",
            "True",
            "bool to an element of type int64",
        ),
        (
            "list[int32] xs = [1]",
            "xs[0] = n",
            "n",
            "int64 to an element of type int32",
        ),
        (
            "list[bytes] xs = []",
            "xs[0] = \"x\"",
            "\"x\"",
            "str to an element of type bytes",
        ),
        (
            "list[int64] xs = [1]",
            "xs[0] = on",
            "on",
            "Optional[int64] to an element",
        ),
        (
            "list[Shape] xs = []",
            "xs[0] = NotShape(1)",
            "NotShape(1)",
            "missing method",
        ),
        (
            "list[list[str]] xs = []",
            "xs[0] = lc",
            "lc",
            "list[char] to an element",
        ),
        (
            "deque[str] xs = deque[str]()",
            "xs[0] = c",
            "c",
            "char to an element of type str",
        ),
        (
            "deque[bytes] xs = deque[bytes]()",
            "xs[0] = \"x\"",
            "\"x\"",
            "str to an element",
        ),
        (
            "dict[str, str] xs = {}",
            "xs[\"k\"] = c",
            "c",
            "char to an element of type str",
        ),
        (
            "dict[str, int64] xs = {}",
            "xs[\"k\"] = \"v\"",
            "\"v\"",
            "str to an element",
        ),
    ];
    for (decl, stmt, at, needle) in cases {
        let body = format!("    {decl}\n    {stmt}");
        assert_one(&body, stmt, at, "ZAP4001", needle);
    }
}

#[test]
fn indexed_store_of_an_existing_list_keeps_its_representation() {
    let body = "    list[list[float64]] xs = [[1.5]]\n    xs[0] = li";
    assert_one(body, "xs[0] = li", "li", "ZAP4001", "#2493");
    let body = "    dict[str, list[float64]] d = {}\n    d[\"k\"] = li";
    assert_one(body, "d[\"k\"] = li", "li", "ZAP4001", "#2493");
}

#[test]
fn indexed_store_accepts_every_conversion_lowering_builds() {
    for (decl, stmt) in [
        ("list[float64] xs = [1.5]", "xs[0] = 1"),
        ("list[float64] xs = [1.5]", "xs[0] = n"),
        ("list[int64] xs = [1]", "xs[0] = m"),
        ("list[Optional[int64]] xs = [None]", "xs[0] = 1"),
        ("list[Optional[int64]] xs = [None]", "xs[0] = None"),
        ("list[Shape] xs = []", "xs[0] = Sq(1)"),
        ("list[list[float64]] xs = []", "xs[0] = [1]"),
        ("list[str] xs = [\"a\"]", "xs[0] = s0"),
        ("deque[float64] xs = deque[float64]()", "xs[0] = n"),
        ("dict[str, float64] xs = {}", "xs[\"k\"] = 1"),
        ("dict[str, Optional[int64]] xs = {}", "xs[\"k\"] = 2"),
        ("dict[float64, int64] xs = {}", "xs[1] = 2"),
        ("dict[Optional[int64], int64] xs = {}", "xs[1] = 2"),
        ("dict[str, fn(int64) -> int64] xs = {}", "xs[\"k\"] = inc"),
    ] {
        assert_ok(&format!("    {decl}\n    {stmt}"));
    }
}

#[test]
fn indexed_store_checks_a_dict_key() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "dict[str, int64] d = {}",
            "d[c] = 1",
            "c]",
            "key of type char in a dict keyed by str",
        ),
        (
            "dict[int64, int64] d = {}",
            "d[True] = 1",
            "True]",
            "key of type bool",
        ),
        (
            "dict[bytes, int64] d = {}",
            "d[\"x\"] = 1",
            "\"x\"]",
            "key of type str",
        ),
        (
            "dict[fn(int64) -> int64, int64] d = {}",
            "d[fneg] = 1",
            "fneg]",
            "parameter 1 is float64, but int64 is expected",
        ),
    ];
    for (decl, stmt, at, needle) in cases {
        let body = format!("    {decl}\n    {stmt}");
        assert_one(&body, stmt, at, "ZAP4001", needle);
    }
    assert_ok("    dict[fn(int64) -> int64, int64] d = {}\n    d[inc] = 1");
}

#[test]
fn a_user_setitem_is_not_an_element_store() {
    // `Grid.__getitem__` returns `str` but `__setitem__` takes an `int64`:
    // the builtin element rule must not apply to a user type.
    assert_ok("    Grid g = Grid(cells=[\"a\"])\n    g[0] = 7");
}

#[test]
fn chained_assignment_checks_each_indexed_target() {
    let body = "    list[str] xs = [\"a\"]\n    list[char] ys = [c]\n    xs[0] = ys[0] = c";
    assert_one(
        body,
        "xs[0] = ys[0] = c",
        "c",
        "ZAP4001",
        "char to an element of type str",
    );
    assert_ok("    list[float64] xs = [1.5]\n    list[int64] ys = [1]\n    xs[0] = ys[0] = 2");
}

#[test]
fn sliced_store_checks_the_right_hand_list() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "list[str] xs = []",
            "xs[0:1] = [c]",
            "[c]",
            "list[char] to a slice of type list[str]",
        ),
        (
            "list[int64] xs = []",
            "xs[0:1] = [1.5]",
            "[1.5]",
            "to a slice of type list[int64]",
        ),
        (
            "list[int64] xs = []",
            "xs[:] = [True]",
            "[True]",
            "list[bool] to a slice",
        ),
        (
            "list[bytes] xs = []",
            "xs[1:] = [\"x\"]",
            "[\"x\"]",
            "list[str] to a slice",
        ),
        (
            "list[int64] xs = []",
            "xs[0:1] = [on]",
            "[on]",
            "to a slice of type list[int64]",
        ),
    ];
    for (decl, stmt, at, needle) in cases {
        let body = format!("    {decl}\n    {stmt}");
        assert_one(&body, stmt, at, "ZAP4001", needle);
    }
    // An existing list of another representation is the #2493 reinterpret.
    let body = "    list[float64] xs = []\n    xs[0:1] = li";
    assert_one(body, "xs[0:1] = li", "li", "ZAP4001", "#2493");
}

#[test]
fn sliced_store_accepts_a_display_built_against_the_target() {
    for (decl, stmt) in [
        ("list[float64] xs = []", "xs[0:0] = [1, n]"),
        ("list[Optional[int64]] xs = []", "xs[0:0] = [1, None, on]"),
        ("list[Shape] xs = []", "xs[0:0] = [Sq(1)]"),
        ("list[int64] xs = []", "xs[::2] = li"),
        ("list[int64] xs = []", "xs[0:1] = []"),
        ("list[str] xs = []", "xs[0:1] = [s0]"),
    ] {
        assert_ok(&format!("    {decl}\n    {stmt}"));
    }
}

// --- set / oset / deque / dict mutators ----------------------------------------

#[test]
fn hashed_mutators_check_a_callable_member_by_signature() {
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "set[fn(int64) -> int64] s = set[fn(int64) -> int64]()",
            "s.add(fneg)",
            "fneg)",
            "ZAP4024",
        ),
        (
            "set[fn(int64) -> int64] s = set[fn(int64) -> int64]()",
            "s.remove(fneg)",
            "fneg)",
            "ZAP4024",
        ),
        (
            "set[fn(int64) -> int64] s = set[fn(int64) -> int64]()",
            "s.discard(fneg)",
            "fneg)",
            "ZAP4024",
        ),
        (
            "set[fn(int64) -> int64] s = set[fn(int64) -> int64]()",
            "s.update([fneg])",
            "[fneg]",
            "ZAP4024",
        ),
        (
            "oset[fn(int64) -> int64] s = oset[fn(int64) -> int64]()",
            "s.add(fneg)",
            "fneg)",
            "ZAP4024",
        ),
        (
            "dict[str, fn(int64) -> int64] d = {}",
            "auto r = d.setdefault(\"k\", fneg)",
            "fneg)",
            "ZAP4024",
        ),
        (
            "dict[str, fn(int64) -> int64] d = {}",
            "d.update(k=fneg)",
            "fneg)",
            "ZAP4024",
        ),
    ];
    for (decl, stmt, at, code) in cases {
        let body = format!("    {decl}\n    {stmt}");
        assert_one(&body, stmt, at, code, "fn(float64) -> float64");
    }
    assert_ok("    set[fn(int64) -> int64] s = set[fn(int64) -> int64]()\n    s.add(inc)");
}

#[test]
fn set_and_oset_mutators_accept_widening_and_optional_lift() {
    assert_ok(
        "    set[float64] s = set[float64]()\n    s.add(1)\n    s.add(n)\n    \
         s.remove(n)\n    s.discard(2)\n    s.update([1, 2])",
    );
    assert_ok(
        "    set[Optional[int64]] s = set[Optional[int64]]()\n    s.add(1)\n    \
         s.add(None)\n    s.update([1, 2])",
    );
    assert_ok("    oset[float64] o = oset[float64]()\n    o.add(1)\n    o.add(n)");
    assert_ok("    auto h = heap[float64]([])\n    h.push(1)\n    h.push(n)");
    let body = "    set[str] s = set[str]()\n    s.add(c)";
    assert_one(
        body,
        "s.add(c)",
        "c)",
        "ZAP4024",
        "set[str] element has type char",
    );
}

#[test]
fn deque_store_keeps_an_existing_collection_representation() {
    for stmt in ["q.append(li)", "q.appendleft(li)", "q.insert(0, li)"] {
        let body = format!("    deque[list[float64]] q = deque[list[float64]]()\n    {stmt}");
        assert_one(&body, stmt, "li)", "ZAP4001", "#2493");
    }
    let body = "    deque[list[float64]] q = deque[list[float64]]()\n    q.extend([li])";
    assert_one(body, "q.extend([li])", "[li]", "ZAP4001", "#2493");
    assert_ok(
        "    deque[list[float64]] q = deque[list[float64]]()\n    q.append([1])\n    \
         q.extend([[1], [2.5]])\n    deque[float64] r = deque[float64]()\n    r.append(n)",
    );
}

// --- membership probes on a set / oset ------------------------------------------

#[test]
fn set_membership_rejects_a_value_of_another_representation() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "set[int64] s = {1}",
            "auto b = 1.5 in s",
            "set membership expects int64, found float",
        ),
        ("set[int64] s = {1}", "auto b = True in s", "found bool"),
        (
            "set[bool] s = {True}",
            "auto b = 1 in s",
            "set membership expects bool, found int",
        ),
        (
            "set[str] s = {\"a\"}",
            "auto b = b\"a\" in s",
            "found bytes",
        ),
        (
            "set[int64] s = {1}",
            "auto b = on in s",
            "found Optional[int64]",
        ),
        ("set[str] s = {\"a\"}", "auto b = 1 not in s", "found int"),
        (
            "oset[str] s = oset[str]()",
            "auto b = 1 in s",
            "oset membership expects str",
        ),
    ];
    for (decl, stmt, needle) in cases {
        let body = format!("    {decl}\n    {stmt}");
        let at = &stmt["auto b = ".len()..];
        assert_one(&body, stmt, at, "ZAP4021", needle);
    }
}

#[test]
fn set_membership_accepts_a_convertible_probe() {
    for (decl, probe) in [
        ("set[float64] s = {1.5}", "1"),
        ("set[float64] s = {1.5}", "n"),
        ("set[int32] s = set[int32]()", "n"),
        ("set[int64] s = {1}", "m"),
        ("set[Optional[int64]] s = {None}", "1"),
        ("set[Optional[int64]] s = {None}", "None"),
        ("set[str] s = {\"a\"}", "c"),
        ("set[char] s = {c}", "\"a\""),
        ("oset[float64] s = oset[float64]()", "1"),
    ] {
        assert_ok(&format!(
            "    {decl}\n    auto b = {probe} in s\n    auto d = {probe} not in s"
        ));
    }
}

#[test]
fn set_membership_compares_text_of_either_layout_inside_a_key() {
    // A tuple key of the other text layout is re-keyed by the probe (#2559).
    assert_ok(
        "    set[tuple[char, int64]] s = set[tuple[char, int64]]()\n    \
         tuple[str, int64] k = (\"a\", 1)\n    auto b = k in s",
    );
    assert_ok(
        "    set[tuple[str, int64]] s = set[tuple[str, int64]]()\n    \
         tuple[char, int64] k = (c, 1)\n    auto b = k not in s",
    );
    let body = "    set[tuple[str, int64]] s = set[tuple[str, int64]]()\n    \
                tuple[bytes, int64] k = (b\"a\", 1)\n    auto b = k in s";
    assert_one(
        body,
        "auto b = k in s",
        "k in s",
        "ZAP4021",
        "found (bytes, int64)",
    );
}
