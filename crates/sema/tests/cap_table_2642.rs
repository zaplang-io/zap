//! The capability table's subscript rows — load `c[i]`, store `c[i] = v`
//! (and the write of `c[i] OP= v`), and `del c[i]` — as sema reads them
//! (#2642, Discussion #2637, epic #2645).
//!
//! `zapc_sema_types::cap` decides each cell from (container shape, index
//! shape). Sema reads the cell on the source types; lowering repeats it on its
//! concrete types. These tests pin the FRONT END: one test per `Reject` cell
//! asserting its code, its location (the container for a container rejection,
//! the index for an index rejection) and its source-level type name, and
//! positive guards for every `Lower` cell. The grid itself is pinned in
//! `crates/sema_types/src/cap/tests.rs`; the lowered code by
//! `crates/ir/tests/cap_table_2642.rs`; runtime values by the
//! `cap_subscript_2642` golden.
//!
//! The converted #2621 gate probes live here now: `2624_opt_index`,
//! `2624_opt_idx_dict`, `2624_opt_setidx` (Optional containers),
//! `2627_array_idx_str` (a `str` array index), `2627_array_setidx_str` and
//! `2622_ba_set_str` (a non-numeric value stored into an array / bytearray
//! element) and `2622_aug_index_no_setitem` (`+=` on a type without
//! `__setitem__`) are located sema errors instead of late lowering failures.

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
    def __delitem__(self, int64 i):
        self.xs.pop(i)
struct Reader:
    def __getitem__(self, int64 key) -> int64:
        return key
struct Writer:
    list[int64] xs
    def __setitem__(self, int64 i, int64 v):
        self.xs[i] = v
struct Eraser:
    list[int64] xs
    def __delitem__(self, int64 i):
        self.xs.pop(i)
struct Plain:
    int64 x
struct Box[T]:
    list[T] xs
    def __getitem__(self, int64 i) -> T:
        return self.xs[i]
    def __setitem__(self, int64 i, T v):
        self.xs[i] = v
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

// --- load: positive guards (every Lower cell) --------------------------------

#[test]
fn load_lower_cells_are_accepted() {
    for (decl, expr) in [
        ("list[int64] xs = [1, 2]", "xs[0]"),
        ("list[int64] xs = [1, 2]", "xs[-1]"),
        ("tuple[int64] t = tuple[int64]([1, 2])", "t[1]"),
        ("tuple[int64] t = tuple[int64]([1, 2])", "t[-1]"),
        ("deque[int64] q = deque[int64]([1, 2])", "q[0]"),
        ("dict[str, int64] d = {\"a\": 1}", "d[\"a\"]"),
        ("dict[int64, str] d = {1: \"a\"}", "d[1]"),
        ("str s = \"abc\"", "s[0]"),
        ("str s = \"abc\"", "s[-1]"),
        ("bytes b = b\"ab\"", "b[1]"),
        ("auto ba = bytearray(b\"ab\")", "ba[0]"),
        ("auto r = range(5)", "r[2]"),
        ("auto a = array[f64]([1.0, 2.0])", "a[0]"),
        ("auto t = (1, \"a\")", "t[1]"),
        ("Grid g = Grid([1])", "g[0]"),
        ("Reader rd = Reader()", "rd[3]"),
        ("Box[str] bx = Box[str]([\"a\"])", "bx[0]"),
        ("Shape sh = Shape.Circle(1.0)", "sh[0]"),
    ] {
        assert_ok(&with_types(decl, &format!("print({expr})")));
    }
}

#[test]
fn load_integer_index_kinds_are_accepted() {
    // Every integer width, `bool`, an untyped literal and a tier-1 enum (an
    // unboxed integer, #2190) is an integer position.
    for idx in [
        "0",
        "int64(0)",
        "int32(0)",
        "int16(0)",
        "int8(0)",
        "uint8(0)",
        "uint16(0)",
        "uint32(0)",
        "uint64(0)",
        "usize(0)",
        "False",
        "Color.Red",
    ] {
        for (decl, base) in [
            ("list[int64] xs = [1, 2]", "xs"),
            ("str s = \"ab\"", "s"),
            ("bytes b = b\"ab\"", "b"),
            ("auto ba = bytearray(b\"ab\")", "ba"),
            ("deque[int64] q = deque[int64]([1])", "q"),
            ("auto r = range(3)", "r"),
            ("tuple[int64] t = tuple[int64]([1])", "t"),
        ] {
            assert_ok(&with_types(decl, &format!("print({base}[{idx}])")));
        }
    }
}

