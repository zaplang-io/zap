//! The capability table's CAP-4 rows as sema reads them (#2644, Discussion
//! #2637, epic #2645): iteration (statement `for`, comprehensions, generator
//! expressions, and every builtin that consumes an iterable) and collection
//! element support.
//!
//! `zapc_sema_types::cap::iter_cap` decides iteration from the iterable's
//! shape; `elem_cap` / `elem_bound_cap` decide whether an element type can be
//! stored in a position. Sema reads the cells on source types; lowering
//! repeats them on its ZIR types (`crates/ir/tests/cap_table_2644.rs`). The
//! grid itself is pinned in `crates/sema_types/src/cap/tests_iter_elem.rs`.
//!
//! These tests pin the FRONT END: every `Reject` cell at every consuming site
//! (its code, its location — the iterable, or the parameter / annotation — and
//! its source-level type name), and positive guards for every `Lower` cell and
//! every element type it yields.
//!
//! The converted #2621 gate probes live here now: `2628_va_uint8`,
//! `2628_va_uint64`, `2628_va_uint8_iter` and `2628_kw_uint8` (an unsigned
//! variadic / `**kw` collector) are located sema errors at the parameter
//! instead of late lowering failures (#2628).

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

/// A `main` with `decls` (one statement per line) followed by `body`, after
/// the top-level `prelude` (struct and function declarations).
fn prog(prelude: &str, decls: &str, body: &str) -> String {
    let mut s = String::from(prelude);
    s.push_str("def main():\n");
    for line in decls.lines().chain(body.lines()) {
        s.push_str("    ");
        s.push_str(line);
        s.push('\n');
    }
    s
}

const STRUCTS: &str = "\
struct P:
    int64 x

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

enum Color:
    RED
    GREEN

def gen():
    yield 1
    yield 2

";

/// The three consuming sites of an iterable `it` (an expression): a statement
/// `for`, a list comprehension, and a builtin (`list(...)`).
fn sites(it: &str) -> [String; 3] {
    [
        format!("for x in {it}:\n    pass"),
        format!("print([x for x in {it}])"),
        format!("print(list({it}))"),
    ]
}

// --- iteration: rejected iterables, at every site --------------------------

/// Exactly one diagnostic, `code`, located on `len` bytes at `start`.
#[track_caller]
fn assert_one_span(src: &str, code: &str, start: usize, len: usize, needles: &[&str]) {
    let errs = sema_errors(src);
    assert_eq!(
        errs.len(),
        1,
        "expected exactly one error, got: {errs:?}\n{src}"
    );
    let (c, msg, s, e) = &errs[0];
    assert_eq!(c, code, "wrong code: {msg}\n{src}");
    assert_eq!(
        (*s as usize, *e as usize),
        (start, start + len),
        "{code} should be located on `{}`: {msg}\n{src}",
        &src[start..start + len]
    );
    for n in needles {
        assert!(msg.contains(n), "message should mention `{n}`: {msg}");
    }
    assert!(!msg.contains('$'), "a mangled name leaked into: {msg}");
}

/// The byte offset of the iterable `it` in a [`sites`] body inside `src`.
fn iterable_at(src: &str, it: &str) -> usize {
    for lead in ["in ", "list("] {
        if let Some(i) = src.rfind(&format!("{lead}{it}")) {
            return i + lead.len();
        }
    }
    panic!("`{it}` is not iterated in:\n{src}")
}

#[track_caller]
fn assert_not_iterable(decl: &str, it: &str, needles: &[&str]) {
    for body in sites(it) {
        let src = prog(STRUCTS, decl, &body);
        let at = iterable_at(&src, it);
        assert_one_span(&src, "ZAP4070", at, it.len(), needles);
    }
}

#[test]
fn an_optional_iterable_is_rejected_with_an_unwrap_hint() {
    // Python: TypeError: 'NoneType' object is not iterable (when it is None).
    assert_not_iterable(
        "Optional[list[int64]] a = [1]",
        "a",
        &["'Optional[list[int64]]' is not iterable", "unwrap it first"],
    );
    assert_not_iterable(
        "Optional[str] s = \"ab\"",
        "s",
        &["'Optional[str]' is not iterable", "if x is not None:"],
    );
}

#[test]
fn a_narrowed_optional_iterates() {
    assert_ok(&prog(
        "",
        "Optional[list[int64]] a = [1]",
        "if a is not None:\n    for x in a:\n        int64 y = x",
    ));
}

