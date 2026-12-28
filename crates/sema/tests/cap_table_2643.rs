//! The capability table's slice rows — load `c[lo:hi:step]` and store
//! `xs[lo:hi:step] = ys` — as sema reads them (#2643, Discussion #2637, epic
//! #2645).
//!
//! `zapc_sema_types::cap` decides each cell from (container shape, slice form,
//! the shape of each written bound). Sema reads the cell on the source types;
//! lowering repeats it on its concrete types. These tests pin the FRONT END:
//! one test per `Reject` cell asserting its code, its location (the container
//! for a container rejection, the bound for a bound rejection) and its
//! source-level type name; positive guards for every `Lower` cell with the
//! result type each strategy produces; the fixed-tuple constant rules; and the
//! literal-`None` bound (#2661). The grid itself is pinned in
//! `crates/sema_types/src/cap/tests.rs`; the lowered code by
//! `crates/ir/tests/cap_table_2643.rs`; runtime values by the
//! `cap_slice_2643` golden.
//!
//! The converted #2621 gate probes live here now: `2624_opt_slice` (an
//! Optional container) and `2627_array_slice_float` (a float array slice
//! bound) are located sema errors instead of late lowering failures.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, u32, u32)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(
        perrs.is_empty(),
        "unexpected parse errors: {perrs:?}\n{src}"
    );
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
struct Grid:
    list[int64] xs
    def __getitem__(self, int64 i) -> int64:
        return self.xs[i]
    def __setitem__(self, int64 i, int64 v):
        self.xs[i] = v
struct Plain:
    int64 x
enum Shape:
    Circle(float64 r)
    Square(float64 s)
    def __getitem__(self, int64 i) -> float64:
        return 1.0
enum Color:
    Red
    Green
enum Indexed:
    A
    B
    def __getitem__(self, int64 i) -> int64:
        return i
interface Sh:
    def area(self) -> float64
struct Sq:
    float64 s
    def area(self) -> float64:
        return self.s
@exception
struct AppError:
    str message
def f() -> int64:
    return 1
";

fn with_types(decls: &str, body: &str) -> String {
    format!("{TYPES}{}", prog(decls, body))
}

/// Every container that lowers a slice load, with the declared type of its
/// slice (the strategy's result type).
const SLICEABLE: &[(&str, &str, &str)] = &[
    ("str s = \"héllo\"", "s", "str"),
    ("bytes s = b\"hello\"", "s", "bytes"),
    ("bytearray s = bytearray(b\"hello\")", "s", "bytearray"),
    ("list[int64] s = [1, 2, 3]", "s", "list[int64]"),
    (
        "tuple[int64] s = tuple[int64]([1, 2, 3])",
        "s",
        "tuple[int64]",
    ),
    ("str b = \"héllo\"\nstrview s = b.view()", "s", "strview"),
    (
        "bytes b = b\"hello\"\nbytesview s = b.view()",
        "s",
        "bytesview",
    ),
];

/// Every slice form over integer bounds: both bounds, one missing, both
/// missing, negative bounds, out-of-range bounds, a unit step, and a literal
/// `None` in each position (#2661).
const UNIT_FORMS: &[&str] = &[
    "[1:3]",
    "[1:]",
    "[:2]",
    "[:]",
    "[-3:-1]",
    "[-100:100]",
    "[3:1]",
    "[1:3:1]",
    "[::1]",
    "[None:2]",
    "[1:None]",
    "[None:None]",
    "[1:3:None]",
    "[None:None:None]",
    "[True:2]",
    "[int32(1):uint8(2)]",
];

/// Stepped forms: every strategy lowers them; a borrowed view's is an owned
/// copy since #2670 (its result type is pinned below).
const STEPPED_FORMS: &[&str] = &["[::2]", "[::-1]", "[3:0:-1]", "[-1::-2]", "[None::-1]"];

// --- load: positive guards (every Lower cell) --------------------------------

