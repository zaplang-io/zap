//! Typed `getattr`/`setattr`/`hasattr` by a compile-time-constant name — sema
//! behaviour for #2191 (locked decision on #2191, ADR
//! `decisions/lang/2191-getattr-const-name.md`).
//!
//! Host-only (parse + sema, no LLVM). When the attribute name is a
//! compile-time-constant string literal AND the receiver is a plain
//! (non-`@reflect`) struct, these builtins take a strictly-more-precise TYPED
//! field-access path:
//!
//!   * `getattr(p, "f")` is exactly `p.f`, typed as the field's real static type
//!     (NOT widened to `Any`).
//!   * `hasattr(p, "f")` folds to a compile-time `bool`.
//!   * `setattr(p, "f", v)` is exactly `p.f = v`, a plain field store.
//!
//! The typed path's receiver scope (`value struct` gates `setattr`; enums,
//! scalars, collections, `Optional`, interface/function values and `Type`
//! handles have no named fields and are `ZAP4097`), the missing-field /
//! method-name compile errors (`ZAP4097`), and the `setattr` type-mismatch
//! (`ZAP4001`) are all pinned here. A runtime `str` name, or an `@reflect` /
//! `Any` receiver, still takes the unchanged dynamic path (#1731) — guarded
//! here as a regression. The lowered ZIR shape is pinned by
//! `crates/ir/tests/typed_attr_2191.rs`; end-to-end behaviour (the typed read /
//! store and the `hasattr` True/False fold) is the `typed_attr_2191*` goldens on
//! CI.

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

// A plain reference struct with two scalar fields, a nested-struct field, and a
// method (to exercise method-name rejection).
const SHAPE: &str = "struct Inner:\n\
    \x20   int64 v\n\
    struct P:\n\
    \x20   int64 x\n\
    \x20   str label\n\
    \x20   Inner inner\n\
    \x20   def area(self) -> int64:\n\
    \x20       return self.x\n\n";

const MK: &str = "    P p = P(1, \"o\", Inner(7))\n";

// A value struct (copy semantics): `setattr` is rejected, `getattr`/`hasattr`
// are allowed.
const VSHAPE: &str = "value struct V:\n\
    \x20   int64 x\n\
    \x20   int64 y\n\n";

// An `@reflect` struct — the dynamic-path receiver (#1731), every field boxable.
const RP: &str = "@reflect\nstruct RP:\n    float64 x\n    str label\n\n";

// ---- getattr: typed, the field's real static type --------------------------

#[test]
fn getattr_const_name_is_the_field_type_not_any() {
    // `getattr(p, "x")` is exactly `p.x`: an `int64`, assignable to an `int64`
    // binding WITHOUT an `Any` unbox (the #1731 dynamic form needs `as int64`).
    ok(&format!(
        "{SHAPE}def main():\n{MK}    int64 a = getattr(p, \"x\")\n    print(a)\n"
    ));
}

#[test]
fn getattr_const_name_str_field_is_str() {
    ok(&format!(
        "{SHAPE}def main():\n{MK}    str s = getattr(p, \"label\")\n    print(s)\n"
    ));
}

#[test]
fn getattr_const_name_nested_struct_field_is_the_struct_type() {
    // The field is a struct; its type is preserved, so a further field read on
    // the result type-checks.
    ok(&format!(
        "{SHAPE}def main():\n{MK}    Inner i = getattr(p, \"inner\")\n    int64 v = i.v\n    print(v)\n"
    ));
}

#[test]
fn getattr_const_name_field_flows_into_arithmetic() {
    // The typed result participates in `int64` arithmetic with no unbox.
    ok(&format!(
        "{SHAPE}def main():\n{MK}    int64 a = getattr(p, \"x\") + 1\n    print(a)\n"
    ));
}

#[test]
fn getattr_const_name_wrong_binding_type_is_rejected() {
    // `getattr(p, "x")` is `int64`; assigning it to a `str` is the ordinary
    // field-read mismatch (ZAP4001) — proving it is NOT the permissive `Any`.
    rejects(
        &format!("{SHAPE}def main():\n{MK}    str s = getattr(p, \"x\")\n    print(s)\n"),
        "ZAP4001",
    );
}

#[test]
fn getattr_const_name_missing_field_is_a_compile_error() {
    rejects(
        &format!("{SHAPE}def main():\n{MK}    auto a = getattr(p, \"nope\")\n    print(a)\n"),
        "ZAP4097",
    );
}

#[test]
fn getattr_const_name_method_is_a_compile_error() {
    // Methods are not accessible via these builtins in v1 (no bound-method
    // values yet).
    rejects(
        &format!("{SHAPE}def main():\n{MK}    auto a = getattr(p, \"area\")\n    print(a)\n"),
        "ZAP4097",
    );
}