#[test]
fn a_struct_without_the_protocol_is_rejected() {
    assert_not_iterable(
        "P p = P(x=1)",
        "p",
        &["type 'P' is not iterable", "'__iter__'", "D-0048"],
    );
}

#[test]
fn a_scalar_is_rejected() {
    assert_not_iterable("int64 n = 3", "n", &["type 'int64' is not iterable"]);
    assert_not_iterable("float64 f = 1.5", "f", &["type 'float64' is not iterable"]);
    assert_not_iterable("bool t = True", "t", &["type 'bool' is not iterable"]);
}

#[test]
fn a_tier1_enum_value_is_rejected_but_the_enum_type_iterates() {
    assert_not_iterable(
        "Color c = Color.RED",
        "c",
        &["type 'Color' is not iterable"],
    );
    // `for m in Color` is the header form over the enum *type* (D-0018).
    assert_ok(&prog(STRUCTS, "", "for m in Color:\n    Color k = m"));
}

#[test]
fn a_function_value_is_rejected() {
    assert_not_iterable("fn() -> int64 f = lambda: 1", "f", &["is not iterable"]);
}

#[test]
fn a_channel_is_rejected() {
    assert_not_iterable(
        "auto ch = channel[int64](2)",
        "ch",
        &["type 'channel[int64]' is not iterable"],
    );
}

#[test]
fn a_view_iterates_its_window() {
    // Since #2676 (cap_table_views_2668 covers it in full).
    assert_ok(&prog(
        "",
        "str s = \"hello\"\nauto v = s.view(1, 3)",
        "for c in v:\n    char d = c",
    ));
    assert_ok(&prog(
        "",
        "str s = \"hello\"\nauto v = s.view(1, 3)",
        "for c in v.to_str():\n    char d = c",
    ));
}

#[test]
fn an_exception_value_is_rejected() {
    // #2664: lowering panicked on this before the table; sema already
    // rejected a typed exception, now with the exception-specific message.
    for body in sites("e") {
        let src = format!("def f(ValueError e):\n{}\n", indent(&body));
        let at = iterable_at(&src, "e");
        assert_one_span(
            &src,
            "ZAP4070",
            at,
            1,
            &["type 'ValueError' is not iterable", "not a container"],
        );
    }
}

