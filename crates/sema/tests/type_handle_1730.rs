//! `type(x)` -> first-class `Type` handle — sema (type-check) behaviour for
//! #1730 (ADR `decisions/lang/1724-any-type.md` #6).
//!
//! Host-only (parse + sema, no LLVM). Pins the type rules of the handle: the
//! bare `Type` annotation, `type(x)` yielding a `Type`, `.name` -> `str`, the
//! identity `==` / `!=` (handle-vs-handle only), and `isinstance(x, t)` taking a
//! `Type` handle as its second operand (alongside the existing type-name form).
//! The runtime descriptor compare, the emitted instructions, and the exact
//! names/booleans are pinned by `crates/ir/tests/type_handle_1730.rs` (lowering)
//! and the `type_handle_*` goldens (end-to-end, both GC builds) on CI.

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
fn code(src: &str, want: &str) {
    let e = errors(src);
    assert!(
        e.iter().any(|(c, _)| c == want),
        "expected a {want} error, got: {e:?}",
    );
}

// ---- `type(x)` yields a `Type` handle, bindable to a bare `Type` ----------

#[test]
fn type_of_any_binds_to_type_annotation() {
    ok("def main():\n    Any a = Any(42)\n    Type t = type(a)\n");
}

#[test]
fn type_of_each_static_scalar_kind() {
    ok("def main():\n    Type t = type(42)\n");
    ok("def main():\n    Type t = type(3.5)\n");
    ok("def main():\n    Type t = type(True)\n");
    ok("def main():\n    Type t = type('c')\n");
}

#[test]
fn type_of_str_and_collection_receivers() {
    ok("def main():\n    Type t = type(\"hi\")\n");
    ok("def main():\n    Type t = type([1, 2, 3])\n");
    ok("def main():\n    Type t = type({1: 2})\n");
    ok("def main():\n    Type t = type({1, 2})\n");
}

#[test]
fn type_of_struct_and_enum_receivers() {
    ok(concat!(
        "struct Point:\n    int64 x\n    int64 y\n\n",
        "def main():\n    Type t = type(Point(1, 2))\n",
    ));
    // A tier-3 (data-carrying) enum boxes to a heap pointer, so it has a
    // descriptor and is a valid receiver. A tier-1 (scalar-discriminant) enum is
    // deferred — the same `any_boxable` set as #1727 (see the reject test below).
    ok(concat!(
        "enum Shape:\n    Circle(float64 r)\n    Square(float64 s)\n\n",
        "def main():\n    Type t = type(Shape.Circle(1.0))\n",
    ));
}

#[test]
fn type_of_unsupported_receiver_is_rejected() {
    // A tier-1 enum has no dedicated descriptor yet (a documented #1724
    // follow-up, matching `Any`'s boxable set).
    code(
        concat!(
            "enum Color:\n    RED\n    GREEN\n\n",
            "def main():\n    Type t = type(Color.RED)\n",
        ),
        "ZAP4093",
    );
}

// ---- `.name` -> str --------------------------------------------------------

#[test]
fn name_attr_yields_str() {
    ok("def main():\n    Any a = Any(42)\n    str n = type(a).name\n");
    ok("def main():\n    Type t = type(\"hi\")\n    str n = t.name\n");
}

#[test]
fn name_is_the_only_attribute() {
    code(
        "def main():\n    Type t = type(42)\n    auto bogus = t.kind\n",
        "ZAP4062",
    );
}

// ---- identity `==` / `!=` --------------------------------------------------

#[test]
fn handle_equality_yields_bool() {
    ok("def main():\n    bool b = type(1) == type(2)\n");
    ok("def main():\n    bool b = type(1) != type(\"x\")\n");
    ok(concat!(
        "def main():\n    Type a = type(1)\n    Type b = type(2)\n",
        "    bool eq = a == b\n",
    ));
}

#[test]
fn handle_compared_with_non_handle_is_rejected() {
    // A `Type` handle compares only with another `Type` handle.
    code("def main():\n    bool b = type(1) == 5\n", "ZAP4012");
    code(
        "def main():\n    Type t = type(1)\n    bool b = t == \"int64\"\n",
        "ZAP4012",
    );
}

// ---- `isinstance(x, t)` — a `Type` handle as the second operand -----------

#[test]
fn isinstance_accepts_a_type_handle() {
    ok(concat!(
        "def main():\n    Any a = Any(42)\n    Type t = type(a)\n",
        "    bool b = isinstance(a, t)\n",
    ));
}

#[test]
fn isinstance_accepts_a_type_call_directly() {
    ok(concat!(
        "def main():\n    Any a = Any(42)\n    Any b = Any(7)\n",
        "    bool same = isinstance(a, type(b))\n",
    ));
}

#[test]
fn isinstance_still_accepts_a_type_name() {
    // The #1727 type-name form is unchanged by the #1730 handle form.
    ok("def main():\n    Any a = Any(42)\n    bool b = isinstance(a, int64)\n");
}

#[test]
fn isinstance_rejects_a_non_handle_non_type_value() {
    // A plain value that is neither a type name nor a `Type` handle.
    code(
        "def main():\n    Any a = Any(42)\n    int64 n = 5\n    bool b = isinstance(a, n)\n",
        "ZAP4093",
    );
}

// ---- argument / receiver arity + receiver-type rules ----------------------

#[test]
fn type_requires_exactly_one_argument() {
    code("def main():\n    auto t = type()\n", "ZAP4025");
    code("def main():\n    auto t = type(1, 2)\n", "ZAP4025");
}

// ---- bare `Type` vs parameterized `Type[T]` (the #1527 type value) ---------

#[test]
fn bare_type_and_parameterized_type_are_distinct() {
    // A bare `Type` handle is not assignable to/from the #1527 `Type[int64]`
    // type value: they are different kinds (runtime handle vs compile-time
    // type-id token).
    code(
        "def main():\n    Type[int64] tv = int64\n    Type h = tv\n",
        "ZAP4001",
    );
}