#[test]
fn load_every_sequence_in_every_unit_form() {
    for (decl, base, ty) in SLICEABLE {
        for form in UNIT_FORMS {
            assert_ok(&prog(
                decl,
                &format!("{ty} r = {base}{form}\nprint(len(r))"),
            ));
        }
    }
}

#[test]
fn load_every_sequence_in_every_stepped_form() {
    for (decl, base, ty) in SLICEABLE {
        // A stepped view slice copies out: `strview` -> `str`,
        // `bytesview` -> `bytes` (#2670).
        let ty = match *ty {
            "strview" => "str",
            "bytesview" => "bytes",
            t => t,
        };
        for form in STEPPED_FORMS {
            assert_ok(&prog(
                decl,
                &format!("{ty} r = {base}{form}\nprint(len(r))"),
            ));
        }
    }
}

#[test]
fn load_runtime_integer_bounds_of_every_width() {
    for (decl, base, _) in SLICEABLE {
        for bound in [
            "int64 i = 1",
            "int32 i = 1",
            "int16 i = 1",
            "int8 i = 1",
            "uint8 i = 1",
            "uint16 i = 1",
            "uint32 i = 1",
            "uint64 i = 1",
            "bool i = True",
            "Color i = Color.Green",
        ] {
            assert_ok(&with_types(
                &format!("{decl}\n{bound}"),
                &format!("print(len({base}[i:]))\nprint(len({base}[:i]))"),
            ));
        }
    }
}

#[test]
fn load_a_runtime_step_lowers_on_every_sequence() {
    for (decl, base, _) in SLICEABLE {
        assert_ok(&prog(
            &format!("{decl}\nint64 k = 0"),
            &format!("print(len({base}[::k]))"),
        ));
    }
}

#[test]
fn load_result_types_are_the_strategy_results() {
    // A str / bytes / bytearray / list / tuple[T] slice keeps its type; a view
    // slice is a view; a wrong declared type is a plain assignability error.
    for (decl, base, ty) in SLICEABLE {
        let wrong = if *ty == "str" { "int64" } else { "str" };
        let src = prog(decl, &format!("{wrong} r = {base}[1:]"));
        let errs = sema_errors(&src);
        assert_eq!(errs.len(), 1, "{errs:?}\n{src}");
        assert_eq!(errs[0].0, "ZAP4001", "{errs:?}\n{src}");
    }
    assert_ok(&prog("list[str] xs = [\"a\"]", "list[str] ys = xs[1:]"));
}

#[test]
fn load_array_slice_is_a_rank_preserving_view() {
    assert_ok(&prog(
        "auto a = array[f64]([1.0, 2.0, 3.0])",
        "auto v = a[1:]\nprint(v.ndim)\nprint(len(a[::-1]))\nprint(len(a[None:2]))",
    ));
    assert_ok(&prog(
        "auto m = array[i64]([[1, 2], [3, 4]])",
        "print(m[1:].ndim)\nprint(m[::-1][0, 1])",
    ));
    for form in UNIT_FORMS.iter().chain(STEPPED_FORMS) {
        assert_ok(&prog(
            "auto a = array[f64]([1.0, 2.0, 3.0])",
            &format!("print(len(a{form}))"),
        ));
    }
}

#[test]
fn load_slice_of_a_slice_and_of_a_literal() {
    assert_ok(&prog(
        "str s = \"héllo\"\nstrview v = s.view()",
        "print(s[1:][::-1])\nprint(v[1:][1:].to_str())\nprint(\"abc\"[1:])\nprint([1, 2, 3][::2])",
    ));
}

#[test]
fn load_generic_and_dynamic_containers() {
    // A `list[T]` is still a list; a bare type variable and an interface value
    // have no sema-time answer (Defer), as before the table.
    assert_ok(&format!(
        "{TYPES}def tail[T](list[T] xs) -> list[T]:\n    return xs[1:]\n\
         def main():\n    print(tail([1, 2]))\n"
    ));
    assert_ok(&format!(
        "{TYPES}def cut[T](T xs) -> T:\n    auto r = xs[1:]\n    return xs\n\
         def main():\n    print(cut([1, 2]))\n"
    ));
    assert_ok(&with_types("Sh s = Sq(1.0)", "auto r = s[1:]"));
}

