//! The capability table's `len` and `in` rows, as sema reads them (#2641,
//! Discussion #2637, epic #2645).
//!
//! `zapc_sema_types::cap` decides, per operand shape, whether `len(x)` and
//! `x in c` are supported. Sema reads the cell on the source type; lowering
//! repeats it on its concrete type. These tests pin the FRONT END: one test per
//! `Reject` cell asserting its code and its location (the operand, with its
//! source-level type name), and positive guards for every `Lower` cell. The
//! cell grid itself is pinned in `crates/sema_types/src/cap/tests.rs`; the
//! lowered code by `crates/ir/tests/cap_table_2641.rs`; runtime values by the
//! `cap_len_in_2641` golden.
//!
//! The converted #2621 gate probes live here now: `2622_len2` (arity),
//! `2624_opt_len`, `2624_opt_len_str`, `2624_opt_in` (Optional operands) and
//! `2627_array_in` (array container) are located sema errors instead of late
//! lowering failures.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, u32, u32)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start, e.span.end))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.is_empty(),
        "expected no sema errors, got: {errs:?}\n{src}"
    );
}

/// Exactly one diagnostic, with `code`, located on the LAST occurrence of `at`
/// in the source, and a message containing every `needles` entry.
#[track_caller]
fn assert_one(src: &str, code: &str, at: &str, needles: &[&str]) {
    let errs = sema_errors(src);
    assert_eq!(
        errs.len(),
        1,
        "expected exactly one error, got: {errs:?}\n{src}"
    );
    let (c, msg, start, end) = &errs[0];
    assert_eq!(c, code, "wrong code: {msg}\n{src}");
    let want = src.rfind(at).expect("`at` text is in the source");
    assert_eq!(
        (*start as usize, *end as usize),
        (want, want + at.len()),
        "{code} should be located on `{at}`, got {start}..{end}: {msg}\n{src}"
    );
    for n in needles {
        assert!(msg.contains(n), "message should mention `{n}`: {msg}");
    }
    assert!(!msg.contains('$'), "a mangled name leaked into: {msg}");
}

