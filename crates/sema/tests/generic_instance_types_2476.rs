//! #2476: sema carries the type arguments of a generic struct / enum instance.
//! `Box[int64]` is `Ty::Named("Box", [Int64])`: its parameter-typed field reads
//! and method results are typed through the arguments, its method arguments and
//! explicit-type-argument constructor fields are checked against them, a store
//! into a field is checked against the field's type, and two instances with
//! different concrete arguments are distinct types. An argument-less spelling
//! (a bare `Box`, an erased `self`, a bare `Box(...)` constructor) and an
//! `Unknown` argument stay wildcards, so nothing that type-checked without
//! arguments is newly rejected. Before #2476 every case below was accepted by
//! sema and only caught (as a located error) in lowering (#2467). Host-only.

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
/// occurrence of `at` (searched after the library prefix).
#[track_caller]
fn assert_one(src: &str, code: &str, needles: &[&str], at: &str) {
    let errs = sema_errors(src);
    assert_eq!(errs.len(), 1, "expected exactly one error, got: {errs:?}");
    let (c, msg, start) = &errs[0];
    assert_eq!(c, code, "{errs:?}");
    for n in needles {
        assert!(msg.contains(n), "message {msg:?} lacks {n:?}");
    }
    let body = src.find("def main").expect("main");
    assert_eq!(
        *start,
        body + src[body..].find(at).expect("anchor"),
        "wrong span: {errs:?}"
    );
}

const BOX: &str = "\
struct Box[T]:
    T v

    def get(self) -> T:
        return self.v

    def put(self, T x):
        self.v = x

    def pair(self, T other) -> (T, T):
        return (self.v, other)

    def items(self) -> list[T]:
        return [self.v]

    def size(self) -> int64:
        return 1

struct Pair[K, V]:
    K key
    V val

    def k(self) -> K:
        return self.key

    def v(self) -> V:
        return self.val

    def swap(self) -> Pair[V, K]:
        return Pair[V, K](key=self.val, val=self.key)
";

fn prog(body: &str) -> String {
    format!("{BOX}\ndef main():\n{body}\n")
}

// --- the issue's four lines -------------------------------------------------

#[test]
fn method_result_is_typed_through_the_type_argument() {
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    str s = b.get()");
    assert_one(&src, "ZAP4001", &["int64", "str s"], "b.get()");
}

#[test]
fn field_read_is_typed_through_the_type_argument() {
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    str t = b.v");
    assert_one(&src, "ZAP4001", &["int64", "str t"], "b.v");
}

#[test]
fn instances_with_different_arguments_are_distinct() {
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    Box[str] c = b");
    assert_one(&src, "ZAP4001", &["Box[int64]", "Box[str] c"], "b\n");
}

#[test]
fn auto_binding_from_a_method_result_is_typed() {
    // `auto u = b.get()` is `int64`, so a later mismatch through it is caught.
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    auto u = b.get()\n    str w = u");
    assert_one(&src, "ZAP4001", &["int64", "str w"], "u\n");
}

// --- what stays accepted ------------------------------------------------------

#[test]
fn matching_uses_are_accepted() {
    assert_ok(&prog(
        "    Box[int64] b = Box[int64](v=1)\n    int64 x = b.get() + b.v\n    b.put(3)\n\
         \x20   Box[int64] c = b\n    list[int64] xs = b.items()\n    (int64, int64) p = b.pair(2)\n\
         \x20   print(x + len(xs) + p[0] + c.size())",
    ));
}

#[test]
fn untyped_literals_and_widening_into_the_instance() {
    assert_ok(&prog(
        "    Box[float64] f = Box[float64](v=1)\n    f.put(2)\n    float64 y = f.get()\n    print(y)",
    ));
}

#[test]
fn bare_generic_name_is_a_wildcard() {
    // An argument-less `Box` accepts and is accepted by every instance.
    assert_ok(&prog(
        "    Box[int64] b = Box[int64](v=1)\n    Box any = b\n    Box[str] s = Box[str](v=\"x\")\n\
         \x20   any = s\n    print(any.size())",
    ));
}

#[test]
fn bare_constructor_is_a_wildcard() {
    // The type arguments come from the annotation (#2467 lowering); sema does
    // not infer them from the field arguments, so no false rejection.
    assert_ok(&prog(
        "    Box[int64] a = Box(v=2)\n    Box[float64] b = Box(v=2)\n    print(a.get() + 1)\n    print(b.get())",
    ));
}