// --- load: fixed tuples (TupleStatic) ----------------------------------------

#[test]
fn tuple_slice_types_the_selected_fields() {
    let decl = "tuple[int64, str, float64, bool] t = (1, \"a\", 2.0, True)";
    for (form, ty) in [
        ("[1:3]", "tuple[str, float64]"),
        ("[::-1]", "tuple[bool, float64, str, int64]"),
        ("[::2]", "tuple[int64, float64]"),
        ("[-2:]", "tuple[float64, bool]"),
        ("[:1]", "tuple[int64]"),
        ("[5:]", "tuple[]"),
        ("[None:None:-2]", "tuple[bool, str]"),
        ("[3:0:-1]", "tuple[bool, float64, str]"),
        ("[-100:100]", "tuple[int64, str, float64, bool]"),
        ("[+1:2]", "tuple[str]"),
        ("[1:3:1]", "tuple[str, float64]"),
    ] {
        // `auto` takes the result; a field read proves the element types.
        assert_ok(&prog(decl, &format!("auto r = t{form}\nprint(len(r))")));
        // A declared fixed tuple of two or more fields names the result type
        // exactly (`tuple[T]` alone is the variadic tuple, `tuple[]` is not
        // a type annotation).
        if ty.contains(", ") {
            assert_ok(&prog(decl, &format!("{ty} r = t{form}")));
        }
    }
    assert_ok(&prog(
        decl,
        "auto r = t[1:3]\nstr a = r[0]\nfloat64 b = r[1]",
    ));
    assert_ok(&prog(
        decl,
        "auto r = t[::-1]\nbool a = r[0]\nint64 b = r[3]",
    ));
    // The selected field types are exact: reading a field as the wrong type
    // is an assignability error.
    let src = prog(decl, "auto r = t[1:3]\nint64 a = r[0]");
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "ZAP4001", "{errs:?}");
    // Out of range after the slice: the result's arity is the kept count.
    let src = prog(decl, "auto r = t[1:3]\nprint(r[2])");
    assert_one(&src, "ZAP4050", "r[2]", &["out of range", "2-element"]);
}

#[test]
fn tuple_slice_bounds_must_be_constants() {
    let decl = "tuple[int64, str] t = (1, \"a\")\nint64 k = 1";
    for (form, at) in [
        ("[k:]", "k"),
        ("[:k]", "k"),
        ("[::k]", "k"),
        ("[0:len(t)]", "len(t)"),
    ] {
        let src = prog(decl, &format!("print(t{form})"));
        assert_one(&src, "ZAP4051", at, &["compile-time-constant"]);
    }
    // `True` is an integer bound elsewhere, but not a constant integer
    // literal: a tuple slice needs a literal.
    let src = prog(decl, "print(t[True:])");
    assert_one(&src, "ZAP4051", "True", &["compile-time-constant"]);
}

#[test]
fn tuple_slice_zero_step_is_a_compile_error() {
    let src = prog("tuple[int64, str] t = (1, \"a\")", "print(t[::0])");
    assert_one(&src, "ZAP4024", "0", &["slice step cannot be zero"]);
    let src = prog("tuple[int64, str] t = (1, \"a\")", "print(t[1:2:-0])");
    assert_one(&src, "ZAP4024", "-0", &["slice step cannot be zero"]);
}

#[test]
fn tuple_slice_non_integer_bound_is_the_bound_rule_first() {
    let src = prog("tuple[int64, str] t = (1, \"a\")", "print(t[0.5:])");
    assert_one(&src, "ZAP4024", "0.5", &["slice indices must be integers"]);
}

// --- load: container Reject cells --------------------------------------------

#[test]
fn load_optional_container_is_zap4102_at_the_container() {
    // Converted probe tests/sema_lower/2624_opt_slice.zap (#2624).
    let src = prog("Optional[str] opt = \"abc\"", "print(opt[1:])");
    assert_one(
        &src,
        "ZAP4102",
        "opt",
        &["Optional[str]", "unwrap it first", "slice"],
    );
}

