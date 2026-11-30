//! Compile-time introspection complements — sema (type-check) behaviour for
//! #1383, layered on the merged `Any` surface (epic #1724).
//!
//! Host-only (parse + sema, no LLVM). This slice adds two static-introspection
//! builtins that need no `Any` box:
//!
//! * `dir(T)` / `dir(structvalue) -> list[str]` — the member *names* of a
//!   struct (data fields) or enum (variants), in declaration order. v1 accepts
//!   any struct/enum *type name* and a *struct value*; an enum *value* is a
//!   deferred follow-up (ZAP4096), as are non-aggregate receivers.
//! * static-receiver `isinstance(x, T)` — the #1727 runtime test on an `Any`
//!   receiver, extended to a *statically-typed* receiver whose answer Zap
//!   already knows at compile time. It is no longer the ZAP4093 error #1727
//!   alone made it; instead it type-checks to `bool` and raises the non-fatal
//!   ZAP5142 "statically decidable" advisory. The interface-target form (a
//!   conformance test) stays a ZAP4093 follow-up.
//!
//! The lowered IR (the `dir` list materialization and the `isinstance`
//! descriptor-identity compare) is pinned by `crates/ir/tests/introspection_1383.rs`.

use zapc_sema::{check_str, warnings_str};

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
fn warns(src: &str) -> Vec<String> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    assert!(
        terrs.is_empty(),
        "expected no errors (only a warning), got: {:?}",
        terrs
            .iter()
            .map(|e| (e.code.to_string(), &e.message))
            .collect::<Vec<_>>()
    );
    warnings_str(src)
        .iter()
        .map(|e| e.code.to_string())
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

#[track_caller]
fn err_with(src: &str, want: &str, needle: &str) {
    let e = errors(src);
    assert!(
        e.iter().any(|(c, m)| c == want && m.contains(needle)),
        "expected a {want} error whose message contains {needle:?}, got: {e:?}",
    );
}

const POINT: &str = "struct Point:\n    int64 x\n    int64 y\n\n";
const COLOR: &str = "enum Color:\n    Red\n    Green\n    Blue\n\n";

// ======================================================================
// dir(...) -> list[str]
// ======================================================================

#[test]
fn dir_of_a_struct_type_name_is_list_str() {
    ok(&format!(
        "{POINT}def main():\n    list[str] d = dir(Point)\n"
    ));
}

#[test]
fn dir_of_a_struct_value_is_list_str() {
    ok(&format!(
        "{POINT}def main():\n    Point p = Point(1, 2)\n    list[str] d = dir(p)\n"
    ));
}

#[test]
fn dir_of_an_enum_type_name_is_list_str() {
    ok(&format!(
        "{COLOR}def main():\n    list[str] d = dir(Color)\n"
    ));
}

#[test]
fn dir_result_is_specifically_list_str_not_another_type() {
    // A wrong annotation on `dir(...)`'s result is a type mismatch, pinning the
    // return type as exactly `list[str]`.
    assert!(
        !errors(&format!(
            "{POINT}def main():\n    list[int64] d = dir(Point)\n"
        ))
        .is_empty(),
        "dir() must not be assignable to list[int64]"
    );
    assert!(
        !errors(&format!("{POINT}def main():\n    str d = dir(Point)\n")).is_empty(),
        "dir() must not be assignable to str"
    );
}

#[test]
fn dir_of_a_tier1_enum_value_is_list_str() {
    // #2190: a tier-1 (scalar-discriminant) enum *value* now type-checks to
    // `list[str]`, exactly like the type-name form — its member set depends only
    // on the enum type, which sema knows statically.
    ok(&format!(
        "{COLOR}def main():\n    Color c = Color.Red\n    list[str] d = dir(c)\n"
    ));
    ok(&format!(
        "{COLOR}def main():\n    auto c = Color.Green\n    list[str] d = dir(c)\n"
    ));
}

