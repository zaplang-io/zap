//! #2493 (soundness): a collection's element type is fixed once it is built.
//! An existing `list[T]` / `set[T]` / `dict[K, V]` (a variable, a call result,
//! a field) used where a collection of a wider element type is expected must
//! not be reinterpreted: `T` into `Optional[T]`, an int into a float, a struct
//! into an interface and a primitive into a capability interface all change
//! the element's representation. Each is a located ZAP4001. A display, a
//! comprehension or a `*spread` builds a fresh collection element by element
//! against the expected type and keeps working, and representation-preserving
//! widenings (same-signedness integer widths, an exception subclass, an erased
//! element) stay accepted. ADR `decisions/lang/2493-collection-element-invariance.md`.
//! Host-only.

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

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

/// Exactly one #2493 error, located at the first occurrence of `at` in `src`.
#[track_caller]
fn assert_reinterpret(src: &str, at: &str, needle: &str) {
    let errs = sema_errors(src);
    let hits: Vec<_> = errs
        .iter()
        .filter(|(c, m, _)| c == "ZAP4001" && m.contains("#2493"))
        .collect();
    assert_eq!(hits.len(), 1, "expected one #2493 ZAP4001, got: {errs:?}");
    let (_, msg, start) = hits[0];
    assert!(msg.contains(needle), "message {msg:?} lacks {needle:?}");
    let want = src.find(at).expect("anchor in source");
    assert_eq!(*start, want, "error not located at {at:?}: {errs:?}");
}

const PRELUDE: &str = "interface Shape:
    def area(self) -> float64

struct Sq:
    float64 s

    def area(self) -> float64:
        return self.s * self.s

struct Holder:
    list[Optional[int64]] xs

def takes(list[Optional[int64]] xs) -> int64:
    return len(xs)

def make() -> list[int64]:
    return [1, 2]

";

fn prog(body: &str) -> String {
    format!("{PRELUDE}def main():\n    list[int64] a = [1]\n    set[int64] s = {{1}}\n    dict[str, int64] d = {{\"k\": 1}}\n    list[Sq] q = [Sq(2.0)]\n{body}\n")
}

// --- The issue's repro, and every binding site --------------------------

#[test]
fn issue_repro_list_variable_into_optional_list() {
    let src = prog("    list[Optional[int64]] b = a\n    print(b[0])");
    assert_reinterpret(
        &src,
        "a\n    print(b[0])",
        "int64 elements are not stored as Optional[int64]",
    );
}

#[test]
fn set_variable_into_optional_set() {
    let src = prog("    set[Optional[int64]] b = s\n    print(len(b))");
    assert_reinterpret(
        &src,
        "s\n    print(len(b))",
        "set[int64] as a set[Optional[int64]]",
    );
}

#[test]
fn reassignment_is_checked() {
    let src = prog("    list[Optional[int64]] b = [None]\n    b = a\n    print(len(b))");
    assert_reinterpret(&src, "a\n    print(len(b))", "list[int64]");
}

#[test]
fn return_is_checked() {
    let src = format!(
        "{PRELUDE}def f(list[int64] a) -> list[Optional[int64]]:\n    return a\n\ndef main():\n    print(len(f([1])))\n"
    );
    assert_reinterpret(&src, "a\n\ndef main", "list[int64]");
}

#[test]
fn positional_argument_is_checked() {
    let src = prog("    print(takes(a))");
    assert_reinterpret(&src, "a))", "list[Optional[int64]]");
}

#[test]
fn keyword_argument_is_checked() {
    let src = prog("    print(takes(xs=a))");
    assert_reinterpret(&src, "a))", "list[Optional[int64]]");
}

#[test]
fn struct_constructor_field_is_checked() {
    let src = prog("    Holder h = Holder(a)\n    print(len(h.xs))");
    assert_reinterpret(&src, "a)\n", "list[Optional[int64]]");
}

#[test]
fn field_store_is_checked() {
    let src = prog("    Holder h = Holder([None])\n    h.xs = a\n    print(len(h.xs))");
    assert_reinterpret(&src, "a\n    print(len(h.xs))", "list[Optional[int64]]");
}