#[test]
fn load_optional_of_every_sliceable_is_zap4102() {
    for (decl, ty) in [
        ("Optional[str] opt = \"a\"", "Optional[str]"),
        ("Optional[bytes] opt = b\"a\"", "Optional[bytes]"),
        ("Optional[list[int64]] opt = [1]", "Optional[list[int64]]"),
        (
            "Optional[tuple[int64]] opt = tuple[int64]([1])",
            "Optional[tuple[int64]]",
        ),
        ("Optional[Grid] opt = Grid([1])", "Optional[Grid]"),
    ] {
        for form in ["[1:]", "[::-1]", "[None:None]"] {
            let src = with_types(decl, &format!("print(opt{form})"));
            assert_one(&src, "ZAP4102", "opt", &[ty, "possibly-None"]);
        }
    }
}

#[test]
fn load_narrowed_optional_slices() {
    assert_ok(&prog(
        "Optional[str] opt = \"abc\"",
        "if opt is not None:\n    print(opt[1:])",
    ));
}

#[test]
fn load_struct_is_zap4071_with_or_without_getitem() {
    // No slice object can be passed to `__getitem__` yet (#1391).
    for (decl, base, ty) in [
        ("Plain p = Plain(1)", "p", "Plain"),
        ("Grid g = Grid([1])", "g", "Grid"),
        ("Shape c = Shape.Circle(1.0)", "c", "Shape"),
    ] {
        let src = with_types(decl, &format!("print({base}[1:])"));
        assert_one(
            &src,
            "ZAP4071",
            base,
            &[ty, "does not support slicing", "#1391"],
        );
    }
}

#[test]
fn load_exception_is_zap4071() {
    let src = with_types("AppError err = AppError(\"bad\")", "print(err[1:])");
    assert_one(
        &src,
        "ZAP4071",
        "err",
        &["AppError", "does not support slicing"],
    );
}

#[test]
fn load_range_is_not_supported_yet() {
    let src = prog("auto rg = range(10)", "print(rg[1:3])");
    assert_one(
        &src,
        "ZAP4024",
        "rg",
        &["range", "not supported yet", "#2662"],
    );
}

#[test]
fn load_non_sequences_are_zap4024() {
    for (decl, base, ty) in [
        ("dict[str, int64] d = {\"a\": 1}", "d", "dict[str, int64]"),
        ("set[int64] st = {1}", "st", "set[int64]"),
        ("oset[int64] st = oset[int64]()", "st", "oset[int64]"),
        ("heap[int64] hp = heap[int64]()", "hp", "heap[int64]"),
        ("deque[int64] q = deque[int64]([1])", "q", "deque[int64]"),
        ("int64 n = 1", "n", "int64"),
        ("float64 x = 1.0", "x", "float64"),
        ("bool bb = True", "bb", "bool"),
        ("char ch = \"a\"[0]", "ch", "char"),
        ("Color cc = Color.Red", "cc", "Color"),
        ("Indexed ix = Indexed.A", "ix", "Indexed"),
        ("auto g = f", "g", "fn"),
        ("auto ch = channel[int64]()", "ch", "chan"),
    ] {
        for form in ["[1:]", "[::2]"] {
            let src = with_types(decl, &format!("print({base}{form})"));
            assert_one(&src, "ZAP4024", base, &[ty, "cannot be sliced"]);
        }
    }
}

#[test]
fn load_stepped_view_is_an_owned_copy() {
    // Rejected until #2670; now a copy of the window's selected elements.
    for (decl, owned) in [
        ("str b = \"abc\"\nstrview vw = b.view()", "str"),
        ("bytes b = b\"abc\"\nbytesview vw = b.view()", "bytes"),
    ] {
        for form in STEPPED_FORMS {
            assert_ok(&prog(decl, &format!("{owned} r = vw{form}")));
        }
        assert_ok(&prog(
            &format!("{decl}\nint64 k = 1"),
            &format!("{owned} r = vw[::k]"),
        ));
    }
}