#[test]
fn dir_of_a_tier3_enum_value_is_list_str() {
    // #2190: a tier-3 (data-carrying) enum value is accepted too — the recovery
    // from the tagged-struct ZIR type is uniform with the tier-1 case.
    ok("enum Shape:\n    Dot\n    Box(int64 w)\n\n\
        def main():\n    Shape s = Shape.Dot\n    list[str] d = dir(s)\n");
    ok("enum Shape:\n    Dot\n    Box(int64 w)\n\n\
        def main():\n    Shape s = Shape.Box(3)\n    list[str] d = dir(s)\n");
}

#[test]
fn dir_of_an_enum_value_with_methods_is_list_str() {
    // The value form of #2188: variants then methods are listed from the type,
    // whether the subject is a type name or a value.
    ok(
        "enum Dir:\n    North\n    South\n    def flip(self) -> int64:\n        return 0\n\n\
        def main():\n    Dir d = Dir.North\n    list[str] names = dir(d)\n",
    );
}

#[test]
fn dir_of_an_enum_value_is_not_assignable_to_other_types() {
    // The `list[str]` result type is unchanged for the value form.
    assert!(
        !errors(&format!(
            "{COLOR}def main():\n    Color c = Color.Red\n    list[int64] d = dir(c)\n"
        ))
        .is_empty(),
        "dir(enumvalue) must not be assignable to list[int64]"
    );
}

#[test]
fn dir_of_a_scalar_value_is_rejected() {
    code(
        "def main():\n    int64 n = 5\n    list[str] d = dir(n)\n",
        "ZAP4096",
    );
}

#[test]
fn dir_of_a_collection_value_is_rejected() {
    code(
        "def main():\n    list[int64] xs = [1, 2]\n    list[str] d = dir(xs)\n",
        "ZAP4096",
    );
}

#[test]
fn dir_of_an_interface_type_name_is_list_str() {
    // #2188: an interface type name lists its required-method names.
    ok(&format!(
        "interface Shape:\n    def area(self) -> int64\n\n{POINT}\
         def main():\n    list[str] d = dir(Shape)\n"
    ));
}

#[test]
fn dir_of_an_interface_value_is_a_deferred_followup() {
    // #2188: an interface *value* (as opposed to the type name) is not
    // recoverable from the erased fat-pointer type — a #1383 follow-up.
    code(
        "interface Shape:\n    def area(self) -> int64\n\n\
         struct Circle:\n    int64 r\n    def area(self) -> int64:\n        return self.r\n\n\
         def main():\n    Shape s = Circle(1)\n    list[str] d = dir(s)\n",
        "ZAP4096",
    );
}

#[test]
fn dir_of_a_struct_with_methods_is_list_str() {
    // #2188: a struct with methods still type-checks to list[str] (the method
    // names are materialized in lowering; sema only validates the kind).
    ok(
        "struct Point:\n    int64 x\n    int64 y\n    def norm(self) -> int64:\n        \
        return self.x * self.x + self.y * self.y\n\n\
        def main():\n    list[str] d = dir(Point)\n",
    );
}

#[test]
fn dir_of_an_enum_with_methods_is_list_str() {
    // #2188: an enum carrying methods type-checks to list[str] on its type name.
    ok(
        "enum Dir:\n    North\n    South\n    def flip(self) -> int64:\n        return 0\n\n\
        def main():\n    list[str] d = dir(Dir)\n",
    );
}

#[test]
fn dir_wrong_arity_is_rejected() {
    code(
        &format!("{POINT}def main():\n    list[str] d = dir()\n"),
        "ZAP4096",
    );
    code(
        &format!("{POINT}def main():\n    list[str] d = dir(Point, Point)\n"),
        "ZAP4096",
    );
}

#[test]
fn dir_rejects_a_keyword_argument() {
    code(
        &format!("{POINT}def main():\n    list[str] d = dir(x=Point)\n"),
        "ZAP4096",
    );
}

// ======================================================================
// static-receiver isinstance(x, T)
// ======================================================================