fn indent(body: &str) -> String {
    body.lines()
        .map(|l| format!("    {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_type_variable_and_any_stay_rejected() {
    // Before the table these were rejected (no bound / descriptor path for
    // iteration); the table keeps that, rather than deferring them.
    // A bounded type variable is a nominal `T` in sema (an unbounded one is
    // `Unknown`, decided after specialization, as before).
    let src = "def f[T: Hashable](T x):\n    for y in x:\n        pass\n";
    let at = iterable_at(src, "x");
    assert_one_span(src, "ZAP4070", at, 1, &["type 'T' is not iterable"]);
    assert_ok("def g[T](T x):\n    for y in x:\n        pass\n");
    assert_not_iterable("Any a = Any(1)", "a", &["type 'Any' is not iterable"]);
}

#[test]
fn a_mixed_tuple_keeps_its_own_message() {
    assert_not_iterable(
        "auto t = (1, \"a\")",
        "t",
        &[
            "a tuple is iterable only when all its elements share one type",
            "#2172",
        ],
    );
}

#[test]
fn every_builtin_consumer_reports_a_rejected_iterable_at_its_argument() {
    for call in [
        "list(a)",
        "set(a)",
        "sorted(a)",
        "sum(a)",
        "min(a)",
        "max(a)",
        "any(a)",
        "all(a)",
        "tuple(a)",
    ] {
        let src = prog(
            "",
            "Optional[list[int64]] a = [1]",
            &format!("print({call})"),
        );
        let errs = sema_errors(&src);
        assert!(
            errs.iter().any(|(c, m, s, e)| c == "ZAP4070"
                && m.contains("'Optional[list[int64]]' is not iterable")
                && &src[*s as usize..*e as usize] == "a"),
            "{call}: {errs:?}"
        );
    }
}

#[test]
fn sum_reports_a_rejected_iterable_like_every_other_consumer() {
    // #2674: a non-iterable fell through to an `Unknown` total silently.
    for (decl, ty) in [
        ("P a = P(x=1)", "P"),
        ("Optional[list[int64]] a = [1]", "Optional[list[int64]]"),
        ("auto a = channel[int64](1)", "channel[int64]"),
        ("int64 a = 3", "int64"),
    ] {
        let src = prog(STRUCTS, decl, "print(sum(a))");
        let at = src.rfind("sum(a)").unwrap() + 4;
        assert_one_span(
            &src,
            "ZAP4070",
            at,
            1,
            &[&format!("type '{ty}' is not iterable")],
        );
    }
    assert_ok(&prog(STRUCTS, "set[int64] a = {1}", "int64 t = sum(a)"));
}

#[test]
fn a_generator_expression_and_set_comprehension_report_at_the_iterable() {
    for body in [
        "print(sum(x for x in a))",
        "print({x for x in a})",
        "print({x: 1 for x in a})",
    ] {
        let src = prog("", "Optional[list[int64]] a = [1]", body);
        let at = iterable_at(&src, "a");
        assert_one_span(&src, "ZAP4070", at, 1, &["is not iterable"]);
    }
}

#[test]
fn a_tier1_enum_declaring_iter_is_left_to_lowering() {
    // Whether a dunder on a tier-1 enum takes effect is #2639's decision.
    let src = "\
enum Lit:
    A
    B
    def __iter__(self) -> list[int64]:
        return [1]

def main():
    Lit l = Lit.A
    for x in l:
        pass
";
    assert_ok(src);
}

// --- iteration: every Lower cell, with its element type --------------------

/// `for x in <it>: <elem> y = x` and the comprehension / builtin forms
/// type-check, so the iteration yields `elem`.
#[track_caller]
fn assert_iterates(prelude: &str, decl: &str, it: &str, elem: &str) {
    for body in [
        format!("for x in {it}:\n    {elem} y = x"),
        format!("list[{elem}] ys = [x for x in {it}]"),
        format!("list[{elem}] zs = list({it})"),
    ] {
        assert_ok(&prog(prelude, decl, &body));
    }
}

#[test]
fn every_builtin_iterable_yields_its_element_type() {
    assert_iterates("", "list[int64] a = [1]", "a", "int64");
    assert_iterates(
        "",
        "tuple[str, ...] a = tuple[str]([\"a\", \"b\"])",
        "a",
        "str",
    );
    assert_iterates("", "set[int64] a = {1}", "a", "int64");
    assert_iterates("", "oset[str] a = oset[str]()", "a", "str");
    assert_iterates("", "heap[int64] a = heap[int64]()", "a", "int64");
    assert_iterates("", "deque[float64] a = deque[float64]()", "a", "float64");
    // A dict iterates its keys (#299).
    assert_iterates("", "dict[str, int64] a = {\"k\": 1}", "a", "str");
    // A str iterates its codepoints as chars (D-0025).
    assert_iterates("", "str a = \"héllo\"", "a", "char");
    // bytes / bytearray iterate bytes as int64 in 0..=255 (#1349, #1385).
    assert_iterates("", "bytes a = b\"ab\"", "a", "int64");
    assert_iterates("", "bytearray a = bytearray(b\"ab\")", "a", "int64");
    // A range value.
    assert_iterates("", "auto a = range(3)", "a", "int64");
    // A homogeneous fixed tuple (#2172).
    assert_iterates("", "auto a = (1, 2, 3)", "a", "int64");
}

#[test]
fn a_string_literal_iterates_codepoints() {
    assert_ok(&prog(
        "",
        "",
        "print([c for c in \"héllo\"])\nfor c in \"ab\":\n    char d = c",
    ));
}

#[test]
fn the_empty_tuple_iterates_zero_times() {
    assert_ok(&prog(
        "",
        "",
        "for x in ():\n    pass\nprint([x for x in ()])",
    ));
}

#[test]
fn a_nested_collection_element_keeps_its_type() {
    assert_iterates("", "list[list[int64]] a = [[1]]", "a", "list[int64]");
    assert_iterates(
        "",
        "list[(int64, str)] a = [(1, \"a\")]",
        "a",
        "(int64, str)",
    );
    assert_ok(&prog(
        "",
        "dict[str, int64] d = {\"a\": 1}",
        "for k, v in d.items():\n    str s = k\n    int64 n = v",
    ));
}

#[test]
fn the_iteration_protocol_yields_next_element() {
    // `__iter__` -> an iterator whose `__next__` raises StopIteration.
    assert_iterates(STRUCTS, "Bag b = Bag(items=[\"a\"])", "b", "str");
    // A struct with `__next__` is its own iterator, comma-ok form.
    assert_iterates(STRUCTS, "Count c = Count(i=0)", "c", "int64");
}

#[test]
fn a_generator_and_a_generator_expression_iterate() {
    assert_iterates(STRUCTS, "", "gen()", "int64");
    assert_iterates(STRUCTS, "", "(x * 2 for x in gen())", "int64");
    assert_ok(&prog(STRUCTS, "", "print(sum(x for x in gen()))"));
}

#[test]
fn an_iterator_interface_value_iterates_its_argument() {
    let src = format!(
        "{STRUCTS}def take(Iterator[int64] it) -> int64:\n    int64 t = 0\n    \
         for x in it:\n        t += x\n    return t\n\ndef main():\n    \
         print(take(Count(i=0)))\n"
    );
    assert_ok(&src);
}

#[test]
fn an_array_iterates_loosely_while_the_cell_is_undecided() {
    // #2627: sema keeps accepting (an `Unknown` element); lowering reports
    // the undecided cell. The probes stay allowlisted until it is decided.
    assert_ok(&prog(
        "",
        "auto a = array[f64]([1.0, 2.0])",
        "for v in a:\n    print(v)\nprint([x for x in a])",
    ));
}

#[test]
fn the_header_forms_are_not_table_cells() {
    assert_ok(&prog(
        "",
        "list[str] xs = [\"a\"]",
        "for i, x in enumerate(xs):\n    int64 j = i\n    str s = x\n\
         for a, b in zip(xs, xs):\n    str t = a\n\
         for i in range(3):\n    int64 k = i\n\
         for i in range(0, 10, 2):\n    int64 m = i",
    ));
}

// --- element support: the converted #2628 probes ---------------------------

#[test]
fn an_unsigned_variadic_is_rejected_at_the_parameter() {
    // 2628_va_uint8 / 2628_va_uint64.
    for (w, want) in [("uint8", "uint8"), ("uint64", "uint64")] {
        let src = format!(
            "def f({w}... xs) -> int64:\n    return len(xs)\ndef main():\n    \
             print(f({w}(1)))\n"
        );
        assert_one(
            &src,
            "ZAP4024",
            &format!("{w}... xs"),
            &[
                &format!("{want} is not supported as a collection element yet"),
                &format!("array[{want}]"),
            ],
        );
    }
}

#[test]
fn an_unsigned_variadic_iterated_is_rejected_once() {
    // 2628_va_uint8_iter.
    let src = "def f(uint8... xs) -> int64:\n    int64 t = 0\n    for x in xs:\n        \
               t += int64(x)\n    return t\ndef main():\n    print(f(uint8(1)))\n";
    assert_one(
        src,
        "ZAP4024",
        "uint8... xs",
        &["uint8 is not supported as a collection element yet"],
    );
}

#[test]
fn an_unsigned_kwargs_collector_is_rejected_at_the_parameter() {
    // 2628_kw_uint8.
    let src = "def f(uint8 **kw) -> int64:\n    return len(kw)\ndef main():\n    \
               print(f(a=uint8(1)))\n";
    let errs = sema_errors(src);
    let at = src.find("uint8 **kw").unwrap();
    assert!(
        errs.iter().any(|(c, m, s, e)| c == "ZAP4024"
            && m.starts_with("uint8 is not supported as a collection element yet")
            && (*s as usize, *e as usize) == (at, at + "uint8 **kw".len())),
        "{errs:?}"
    );
}

#[test]
fn every_rejected_element_type_is_rejected_as_a_variadic() {
    for (w, code, needle) in [
        (
            "uint16",
            "ZAP4024",
            "uint16 is not supported as a collection element yet",
        ),
        (
            "uint32",
            "ZAP4024",
            "uint32 is not supported as a collection element yet",
        ),
        (
            "float32",
            "ZAP4027",
            "'f32'/'float32' is not supported as a collection element",
        ),
        (
            "bigint",
            "ZAP4024",
            "bigint is not supported as a collection element",
        ),
    ] {
        let src = format!("def f({w}... xs) -> int64:\n    return len(xs)\n");
        let errs = sema_errors(&src);
        let at = src.find(&format!("{w}... xs")).unwrap();
        let len = format!("{w}... xs").len();
        assert!(
            errs.iter().any(|(c, m, s, e)| c == code
                && m.contains(needle)
                && (*s as usize, *e as usize) == (at, at + len)),
            "{w}: {errs:?}"
        );
        // Any other report is the same finding at a use of `xs` (the
        // `float32` value gate runs on expressions too).
        assert!(
            errs.iter()
                .all(|(c, m, ..)| c == code && m.contains(needle)),
            "{errs:?}"
        );
    }
}

#[test]
fn every_supported_element_type_is_a_variadic() {
    for w in [
        "int64",
        "int32",
        "int8",
        "bool",
        "char",
        "float64",
        "str",
        "bytes",
        "complex",
        "list[int64]",
        "P",
        "Color",
        "(int64, str)",
        "Optional[int64]",
    ] {
        let src = format!("{STRUCTS}def f({w}... xs) -> int64:\n    return len(xs)\n");
        assert_ok(&src);
    }
}

// --- element support: annotations and expressions ---------------------------

/// `decl` is a parameter (`<type> name`): only its annotation is checked.
#[track_caller]
fn assert_elem_rejected(decl: &str, code: &str, needle: &str) {
    let src = format!("{STRUCTS}def g({decl}):\n    pass\n");
    let errs = sema_errors(&src);
    assert!(
        !errs.is_empty()
            && errs
                .iter()
                .all(|(c, m, ..)| c == code && m.contains(needle)),
        "{decl}: expected only {code} `{needle}`, got {errs:?}"
    );
    let at = src.rfind(decl).unwrap();
    assert!(
        errs.iter().any(|(_, _, s, _)| *s as usize == at),
        "{decl}: not reported at the parameter: {errs:?}"
    );
    // Reported once per place, never twice at the same span.
    let mut spans: Vec<_> = errs
        .iter()
        .map(|(_, m, s, e)| (m.clone(), *s, *e))
        .collect();
    let n = spans.len();
    spans.sort();
    spans.dedup();
    assert_eq!(spans.len(), n, "{decl}: a duplicate report: {errs:?}");
}

#[track_caller]
fn assert_param_ok(decl: &str) {
    assert_ok(&format!("{STRUCTS}def g({decl}):\n    pass\n"));
}

#[test]
fn a_raw_c_pointer_is_never_a_collection_element() {
    // #2666: sema had no check; lowering rejected it unlocated.
    for decl in [
        "list[cptr[cvoid]] xs",
        "deque[cstr] xs",
        "dict[str, cptr[cvoid]] d",
        "dict[cstr, int64] d",
        "set[cstr] s",
        "oset[cstr] s",
        "channel[cstr] c",
        "tuple[cstr, ...] t",
        "list[list[cstr]] xs",
    ] {
        assert_elem_rejected(decl, "ZAP4024", "cannot be stored in a Zap collection");
    }
    let src = "def f() -> int64:\n    list[cptr[cvoid]] xs = []\n    return len(xs)\n";
    let errs = sema_errors(src);
    let at = src.find("list[cptr[cvoid]]").unwrap();
    assert!(
        errs.iter().any(|(c, m, s, _)| c == "ZAP4024"
            && m.contains("a raw C pointer (cptr[cvoid]) cannot be stored in a Zap collection")
            && *s as usize == at),
        "{errs:?}"
    );
}

#[test]
fn a_raw_c_pointer_tuple_field_is_fine() {
    // A tuple field lives in the tuple's struct layout, not an element word.
    assert_param_ok("list[(cptr[cvoid], int64)] xs");
    assert_param_ok("(cptr[cvoid], int64) t");
}

#[test]
fn unsigned_elements_are_rejected_in_every_position() {
    for decl in [
        "list[uint8] xs",
        "list[usize] xs",
        "deque[uint16] q",
        "dict[str, uint32] d",
        "dict[uint64, str] d",
        "set[uint8] s",
        "oset[uint8] s",
        "heap[uint8] h",
        "channel[uint8] c",
        "tuple[uint8, ...] t",
        "list[list[uint8]] xs",
        "Optional[list[uint8]] xs",
    ] {
        assert_elem_rejected(
            decl,
            "ZAP4024",
            "is not supported as a collection element yet",
        );
    }
}

#[test]
fn an_unsigned_tuple_field_or_optional_payload_in_a_collection_is_fine() {
    assert_param_ok("list[(uint8, int64)] xs");
    assert_param_ok("list[Optional[uint8]] xs");
    assert_param_ok("Optional[uint8] x");
}

#[test]
fn float32_elements_are_rejected_in_every_position() {
    for decl in [
        "list[float32] xs",
        "dict[str, float32] d",
        "dict[float32, str] d",
        "set[float32] s",
        "deque[float32] q",
        "channel[float32] c",
        // A variadic tuple was not gated before the row (#2644).
        "tuple[float32, ...] t",
    ] {
        assert_elem_rejected(decl, "ZAP4027", "'f32'/'float32' is not supported");
    }
    assert_param_ok("list[(float32, int64)] xs");
}

#[test]
fn bigint_is_never_an_element_and_complex_only_a_value() {
    for decl in [
        "list[bigint] xs",
        "dict[str, bigint] d",
        "set[complex] s",
        "dict[complex, int64] d",
        // A variadic tuple was not gated before the row (#2644).
        "tuple[bigint, ...] t",
        // The #928 rule for a tuple stored in a collection.
        "list[(bigint, int64)] xs",
        "list[(complex, int64)] xs",
    ] {
        assert_elem_rejected(
            decl,
            "ZAP4024",
            "bigint is not supported as a collection element",
        );
    }
    // A heap of complex breaks two rules: no order, and not a value position.
    let src = format!("{STRUCTS}def g(heap[complex] h):\n    pass\n");
    let errs = sema_errors(&src);
    assert!(
        errs.iter()
            .any(|(_, m, ..)| m.starts_with("heap[complex] is not supported"))
            && errs
                .iter()
                .any(|(_, m, ..)| m.starts_with("bigint is not supported as a collection")),
        "{errs:?}"
    );
    for decl in [
        "list[complex] xs",
        "dict[str, complex] d",
        "channel[complex] c",
        "(bigint, int64) t",
        "Optional[bigint] b",
    ] {
        assert_param_ok(decl);
    }
}

#[test]
fn a_heap_element_must_be_orderable() {
    assert_elem_rejected(
        "heap[list[int64]] h",
        "ZAP4024",
        "heap[list[int64]] is not supported: a heap element must be orderable",
    );
    assert_elem_rejected(
        "heap[P] h",
        "ZAP4024",
        "heap[P] is not supported: a heap element must be orderable",
    );
    for decl in [
        "heap[int64] h",
        "heap[float64] h",
        "heap[str] h",
        "heap[bytes] h",
        "heap[char] h",
        "heap[bool] h",
        "heap[(int64, str)] h",
        "heap[Color] h",
    ] {
        assert_param_ok(decl);
    }
}

#[test]
fn an_unhashable_key_is_rejected_with_its_reason() {
    assert_elem_rejected(
        "set[list[int64]] s",
        "ZAP4024",
        "list[int64] cannot be a dict key or a set / oset element: a list[int64] is \
         mutable and so unhashable",
    );
    assert_elem_rejected(
        "dict[P, int64] d",
        "ZAP4024",
        "P cannot be a dict key or a set / oset element: 'P' needs '__hash__' and '__eq__'",
    );
}

#[test]
fn every_supported_element_type_is_accepted_in_every_position() {
    for decl in [
        "list[int64] a",
        "list[int8] a",
        "list[bool] a",
        "list[char] a",
        "list[float64] a",
        "list[str] a",
        "list[bytes] a",
        "list[bytearray] a",
        "list[list[int64]] a",
        "list[dict[str, int64]] a",
        "list[tuple[int64, ...]] a",
        "list[Color] a",
        "list[P] a",
        "list[Optional[int64]] a",
        "list[fn() -> int64] a",
        "list[None] a",
        "dict[str, None] d",
        "dict[float64, str] d",
        "dict[tuple[int64, ...], int64] d",
        "dict[(int64, str), int64] d",
        "set[str] s",
        "set[Color] s",
        "set[bytes] s",
        "oset[int64] s",
        "deque[str] q",
        "channel[str] c",
        "channel[list[int64]] c",
        "tuple[str, ...] t",
    ] {
        assert_param_ok(decl);
    }
    // `None` elements store and type-check (`generic_lambda_unit_2071`).
    assert_ok(&prog(
        "",
        "list[None] a = [None]\ndict[str, None] d = {\"k\": None}",
        "pass",
    ));
}