// ---- hasattr: a compile-time bool fold -------------------------------------

#[test]
fn hasattr_const_name_present_field_type_checks_as_bool() {
    ok(&format!(
        "{SHAPE}def main():\n{MK}    bool h = hasattr(p, \"x\")\n    print(h)\n"
    ));
}

#[test]
fn hasattr_const_name_missing_field_is_not_an_error() {
    // A missing name is simply the `False` fold — never a compile error (unlike
    // getattr/setattr), since hasattr is a presence test.
    ok(&format!(
        "{SHAPE}def main():\n{MK}    print(hasattr(p, \"nope\"))\n"
    ));
}

#[test]
fn hasattr_const_name_method_is_not_an_error() {
    // A method name folds to `False` in v1 (data fields only); never an error.
    ok(&format!(
        "{SHAPE}def main():\n{MK}    print(hasattr(p, \"area\"))\n"
    ));
}

#[test]
fn hasattr_const_name_in_an_if_condition() {
    ok(&format!(
        "{SHAPE}def main():\n{MK}    if hasattr(p, \"label\"):\n        print(1)\n"
    ));
}

// ---- setattr: exactly `p.f = v` --------------------------------------------

#[test]
fn setattr_const_name_stores_the_field() {
    ok(&format!(
        "{SHAPE}def main():\n{MK}    setattr(p, \"x\", 5)\n    print(p.x)\n"
    ));
}

#[test]
fn setattr_const_name_str_field() {
    ok(&format!(
        "{SHAPE}def main():\n{MK}    setattr(p, \"label\", \"moved\")\n    print(p.label)\n"
    ));
}

#[test]
fn setattr_const_name_accepts_a_bare_value_not_an_any() {
    // The typed form is a plain field store, so the value is NOT required to be
    // boxed as `Any` (the #1731 dynamic form requires `Any(5)`).
    ok(&format!(
        "{SHAPE}def main():\n{MK}    setattr(p, \"x\", 5)\n    setattr(p, \"label\", \"m\")\n"
    ));
}

#[test]
fn setattr_const_name_type_mismatch_is_rejected() {
    // Storing a `str` into an `int64` field is the ordinary assignment mismatch.
    rejects(
        &format!("{SHAPE}def main():\n{MK}    setattr(p, \"x\", \"bad\")\n"),
        "ZAP4001",
    );
}

#[test]
fn setattr_const_name_missing_field_is_a_compile_error() {
    rejects(
        &format!("{SHAPE}def main():\n{MK}    setattr(p, \"nope\", 1)\n"),
        "ZAP4097",
    );
}

#[test]
fn setattr_const_name_method_is_a_compile_error() {
    rejects(
        &format!("{SHAPE}def main():\n{MK}    setattr(p, \"area\", 1)\n"),
        "ZAP4097",
    );
}

// ---- value struct: get/has yes, set no -------------------------------------

#[test]
fn getattr_const_name_on_a_value_struct_is_typed() {
    ok(&format!(
        "{VSHAPE}def main():\n    V v = V(1, 2)\n    int64 a = getattr(v, \"x\")\n    print(a)\n"
    ));
}

#[test]
fn hasattr_const_name_on_a_value_struct_folds() {
    ok(&format!(
        "{VSHAPE}def main():\n    V v = V(1, 2)\n    print(hasattr(v, \"y\"))\n    print(hasattr(v, \"z\"))\n"
    ));
}

#[test]
fn setattr_const_name_on_a_value_struct_is_a_compile_error() {
    // Copy-on-receipt semantics make a reflective store misleading — rejected,
    // with a nudge to direct field assignment.
    rejects(
        &format!(
            "{VSHAPE}def main():\n    V v = V(1, 2)\n    setattr(v, \"x\", 5)\n    print(v.x)\n"
        ),
        "ZAP4097",
    );
}

// ---- receiver scope: a constant name needs named data fields ----------------

#[test]
fn getattr_const_name_on_a_scalar_is_a_compile_error() {
    rejects(
        "def main():\n    int64 n = 3\n    auto a = getattr(n, \"x\")\n    print(a)\n",
        "ZAP4097",
    );
}

#[test]
fn getattr_const_name_on_a_str_is_a_compile_error() {
    rejects(
        "def main():\n    str s = \"hi\"\n    auto a = getattr(s, \"x\")\n    print(a)\n",
        "ZAP4097",
    );
}