#[test]
fn isinstance_static_same_type_is_bool_and_decidable() {
    let src = format!(
        "{POINT}def main():\n    Point p = Point(1, 2)\n    bool b = isinstance(p, Point)\n"
    );
    ok(&src);
    assert!(
        warns(&src).iter().any(|c| c == "ZAP5142"),
        "a statically-decidable isinstance must warn ZAP5142"
    );
}

#[test]
fn isinstance_static_different_type_is_still_decidable() {
    let src = format!(
        "{POINT}struct Line:\n    int64 a\n\n\
         def main():\n    Point p = Point(1, 2)\n    bool b = isinstance(p, Line)\n"
    );
    ok(&src);
    assert!(
        warns(&src).iter().any(|c| c == "ZAP5142"),
        "an always-false static isinstance must still warn ZAP5142"
    );
}

#[test]
fn isinstance_static_scalar_receiver_is_decidable() {
    let src = "def main():\n    int64 n = 5\n    bool b = isinstance(n, int64)\n";
    ok(src);
    assert!(warns(src).iter().any(|c| c == "ZAP5142"));
}

#[test]
fn isinstance_on_an_any_receiver_does_not_warn() {
    // The genuine runtime test (#1727) must stay quiet — it is not statically
    // decidable.
    let src = "def main():\n    Any a = Any(42)\n    bool b = isinstance(a, int64)\n";
    ok(src);
    assert!(
        !warns(src).iter().any(|c| c == "ZAP5142"),
        "an Any-receiver isinstance must not warn ZAP5142"
    );
}

#[test]
fn isinstance_static_conformer_against_an_interface_is_decidable() {
    // #2189: a struct value that conforms to the interface folds to True and
    // warns ZAP5142 (statically decidable).
    let src = "interface Shape:\n    def area(self) -> int64\n\n\
        struct Circle:\n    int64 r\n    def area(self) -> int64:\n        return self.r * self.r\n\n\
        def main():\n    Circle c = Circle(1)\n    bool b = isinstance(c, Shape)\n";
    ok(src);
    assert!(
        warns(src).iter().any(|c| c == "ZAP5142"),
        "a statically-decidable interface conformance must warn ZAP5142"
    );
}

#[test]
fn isinstance_static_nonconformer_against_an_interface_is_decidable() {
    // #2189: a struct value that does NOT conform (no `area`) folds to False and
    // still warns ZAP5142 — no error.
    let src = format!(
        "interface Shape:\n    def area(self) -> int64\n\n{POINT}\
         def main():\n    Point p = Point(1, 2)\n    bool b = isinstance(p, Shape)\n"
    );
    ok(&src);
    assert!(
        warns(&src).iter().any(|c| c == "ZAP5142"),
        "an always-false interface conformance must still warn ZAP5142"
    );
}

#[test]
fn isinstance_static_against_a_refining_interface_is_decidable() {
    // #2189: conformance is checked against the full supertype closure
    // (D-0139). `Solid` refines `Shape`; `Ball` provides both `area` and
    // `volume`, so it conforms to `Solid` — folds True, warns ZAP5142.
    let src = "interface Shape:\n    def area(self) -> int64\n\n\
        interface Solid: Shape\n    def volume(self) -> int64\n\n\
        struct Ball:\n    int64 r\n    def area(self) -> int64:\n        return self.r\n    \
        def volume(self) -> int64:\n        return self.r\n\n\
        def main():\n    Ball b = Ball(1)\n    bool ok1 = isinstance(b, Solid)\n";
    ok(src);
    assert!(warns(src).iter().any(|c| c == "ZAP5142"));
}

#[test]
fn isinstance_static_enum_conformer_against_an_interface_is_decidable() {
    // #2189: a data-carrying (tier-3) enum value that conforms folds and warns.
    let src = "interface Named:\n    def tag(self) -> int64\n\n\
        enum Shape:\n    Dot\n    Box(int64 w)\n    def tag(self) -> int64:\n        return 1\n\n\
        def main():\n    Shape s = Shape.Dot\n    bool b = isinstance(s, Named)\n";
    ok(src);
    assert!(warns(src).iter().any(|c| c == "ZAP5142"));
}