#[test]
fn erased_self_inside_the_generic_type_stays_loose() {
    // The `BOX` library itself (methods typed through `self`) type-checks.
    assert_ok(&prog("    print(1)"));
}

#[test]
fn unknown_argument_is_a_wildcard() {
    // A generic function's own type parameter resolves loosely inside its body.
    let src = format!(
        "{BOX}\ndef wrap[T](T x) -> Box[T]:\n    return Box[T](v=x)\n\n\
         def main():\n    Box[int64] b = wrap(1)\n    print(b.get())\n"
    );
    assert_ok(&src);
}

// --- method arguments ---------------------------------------------------------

#[test]
fn method_argument_is_checked_against_the_type_argument() {
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    b.put(\"no\")");
    assert_one(
        &src,
        "ZAP4021",
        &["argument 1", "'Box.put'", "str", "int64"],
        "\"no\"",
    );
}

#[test]
fn keyword_method_argument_is_checked_against_the_type_argument() {
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    b.put(x=\"no\")");
    assert_one(&src, "ZAP4022", &["'x'", "str", "int64"], "\"no\"");
}

#[test]
fn compound_method_results_substitute_inside() {
    let src = prog("    Box[str] b = Box[str](v=\"a\")\n    list[int64] xs = b.items()");
    assert_one(
        &src,
        "ZAP4001",
        &["list[str]", "list[int64] xs"],
        "b.items()",
    );
}

#[test]
fn tuple_method_result_substitutes() {
    let src = prog("    Box[str] b = Box[str](v=\"a\")\n    (int64, int64) p = b.pair(\"b\")");
    assert_one(&src, "ZAP4001", &["(str, str)"], "b.pair(");
}

// --- several type parameters ---------------------------------------------------

#[test]
fn two_parameter_instance_substitutes_each_parameter() {
    assert_ok(&prog(
        "    Pair[str, int64] p = Pair[str, int64](key=\"a\", val=1)\n    str k = p.k()\n\
         \x20   int64 v = p.v()\n    str k2 = p.key\n    print(k + k2)\n    print(v)",
    ));
    let src =
        prog("    Pair[str, int64] p = Pair[str, int64](key=\"a\", val=1)\n    str v = p.v()");
    assert_one(&src, "ZAP4001", &["int64", "str v"], "p.v()");
}

#[test]
fn argument_order_matters() {
    let src = prog(
        "    Pair[str, int64] p = Pair[str, int64](key=\"a\", val=1)\n    Pair[int64, str] q = p",
    );
    assert_one(
        &src,
        "ZAP4001",
        &["Pair[str, int64]", "Pair[int64, str] q"],
        "p\n",
    );
}

#[test]
fn method_returning_an_instance_of_its_own_type_substitutes() {
    // `swap() -> Pair[V, K]` on `Pair[str, int64]` is `Pair[int64, str]`.
    assert_ok(&prog(
        "    Pair[str, int64] p = Pair[str, int64](key=\"a\", val=1)\n    Pair[int64, str] q = p.swap()\n    print(q.k())",
    ));
    let src = prog(
        "    Pair[str, int64] p = Pair[str, int64](key=\"a\", val=1)\n    Pair[str, int64] q = p.swap()",
    );
    assert_one(
        &src,
        "ZAP4001",
        &["Pair[int64, str]", "Pair[str, int64] q"],
        "p.swap()",
    );
}

// --- nested instances and containers -----------------------------------------

#[test]
fn nested_instance_arguments_are_compared_structurally() {
    let src = prog("    Box[list[int64]] a = Box[list[int64]](v=[1])\n    Box[list[str]] b = a");
    assert_one(
        &src,
        "ZAP4001",
        &["Box[list[int64]]", "Box[list[str]] b"],
        "a\n",
    );
    let src = prog(
        "    Box[Box[int64]] a = Box[Box[int64]](v=Box[int64](v=1))\n    int64 x = a.get().get()\n    print(x)",
    );
    assert_ok(&src);
    let src = prog(
        "    Box[Box[int64]] a = Box[Box[int64]](v=Box[int64](v=1))\n    str x = a.get().get()",
    );
    assert_one(&src, "ZAP4001", &["int64", "str x"], "a.get()");
}