#[test]
fn load_array_mask_gather_and_axes_are_accepted() {
    assert_ok(&prog(
        "auto a = array[f64]([1.0, 2.0, 3.0])\nauto m = array[i64]([[1, 2], [3, 4]])",
        "print(a[a > 1.5])\nprint(a[array[i64]([0, 2])])\nprint(m[1, 0])\nprint(m[0])",
    ));
}

#[test]
fn load_result_types_are_pinned() {
    // The element type a load yields is what an assignment checks.
    let src = prog(
        "list[str] xs = [\"a\"]\nstr s = \"ab\"\nbytes b = b\"ab\"\nauto r = range(3)\n\
         dict[str, float64] d = {\"a\": 1.0}\ntuple[bool] t = tuple[bool]([True])",
        "str x1 = xs[0]\nchar x2 = s[0]\nint64 x3 = b[0]\nint64 x4 = r[0]\n\
         float64 x5 = d[\"a\"]\nbool x6 = t[0]\nint64 bad = xs[0]",
    );
    assert_one(&src, "ZAP4001", "xs[0]", &["str"]);
}

#[test]
fn load_narrowed_optional_is_accepted() {
    assert_ok(&prog(
        "Optional[list[int64]] a = [1]\nOptional[dict[str, int64]] d = {\"a\": 1}",
        "if a is not None:\n    print(a[0])\nif d is not None:\n    print(d[\"a\"])",
    ));
}

#[test]
fn load_json_value_is_accepted() {
    assert_ok(
        "import json\ndef main():\n    JsonValue j = json.loads(\"[1, {\\\"a\\\": 2}]\")\n    print(j[0], j[1][\"a\"])\n",
    );
}

#[test]
fn load_json_value_keeps_its_index_rule() {
    let src =
        "import json\ndef main():\n    JsonValue j = json.loads(\"[1]\")\n    print(j[1.5])\n";
    assert_one(
        src,
        "ZAP4024",
        "j[1.5]",
        &["JsonValue indexing expects str"],
    );
}

#[test]
fn load_counter_with_optional_key_is_accepted() {
    // A bare `K` probes a `Counter[Optional[K]]` (#2496).
    assert_ok(
        "import collections\ndef main():\n    auto c = collections.Counter[Optional[int64]]()\n    print(c[2])\n",
    );
}

#[test]
fn load_generic_and_dynamic_containers_defer() {
    // A type variable and an interface value have no sema-time answer.
    assert_ok(&format!(
        "{TYPES}def first[T](list[T] xs) -> T:\n    return xs[0]\n\
         def main():\n    print(first([1, 2]))\n"
    ));
}

#[test]
fn load_tier1_enum_declaring_getitem_is_left_to_lowering() {
    // Whether a tier-1 enum's dunder takes effect is #2639's decision.
    assert_ok(&with_types("Indexed e = Indexed.A", "print(e[0])"));
}

#[test]
fn load_tuple_keeps_its_constant_index_rules() {
    let oob = prog("auto t = (1, 2)", "print(t[5])");
    assert_one(&oob, "ZAP4050", "t[5]", &["out of range"]);
    let dynamic = prog("auto t = (1, 2)\nint64 i = 0", "print(t[i])");
    assert_one(&dynamic, "ZAP4051", "t[i]", &["compile-time-constant"]);
}

// --- load: Reject cells -----------------------------------------------------

#[test]
fn load_optional_container_is_zap4102_at_the_container() {
    // Converted probe tests/sema_lower/2624_opt_index.zap (#2624).
    let src = prog("Optional[list[int64]] a = [1]", "print(a[0])");
    assert_one(
        &src,
        "ZAP4102",
        "a",
        &["Optional[list[int64]]", "unwrap it first"],
    );
}

