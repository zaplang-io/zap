//! Runtime-name attribute access over an `@reflect` type — sema behaviour for
//! #1731 (ADR `decisions/lang/1724-any-type.md` point 10).
//!
//! Host-only (parse + sema, no LLVM). Pins the type rules for the runtime-name
//! accessors (`getattr` → `Any`, `hasattr` → `bool`, `setattr` accepting an
//! `Any` value) and the `@reflect` opt-in: the receiver must be a type that
//! opts in with `@reflect`, a `@reflect` type must be a non-generic reference
//! `struct` whose every field is `Any`-boxable, `setattr`'s value must be an
//! `Any`, and `delattr` is rejected outright — all `ZAP4095` (the `@reflect`
//! argument/target shape is `ZAP5041`/`ZAP5047`). The lowered dispatch shape is
//! pinned by `crates/ir/tests/reflect_attr_1731.rs`; end-to-end behaviour (hit /
//! `AttributeError` miss / `TypeError` mismatch) is the `reflect_*_1731` goldens
//! on CI.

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

// ---- positive: the accessors type as specified ------------------------------

#[test]
fn getattr_runtime_name_is_any() {
    // A runtime (variable) name, and the result unboxed back to the field type.
    ok(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    str f = \"x\"\n    \
         Any v = getattr(p, f)\n    float64 x = v as float64\n    print(x)\n"
    ));
}

#[test]
fn getattr_literal_name_also_any() {
    // On an `@reflect` receiver a literal name still routes through the dynamic
    // `Any` path: the result is `Any`, not the field type. (The typed literal
    // form, #2191, fires only on a NON-`@reflect` struct — see
    // `typed_attr_2191.rs`.)
    ok(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
         print(getattr(p, \"label\") as str)\n"
    ));
}

#[test]
fn hasattr_is_bool() {
    ok(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    str f = \"y\"\n    \
         bool h = hasattr(p, f)\n    print(h)\n    print(hasattr(p, \"z\"))\n"
    ));
}

#[test]
fn setattr_accepts_an_any_value() {
    ok(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    str f = \"x\"\n    \
         setattr(p, f, Any(10.0))\n    setattr(p, \"label\", Any(\"moved\"))\n"
    ));
}

#[test]
fn getattr_result_is_not_the_field_type() {
    // The result is `Any`, so assigning it directly to the field's static type
    // (without an unbox) is a type error — the dynamic boundary is explicit.
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             float64 x = getattr(p, \"x\")\n    print(x)\n"
        ),
        "ZAP4001",
    );
}

// ---- opt-in: the receiver must be an `@reflect` type ------------------------

#[test]
fn getattr_on_non_reflect_struct_rejected() {
    rejects(
        "struct Point:\n    float64 x\n\ndef main():\n    Point p = Point(1.0)\n    \
         str f = \"x\"\n    print(getattr(p, f) as float64)\n",
        "ZAP4095",
    );
}

#[test]
fn hasattr_on_non_reflect_struct_rejected() {
    // A RUNTIME name on a plain struct is the dynamic path, which needs
    // `@reflect` (a literal name is the #2191 typed fold, covered separately).
    rejects(
        "struct Point:\n    float64 x\n\ndef main():\n    Point p = Point(1.0)\n    \
         str f = \"x\"\n    print(hasattr(p, f))\n",
        "ZAP4095",
    );
}

#[test]
fn setattr_on_non_reflect_struct_rejected() {
    // A RUNTIME name on a plain struct is the dynamic path, which needs
    // `@reflect` (a literal name is the #2191 typed store, covered separately).
    rejects(
        "struct Point:\n    float64 x\n\ndef main():\n    Point p = Point(1.0)\n    \
         str f = \"x\"\n    setattr(p, f, Any(2.0))\n",
        "ZAP4095",
    );
}