#[test]
fn instances_inside_collections_are_distinct() {
    let src = prog("    list[Box[int64]] xs = [Box[int64](v=1)]\n    list[Box[str]] ys = xs");
    assert_one(
        &src,
        "ZAP4001",
        &["list[Box[int64]]", "list[Box[str]] ys"],
        "xs\n",
    );
}

#[test]
fn parameter_and_return_positions_carry_arguments() {
    let src = format!(
        "{BOX}\ndef take(Box[str] b) -> int64:\n    return 1\n\n\
         def main():\n    print(take(Box[int64](v=1)))\n"
    );
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "ZAP4021", "{errs:?}");
    assert!(
        errs[0].1.contains("Box[int64]") && errs[0].1.contains("Box[str]"),
        "{errs:?}"
    );

    let src = format!(
        "{BOX}\ndef make() -> Box[str]:\n    return Box[int64](v=1)\n\ndef main():\n    print(make().get())\n"
    );
    let errs = sema_errors(&src);
    assert!(
        !errs.is_empty(),
        "return of a mismatched instance must be rejected"
    );
}

// --- constructor fields and field stores ---------------------------------------

#[test]
fn explicit_constructor_field_is_checked() {
    let src = prog("    Box[int64] b = Box[int64](v=\"bad\")");
    assert_one(
        &src,
        "ZAP4021",
        &["field 'v'", "Box[int64]", "int64", "str"],
        "\"bad\"",
    );
}

#[test]
fn explicit_constructor_positional_field_is_checked() {
    let src = prog("    Pair[str, int64] p = Pair[str, int64](\"a\", \"b\")");
    assert_one(&src, "ZAP4021", &["field 'val'", "int64", "str"], "\"b\"");
}

#[test]
fn field_store_is_checked_against_the_type_argument() {
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    b.v = \"z\"");
    assert_one(&src, "ZAP4001", &["field 'v'", "str", "int64"], "\"z\"");
}

#[test]
fn field_store_of_a_plain_struct_is_checked() {
    // The same check covers every user struct field store (found while
    // scanning #2476: field stores were not type-checked at all).
    let src = "struct S:\n    int64 x\n\ndef main():\n    S s = S(1)\n    s.x = \"a\"\n";
    assert_one(src, "ZAP4001", &["field 'x'", "str", "int64"], "\"a\"");
    assert_ok(
        "struct S:\n    float64 x\n\ndef main():\n    S s = S(1.0)\n    s.x = 2\n    print(s.x)\n",
    );
}

#[test]
fn field_store_through_self_in_a_generic_method_stays_loose() {
    assert_ok(&prog(
        "    Box[int64] b = Box[int64](v=1)\n    b.put(4)\n    b.v = 5\n    print(b.v)",
    ));
}

// --- generic enums ------------------------------------------------------------

const RES: &str = "\
enum Res[T]:
    Ok(T value)
    Err(str msg)

    def get_or(self, T d) -> T:
        match self:
            case Res.Ok(v):
                return v
            case Res.Err(_):
                return d
";

#[test]
fn generic_enum_instances_are_distinct_and_methods_substitute() {
    let src = format!("{RES}\ndef f(Res[int64] r) -> int64:\n    return r.get_or(0)\n\ndef main():\n    print(f(Res[int64].Ok(1)))\n");
    assert_ok(&src);
    let src = format!("{RES}\ndef f(Res[int64] r) -> str:\n    return r.get_or(0)\n\ndef main():\n    print(f(Res[int64].Ok(1)))\n");
    let errs = sema_errors(&src);
    assert!(
        !errs.is_empty(),
        "an int64 result returned as str must be rejected"
    );
    let src = format!("{RES}\ndef f(Res[int64] r) -> int64:\n    return r.get_or(\"d\")\n\ndef main():\n    print(f(Res[int64].Ok(1)))\n");
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].0, "ZAP4021", "{errs:?}");
    let src = format!(
        "{RES}\ndef f(Res[int64] r, Res[str] s):\n    s = r\n\ndef main():\n    print(1)\n"
    );
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(
        errs[0].1.contains("Res[int64]") && errs[0].1.contains("Res[str]"),
        "{errs:?}"
    );
}

// --- diagnostics render the arguments -------------------------------------------

#[test]
fn diagnostics_name_the_instance_with_its_arguments() {
    let src = prog("    Box[int64] b = Box[int64](v=1)\n    int64 x = b");
    let errs = sema_errors(&src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].1.contains("Box[int64]"), "{errs:?}");
}