/// A `main` with `decls` (one statement per line) followed by `body`.
fn prog(decls: &str, body: &str) -> String {
    let mut s = String::from("def main():\n");
    for line in decls.lines().chain(body.lines()) {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s
}

const TYPES: &str = "\
struct Sized:
    int64 n
    def __len__(self) -> int64:
        return self.n
struct Bag:
    list[int64] xs
    def __contains__(self, int64 x) -> bool:
        return x in self.xs
struct Counter3:
    int64 i
    def __iter__(self) -> Counter3:
        return Counter3(0)
    def __next__(self) -> (int64, bool):
        if self.i >= 3:
            return (0, False)
        self.i += 1
        return (self.i, True)
struct Plain:
    int64 x
enum Shape:
    Circle(float64 r)
    Square(float64 s)
    def __len__(self) -> int64:
        return 4
    def __contains__(self, int64 n) -> bool:
        return n == 4
enum Color:
    Red
    Green
enum Lengthy:
    A
    B
    def __len__(self) -> int64:
        return 7
interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
def f() -> int64:
    return 1
";

fn with_types(decls: &str, body: &str) -> String {
    format!("{TYPES}{}", prog(decls, body))
}

// --- len: arity ------------------------------------------------------------

#[test]
fn len_arity_two_arguments() {
    // Converted probe tests/sema_lower/2622_len2.zap (#2622).
    let src = prog("", "print(len(\"a\", \"b\"))");
    assert_one(
        &src,
        "ZAP4025",
        "len(\"a\", \"b\")",
        &["len() takes exactly one argument (2 given)"],
    );
}

#[test]
fn len_arity_zero_arguments() {
    let src = prog("", "print(len())");
    assert_one(
        &src,
        "ZAP4025",
        "len()",
        &["len() takes exactly one argument (0 given)"],
    );
}

#[test]
fn len_arity_three_arguments_reports_once() {
    let src = prog("", "print(len([1], [2], [3]))");
    assert_one(&src, "ZAP4025", "len([1], [2], [3])", &["(3 given)"]);
}

// --- len: Reject cells -----------------------------------------------------

#[test]
fn len_optional_list() {
    // Converted probe tests/sema_lower/2624_opt_len.zap (#2624).
    let src = prog("Optional[list[int64]] a = [1]", "print(len(a))");
    assert_one(
        &src,
        "ZAP4102",
        "a",
        &[
            "len() of a possibly-None value of type Optional[list[int64]]",
            "unwrap it first",
        ],
    );
}

#[test]
fn len_optional_str() {
    // Converted probe tests/sema_lower/2624_opt_len_str.zap (#2624).
    let src = prog("Optional[str] a = \"x\"", "print(len(a))");
    assert_one(&src, "ZAP4102", "a", &["Optional[str]", "unwrap it first"]);
}

#[test]
fn len_optional_of_every_container() {
    for (decl, ty) in [
        (
            "Optional[dict[str, int64]] a = {\"k\": 1}",
            "Optional[dict[str, int64]]",
        ),
        ("Optional[set[int64]] a = {1}", "Optional[set[int64]]"),
        ("Optional[bytes] a = b\"x\"", "Optional[bytes]"),
        (
            "Optional[tuple[int64, ...]] a = tuple[int64]([1])",
            "Optional[tuple[int64]]",
        ),
    ] {
        let src = prog(decl, "print(len(a))");
        assert_one(&src, "ZAP4102", "a", &[ty]);
    }
}

#[test]
fn len_optional_struct_with_dunder_is_still_rejected() {
    let src = with_types("Optional[Sized] a = Sized(2)", "print(len(a))");
    assert_one(&src, "ZAP4102", "a", &["Optional[Sized]"]);
}

#[test]
fn len_struct_without_dunder() {
    let src = with_types("Plain p = Plain(1)", "print(len(p))");
    assert_one(
        &src,
        "ZAP4071",
        "p",
        &["type 'Plain' has no len()", "'__len__'"],
    );
}

#[test]
fn len_data_enum_without_dunder() {
    let src = "\
enum E:
    A(int64 x)
    B(int64 y)
def main():
    E e = E.A(1)
    print(len(e))
";
    assert_one(src, "ZAP4071", "e", &["type 'E' has no len()"]);
}

#[test]
fn len_scalars() {
    for (decl, ty) in [
        ("int64 x = 1", "int64"),
        ("int32 x = 1", "int32"),
        ("uint8 x = 1", "uint8"),
        ("float64 x = 1.0", "float64"),
        ("bool x = True", "bool"),
        ("str t = \"a\"\nchar x = t[0]", "char"),
        ("bigint x = bigint(1)", "bigint"),
        ("complex x = complex(1.0, 2.0)", "complex"),
    ] {
        let src = prog(decl, "print(len(x))");
        assert_one(&src, "ZAP4024", "x", &[&format!("{ty} has no len()")]);
    }
}

#[test]
fn len_untyped_literal() {
    let src = prog("", "print(len(5))");
    assert_one(&src, "ZAP4024", "5", &["has no len()"]);
}

#[test]
fn len_tier1_enum_without_dunder_is_a_scalar() {
    let src = with_types("Color c = Color.Red", "print(len(c))");
    assert_one(&src, "ZAP4024", "c", &["Color has no len()"]);
}

#[test]
fn len_function_value() {
    let src = with_types("", "print(len(f))");
    assert_one(&src, "ZAP4024", "f", &["fn() -> int64 has no len()"]);
}

#[test]
fn len_none_literal() {
    // Python: TypeError: object of type 'NoneType' has no len().
    let src = prog("", "print(len(None))");
    assert_one(&src, "ZAP4024", "None", &["None has no len()"]);
}

#[test]
fn in_none_literal() {
    // Python: TypeError: argument of type 'NoneType' is not iterable.
    let src = prog("", "print(1 in None)");
    assert_one(
        &src,
        "ZAP4072",
        "None",
        &["argument of type None is not a container"],
    );
    let src = prog("", "print(1 not in None)");
    assert_one(
        &src,
        "ZAP4072",
        "None",
        &["argument of type None is not a container"],
    );
}

// --- len: Lower cells (positive guards) ------------------------------------

#[test]
fn len_lower_cells_are_accepted() {
    for (decl, arg) in [
        ("str s = \"héllo\"", "s"),
        ("bytes b = b\"ab\"", "b"),
        ("auto ba = bytearray(b\"ab\")", "ba"),
        ("str s = \"hello\"\nstrview v = s.view()", "v"),
        ("bytes b = b\"hello\"\nbytesview v = b.view()", "v"),
        ("list[int64] xs = [1, 2]", "xs"),
        ("tuple[int64] t = tuple[int64]([1, 2])", "t"),
        ("auto t = (1, \"a\", 2.0)", "t"),
        ("dict[str, int64] d = {\"a\": 1}", "d"),
        ("set[int64] s = {1}", "s"),
        ("oset[int64] s = oset[int64]()", "s"),
        ("heap[int64] h = heap[int64]()", "h"),
        ("deque[int64] q = deque[int64]()", "q"),
        ("auto a = array[f64]([1.0, 2.0])", "a"),
        ("auto r = range(10)", "r"),
    ] {
        assert_ok(&prog(decl, &format!("print(len({arg}))")));
    }
}

#[test]
fn len_of_expressions_is_accepted() {
    assert_ok(&prog(
        "",
        "print(len([1, 2, 3]), len(\"abc\"), len(range(2, 9, 3)))",
    ));
    assert_ok(&prog("", "print(len({1: 2}), len({1, 2}), len(()))"));
}

#[test]
fn len_narrowed_optional_is_accepted() {
    let src = prog(
        "Optional[list[int64]] a = [1]\nOptional[str] s = \"x\"",
        "if a is not None:\n    print(len(a))\nif s is not None and len(s) > 0:\n    print(len(s))",
    );
    assert_ok(&src);
}

#[test]
fn len_struct_with_dunder_is_accepted() {
    assert_ok(&with_types("Sized s = Sized(3)", "print(len(s))"));
}

#[test]
fn len_data_enum_with_dunder_is_accepted() {
    // #2639: sema's dunder lookup must see enum methods, or a data enum such
    // as JsonValue would be rejected wrongly.
    assert_ok(&with_types("Shape s = Shape.Circle(1.0)", "print(len(s))"));
}

#[test]
fn len_json_value_is_accepted() {
    let src = "\
import json
def main():
    auto v = json.loads(\"[1, 2]\")
    print(len(v))
";
    assert_ok(src);
}

#[test]
fn len_exception_value_is_accepted() {
    let src = prog(
        "",
        "try:\n    raise ValueError(\"bad\")\nexcept ValueError as e:\n    print(len(e))",
    );
    assert_ok(&src);
}

#[test]
fn len_tier1_enum_with_dunder_is_deferred_to_lowering() {
    // Whether a dunder on a tier-1 enum takes effect is undecided (#2639):
    // sema leaves the cell to lowering, which reports a located error.
    assert_ok(&with_types("Lengthy l = Lengthy.A", "print(len(l))"));
}

#[test]
fn len_in_generic_body_is_deferred() {
    let src = "\
def size[T](T x) -> int64:
    return len(x)
def main():
    print(size([1, 2]))
";
    assert_ok(src);
}

#[test]
fn len_as_key_function_is_accepted() {
    assert_ok(&prog(
        "list[str] xs = [\"bb\", \"a\"]",
        "print(sorted(xs, key=len))",
    ));
}

// --- in: Reject cells --------------------------------------------------------

#[test]
fn in_optional_list() {
    // Converted probe tests/sema_lower/2624_opt_in.zap (#2624).
    let src = prog("Optional[list[int64]] a = [1]", "print(1 in a)");
    assert_one(
        &src,
        "ZAP4102",
        "a",
        &[
            "'in' on a possibly-None value of type Optional[list[int64]]",
            "unwrap it first",
        ],
    );
}

#[test]
fn not_in_optional_list() {
    let src = prog("Optional[list[int64]] a = [1]", "print(1 not in a)");
    assert_one(&src, "ZAP4102", "a", &["Optional[list[int64]]"]);
}

#[test]
fn in_optional_of_every_container() {
    for (decl, probe, ty) in [
        ("Optional[str] a = \"x\"", "\"x\"", "Optional[str]"),
        (
            "Optional[dict[str, int64]] a = {\"k\": 1}",
            "\"k\"",
            "Optional[dict[str, int64]]",
        ),
        ("Optional[set[int64]] a = {1}", "1", "Optional[set[int64]]"),
        ("Optional[bytes] a = b\"x\"", "b\"x\"", "Optional[bytes]"),
    ] {
        let src = prog(decl, &format!("print({probe} in a)"));
        assert_one(&src, "ZAP4102", "a", &[ty]);
    }
}

#[test]
fn in_array_container() {
    // Converted probe tests/sema_lower/2627_array_in.zap (#2627); `x in a` is
    // NumPy's `(a == x).any()` since #2667 (see cap_table_2667).
    assert_ok(&prog("auto a = array[f64]([1.0, 2.0])", "print(1.0 in a)"));
    let src = prog("auto a = array[f64]([1.0, 2.0])", "print(\"x\" in a)");
    assert_one(
        &src,
        "ZAP4021",
        "\"x\" in a",
        &["'in <array>'", "found str"],
    );
}

#[test]
fn in_scalar_containers() {
    for (decl, ty) in [
        ("int64 x = 5", "int64"),
        ("float64 x = 1.0", "float64"),
        ("bool x = True", "bool"),
        ("bigint x = bigint(5)", "bigint"),
    ] {
        let src = prog(decl, "print(1 in x)");
        assert_one(
            &src,
            "ZAP4072",
            "x",
            &[&format!("argument of type {ty} is not a container")],
        );
    }
}

#[test]
fn in_char_container_with_a_non_text_probe() {
    let src = prog("str t = \"a\"\nchar c = t[0]", "print(1 in c)");
    assert_one(
        &src,
        "ZAP4072",
        "c",
        &["argument of type char is not a container"],
    );
}

#[test]
fn in_function_value() {
    let src = with_types("", "print(1 in f)");
    assert_one(&src, "ZAP4072", "f", &["fn() -> int64 is not a container"]);
}

#[test]
fn in_tier1_enum_without_dunder() {
    let src = with_types("Color c = Color.Red", "print(1 in c)");
    assert_one(&src, "ZAP4072", "c", &["Color is not a container"]);
}

#[test]
fn in_struct_without_contains_or_iter() {
    let src = with_types("Plain p = Plain(1)", "print(1 in p)");
    assert_one(
        &src,
        "ZAP4072",
        "p",
        &[
            "type 'Plain' does not support operator 'in'",
            "'__contains__'",
        ],
    );
}

#[test]
fn not_in_struct_without_contains_or_iter() {
    // #2651: `not in` was not checked at all.
    let src = with_types("Plain p = Plain(1)", "print(1 not in p)");
    assert_one(
        &src,
        "ZAP4072",
        "p",
        &["type 'Plain' does not support operator 'in'"],
    );
}

#[test]
fn in_chained_comparison_rejects_the_bad_link() {
    let src = prog("int64 x = 5\nlist[int64] xs = [1]", "print(1 in xs in x)");
    let errs = sema_errors(&src);
    assert!(
        errs.iter()
            .any(|(c, m, ..)| c == "ZAP4072" && m.contains("int64 is not a container")),
        "{errs:?}"
    );
}

// --- in: probe rules of the Lower cells (#2651) -------------------------------

#[test]
fn in_str_needs_a_text_probe() {
    let src = prog("", "print(1 in \"abc\")");
    assert_one(
        &src,
        "ZAP4021",
        "1 in \"abc\"",
        &["'in <str>' requires a str, char or strview on the left"],
    );
}

#[test]
fn in_bytes_needs_an_int_or_bytes_probe() {
    // A bool is a byte value and a bytearray a subsequence since #2700.
    for probe in ["1.5", "\"a\""] {
        let src = prog("", &format!("print({probe} in b\"abc\")"));
        let at = format!("{probe} in b\"abc\"");
        assert_one(
            &src,
            "ZAP4021",
            &at,
            &["'in <bytes>' requires an int or bool"],
        );
    }
}

#[test]
fn in_bytearray_needs_an_int_or_bytes_probe() {
    let src = prog("auto b = bytearray(b\"abc\")", "print(1.5 in b)");
    assert_one(
        &src,
        "ZAP4021",
        "1.5 in b",
        &["'in <bytearray>' requires an int or bool"],
    );
}

#[test]
fn in_range_needs_a_number() {
    let src = prog("", "print(\"a\" in range(3))");
    assert_one(
        &src,
        "ZAP4021",
        "\"a\" in range(3)",
        &["'in <range>' requires a number"],
    );
}

#[test]
fn in_strview_needs_a_text_probe() {
    let src = prog("str s = \"hello\"\nstrview v = s.view()", "print(1 in v)");
    assert_one(
        &src,
        "ZAP4021",
        "1 in v",
        &["'in <strview>' requires a str"],
    );
}

#[test]
fn in_bytesview_needs_a_bytes_probe() {
    let src = prog(
        "bytes b = b\"hello\"\nbytesview v = b.view()",
        "print(\"e\" in v)",
    );
    assert_one(
        &src,
        "ZAP4021",
        "\"e\" in v",
        // An int probe is a byte value since #2677 (see cap_table_views_2668).
        &["'in <bytesview>' requires an int or bool (a byte value) or bytes"],
    );
}

#[test]
fn set_and_heap_probe_rules_are_unchanged() {
    let src = prog("set[int64] s = {1}", "print(\"a\" in s)");
    assert_one(
        &src,
        "ZAP4021",
        "\"a\" in s",
        &["set membership expects int64, found str"],
    );
    let src = prog("heap[int64] h = heap[int64]()", "print(\"a\" in h)");
    assert_one(
        &src,
        "ZAP4021",
        "\"a\" in h",
        &["heap membership expects int64, found str"],
    );
}

// --- in: Lower cells (positive guards) ------------------------------------

#[test]
fn in_lower_cells_are_accepted() {
    for (decl, expr) in [
        ("str s = \"hello\"", "\"ell\" in s"),
        ("str s = \"hello\"", "'e' in s"),
        ("str t = \"a\"\nchar c = t[0]", "\"a\" in c"),
        ("str t = \"a\"\nchar c = t[0]", "c in c"),
        ("bytes b = b\"abc\"", "97 in b"),
        ("bytes b = b\"abc\"", "b\"bc\" in b"),
        ("bytes b = b\"abc\"\nuint8 u = uint8(97)", "u in b"),
        ("auto ba = bytearray(b\"abc\")", "97 in ba"),
        ("str s = \"hello\"\nstrview v = s.view()", "\"ell\" in v"),
        ("str s = \"hello\"\nstrview v = s.view()", "'e' in v"),
        ("str s = \"hello\"\nstrview v = s.view()", "v in v"),
        (
            "str s = \"hello\"\nstrview v = s.view()",
            "v in \"xhellox\"",
        ),
        (
            "bytes b = b\"hello\"\nbytesview v = b.view()",
            "b\"ell\" in v",
        ),
        ("list[int64] xs = [1, 2]", "1 in xs"),
        (
            "list[complex] xs = [complex(1.0, 2.0)]",
            "complex(1.0, 2.0) in xs",
        ),
        ("tuple[int64] t = tuple[int64]([1, 2])", "1 in t"),
        ("auto t = (1, \"a\", 2.0)", "1 in t"),
        ("dict[str, int64] d = {\"a\": 1}", "\"a\" in d"),
        ("set[int64] s = {1}", "1 in s"),
        ("oset[int64] s = oset[int64]()", "1 in s"),
        ("heap[int64] h = heap[int64]()", "1 in h"),
        ("deque[int64] q = deque[int64]()", "1 in q"),
        ("auto r = range(10)", "5 in r"),
        ("auto r = range(10)", "2.5 in r"),
        ("auto r = range(10)\nuint64 u = uint64(3)", "u in r"),
    ] {
        assert_ok(&prog(decl, &format!("print({expr})")));
        let not_in = expr.replacen(" in ", " not in ", 1);
        assert_ok(&prog(decl, &format!("print({not_in})")));
    }
}

#[test]
fn in_narrowed_optional_is_accepted() {
    let src = prog(
        "Optional[list[int64]] a = [1]",
        "if a is not None:\n    print(len(a), 1 in a, 2 not in a)",
    );
    assert_ok(&src);
}

#[test]
fn in_struct_protocols_are_accepted() {
    assert_ok(&with_types("Bag b = Bag([1])", "print(1 in b, 2 not in b)"));
    assert_ok(&with_types(
        "Counter3 c = Counter3(0)",
        "print(2 in c, 9 not in c)",
    ));
    assert_ok(&with_types("Shape s = Shape.Square(1.0)", "print(4 in s)"));
}

#[test]
fn in_exception_message_is_accepted() {
    let src = prog(
        "",
        "try:\n    raise ValueError(\"bad\")\nexcept ValueError as e:\n    print(\"ba\" in e, e in \"a bad day\")",
    );
    assert_ok(&src);
}

#[test]
fn in_typed_exception_message_needs_a_text_probe() {
    // An exception VALUE (#2070) is typed in sema (an `except ... as e`
    // binding of a built-in exception is not), so a probe of its message is
    // checked like a str's.
    let src = "\
@exception
struct AppError:
    str message
    int64 code
def main():
    AppError e = AppError(\"bad\", 3)
    ValueError v = ValueError(\"worse\")
    print(\"ba\" in e, \"wo\" in v, e in \"a bad day\")
    print(1 in e)
";
    assert_one(src, "ZAP4021", "1 in e", &["requires a str"]);
}

#[test]
fn in_exception_in_a_collection_is_accepted() {
    let src = prog(
        "",
        "try:\n    raise ValueError(\"bad\")\nexcept ValueError as e:\n    list[Exception] es = [e]\n    print(e in es)",
    );
    assert_ok(&src);
}

#[test]
fn in_interface_container_is_deferred() {
    // An interface value's capability needs its method set: sema defers.
    assert_ok(&with_types(
        "Sh s = Sq(1.0)",
        "list[Sh] l = [s]\nprint(len(l))",
    ));
}

#[test]
fn in_generic_body_is_deferred() {
    let src = "\
def has[T](T xs, int64 v) -> bool:
    return v in xs
def main():
    print(has([1, 2], 2))
";
    assert_ok(src);
}

#[test]
fn in_json_value_is_accepted() {
    let src = "\
import json
def main():
    auto v = json.loads(\"{\\\"a\\\": 1}\")
    print(\"a\" in v)
";
    assert_ok(src);
}

#[test]
fn in_json_value_rejects_a_non_text_probe() {
    let src = "\
import json
def main():
    auto v = json.loads(\"[1]\")
    print(1 in v)
";
    let errs = sema_errors(src);
    assert!(
        errs.iter()
            .any(|(c, m, ..)| c == "ZAP4024" && m.contains("JsonValue membership")),
        "{errs:?}"
    );
}

#[test]
fn in_chained_comparison_is_accepted() {
    assert_ok(&prog(
        "list[int64] xs = [1]",
        "print(0 < 1 in xs, 0 < 1 not in xs)",
    ));
}