#[test]
fn isinstance_static_tier1_enum_against_its_own_type_is_decidable() {
    // #2190: a tier-1 enum value tested against its own enum type folds to a
    // compile-time `True` (no runtime descriptor exists for a bare discriminant,
    // so the outcome is folded, not descriptor-compared) and warns ZAP5142.
    let src = format!(
        "{COLOR}def main():\n    Color c = Color.Green\n    bool b = isinstance(c, Color)\n"
    );
    ok(&src);
    assert!(
        warns(&src).iter().any(|c| c == "ZAP5142"),
        "a statically-decidable enum isinstance must warn ZAP5142"
    );
}

#[test]
fn isinstance_static_tier1_enum_against_a_different_type_is_decidable() {
    // Against a different enum, or a scalar, the fold is `False` — still a valid,
    // decidable test (not a ZAP4093 "no descriptor" rejection).
    let diff = "enum Mood:\n    Happy\n    Sad\n\n";
    let src = format!(
        "{COLOR}{diff}def main():\n    Color c = Color.Red\n    bool b = isinstance(c, Mood)\n"
    );
    ok(&src);
    assert!(warns(&src).iter().any(|c| c == "ZAP5142"));
    let src2 =
        format!("{COLOR}def main():\n    Color c = Color.Red\n    bool b = isinstance(c, int64)\n");
    ok(&src2);
    assert!(warns(&src2).iter().any(|c| c == "ZAP5142"));
}

#[test]
fn isinstance_static_tier3_enum_against_its_own_type_is_decidable() {
    // A tier-3 (data-carrying) enum value against its own type folds too.
    let src = "enum Shape:\n    Dot\n    Box(int64 w)\n\n\
        def main():\n    Shape s = Shape.Box(2)\n    bool b = isinstance(s, Shape)\n";
    ok(src);
    assert!(warns(src).iter().any(|c| c == "ZAP5142"));
}

#[test]
fn isinstance_static_tier1_enum_against_a_conforming_interface_is_decidable() {
    // A tier-1 enum carrying the required method conforms; the fold routes
    // through the same `issubclass`-style conformance oracle as the tier-3 case.
    let src = "interface Named:\n    def tag(self) -> int64\n\n\
        enum Color:\n    Red\n    Green\n    def tag(self) -> int64:\n        return 0\n\n\
        def main():\n    Color c = Color.Red\n    bool b = isinstance(c, Named)\n";
    ok(src);
    assert!(warns(src).iter().any(|c| c == "ZAP5142"));
}

#[test]
fn isinstance_static_tier1_enum_against_a_nonconforming_interface_is_decidable() {
    // A method-less tier-1 enum does not conform; the fold is `False`, still
    // decidable rather than a rejection.
    let src = "interface Named:\n    def tag(self) -> int64\n\n\
        enum Color:\n    Red\n    Green\n\n\
        def main():\n    Color c = Color.Red\n    bool b = isinstance(c, Named)\n";
    ok(src);
    assert!(warns(src).iter().any(|c| c == "ZAP5142"));
}

// ======================================================================
// #2190 (locked): runtime type recovery of a TIER-1 enum is UNSUPPORTED BY
// DESIGN — a tier-1 enum is a bare scalar discriminant with no heap object and
// no runtime type descriptor, so it is deliberately not `any_boxable` and
// carries no identity to recover at run time. Every surface that would try to
// recover its type at run time (`Any(e)`, `e as Any`, a runtime `isinstance`,
// `type(e)`) is rejected with a CLEAN, decision-documenting diagnostic that
// names the scalar-vs-reference distinction and points at the static form / a
// tier-3 enum. Never an ICE, never a silently-wrong answer. A TIER-3
// (data-carrying) enum, which does carry a header descriptor, stays accepted.
// These tests are the walled garden pinning that decision.
// ======================================================================

