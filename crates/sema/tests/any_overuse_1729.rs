//! The `Any`-overuse lint (ZAP5141) and its `@dynamic` opt-out (#1729, ADR
//! `decisions/lang/1724-any-type.md`).
//!
//! `Any` is the dynamic-boundary escape hatch, not a general-purpose type:
//! generics are the advertised default. This default-on, non-fatal lint fires
//! wherever `Any` appears in a declaration's type *surface* a type parameter
//! `[T]` would usually have served — a function parameter type, a function
//! return type, or a struct field — whether bare or nested as a container
//! element. The `@dynamic` marker (on a `fn`, a parameter, a struct field, or a
//! `struct`) opts a genuine dynamic boundary out, mirroring the `@shareable` /
//! `@scoped` contagion-lint escape markers; a per-site `# noqa` also suppresses
//! it like any other warning.
//!
//! These tests are intent documentation: every fires-case, every suppression
//! path, and every out-of-scope position (local/global annotations, boxing
//! expressions, generics) is pinned so a later change cannot silently widen or
//! narrow the lint. The warnings are read through [`warnings_str`], the real
//! user-visible warning surface (per-site suppression already applied).

use zapc_sema::{check_str, warnings_str};

/// Count the ZAP5141 warnings `src` raises (after `# noqa` suppression). Also
/// asserts `src` lexes and parses and raises no *errors* — the lint is a pure
/// non-fatal advisory, so a linted program must still be well-formed.
#[track_caller]
fn overuse_count(src: &str) -> usize {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(
        lerrs.is_empty(),
        "unexpected lex errors for {src:?}: {lerrs:?}"
    );
    assert!(
        perrs.is_empty(),
        "unexpected parse errors for {src:?}: {perrs:?}"
    );
    assert!(
        terrs.is_empty(),
        "the overuse lint must not raise errors, only warnings; got for {src:?}: {:?}",
        terrs
            .iter()
            .map(|e| (e.code.to_string(), &e.message))
            .collect::<Vec<_>>()
    );
    warnings_str(src)
        .iter()
        .filter(|w| w.code.to_string() == "ZAP5141")
        .count()
}

/// Assert `src` fires the lint exactly `n` times.
#[track_caller]
fn fires(src: &str, n: usize) {
    let got = overuse_count(src);
    assert_eq!(
        got, n,
        "expected {n} ZAP5141 warning(s) for {src:?}, got {got}"
    );
}

/// Assert `src` raises no overuse warning (the clean / suppressed / out-of-scope
/// cases).
#[track_caller]
fn silent(src: &str) {
    fires(src, 0);
}

/// Error codes raised by `src` (for the decorator well-formedness cases, which
/// are real errors, not warnings).
#[track_caller]
fn error_codes(src: &str) -> Vec<String> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs.iter().map(|e| e.code.to_string()).collect()
}

// ======================================================================
// FIRES — `Any` in a position a type parameter `[T]` would serve.
// ======================================================================

#[test]
fn bare_any_parameter_fires() {
    fires("def f(Any x):\n    pass\n", 1);
}

#[test]
fn bare_any_return_fires() {
    fires("def f(int64 n) -> Any:\n    return Any(n)\n", 1);
}

#[test]
fn param_and_return_both_any_fire_twice() {
    // The canonical ADR example: `fn first(list[Any] xs) -> Any`. One warning
    // for the `list[Any]` element, one for the bare `Any` return.
    fires("def first(list[Any] xs) -> Any:\n    return xs[0]\n", 2);
}

#[test]
fn list_of_any_parameter_fires() {
    fires("def f(list[Any] xs):\n    pass\n", 1);
}

#[test]
fn dict_str_any_return_fires() {
    fires("def decode() -> dict[str, Any]:\n    return {}\n", 1);
}

#[test]
fn nested_container_any_fires_at_the_inner_occurrence() {
    // `list[dict[str, Any]]` — a single deeply nested `Any` → a single warning.
    fires("def f(list[dict[str, Any]] rows):\n    pass\n", 1);
}

#[test]
fn tuple_field_any_in_a_parameter_fires() {
    // A tuple type `(Any, int64)` is position-transparent: the `Any` field in a
    // parameter is erased surface, so it fires once.
    fires("def f((Any, int64) t):\n    pass\n", 1);
}

#[test]
fn fn_type_parameter_carrying_any_fires() {
    // An `Any` nested inside a `fn`-type operand is still erased surface.
    fires("def apply(fn(Any) -> int64 g):\n    pass\n", 1);
}

#[test]
fn multiple_distinct_any_occurrences_each_fire() {
    // Two separate `Any` element positions → two warnings, each at its own site.
    fires("def f(list[Any] a, dict[str, Any] b):\n    pass\n", 2);
}

#[test]
fn struct_field_bare_any_fires() {
    fires("struct S:\n    Any payload\n", 1);
}

#[test]
fn struct_field_container_any_fires() {
    fires("struct S:\n    dict[str, Any] attrs\n", 1);
}

#[test]
fn method_signature_any_fires() {
    fires(
        "struct S:\n    int64 n\n    def take(self, Any x):\n        pass\n",
        1,
    );
}