#[test]
fn getattr_const_name_on_a_list_is_a_compile_error() {
    rejects(
        "def main():\n    list[int64] xs = [1, 2]\n    auto a = getattr(xs, \"x\")\n    print(a)\n",
        "ZAP4097",
    );
}

#[test]
fn getattr_const_name_on_a_dict_is_a_compile_error() {
    rejects(
        "def main():\n    dict[str, int64] d = {\"a\": 1}\n    auto a = getattr(d, \"x\")\n    print(a)\n",
        "ZAP4097",
    );
}

#[test]
fn hasattr_const_name_on_a_scalar_is_a_compile_error() {
    rejects(
        "def main():\n    int64 n = 3\n    print(hasattr(n, \"x\"))\n",
        "ZAP4097",
    );
}

#[test]
fn setattr_const_name_on_a_scalar_is_a_compile_error() {
    rejects(
        "def main():\n    int64 n = 3\n    setattr(n, \"x\", 1)\n",
        "ZAP4097",
    );
}

#[test]
fn getattr_const_name_on_an_enum_value_is_a_compile_error() {
    rejects(
        "enum Color:\n    Red\n    Green\n\ndef main():\n    Color c = Color.Red\n    auto a = getattr(c, \"x\")\n    print(a)\n",
        "ZAP4097",
    );
}

#[test]
fn getattr_const_name_on_a_type_handle_is_a_compile_error() {
    // `type(x)` is a `Type` handle (#1730) — no named data fields.
    rejects(
        &format!("{SHAPE}def main():\n{MK}    auto t = type(p)\n    auto a = getattr(t, \"x\")\n    print(a)\n"),
        "ZAP4097",
    );
}

#[test]
fn getattr_const_name_on_an_interface_value_is_a_compile_error() {
    // An interface value has no named data fields; a constant name is rejected.
    let src = "interface Shape:\n\
        \x20   def area(self) -> int64\n\
        struct Sq:\n\
        \x20   int64 side\n\
        \x20   def area(self) -> int64:\n\
        \x20       return self.side\n\
        def main():\n\
        \x20   Shape s = Sq(2)\n\
        \x20   auto a = getattr(s, \"side\")\n\
        \x20   print(a)\n";
    rejects(src, "ZAP4097");
}

// ---- regression: the dynamic `@reflect` path (#1731) is unchanged -----------

#[test]
fn getattr_const_name_on_a_reflect_struct_stays_dynamic_any() {
    // On an `@reflect` receiver a literal name keeps the dynamic path: the
    // result is `Any`, so a bare assignment to the field type is still rejected
    // (it needs an explicit `as` unbox).
    rejects(
        &format!("{RP}def main():\n    RP r = RP(1.0, \"o\")\n    float64 x = getattr(r, \"x\")\n    print(x)\n"),
        "ZAP4001",
    );
}

#[test]
fn getattr_const_name_on_a_reflect_struct_unboxes() {
    // The dynamic `Any` result unboxes back to the field type with `as`.
    ok(&format!(
        "{RP}def main():\n    RP r = RP(1.0, \"o\")\n    print(getattr(r, \"x\") as float64)\n"
    ));
}

#[test]
fn setattr_const_name_on_a_reflect_struct_requires_an_any_value() {
    // The dynamic `setattr` still requires an `Any` value — a bare value is the
    // #1731 ZAP4095 error, NOT the typed store.
    rejects(
        &format!("{RP}def main():\n    RP r = RP(1.0, \"o\")\n    setattr(r, \"x\", 2.0)\n"),
        "ZAP4095",
    );
}

#[test]
fn setattr_const_name_on_a_reflect_struct_with_an_any_value_is_ok() {
    ok(&format!(
        "{RP}def main():\n    RP r = RP(1.0, \"o\")\n    setattr(r, \"x\", Any(2.0))\n"
    ));
}

#[test]
fn runtime_name_on_a_plain_struct_still_needs_reflect() {
    // A RUNTIME `str` name on a plain struct is the unchanged dynamic path, which
    // requires `@reflect` (ZAP4095) — the typed path is literal-name only.
    rejects(
        &format!(
            "{SHAPE}def main():\n{MK}    str f = \"x\"\n    auto a = getattr(p, f)\n    print(a)\n"
        ),
        "ZAP4095",
    );
}

#[test]
fn fstring_name_on_a_plain_struct_is_not_the_typed_path() {
    // An f-string is a runtime value, not a compile-time-constant literal, so it
    // takes the dynamic path (ZAP4095 on a plain struct).
    rejects(
        &format!(
            "{SHAPE}def main():\n{MK}    auto a = getattr(p, f\"{{\\\"x\\\"}}\")\n    print(a)\n"
        ),
        "ZAP4095",
    );
}