#[test]
fn box_tier1_enum_into_any_via_call_is_rejected_by_design() {
    // `Any(c)` on a tier-1 enum: ZAP4024, by-design message (not "yet").
    err_with(
        &format!("{COLOR}def main():\n    Color c = Color.Red\n    Any a = Any(c)\n"),
        "ZAP4024",
        "tier-1 enum",
    );
    err_with(
        &format!("{COLOR}def main():\n    Color c = Color.Red\n    Any a = Any(c)\n"),
        "ZAP4024",
        "by design",
    );
}

#[test]
fn box_tier1_enum_into_any_via_as_cast_is_rejected_by_design() {
    // `c as Any` (the Cast surface) is the same box and the same rejection.
    err_with(
        &format!("{COLOR}def main():\n    Color c = Color.Red\n    Any a = c as Any\n"),
        "ZAP4024",
        "tier-1 enum",
    );
}

#[test]
fn runtime_isinstance_of_a_tier1_enum_is_rejected_by_design() {
    // Static `isinstance(c, Color)` (type NAME) folds to a compile-time bool
    // (ZAP5142) — tested elsewhere. A RUNTIME recovery — the second operand is
    // a `Type` HANDLE value, not a type name — has no tier-1 carrier, so it is
    // rejected (ZAP4093) with the scalar-vs-reference message, not folded and
    // not an ICE.
    let src = format!(
        "{POINT}{COLOR}def main():\n    Any a = Any(Point(1, 2))\n    Type t = type(a)\n    \
         Color c = Color.Red\n    bool b = isinstance(c, t)\n"
    );
    err_with(&src, "ZAP4093", "tier-1 enum");
    err_with(&src, "ZAP4093", "unsupported by design");
}

#[test]
fn type_of_a_tier1_enum_value_is_rejected_by_design() {
    // `type(c)` on a tier-1 enum is runtime type recovery with no carrier.
    err_with(
        &format!("{COLOR}def main():\n    Color c = Color.Red\n    Type t = type(c)\n"),
        "ZAP4093",
        "tier-1 enum",
    );
}

#[test]
fn tier1_enum_runtime_diagnostics_point_at_the_static_form() {
    // The diagnostic must suggest the supported static alternative, so a user
    // is steered to it rather than left at a dead end.
    err_with(
        &format!("{COLOR}def main():\n    Color c = Color.Red\n    Any a = Any(c)\n"),
        "ZAP4024",
        "isinstance(e, Color)",
    );
    err_with(
        &format!("{COLOR}def main():\n    Color c = Color.Red\n    Type t = type(c)\n"),
        "ZAP4093",
        "isinstance(e, Color)",
    );
}

#[test]
fn tier3_enum_can_be_boxed_and_runtime_tested_unlike_tier1() {
    // Contrast: a TIER-3 (data-carrying) enum DOES carry a header descriptor,
    // so boxing, `type()`, and the runtime isinstance path all type-check. This
    // pins that the by-design rejection is specific to the tier-1 scalar form.
    ok("enum Shape:\n    Dot\n    Box(int64 w)\n\n\
        def main():\n    Shape s = Shape.Dot\n    Any a = Any(s)\n");
    ok("enum Shape:\n    Dot\n    Box(int64 w)\n\n\
        def main():\n    Shape s = Shape.Dot\n    Type t = type(s)\n");
}

#[test]
fn isinstance_any_receiver_against_an_interface_is_a_followup() {
    // #2189 scope: an `Any` receiver + interface target is a genuine RUNTIME
    // conformance test (needs itable support) — still a tracked follow-up.
    code(
        &format!(
            "interface Shape:\n    def area(self) -> int64\n\n{POINT}\
             def main():\n    Any a = Any(Point(1, 2))\n    bool b = isinstance(a, Shape)\n"
        ),
        "ZAP4093",
    );
}

#[test]
fn isinstance_receiver_without_a_descriptor_is_rejected() {
    // A tuple value has no canonical descriptor, so it cannot be introspected.
    code(
        "def main():\n    auto t = (1, 2)\n    bool b = isinstance(t, int64)\n",
        "ZAP4093",
    );
}