#[test]
fn call_result_is_not_a_display() {
    let src = prog("    list[Optional[int64]] b = make()\n    print(len(b))");
    assert_reinterpret(&src, "make()\n", "list[int64]");
}

// --- Every representation-changing element widening ----------------------

#[test]
fn int_into_float_list() {
    let src = prog("    list[float64] f = a\n    print(f[0])");
    assert_reinterpret(
        &src,
        "a\n    print(f[0])",
        "int64 elements are not stored as float64",
    );
}

#[test]
fn struct_into_interface_list() {
    let src = prog("    list[Shape] sh = q\n    print(sh[0].area())");
    assert_reinterpret(&src, "q\n", "Sq elements are not stored as Shape");
}

#[test]
fn dict_value_int_into_float() {
    let src = prog("    dict[str, float64] df = d\n    print(df[\"k\"])");
    assert_reinterpret(
        &src,
        "d\n    print(df",
        "dict[str, int64] as a dict[str, float64]",
    );
}

#[test]
fn dict_value_into_optional() {
    let src = prog("    dict[str, Optional[int64]] dn = d\n    print(len(dn))");
    assert_reinterpret(&src, "d\n    print(len(dn))", "Optional[int64]");
}

#[test]
fn nested_collection_element() {
    let src = prog(
        "    list[list[int64]] ll = [a]\n    list[list[Optional[int64]]] lo = ll\n    print(len(lo))",
    );
    assert_reinterpret(&src, "ll\n    print(len(lo))", "list[list[int64]]");
}

#[test]
fn variable_nested_in_a_display() {
    // The outer display is fresh, but its element `a` is an existing list.
    let src = prog("    list[list[Optional[int64]]] lo = [a]\n    print(len(lo))");
    assert_reinterpret(&src, "[a]", "Optional[int64]");
}

#[test]
fn variable_nested_in_a_dict_display_value() {
    let src = prog("    dict[str, list[Optional[int64]]] m = {\"x\": a}\n    print(len(m))");
    assert_reinterpret(&src, "{\"x\": a}", "Optional[int64]");
}

#[test]
fn dict_spread_is_a_copy_of_stored_entries() {
    // `**d` merges `d`'s stored values as they are, so it must match.
    let src = prog("    dict[str, Optional[int64]] m = {**d}\n    print(len(m))");
    assert_reinterpret(&src, "{**d}", "Optional[int64]");
}

// --- Fresh builds and representation-preserving widenings stay accepted ---

#[test]
fn displays_comprehensions_and_spreads_are_accepted() {
    assert_ok(&prog(
        "    list[Optional[int64]] b1 = [None, 1]\n    \
         list[Optional[int64]] b2 = [x for x in a]\n    \
         list[Optional[int64]] b3 = [*a]\n    \
         list[Optional[int64]] b4 = [*a, None]\n    \
         set[Optional[int64]] b5 = {None, *s}\n    \
         set[Optional[int64]] b6 = {x for x in s}\n    \
         list[float64] f1 = [*a, 2.5]\n    \
         list[Shape] sh = [*q]\n    \
         list[Shape] sh2 = [x for x in q]\n    \
         list[list[Optional[int64]]] lo = [[None, 2], [3]]\n    \
         dict[str, Optional[int64]] dn = {k: d[k] for k in d}\n    \
         print(len(b1), len(b2), len(b3), len(b4), len(b5), len(b6), len(f1), len(sh), len(sh2), len(lo), len(dn))",
    ));
}

#[test]
fn display_arguments_and_fields_are_accepted() {
    assert_ok(&prog(
        "    print(takes([None, 1]), takes(xs=[x for x in a]))\n    \
         Holder h = Holder([None])\n    h.xs = [2, None]\n    print(len(h.xs))",
    ));
}