#[test]
fn load_optional_dict_is_zap4102() {
    // Converted probe tests/sema_lower/2624_opt_idx_dict.zap (#2624).
    let src = prog(
        "Optional[dict[str, int64]] d = {\"a\": 1}",
        "print(d[\"a\"])",
    );
    assert_one(&src, "ZAP4102", "d", &["Optional[dict[str, int64]]"]);
}

#[test]
fn load_optional_of_every_container_is_zap4102() {
    for (decl, base) in [
        ("Optional[str] s = \"a\"", "s"),
        ("Optional[bytes] b = b\"a\"", "b"),
        ("Optional[deque[int64]] q = deque[int64]()", "q"),
        ("Optional[tuple[int64]] t = tuple[int64]([1])", "t"),
        ("Optional[Grid] g = Grid([1])", "g"),
    ] {
        let src = with_types(decl, &format!("print({base}[0])"));
        assert_one(&src, "ZAP4102", base, &["possibly-None"]);
    }
}

#[test]
fn load_struct_without_getitem_is_zap4071() {
    for (decl, base, ty) in [
        ("Plain p = Plain(1)", "p", "Plain"),
        ("Writer w = Writer([1])", "w", "Writer"),
        ("Eraser e = Eraser([1])", "e", "Eraser"),
    ] {
        let src = with_types(decl, &format!("print({base}[0])"));
        assert_one(&src, "ZAP4071", base, &[ty, "__getitem__"]);
    }
}

#[test]
fn load_typed_exception_without_getitem_is_zap4071() {
    let src = with_types("AppError e = AppError(\"bad\")", "print(e[0])");
    assert_one(&src, "ZAP4071", "e", &["AppError", "__getitem__"]);
}

#[test]
fn load_non_subscriptable_shapes_are_zap4024() {
    for (decl, base, ty) in [
        ("set[int64] s = {1}", "s", "set[int64]"),
        ("oset[int64] s = oset[int64]()", "s", "oset[int64]"),
        ("heap[int64] h = heap[int64]()", "h", "heap[int64]"),
        ("int64 n = 1", "n", "int64"),
        ("float64 x = 1.0", "x", "float64"),
        ("bool b = True", "b", "bool"),
        ("char c = \"a\"[0]", "c", "char"),
        ("Color c = Color.Red", "c", "Color"),
        ("auto g = f", "g", "fn"),
        ("auto ch = channel[int64]()", "ch", "chan"),
    ] {
        let src = with_types(decl, &format!("print({base}[0])"));
        assert_one(&src, "ZAP4024", base, &[ty, "not subscriptable"]);
    }
}

#[test]
fn load_views_index_their_window() {
    // Reading "field 0" of a view's layout was a silent miscompile (#2642):
    // `v[0]` printed the whole backing string. Since #2668 a view indexes its
    // window like its owning type (cap_table_views_2668 covers it in full).
    assert_ok(&prog(
        "str s = \"abc\"\nstrview v = s.view()",
        "char c = v[0]",
    ));
    assert_ok(&prog(
        "bytes b = b\"abc\"\nbytesview v = b.view()",
        "int64 x = v[0]",
    ));
}

#[test]
fn opaque_handles_keep_their_message_for_every_row() {
    // The `Handle` cell rejects every row; sema renders it per handle family
    // (ZAP4024 at the whole subscript), as before the table.
    for stmt in ["auto b = h[0]", "h[0] = 1", "del h[0]", "h[0] += 1"] {
        let src = format!("import zlib\ndef f(zlib.CompressHandle h):\n    {stmt}\n");
        let errs = sema_errors(&src);
        assert_eq!(errs.len(), 1, "{errs:?}\n{src}");
        assert_eq!(errs[0].0, "ZAP4024", "{errs:?}");
        assert!(errs[0].1.contains("handle cannot be indexed"), "{errs:?}");
    }
}

// --- load: index Reject cells -----------------------------------------------