// ======================================================================
// SUPPRESSED — the `@dynamic` escape hatch, on each of its targets.
// ======================================================================

#[test]
fn dynamic_on_function_silences_the_whole_signature() {
    // The ADR's `decode_unknown` boundary: `@dynamic` on the fn silences every
    // `Any` in its parameters AND its return.
    silent("@dynamic\ndef decode_unknown(bytes b) -> dict[str, Any]:\n    return {}\n");
    silent("@dynamic\ndef f(list[Any] xs) -> Any:\n    return xs[0]\n");
}

#[test]
fn dynamic_on_a_single_parameter_silences_only_that_parameter() {
    // `@dynamic` on the first param silences it; the second, un-annotated `Any`
    // param still fires. Precise, per-parameter opt-out.
    fires("def f(@dynamic Any raw, Any other):\n    pass\n", 1);
}

#[test]
fn dynamic_on_a_parameter_silences_a_container_any_too() {
    silent("def f(@dynamic list[Any] xs):\n    pass\n");
}

#[test]
fn dynamic_on_a_field_silences_only_that_field() {
    // Field-level opt-out: the `@dynamic` field is clean, the sibling fires.
    fires(
        "struct S:\n    @dynamic\n    dict[str, Any] attrs\n    Any other\n",
        1,
    );
}

#[test]
fn dynamic_on_a_struct_blankets_all_its_fields() {
    silent("@dynamic\nstruct JsonObject:\n    dict[str, Any] attrs\n    Any extra\n");
}

#[test]
fn dynamic_struct_does_not_silence_its_methods() {
    // The struct-level marker is about the record's fields; a method carries its
    // own `@dynamic`. So a method param `Any` still fires on a `@dynamic` struct.
    fires(
        "@dynamic\nstruct S:\n    Any payload\n    def take(self, Any x):\n        pass\n",
        1,
    );
}

#[test]
fn noqa_suppresses_the_site() {
    silent("def f(Any x):  # noqa\n    pass\n");
}

#[test]
fn noqa_with_the_exact_code_suppresses_the_site() {
    silent("def f(Any x):  # noqa: ZAP5141\n    pass\n");
}

#[test]
fn noqa_with_an_unrelated_code_does_not_suppress() {
    fires("def f(Any x):  # noqa: ZAP5125\n    pass\n", 1);
}

// ======================================================================
// OUT OF SCOPE — positions the lint deliberately does NOT cover.
// ======================================================================

#[test]
fn local_any_annotation_is_not_linted() {
    // `Any a = Any(42)` — boxing a value locally is exactly what `Any` is for;
    // the nudge targets the API/record surface, not local use. (ADR surface.)
    silent("def main():\n    Any a = Any(42)\n    print(a as int64)\n");
}

#[test]
fn local_container_of_any_is_not_linted() {
    // A `dict[str, Any]` *local* (the decoded-JSON shape) is not linted — only a
    // parameter/return/field of that type would be.
    silent(
        "def main():\n    dict[str, Any] obj = {\"n\": Any(1)}\n    print(obj[\"n\"] as int64)\n",
    );
}

#[test]
fn module_global_any_annotation_is_not_linted() {
    // Module globals cannot carry `@dynamic`, so they are out of the lint's
    // scope in v1; the surface the lint governs is signatures and struct fields.
    silent("list[Any] g = []\ndef main():\n    print(len(g))\n");
}

#[test]
fn boxing_expression_is_not_linted() {
    silent("def main():\n    auto a = Any(1)\n    auto b = 2 as Any\n    print(a as int64)\n");
}

#[test]
fn a_generic_signature_never_fires() {
    // The recommended alternative: a type parameter, zero `Any`, zero lint.
    silent("def first[T](list[T] xs) -> T:\n    return xs[0]\n");
}

#[test]
fn concrete_types_never_fire() {
    silent("def add(int64 a, int64 b) -> int64:\n    return a + b\n");
    silent("struct P:\n    int64 x\n    str name\n");
}

// ======================================================================
// `@dynamic` decorator well-formedness (real errors, not warnings).
// ======================================================================

#[test]
fn dynamic_on_an_enum_is_a_target_error() {
    // `@dynamic` applies to a fn/param/field/struct, not an enum → ZAP5047.
    let codes = error_codes("@dynamic\nenum E:\n    A\n    B\n");
    assert!(
        codes.iter().any(|c| c == "ZAP5047"),
        "expected ZAP5047 for @dynamic on an enum, got {codes:?}"
    );
}

#[test]
fn dynamic_with_arguments_is_an_error() {
    // `@dynamic` takes no arguments → ZAP5041.
    let codes = error_codes("@dynamic(\"why\")\ndef f(Any x):\n    pass\n");
    assert!(
        codes.iter().any(|c| c == "ZAP5041"),
        "expected ZAP5041 for @dynamic with arguments, got {codes:?}"
    );
}

#[test]
fn dynamic_is_a_recognized_builtin_decorator() {
    // A plain `@dynamic` must not be flagged as an unknown decorator (ZAP5032).
    let codes = error_codes("@dynamic\ndef f(Any x):\n    pass\n");
    assert!(
        !codes.iter().any(|c| c == "ZAP5032"),
        "@dynamic must be a known built-in, got {codes:?}"
    );
}
