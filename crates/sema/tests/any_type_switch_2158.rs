//! `Any` type-switch — sema (type-check) behaviour for #2158
//! (ADR `decisions/lang/2158-any-type-switch.md`).
//!
//! Host-only (parse + sema, no LLVM). Pins the type rules and diagnostics of
//! the `case T binding:` type pattern: a binding is typed as the arm's concrete
//! type `T`; the subject must be `Any` (ZAP5083 otherwise); `T` must be a type
//! an `Any` can hold (ZAP4093, shared with `x as T`); and an `Any` type-switch
//! with no `_` arm earns the default-on advisory ZAP5084. The runtime dispatch
//! and bound values are pinned by `crates/ir/tests/any_type_switch_2158.rs`
//! (lowering) and the `any_type_switch*` goldens (end-to-end) on CI.

use zapc_sema::{check_str, warnings_str};

#[track_caller]
fn errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(
        lerrs.is_empty(),
        "unexpected lex errors for {src:?}: {lerrs:?}"
    );
    assert!(
        perrs.is_empty(),
        "unexpected parse errors for {src:?}: {perrs:?}"
    );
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

#[track_caller]
fn warns(src: &str, want: &str) -> usize {
    warnings_str(src)
        .iter()
        .filter(|w| w.code.to_string() == want)
        .count()
}

const SHAPES: &str = concat!(
    "struct Circle:\n    int64 r\n\n",
    "struct Square:\n    int64 s\n\n",
    "enum Shape:\n    Dot\n    Seg(int64 len)\n\n",
    "interface Drawable:\n    def draw(self) -> int64\n\n",
    "enum Day:\n    Mon\n    Tue\n\n",
);

// ---- the binding is typed as the arm's concrete type ---------------------

#[test]
fn binding_has_the_case_type_for_a_struct() {
    ok(concat!(
        "struct Circle:\n    int64 r\n\n",
        "def main():\n    Any x = Any(Circle(3))\n",
        "    match x:\n        case Circle c:\n            int64 n = c.r\n        case _:\n            pass\n",
    ));
}

#[test]
fn binding_has_the_case_type_for_scalars() {
    // Each binding is usable at its concrete type inside the arm.
    ok(concat!(
        "def main():\n    Any x = Any(42)\n",
        "    match x:\n",
        "        case int64 n:\n            int64 m = n + 1\n",
        "        case float64 f:\n            float64 g = f * 2.0\n",
        "        case bool b:\n            bool c = b and True\n",
        "        case str s:\n            int64 l = len(s)\n",
        "        case _:\n            pass\n",
    ));
}

#[test]
fn underscore_binding_matches_without_binding() {
    ok(concat!(
        "def main():\n    Any x = Any(1)\n",
        "    match x:\n        case str _:\n            pass\n        case _:\n            pass\n",
    ));
}

#[test]
fn tier3_enum_is_a_valid_case_type() {
    ok(&format!(
        "{SHAPES}def main():\n    Any x = Any(Shape.Dot)\n    match x:\n        case Shape sh:\n            pass\n        case _:\n            pass\n",
    ));
}

// ---- the subject must be `Any` (ZAP5083) ---------------------------------

#[test]
fn type_switch_over_a_concrete_scrutinee_is_an_error() {
    code(
        concat!(
            "struct Circle:\n    int64 r\n\n",
            "def main():\n    Circle x = Circle(1)\n",
            "    match x:\n        case Circle c:\n            pass\n",
        ),
        "ZAP5083",
    );
}

#[test]
fn type_switch_over_an_int_scrutinee_is_an_error() {
    code(
        concat!(
            "def main():\n    int64 x = 5\n",
            "    match x:\n        case int64 n:\n            pass\n",
        ),
        "ZAP5083",
    );
}

// ---- the case type must be boxable (ZAP4093, shared with `x as T`) --------

#[test]
fn case_on_an_interface_can_never_match() {
    code(
        &format!(
            "{SHAPES}def main():\n    Any x = Any(Circle(1))\n    match x:\n        case Drawable d:\n            pass\n        case _:\n            pass\n",
        ),
        "ZAP4093",
    );
}

#[test]
fn case_on_a_tier1_enum_can_never_match() {
    code(
        &format!(
            "{SHAPES}def main():\n    Any x = Any(1)\n    match x:\n        case Day d:\n            pass\n        case _:\n            pass\n",
        ),
        "ZAP4093",
    );
}

// ---- the no-`_`-arm advisory (ZAP5084) -----------------------------------

#[test]
fn missing_default_arm_warns() {
    let src = concat!(
        "struct Circle:\n    int64 r\n\n",
        "def main():\n    Any x = Any(Circle(1))\n",
        "    match x:\n        case Circle c:\n            pass\n",
    );
    // No sema *errors* — the missing case is legal (a runtime no-op), only a
    // non-fatal advisory.
    ok(src);
    assert_eq!(
        warns(src, "ZAP5084"),
        1,
        "a `_`-less type-switch warns once"
    );
}

#[test]
fn default_arm_suppresses_the_warning() {
    let src = concat!(
        "struct Circle:\n    int64 r\n\n",
        "def main():\n    Any x = Any(Circle(1))\n",
        "    match x:\n        case Circle c:\n            pass\n        case _:\n            pass\n",
    );
    ok(src);
    assert_eq!(warns(src, "ZAP5084"), 0, "a `_` arm silences the advisory");
}

#[test]
fn noqa_suppresses_the_warning() {
    let src = concat!(
        "struct Circle:\n    int64 r\n\n",
        "def main():\n    Any x = Any(Circle(1))\n",
        "    match x:  # noqa: ZAP5084\n        case Circle c:\n            pass\n",
    );
    assert_eq!(warns(src, "ZAP5084"), 0, "# noqa suppresses the advisory");
}

#[test]
fn enum_match_does_not_trigger_the_any_advisory() {
    // A non-exhaustive enum match is ZAP5080 (an error), not the ZAP5084 Any
    // advisory — the two must not cross-fire.
    let src = concat!(
        "enum Day:\n    Mon\n    Tue\n\n",
        "def main():\n    Day d = Day.Mon\n    match d:\n        case Day.Mon:\n            pass\n        case _:\n            pass\n",
    );
    assert_eq!(
        warns(src, "ZAP5084"),
        0,
        "an enum match is not an Any type-switch"
    );
}