#[test]
fn load_non_integer_index_is_zap4024_at_the_index() {
    for (decl, base) in [
        ("list[int64] xs = [1]", "xs"),
        ("tuple[int64] t = tuple[int64]([1])", "t"),
        ("deque[int64] q = deque[int64]([1])", "q"),
        ("str s = \"ab\"", "s"),
        ("bytes b = b\"ab\"", "b"),
        ("auto ba = bytearray(b\"ab\")", "ba"),
        ("auto r = range(3)", "r"),
    ] {
        for (decl2, idx, ty) in [
            ("", "\"k\"", "str"),
            ("", "1.5", "float"),
            ("float64 fx = 1.0", "fx", "float64"),
            ("char ch = \"a\"[0]", "ch", "char"),
            ("bigint big = bigint(0)", "big", "bigint"),
            ("Optional[int64] oi = 1", "oi", "Optional[int64]"),
            ("Plain pl = Plain(1)", "pl", "Plain"),
        ] {
            let decls = if decl2.is_empty() {
                decl.to_string()
            } else {
                format!("{decl}\n{decl2}")
            };
            let src = with_types(&decls, &format!("print({base}[{idx}])"));
            assert_one(
                &src,
                "ZAP4024",
                idx,
                &["indices must be integers", &format!("not {ty}")],
            );
        }
    }
}

#[test]
fn load_list_with_an_array_or_axes_index_is_zap4024() {
    let mask = prog(
        "list[int64] xs = [1]\nauto a = array[i64]([0])",
        "print(xs[a])",
    );
    assert_one(&mask, "ZAP4024", "a", &["indices must be integers"]);
}

#[test]
fn load_array_with_a_str_index_is_zap4024() {
    // Converted probe tests/sema_lower/2627_array_idx_str.zap (#2627).
    let src = prog("auto a = array[f64]([1.0, 2.0])", "print(a[\"x\"])");
    assert_one(
        &src,
        "ZAP4024",
        "\"x\"",
        &["array indices must be integers", "not str"],
    );
}

// --- store: positive guards ---------------------------------------------------

#[test]
fn store_lower_cells_are_accepted() {
    for (decl, stmt) in [
        ("list[int64] xs = [1, 2]", "xs[0] = 5"),
        ("list[int64] xs = [1, 2]", "xs[-1] = 5"),
        ("deque[int64] q = deque[int64]([1])", "q[0] = 5"),
        ("dict[str, int64] d = {}", "d[\"a\"] = 1"),
        ("auto ba = bytearray(b\"ab\")", "ba[0] = 65"),
        ("auto a = array[f64]([1.0, 2.0])", "a[0] = 5"),
        ("auto a = array[f64]([1.0, 2.0])", "a[1] = 2.5"),
        ("auto a = array[f64]([1.0, 2.0])", "a[a > 1.0] = 0.0"),
        ("auto m = array[i64]([[1, 2], [3, 4]])", "m[1, 1] = 9"),
        ("Grid g = Grid([1])", "g[0] = 5"),
        ("Box[str] bx = Box[str]([\"a\"])", "bx[0] = \"z\""),
    ] {
        assert_ok(&with_types(decl, stmt));
    }
}

#[test]
fn store_only_struct_is_accepted() {
    // A type with `__setitem__` and no `__getitem__` is writable (D-0047):
    // the store reads the store row, not the load row (#2642).
    assert_ok(&with_types("Writer w = Writer([1])", "w[0] = 5\nw[0] = 6"));
}

#[test]
fn store_only_struct_checks_the_value_against_setitem() {
    // The element type of a store-only type is its `__setitem__` value
    // parameter; a callable mismatch against it is reported at the value.
    assert_ok(&with_types("Writer w = Writer([1])", "w[0] = 1"));
}

#[test]
fn store_chained_targets_use_the_store_row() {
    assert_ok(&with_types(
        "list[int64] xs = [1, 2]\nWriter w = Writer([1])\nauto ba = bytearray(b\"ab\")",
        "xs[0] = w[0] = 5\nba[0] = ba[1] = 65",
    ));
    let src = with_types(
        "str s = \"ab\"\nlist[str] xs = [\"a\"]",
        "xs[0] = s[0] = \"c\"",
    );
    assert_one(&src, "ZAP4024", "s", &["immutable"]);
}

