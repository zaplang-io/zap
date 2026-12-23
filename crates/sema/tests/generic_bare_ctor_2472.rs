//! #2472: a bare generic constructor `Box(v=...)` (no explicit type arguments)
//! that flows into a position whose declared type is a concrete instance
//! `Box[int64]` has its field arguments checked in sema against the instance's
//! substituted field types, at every position that carries a declared type: a
//! typed binding, a reassignment, a call or method argument, a return, a
//! struct constructor field, an explicit-instance constructor field, a field
//! store, an `Optional` target, and the elements of a list / dict / tuple
//! display or the branches of a conditional expression in such a position, and
//! recursively for a bare constructor nested inside another. Before #2472 these
//! were accepted by sema (the bare constructor was a wildcard, #2476) and only
//! caught by lowering after monomorphization, so the language server, which runs
//! sema only, missed them. The bare constructor's own type stays argument-less:
//! its arguments still come from the annotation, so every widening lowering
//! accepts (an untyped literal, `int64` into `float64`, `None` into an
//! `Optional`) stays accepted. Host-only.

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

/// Exactly one error, of `code`, containing every needle, at the first
/// occurrence of `at` searched from `def main`.
#[track_caller]
fn assert_one(src: &str, code: &str, needles: &[&str], at: &str) {
    assert_errs(src, &[(code, needles, at)]);
}

/// Exactly these errors, in order: `(code, needles, anchor)`. Each anchor is
/// searched from the end of the previous anchor (from `def main` for the first).
#[track_caller]
fn assert_errs(src: &str, want: &[(&str, &[&str], &str)]) {
    let errs = sema_errors(src);
    assert_eq!(errs.len(), want.len(), "wrong error count: {errs:?}");
    let mut from = src.find("def main").expect("main");
    for ((c, msg, start), (code, needles, at)) in errs.iter().zip(want) {
        assert_eq!(c, code, "{errs:?}");
        for n in *needles {
            assert!(msg.contains(n), "message {msg:?} lacks {n:?}");
        }
        let pos = from + src[from..].find(at).expect("anchor");
        assert_eq!(*start, pos, "wrong span for {at:?}: {errs:?}");
        from = pos + at.len();
    }
}

const LIB: &str = "\
struct Box[T]:
    T v

    def get(self) -> T:
        return self.v

    def put(self, T x):
        self.v = x

struct Pair[K, V]:
    K key
    V val

struct Outer:
    Box[int64] inner

def take(Box[int64] b) -> int64:
    return b.get()
";

fn prog(body: &str) -> String {
    format!("{LIB}\ndef main():\n{body}\n")
}

/// The diagnostic for field `v` of `Box[int64]` given a `str`.
const V_STR: &[&str] = &["field 'v'", "Box[int64]", "int64", "str"];

// --- every position with a declared type ----------------------------------