#[test]
fn opaque_handles_keep_their_slice_message() {
    // The `Handle` cell; sema renders it per handle family (ZAP4024 at the
    // whole slice), as before the table.
    for stmt in ["auto b = h[0:1]", "auto b = h[::-1]"] {
        let src = format!("import zlib\ndef f(zlib.CompressHandle h):\n    {stmt}\n");
        let errs = sema_errors(&src);
        assert_eq!(errs.len(), 1, "{errs:?}\n{src}");
        assert_eq!(errs[0].0, "ZAP4024", "{errs:?}");
        assert!(errs[0].1.contains("handle cannot be sliced"), "{errs:?}");
    }
}

// --- load: bound Reject cells ------------------------------------------------

#[test]
fn load_non_integer_bound_is_zap4024_at_the_bound() {
    // Converted probe tests/sema_lower/2627_array_slice_float.zap (#2627),
    // and #2660 for the other sequences.
    let containers = [
        ("str s = \"abc\"", "s"),
        ("bytes s = b\"abc\"", "s"),
        ("bytearray s = bytearray(b\"abc\")", "s"),
        ("list[int64] s = [1, 2]", "s"),
        ("tuple[int64] s = tuple[int64]([1, 2])", "s"),
        ("auto s = array[f64]([1.0, 2.0])", "s"),
        ("str b = \"abc\"\nstrview s = b.view()", "s"),
        ("bytes b = b\"abc\"\nbytesview s = b.view()", "s"),
    ];
    let bounds = [
        ("float64 bad = 0.5", "float64"),
        ("float32 bad = float32(0.5)", "float32"),
        ("str bad = \"1\"", "str"),
        ("char bad = \"1\"[0]", "char"),
        ("bigint bad = bigint(1)", "bigint"),
        ("Optional[int64] bad = 1", "Optional[int64]"),
        ("list[int64] bad = [1]", "list[int64]"),
        ("Plain bad = Plain(1)", "Plain"),
        ("auto bad = array[i64]([1])", "array"),
    ];
    for (cdecl, base) in containers {
        for (bdecl, bty) in bounds {
            // Each bound position; the step only where the strategy takes
            // a step (a stepped view is rejected at the container first).
            let view = cdecl.contains("view");
            let mut forms = vec!["[bad:]", "[:bad]", "[1:bad]"];
            if !view {
                forms.push("[::bad]");
            }
            for form in forms {
                let src = with_types(
                    &format!("{cdecl}\n{bdecl}"),
                    &format!("print({base}{form})"),
                );
                assert_one(
                    &src,
                    "ZAP4024",
                    "bad",
                    &["slice indices must be integers or None", bty],
                );
            }
        }
    }
}

#[test]
fn load_literal_non_integer_bounds() {
    let src = prog("auto a = array[f64]([1.0, 2.0])", "print(a[0.5:])");
    assert_one(
        &src,
        "ZAP4024",
        "0.5",
        &["slice indices must be integers", "float"],
    );
    let src = prog("str s = \"abc\"", "print(s[0.5:2])");
    assert_one(&src, "ZAP4024", "0.5", &["float"]);
    let src = prog("str s = \"abc\"", "print(s[\"a\":])");
    assert_one(&src, "ZAP4024", "\"a\"", &["str"]);
    let src = prog("list[int64] xs = [1]", "print(xs[(1, 2):])");
    assert_one(&src, "ZAP4024", "(1, 2)", &["slice indices"]);
}

#[test]
fn only_the_first_bad_bound_is_reported() {
    let src = prog("str s = \"abc\"", "print(s[0.5:\"x\"])");
    assert_one(&src, "ZAP4024", "0.5", &["float"]);
}

#[test]
fn dynamic_bounds_are_accepted() {
    // An earlier error / `py` / a type variable is decided after
    // specialization.
    assert_ok(&format!(
        "{TYPES}def cut[T](list[int64] xs, T k) -> list[int64]:\n    return xs[k:]\n\
         def main():\n    print(cut([1, 2], 1))\n"
    ));
}