#[test]
fn store_narrowed_optional_is_accepted() {
    assert_ok(&prog(
        "Optional[list[int64]] a = [1]",
        "if a is not None:\n    a[0] = 3",
    ));
}

// --- store: Reject cells ----------------------------------------------------

#[test]
fn store_optional_container_is_zap4102() {
    // Converted probe tests/sema_lower/2624_opt_setidx.zap (#2624).
    let src = prog("Optional[list[int64]] a = [1]", "a[0] = 2");
    assert_one(&src, "ZAP4102", "a", &["Optional[list[int64]]"]);
}

#[test]
fn store_immutable_sequences_are_zap4024() {
    for (decl, stmt, base, ty) in [
        ("str s = \"ab\"", "s[0] = \"c\"", "s", "str"),
        ("bytes b = b\"ab\"", "b[0] = 1", "b", "bytes"),
        ("auto t = (1, 2)", "t[0] = 3", "t", "(int64, int64)"),
        (
            "tuple[int64] t = tuple[int64]([1])",
            "t[0] = 3",
            "t",
            "tuple[int64]",
        ),
        ("auto r = range(3)", "r[0] = 1", "r", "range"),
        (
            "str s0 = \"ab\"\nstrview v = s0.view()",
            "v[0] = \"c\"",
            "v",
            "strview",
        ),
    ] {
        let src = with_types(decl, stmt);
        assert_one(&src, "ZAP4024", base, &[ty, "immutable"]);
    }
}

#[test]
fn store_unsupported_shapes_are_zap4024() {
    for (decl, base, ty) in [
        ("set[int64] s = {1}", "s", "set[int64]"),
        ("heap[int64] h = heap[int64]()", "h", "heap[int64]"),
        ("int64 n = 1", "n", "int64"),
        ("Color c = Color.Red", "c", "Color"),
    ] {
        let src = with_types(decl, &format!("{base}[0] = 1"));
        assert_one(
            &src,
            "ZAP4024",
            base,
            &[ty, "does not support item assignment"],
        );
    }
}

#[test]
fn store_struct_without_setitem_is_zap4071() {
    for (decl, base, ty) in [
        ("Plain p = Plain(1)", "p", "Plain"),
        ("Reader rd = Reader()", "rd", "Reader"),
        ("Eraser e = Eraser([1])", "e", "Eraser"),
        ("Shape sh = Shape.Circle(1.0)", "sh", "Shape"),
    ] {
        let src = with_types(decl, &format!("{base}[0] = 1"));
        assert_one(&src, "ZAP4071", base, &[ty, "__setitem__"]);
    }
}

#[test]
fn store_json_value_is_zap4071() {
    // `JsonValue` has no `__setitem__`: the write failed late in lowering.
    let src = "import json\ndef main():\n    JsonValue doc = json.loads(\"{}\")\n    auto one = json.loads(\"1\")\n    doc[\"k\"] = one\n";
    assert_one(src, "ZAP4071", "doc", &["JsonValue", "__setitem__"]);
}

#[test]
fn store_non_integer_index_is_zap4024() {
    for (decl, base) in [
        ("list[int64] xs = [1]", "xs"),
        ("deque[int64] q = deque[int64]([1])", "q"),
        ("auto ba = bytearray(b\"ab\")", "ba"),
    ] {
        let src = prog(decl, &format!("{base}[\"k\"] = 1"));
        assert_one(
            &src,
            "ZAP4024",
            "\"k\"",
            &["indices must be integers", "not str"],
        );
    }
    let arr = prog("auto a = array[f64]([1.0])", "a[\"k\"] = 1.0");
    assert_one(
        &arr,
        "ZAP4024",
        "\"k\"",
        &["array indices must be integers"],
    );
}