#[test]
fn getattr_on_a_scalar_receiver_rejected() {
    rejects(
        "def main():\n    int64 n = 3\n    str f = \"x\"\n    print(getattr(n, f) as int64)\n",
        "ZAP4095",
    );
}

// ---- `@reflect` well-formedness ---------------------------------------------

#[test]
fn reflect_on_value_struct_rejected() {
    rejects(
        "@reflect\nvalue struct Point:\n    float64 x\n    float64 y\n\n\
         def main():\n    Point p = Point(1.0, 2.0)\n    print(hasattr(p, \"x\"))\n",
        "ZAP4095",
    );
}

#[test]
fn reflect_on_generic_struct_rejected() {
    rejects(
        "@reflect\nstruct Box[T]:\n    T item\n\n\
         def main():\n    Box[int64] b = Box[int64](1)\n    print(hasattr(b, \"item\"))\n",
        "ZAP4095",
    );
}

#[test]
fn reflect_with_unboxable_field_rejected() {
    // `uint64` has no `Any` descriptor in v1, so a `getattr` could not box it.
    rejects(
        "@reflect\nstruct Counter:\n    uint64 n\n\n\
         def main():\n    Counter c = Counter(1)\n    print(hasattr(c, \"n\"))\n",
        "ZAP4095",
    );
}

#[test]
fn reflect_with_any_field_rejected() {
    // An `Any`-typed field is excluded in v1 (boxed vs inline representation).
    rejects(
        "@reflect\nstruct Cell:\n    Any v\n\n\
         def main():\n    Cell c = Cell(Any(1))\n    print(hasattr(c, \"v\"))\n",
        "ZAP4095",
    );
}

#[test]
fn reflect_with_struct_field_ok() {
    // A field that is itself a (reference) struct boxes to a heap pointer — it is
    // `Any`-boxable, so a `@reflect` type may hold one.
    ok(
        "struct Inner:\n    int64 a\n\n@reflect\nstruct Outer:\n    Inner inner\n    int64 n\n\n\
        def main():\n    Outer o = Outer(Inner(1), 2)\n    print(getattr(o, \"n\") as int64)\n",
    );
}

#[test]
fn reflect_takes_no_arguments() {
    rejects(
        "@reflect(\"x\")\nstruct Point:\n    float64 x\n\ndef main():\n    print(1)\n",
        "ZAP5041",
    );
}

#[test]
fn reflect_on_a_function_rejected() {
    // `@reflect` applies to a `struct`, not a function.
    let e = errors("@reflect\ndef main():\n    print(1)\n");
    assert!(
        !e.is_empty(),
        "expected @reflect on a function to be rejected"
    );
}

// ---- value shape, name shape, arity, and `delattr` --------------------------

#[test]
fn setattr_value_must_be_any() {
    // A bare (non-`Any`) value is rejected: the store crosses the dynamic
    // boundary, so it must be explicitly boxed.
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             setattr(p, \"x\", 10.0)\n"
        ),
        "ZAP4095",
    );
}

#[test]
fn attribute_name_must_be_str() {
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             print(getattr(p, 5) as float64)\n"
        ),
        "ZAP4095",
    );
}

#[test]
fn getattr_arity_is_two() {
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             print(getattr(p) as float64)\n"
        ),
        "ZAP4025",
    );
}

#[test]
fn setattr_arity_is_three() {
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             setattr(p, \"x\")\n"
        ),
        "ZAP4025",
    );
}

#[test]
fn delattr_is_rejected() {
    rejects(
        &format!(
            "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    \
             delattr(p, \"x\")\n"
        ),
        "ZAP4095",
    );
}

#[test]
fn attribute_error_is_a_catchable_exception_name() {
    // `AttributeError` is a built-in exception name usable in `except`.
    ok(&format!(
        "{POINT}def main():\n    Point p = Point(1.0, 2.0, \"o\")\n    try:\n        \
         Any v = getattr(p, \"z\")\n        print(v as float64)\n    \
         except AttributeError as e:\n        print(e)\n"
    ));
}