#[test]
fn isinstance_static_receiver_with_a_type_handle_is_a_runtime_compare() {
    // Static receiver + a `Type` handle (#1730) second operand: a legitimate
    // runtime descriptor compare (the handle's descriptor is only known at run
    // time), so it type-checks and does NOT raise the statically-decidable
    // advisory.
    let src = format!(
        "{POINT}def main():\n    Any a = Any(Point(1, 2))\n    Type t = type(a)\n    \
         Point p = Point(3, 4)\n    bool b = isinstance(p, t)\n"
    );
    ok(&src);
    assert!(
        !warns(&src).iter().any(|c| c == "ZAP5142"),
        "static receiver + handle is a runtime compare, not statically decidable"
    );
}

#[test]
fn isinstance_wrong_arity_still_rejected() {
    code(
        "def main():\n    int64 n = 5\n    bool b = isinstance(n)\n",
        "ZAP4025",
    );
}

// ======================================================================
// issubclass(A, B) -> bool
// ======================================================================

const SHAPE: &str = "interface Shape:\n    def area(self) -> int64\n\n";

#[test]
fn issubclass_identity_type_names_is_bool() {
    ok(&format!(
        "{POINT}def main():\n    bool b = issubclass(Point, Point)\n"
    ));
}

#[test]
fn issubclass_scalar_identity_is_bool() {
    ok("def main():\n    bool b = issubclass(int64, int64)\n");
}

#[test]
fn issubclass_struct_against_interface_is_bool() {
    // Both the conforming and non-conforming cases are well-formed at sema (the
    // *value* differs; it is pinned by the e2e golden).
    ok(&format!(
        "{SHAPE}struct Circle:\n    int64 r\n    def area(self) -> int64:\n        return self.r\n\n\
         def main():\n    bool b = issubclass(Circle, Shape)\n"
    ));
    ok(&format!(
        "{SHAPE}{POINT}def main():\n    bool b = issubclass(Point, Shape)\n"
    ));
}

#[test]
fn issubclass_interface_refinement_is_bool() {
    ok(&format!(
        "{SHAPE}interface Solid: Shape\n    def volume(self) -> int64\n\n\
         def main():\n    bool b = issubclass(Solid, Shape)\n"
    ));
}

#[test]
fn issubclass_result_is_specifically_bool() {
    assert!(
        !errors(&format!(
            "{POINT}def main():\n    int64 b = issubclass(Point, Point)\n"
        ))
        .is_empty(),
        "issubclass() must not be assignable to int64"
    );
}

#[test]
fn issubclass_rejects_a_value_argument() {
    code(
        &format!(
            "{SHAPE}{POINT}def main():\n    Point p = Point(1, 2)\n    bool b = issubclass(p, Shape)\n"
        ),
        "ZAP4096",
    );
}

#[test]
fn issubclass_rejects_a_non_type_literal() {
    code(
        &format!("{POINT}def main():\n    bool b = issubclass(3, Point)\n"),
        "ZAP4096",
    );
}

#[test]
fn issubclass_wrong_arity_is_rejected() {
    code(
        &format!("{POINT}def main():\n    bool b = issubclass(Point)\n"),
        "ZAP4096",
    );
    code(
        &format!("{POINT}def main():\n    bool b = issubclass(Point, Point, Point)\n"),
        "ZAP4096",
    );
}

#[test]
fn isinstance_statically_decidable_warning_is_suppressible_with_noqa() {
    // Per-site `# noqa` / `# noqa: ZAP5142` suppresses the advisory like any
    // other warning (the mechanism the goldens rely on to stay quiet).
    let bare = "def main():\n    int64 n = 5\n    bool b = isinstance(n, int64)\n";
    assert!(warns(bare).iter().any(|c| c == "ZAP5142"));

    let suppressed =
        "def main():\n    int64 n = 5\n    bool b = isinstance(n, int64)  # noqa: ZAP5142\n";
    assert!(
        !warns(suppressed).iter().any(|c| c == "ZAP5142"),
        "# noqa: ZAP5142 must suppress the advisory"
    );
}