#[test]
fn store_value_into_bytearray_must_be_an_int() {
    // Converted probe tests/sema_lower/2622_ba_set_str.zap (#2622).
    let src = prog("bytearray b = bytearray(b\"ab\")", "b[0] = \"a\"");
    assert_one(&src, "ZAP4001", "\"a\"", &["bytearray", "int byte value"]);
    for ok in ["b[0] = 65", "b[0] = True", "b[0] = uint8(1)"] {
        assert_ok(&prog("bytearray b = bytearray(b\"ab\")", ok));
    }
    let float = prog("bytearray b = bytearray(b\"ab\")", "b[0] = 1.5");
    assert_one(&float, "ZAP4001", "1.5", &["int byte value"]);
}

#[test]
fn store_value_into_array_element_must_be_numeric() {
    // Converted probe tests/sema_lower/2627_array_setidx_str.zap (#2627).
    let src = prog("auto a = array[f64]([1.0, 2.0])", "a[0] = \"x\"");
    assert_one(&src, "ZAP4001", "\"x\"", &["array[f64]", "numeric scalar"]);
    // A whole-row store keeps its own handling (not a scalar slot).
    assert_ok(&prog(
        "auto a = array[f64]([1.0, 2.0])",
        "a[0] = 1\na[1] = 2.5",
    ));
}

// --- augmented assignment: load + store -------------------------------------

#[test]
fn aug_assign_needs_both_cells() {
    for (decl, stmt) in [
        ("list[int64] xs = [1]", "xs[0] += 1"),
        ("dict[str, int64] d = {\"a\": 1}", "d[\"a\"] += 1"),
        ("deque[int64] q = deque[int64]([1])", "q[0] += 1"),
        ("auto ba = bytearray(b\"ab\")", "ba[0] += 1"),
        ("auto a = array[f64]([1.0])", "a[0] += 1.5"),
        ("Grid g = Grid([1])", "g[0] += 1"),
        ("Box[str] bx = Box[str]([\"a\"])", "bx[0] += \"b\""),
    ] {
        assert_ok(&with_types(decl, stmt));
    }
}

#[test]
fn aug_assign_without_setitem_is_zap4071() {
    // Converted probe tests/sema_lower/2622_aug_index_no_setitem.zap (#2622).
    let src = with_types("Reader view = Reader()", "view[0] += 1");
    assert_one(&src, "ZAP4071", "view", &["Reader", "__setitem__"]);
}

#[test]
fn aug_assign_without_getitem_is_zap4071() {
    let src = with_types("Writer w = Writer([1])", "w[0] += 1");
    assert_one(&src, "ZAP4071", "w", &["Writer", "__getitem__"]);
}

#[test]
fn aug_assign_on_immutable_sequences_is_rejected_once() {
    for (decl, base) in [
        ("str s = \"ab\"", "s"),
        ("auto t = (1, 2)", "t"),
        ("tuple[int64] t = tuple[int64]([1])", "t"),
        ("auto r = range(3)", "r"),
    ] {
        let src = prog(decl, &format!("{base}[0] += 1"));
        assert_one(&src, "ZAP4024", base, &["immutable"]);
    }
}

#[test]
fn aug_assign_on_optional_is_zap4102_once() {
    let src = prog("Optional[list[int64]] a = [1]", "a[0] += 1");
    assert_one(&src, "ZAP4102", "a", &["possibly-None"]);
}

#[test]
fn aug_assign_with_a_non_integer_index_is_zap4024_once() {
    let src = prog("list[int64] xs = [1]", "xs[\"k\"] += 1");
    assert_one(&src, "ZAP4024", "\"k\"", &["indices must be integers"]);
}

// --- del: positive guards ---------------------------------------------------

#[test]
fn del_lower_cells_are_accepted() {
    for (decl, stmt) in [
        ("list[int64] xs = [1, 2]", "del xs[0]"),
        ("list[int64] xs = [1, 2]", "del xs[-1]"),
        ("dict[str, int64] d = {\"a\": 1}", "del d[\"a\"]"),
        ("deque[int64] q = deque[int64]([1])", "del q[0]"),
        ("Grid g = Grid([1])", "del g[0]"),
        ("Eraser e = Eraser([1])", "del e[0]"),
    ] {
        assert_ok(&with_types(decl, stmt));
    }
}