#[test]
fn typed_binding_keyword_field() {
    let src = prog("    Box[int64] b = Box(v=\"s\")\n    print(b.get())");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn typed_binding_positional_field() {
    let src = prog("    Box[int64] b = Box(\"s\")\n    print(b.get())");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn reassignment() {
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    b = Box(v=\"s\")\n    print(b.get())");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn positional_call_argument() {
    let src = prog("    print(take(Box(v=\"s\")))");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn keyword_call_argument() {
    let src = prog("    print(take(b=Box(v=\"s\")))");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn return_value() {
    let src = format!(
        "{LIB}\ndef mk() -> Box[int64]:\n    return Box(v=\"s\")\n\ndef main():\n    print(mk().get())\n"
    );
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "ZAP4021");
    assert!(errs[0].1.contains("Box[int64]"), "{errs:?}");
    assert_eq!(errs[0].2, src.find("\"s\"").unwrap());
}

#[test]
fn method_argument() {
    let src = prog(
        "    Box[Box[int64]] bb = Box[Box[int64]](v=Box[int64](v=1))\n    bb.put(Box(v=\"s\"))",
    );
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn plain_struct_constructor_field() {
    let src = prog("    Outer o = Outer(inner=Box(v=\"s\"))\n    print(o.inner.get())");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn plain_struct_constructor_positional_field() {
    let src = prog("    Outer o = Outer(Box(v=\"s\"))\n    print(o.inner.get())");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn explicit_instance_constructor_field() {
    let src = prog("    Box[Box[int64]] bb = Box[Box[int64]](v=Box(v=\"s\"))\n    print(1)");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn field_store() {
    let src = prog(
        "    Outer o = Outer(inner=Box[int64](v=1))\n    o.inner = Box(v=\"s\")\n    print(o.inner.get())",
    );
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn optional_target() {
    let src = prog("    Optional[Box[int64]] o = Box(v=\"s\")\n    print(o is None)");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn list_display_element() {
    let src = prog("    list[Box[int64]] xs = [Box(v=1), Box(v=\"s\")]\n    print(len(xs))");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn list_display_of_optional_element() {
    let src = prog("    list[Optional[Box[int64]]] xs = [None, Box(v=\"s\")]\n    print(len(xs))");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn nested_list_display_element() {
    let src = prog("    list[list[Box[int64]]] xs = [[Box(v=\"s\")]]\n    print(len(xs))");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn dict_display_value() {
    let src = prog("    dict[str, Box[int64]] d = {\"a\": Box(v=\"s\")}\n    print(len(d))");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn tuple_display_element() {
    let src = prog("    (Box[int64], int64) t = (Box(v=\"s\"), 1)\n    print(t[1])");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn conditional_expression_branches() {
    let src = prog(
        "    bool c = True\n    Box[int64] a = Box(v=\"s\") if c else Box(v=1)\n\
         \x20   Box[int64] b = Box(v=1) if c else Box(v=\"t\")\n    print(a.get() + b.get())",
    );
    assert_errs(
        &src,
        &[
            ("ZAP4021", V_STR, "\"s\""),
            ("ZAP4021", &["field 'v'", "Box[int64]", "str"], "\"t\""),
        ],
    );
}

#[test]
fn nested_bare_constructor() {
    let src = prog("    Box[Box[int64]] bb = Box(v=Box(v=\"s\"))\n    print(1)");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn bare_constructor_holding_a_mismatched_instance() {
    let src = prog("    Box[Box[str]] bb = Box(v=Box[int64](v=1))\n    print(1)");
    assert_one(
        &src,
        "ZAP4021",
        &["field 'v'", "Box[Box[str]]", "Box[int64]"],
        "Box[int64](v=1)",
    );
}

#[test]
fn two_parameter_instance_checks_each_field() {
    let src = prog("    Pair[str, int64] p = Pair(key=1, val=\"x\")\n    print(p.key)");
    assert_errs(
        &src,
        &[
            ("ZAP4021", &["field 'key'", "Pair[str, int64]", "str"], "1"),
            (
                "ZAP4021",
                &["field 'val'", "Pair[str, int64]", "int64"],
                "\"x\"",
            ),
        ],
    );
}

#[test]
fn parenthesized_constructor() {
    let src = prog("    Box[int64] b = (Box(v=\"s\"))\n    print(b.get())");
    assert_one(&src, "ZAP4021", V_STR, "\"s\"");
}

#[test]
fn one_error_per_bad_argument_even_when_the_argument_has_its_own_error() {
    // The argument's own error is reported once (no re-inference duplicate).
    let src = prog("    Box[int64] b = Box(v=undefined_name)\n    print(b.get())");
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
}

// --- what stays accepted ---------------------------------------------------

#[test]
fn matching_bare_constructors_are_accepted_everywhere() {
    let src = format!(
        "{LIB}\ndef mk() -> Box[int64]:\n    return Box(v=1)\n\n\
         def main():\n    Box[int64] b = Box(v=1)\n    b = Box(2)\n    print(take(Box(v=3)))\n\
         \x20   Outer o = Outer(inner=Box(v=4))\n    o.inner = Box(v=5)\n\
         \x20   Optional[Box[int64]] p = Box(v=6)\n    list[Box[int64]] xs = [Box(v=7)]\n\
         \x20   dict[str, Box[int64]] d = {{\"a\": Box(v=8)}}\n    Box[Box[int64]] bb = Box(v=Box(v=9))\n\
         \x20   bb.put(Box(v=10))\n    Pair[str, int64] q = Pair(key=\"k\", val=11)\n\
         \x20   print(mk().get() + b.get() + o.inner.get() + len(xs) + len(d) + q.val)\n    print(p is None)\n"
    );
    assert_ok(&src);
}

#[test]
fn widenings_lowering_accepts_stay_accepted() {
    assert_ok(&prog(
        "    int64 i = 2\n    Box[float64] a = Box(v=2)\n    Box[float64] b = Box(v=i)\n\
         \x20   Box[Optional[int64]] c = Box(v=None)\n    Box[Optional[int64]] d = Box(v=1)\n\
         \x20   Box[list[int64]] e = Box(v=[])\n    print(a.get() + b.get())\n    print(c.get() is None)\n\
         \x20   print(d.get() is None)\n    print(len(e.get()))",
    ));
}

#[test]
fn argument_less_targets_stay_wildcards() {
    // `auto`, a bare `Box` annotation and an erased type variable declare no
    // argument to check against.
    let src = format!(
        "{LIB}\ndef wrap[T](T x) -> Box[T]:\n    return Box(v=x)\n\n\
         def main():\n    auto a = Box(v=\"s\")\n    Box b = Box(v=\"s\")\n\
         \x20   Box[int64] c = wrap(1)\n    print(a.get())\n    print(b.size_free())\n    print(c.get())\n"
    );
    let errs = sema_errors(&src);
    // Only the deliberately unknown method is reported.
    assert!(
        errs.iter().all(|e| e.0 != "ZAP4021"),
        "a wildcard target was checked: {errs:?}"
    );
}

#[test]
fn a_different_generic_type_is_not_checked_as_the_target() {
    // `Pair(...)` into `Box[int64]` is a whole-value mismatch, reported once by
    // the existing assignability check, not as a field error.
    let src = prog("    Box[int64] b = Pair(key=1, val=2)\n    print(b.get())");
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "ZAP4001", "{errs:?}");
}