#[test]
fn same_type_and_same_representation_widenings_are_accepted() {
    assert_ok(&prog(
        "    list[int64] same = a\n    \
         list[int32] i3 = [1]\n    list[int64] i6 = i3\n    \
         list[int8] i8 = [1]\n    list[int32] i32 = i8\n    \
         set[int32] s3 = {1}\n    set[int64] s6 = s3\n    \
         dict[str, int32] d3 = {\"a\": 1}\n    dict[str, int64] d6 = d3\n    \
         list[Optional[int64]] o1 = [None]\n    list[Optional[int64]] o2 = o1\n    \
         print(len(same), len(i6), len(i32), len(s6), len(d6), len(o2))",
    ));
}

#[test]
fn exception_subclass_element_is_the_same_object() {
    assert_ok(
        "def main():\n    list[ValueError] es = [ValueError(\"x\")]\n    \
         list[Exception] base = es\n    print(len(base))\n",
    );
}

#[test]
fn generic_parameter_is_not_a_widening() {
    assert_ok(
        "def first[T](list[T] xs) -> T:\n    return xs[0]\n\n\
         def main():\n    list[int64] a = [1]\n    print(first(a))\n",
    );
}

#[test]
fn tuple_element_layout_must_match() {
    // A tuple element is a struct whose layout follows its field types.
    let src = "def main():\n    list[(int32, int32)] t = [(1, 2)]\n    \
               list[(int64, int64)] u = t\n    print(len(u))\n";
    assert_reinterpret(src, "t\n    print(len(u))", "(int32, int32)");
}

// --- Concatenation and extend copy elements too ---------------------------

#[test]
fn concatenation_needs_the_same_element_representation() {
    for (decl, expr) in [
        ("list[float64] f = [0.5]", "f + a"),
        ("list[Optional[int64]] o = [None]", "o + a"),
        ("list[str] w = [\"x\"]", "w + a"),
        ("list[float64] f = [0.5]", "a + f"),
        ("list[Sq] sq = [Sq(1.0)]", "q + sq"),
    ] {
        let src = prog(&format!("    {decl}\n    print({expr})"));
        let errs = sema_errors(&src);
        if expr == "q + sq" {
            assert!(errs.is_empty(), "{expr}: {errs:?}");
            continue;
        }
        assert!(
            errs.iter()
                .any(|(c, m, _)| c == "ZAP4012" && m.contains("are not stored as")),
            "{expr}: {errs:?}"
        );
    }
    let src = prog("    list[float64] f = [0.5]\n    f += a");
    assert!(
        sema_errors(&src)
            .iter()
            .any(|(c, m, _)| c == "ZAP4012" && m.contains("are not stored as")),
        "f += a"
    );
}

#[test]
fn concatenation_of_compatible_lists_is_accepted() {
    assert_ok(&prog(
        "    list[int32] i3 = [1]\n    \
         print(a + a, a + [1], [1] + a, a + [], [] + a, a + i3)\n    \
         list[int64] c = a + [2, 3]\n    c += [4]\n    c += a\n    \
         tuple[int64] t = tuple[int64](a)\n    print(t + t, len(c))",
    ));
}

#[test]
fn extend_converts_each_element_from_any_iterable() {
    assert_ok(&prog(
        "    list[float64] f = [0.5]\n    f.extend(a)\n    f.extend({2, 3})\n    \
         f.extend(range(2))\n    a.extend(a)\n    a.extend((7, 8))\n    \
         list[Optional[int64]] o = [None]\n    o.extend(a)\n    o.extend(s)\n    \
         list[Shape] sh = []\n    sh.extend(q)\n    print(f, a, o, len(sh))",
    ));
    let src = prog("    list[int64] b = []\n    b.extend([\"x\"])");
    assert!(
        sema_errors(&src)
            .iter()
            .any(|(c, m, _)| c == "ZAP4024"
                && m.contains("list.extend() expects an iterable of int64")),
        "extend str into int list"
    );
    let src = prog("    a.extend(5)");
    assert!(
        sema_errors(&src).iter().any(|(c, _, _)| c == "ZAP4024"),
        "extend non-iterable"
    );
}