#[test]
fn del_counter_with_optional_key_is_accepted() {
    assert_ok(
        "import collections\ndef main():\n    auto c = collections.Counter[Optional[int64]]()\n    c[2] += 1\n    del c[2]\n",
    );
}

// --- del: Reject cells ------------------------------------------------------

#[test]
fn del_optional_container_is_zap4102() {
    let src = prog("Optional[list[int64]] a = [1]", "del a[0]");
    assert_one(&src, "ZAP4102", "a", &["Optional[list[int64]]"]);
}

#[test]
fn del_struct_without_delitem_is_zap4071() {
    for (decl, base, ty) in [
        ("Plain p = Plain(1)", "p", "Plain"),
        ("Reader rd = Reader()", "rd", "Reader"),
        ("Writer w = Writer([1])", "w", "Writer"),
    ] {
        let src = with_types(decl, &format!("del {base}[0]"));
        assert_one(&src, "ZAP4071", base, &[ty, "__delitem__"]);
    }
}

#[test]
fn del_json_value_is_zap4071() {
    let src = "import json\ndef main():\n    JsonValue j = json.loads(\"{}\")\n    del j[\"k\"]\n";
    assert_one(src, "ZAP4071", "j", &["JsonValue", "__delitem__"]);
}

#[test]
fn del_unsupported_shapes_are_zap4024() {
    for (decl, base, ty) in [
        ("str s = \"ab\"", "s", "str"),
        ("bytes b = b\"ab\"", "b", "bytes"),
        ("auto ba = bytearray(b\"ab\")", "ba", "bytearray"),
        ("auto t = (1, 2)", "t", "(int64, int64)"),
        ("tuple[int64] t = tuple[int64]([1])", "t", "tuple[int64]"),
        ("auto r = range(3)", "r", "range"),
        ("auto a = array[f64]([1.0])", "a", "array[f64]"),
        ("set[int64] s = {1}", "s", "set[int64]"),
        ("heap[int64] h = heap[int64]()", "h", "heap[int64]"),
        ("int64 n = 1", "n", "int64"),
    ] {
        let src = prog(decl, &format!("del {base}[0]"));
        assert_one(
            &src,
            "ZAP4024",
            base,
            &[ty, "does not support item deletion"],
        );
    }
}

#[test]
fn del_non_integer_index_is_zap4024() {
    for (decl, base) in [
        ("list[int64] xs = [1]", "xs"),
        ("deque[int64] q = deque[int64]([1])", "q"),
    ] {
        let src = prog(decl, &format!("del {base}[\"k\"]"));
        assert_one(&src, "ZAP4024", "\"k\"", &["indices must be integers"]);
    }
}

// --- the operation does not leak to nested or later subscripts --------------

#[test]
fn a_nested_index_in_a_target_is_a_load() {
    // `xs[ys[0]] = v`: only the outer subscript is a store; `ys[0]` on a
    // `tuple[int64]` (not writable) is an ordinary read.
    assert_ok(&prog(
        "list[int64] xs = [1, 2]\ntuple[int64] ys = tuple[int64]([1])",
        "xs[ys[0]] = 5\ndel xs[ys[0]]\nxs[ys[0]] += 1",
    ));
}

#[test]
fn a_store_target_base_that_is_itself_indexed_is_a_load() {
    // `m[0][1] = v`: `m[0]` reads a row (a `str` would not be writable, but
    // it is only read here), and the outer store targets the row list.
    assert_ok(&prog(
        "list[list[int64]] m = [[1, 2]]\ntuple[list[int64]] t = tuple[list[int64]]([[1]])",
        "m[0][1] = 5\nt[0][0] = 7\ndel t[0][0]",
    ));
}

#[test]
fn a_later_read_of_the_same_container_is_not_a_store() {
    assert_ok(&prog(
        "list[int64] xs = [1, 2]\nstr s = \"ab\"",
        "xs[0] = 5\nprint(s[0])",
    ));
}