// --- store -------------------------------------------------------------------

#[test]
fn store_list_in_every_form() {
    for form in UNIT_FORMS.iter().chain(STEPPED_FORMS) {
        assert_ok(&prog(
            "list[int64] xs = [1, 2, 3]",
            &format!("xs{form} = [4, 5]"),
        ));
    }
    assert_ok(&prog(
        "list[int64] xs = [1, 2, 3]\nint64 i = 1",
        "xs[i:] = []",
    ));
    assert_ok(&prog("list[float64] xs = [1.0]", "xs[1:] = [2, 3]"));
}

#[test]
fn store_value_must_be_a_list_of_the_target_type() {
    let src = prog("list[int64] xs = [1, 2, 3]", "xs[1:] = [\"a\"]");
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "ZAP4001", "{errs:?}");
}

#[test]
fn store_non_integer_bound_is_zap4024_at_the_bound() {
    for form in ["[bad:]", "[:bad]", "[::bad]"] {
        let src = prog(
            "list[int64] xs = [1, 2, 3]\nfloat64 bad = 0.5",
            &format!("xs{form} = [1]"),
        );
        assert_one(&src, "ZAP4024", "bad", &["slice indices", "float64"]);
    }
}

#[test]
fn store_immutable_sequences_are_rejected() {
    for (decl, base, ty) in [
        ("str s = \"abc\"", "s", "str"),
        ("bytes s = b\"abc\"", "s", "bytes"),
        ("tuple[int64] s = tuple[int64]([1, 2])", "s", "tuple[int64]"),
        ("tuple[int64, str] s = (1, \"a\")", "s", "(int64, str)"),
        ("auto s = range(5)", "s", "range"),
        ("str b = \"abc\"\nstrview s = b.view()", "s", "strview"),
        (
            "bytes b = b\"abc\"\nbytesview s = b.view()",
            "s",
            "bytesview",
        ),
    ] {
        let src = prog(decl, &format!("{base}[0:1] = [1]"));
        assert_one(
            &src,
            "ZAP4024",
            base,
            &[ty, "immutable", "slice assignment"],
        );
    }
}

#[test]
fn store_not_yet_and_unsupported_shapes() {
    for (decl, base, ty, needle) in [
        (
            "bytearray ba = bytearray(b\"abc\")",
            "ba",
            "bytearray",
            "not supported yet",
        ),
        (
            "auto arr = array[f64]([1.0, 2.0])",
            "arr",
            "array",
            "not supported yet",
        ),
        (
            "deque[int64] q = deque[int64]([1])",
            "q",
            "deque[int64]",
            "does not support slice assignment",
        ),
        (
            "dict[int64, int64] d = {1: 1}",
            "d",
            "dict[int64, int64]",
            "does not support slice assignment",
        ),
        (
            "int64 n = 1",
            "n",
            "int64",
            "does not support slice assignment",
        ),
    ] {
        let src = prog(decl, &format!("{base}[0:1] = [1]"));
        assert_one(&src, "ZAP4024", base, &[ty, needle]);
    }
}

#[test]
fn store_optional_and_struct_are_rejected() {
    let src = prog("Optional[list[int64]] opt = [1]", "opt[0:1] = [2]");
    assert_one(&src, "ZAP4102", "opt", &["Optional[list[int64]]", "unwrap"]);
    let src = with_types("Grid g = Grid([1])", "g[0:1] = [2]");
    assert_one(&src, "ZAP4071", "g", &["Grid", "does not support slicing"]);
}

#[test]
fn chained_and_aug_slice_targets_keep_their_rows() {
    // A slice aug-assignment keeps the load row (#2628 tracks the store).
    // A chained slice target reads no row in sema today.
    let src = prog("str s = \"abc\"", "s[0:1] += \"x\"");
    let errs = sema_errors(&src);
    assert!(
        errs.iter().all(|e| !e.1.contains("immutable")),
        "slice aug-assign is #2628, not the store cell: {errs:?}"
    );
}
