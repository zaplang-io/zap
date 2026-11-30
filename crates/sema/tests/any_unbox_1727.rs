//! `Any` unbox surface — sema (type-check) behaviour for #1727
//! (ADR `decisions/lang/1724-any-type.md`).
//!
//! Host-only (parse + sema, no LLVM). Pins the type rules of the unbox
//! spellings and their diagnostics: `anyval as T` (checked downcast, result
//! type `T`), `x as Any` (the widening box, equivalent to `Any(x)`, result
//! `Any`), and `isinstance(anyval, T)` (runtime type test, result `bool`).
//! The runtime descriptor compare / `TypeError` raise and the exact unboxed
//! values are pinned by `crates/ir/tests/any_unbox_1727.rs` (lowering) and the
//! `any_unbox_*` goldens (end-to-end, both GC builds) on CI.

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

// ---- `anyval as T` — the checked downcast type rule ----------------------

#[test]
fn downcast_scalar_yields_the_concrete_type() {
    ok("def main():\n    Any a = Any(42)\n    int64 n = a as int64\n");
    ok("def main():\n    Any a = Any(3.5)\n    float64 f = a as float64\n");
    ok("def main():\n    Any a = Any(True)\n    bool b = a as bool\n");
}

#[test]
fn downcast_str_and_collection_payloads() {
    ok("def main():\n    Any a = Any(\"hi\")\n    str s = a as str\n");
    ok("def main():\n    Any a = Any([1, 2, 3])\n    list[int64] xs = a as list[int64]\n");
}

#[test]
fn downcast_struct_payload() {
    ok(concat!(
        "struct Point:\n    int64 x\n    int64 y\n\n",
        "def main():\n    Any a = Any(Point(1, 2))\n    Point p = a as Point\n",
    ));
}

#[test]
fn downcast_result_must_match_the_binding_type() {
    // `a as int64` is `int64`, so assigning it into a `str` slot is a plain
    // assignability error (ZAP4001) — the cast pins the result type.
    code(
        "def main():\n    Any a = Any(42)\n    str s = a as int64\n",
        "ZAP4001",
    );
}

// ---- `x as Any` — the widening box (same surface as `Any(x)`) -------------

#[test]
fn widen_to_any_boxes() {
    ok("def main():\n    int64 n = 7\n    Any a = n as Any\n");
    ok("def main():\n    Any a = \"hi\" as Any\n");
    // Re-boxing an `Any` is the identity, still `Any`.
    ok("def main():\n    Any a = Any(1)\n    Any b = a as Any\n");
}

// ---- `isinstance(x, T)` — the runtime type test --------------------------

#[test]
fn isinstance_on_an_any_is_bool() {
    ok("def main():\n    Any a = Any(42)\n    bool b = isinstance(a, int64)\n");
    ok("def main():\n    Any a = Any(\"x\")\n    bool b = isinstance(a, str)\n");
    ok(concat!(
        "struct Point:\n    int64 x\n    int64 y\n\n",
        "def main():\n    Any a = Any(Point(1, 2))\n    bool b = isinstance(a, Point)\n",
    ));
}

#[test]
fn isinstance_in_a_guard_then_downcast() {
    ok(concat!(
        "struct Circle:\n    float64 r\n\n",
        "def main():\n    Any x = Any(Circle(1.0))\n",
        "    if isinstance(x, Circle):\n        Circle c = x as Circle\n",
    ));
}

// ---- diagnostics ----------------------------------------------------------

#[test]
fn as_between_two_non_any_types_is_rejected() {
    // `as` is the `Any` boundary cast, not a numeric conversion.
    code(
        "def main():\n    int64 n = 5\n    str s = n as str\n",
        "ZAP4093",
    );
}

#[test]
fn downcast_to_a_non_boxable_type_is_rejected() {
    // `bytes` is not a type an `Any` can hold (a documented follow-up on #1724).
    code(
        "def main():\n    Any a = Any(1)\n    bytes z = a as bytes\n",
        "ZAP4093",
    );
}

#[test]
fn isinstance_on_a_static_receiver_is_now_allowed_and_decidable() {
    // #1383 superseded the #1727 "requires an `Any` receiver" rule: a
    // statically-typed receiver is allowed and the test is decided at compile
    // time (a non-fatal ZAP5142 advisory, pinned in `introspection_1383.rs`),
    // so this is no longer the ZAP4093 error it was under #1727 alone.
    ok("def main():\n    int64 n = 5\n    bool b = isinstance(n, int64)\n");
}

#[test]
fn isinstance_wrong_arity_is_rejected() {
    code(
        "def main():\n    Any a = Any(1)\n    bool b = isinstance(a)\n",
        "ZAP4025",
    );
}

#[test]
fn widen_a_non_boxable_value_to_any_is_rejected() {
    // Boxing a `bytes` is a documented follow-up (ZAP4024), the same as `Any(x)`.
    code(
        "def main():\n    bytes b = b\"x\"\n    Any a = b as Any\n",
        "ZAP4024",
    );
}
