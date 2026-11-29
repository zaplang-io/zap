//! `vars(obj) -> dict[str, Any]` — sema behaviour for #1732 (ADR
//! `decisions/lang/1724-any-type.md` point 10, the final sub-issue of the `Any`
//! epic #1724).
//!
//! Host-only (parse + sema, no LLVM). Pins the `vars` contract: it is available
//! only on a type that opts into runtime field reflection with `@reflect`
//! (shared with #1731's accessors), it takes exactly one positional argument,
//! and it returns `dict[str, Any]` — a string-keyed dict of the object's data
//! fields boxed into the universal `Any`. A non-`@reflect` receiver, a
//! non-struct receiver, or a wrong-arity / keyword call is rejected. The lowered
//! shape is pinned by `crates/ir/tests/vars_1732.rs`; end-to-end behaviour (field
//! snapshot / empty struct / nested struct / independence) is the `vars_*_1732`
//! goldens on CI.

use zapc_sema::check_str;

#[track_caller]
fn errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn ok(src: &str) {
    let e = errors(src);
    assert!(e.is_empty(), "expected no sema errors, got: {e:?}");
}

#[track_caller]
fn count_code(src: &str, want: &str) -> usize {
    errors(src).iter().filter(|(c, _)| c == want).count()
}

#[track_caller]
fn rejects(src: &str, want: &str) {
    assert!(
        count_code(src, want) >= 1,
        "expected a {want} error, got: {:?}",
        errors(src)
    );
}

const POINT: &str = "@reflect\nstruct Point:\n    float64 x\n    float64 y\n    str label\n\n";

// ---- positive: `vars` types as `dict[str, Any]` -----------------------------

#[test]
fn vars_returns_dict_str_any() {
    // The result binds to a `dict[str, Any]` annotation with no error.
    ok(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
         dict[str, Any] d = vars(p)\n    print(len(d))\n"
    ));
}

#[test]
fn vars_values_unbox_back_to_field_types() {
    // Each value is an `Any`, unboxed back to its field's static type with
    // `x as T` — the heterogeneous-value shape `Any` makes expressible.
    ok(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
         dict[str, Any] d = vars(p)\n    \
         float64 x = d[\"x\"] as float64\n    \
         str lbl = d[\"label\"] as str\n    print(x)\n    print(lbl)\n"
    ));
}

#[test]
fn vars_on_empty_reflect_struct_is_ok() {
    // An empty `@reflect` struct is a valid receiver (its field set is empty).
    ok("@reflect\nstruct Empty:\n    pass\n\ndef main():\n    \
        dict[str, Any] d = vars(Empty())\n    print(len(d))\n");
}

#[test]
fn vars_nested_struct_field_is_any_valued() {
    // A nested struct field is a `dict` value of type `Any` (holding the nested
    // struct), unboxed back to the nested type — never flattened. The nested
    // type need not itself be `@reflect`.
    ok(
        "struct Inner:\n    int64 v\n\n@reflect\nstruct Outer:\n    Inner inner\n    \
        str tag\n\ndef main():\n    dict[str, Any] d = vars(Outer(Inner(1), \"t\"))\n    \
        Inner got = d[\"inner\"] as Inner\n    print(got.v)\n",
    );
}

// ---- negative: wrong return type --------------------------------------------

#[test]
fn vars_result_is_not_a_bare_dict_value() {
    // The value side is `Any`, not a concrete type, so binding to
    // `dict[str, float64]` is an assignment mismatch (ZAP4001).
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             dict[str, float64] d = vars(p)\n    print(len(d))\n"
        ),
        "ZAP4001",
    );
}

#[test]
fn vars_result_is_not_a_scalar() {
    // Binding the `dict` result to a scalar is an assignment mismatch (ZAP4001).
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             int64 n = vars(p)\n    print(n)\n"
        ),
        "ZAP4001",
    );
}

// ---- negative: the `@reflect` opt-in gate (ZAP4095) -------------------------

#[test]
fn vars_on_non_reflect_struct_rejected() {
    // An ordinary (non-`@reflect`) struct carries no runtime field snapshot.
    rejects(
        "struct Plain:\n    int64 a\n\ndef main():\n    \
         dict[str, Any] d = vars(Plain(1))\n    print(len(d))\n",
        "ZAP4095",
    );
}

#[test]
fn vars_on_non_struct_receiver_rejected() {
    // A scalar receiver is not an `@reflect` struct.
    rejects(
        "def main():\n    dict[str, Any] d = vars(3)\n    print(len(d))\n",
        "ZAP4095",
    );
}

// ---- negative: arity / keyword shape (ZAP4025) ------------------------------

#[test]
fn vars_requires_exactly_one_argument() {
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             dict[str, Any] d = vars(p, p)\n    print(len(d))\n"
        ),
        "ZAP4025",
    );
    rejects(
        "def main():\n    dict[str, Any] d = vars()\n    print(len(d))\n",
        "ZAP4025",
    );
}

#[test]
fn vars_rejects_keyword_argument() {
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             dict[str, Any] d = vars(obj=p)\n    print(len(d))\n"
        ),
        "ZAP4025",
    );
}
