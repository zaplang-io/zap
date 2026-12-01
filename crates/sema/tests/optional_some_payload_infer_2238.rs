//! Expected-type flow through `Optional.Some(<literal>)` (#2238).
//!
//! A collection literal carries untyped-numeric-literal leaves (`[2.0, 1.0]` is
//! `list[float]`, i.e. `list[UntypedFloat]`, until its context fixes the width).
//! Those leaves already concretize to context one level down — the direct
//! `list[float64] xs = [2.0, 1.0]` and the `list[float64]` parameter both accept
//! the literal, because `assignable(list[float], list[float64])` holds (untyped
//! float → float64). But when the same literal is wrapped in `Optional.Some(...)`,
//! the value typed `Optional[list[float]]`, the payload-aware `Optional`→`Optional`
//! assignability rule (#1452) compared payloads for EXACT equality, so
//! `Optional[list[float]]` failed to match a declared `Optional[list[float64]]`
//! (`ZAP4021` positional / `ZAP4022` keyword / `ZAP4001` binding) even though the
//! only difference was an untyped literal that had every right to adopt the
//! context width.
//!
//! The fix keeps #1452's invariance on CONCRETE payloads (a genuine
//! `Optional[list[int32]]` still does NOT match `Optional[list[int64]]`) and
//! admits exactly the untyped-literal concretization the direct position already
//! grants. These host-only (sema) checks pin the type-match; no codegen is
//! involved (it is a front-end type-relation gap).

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}"
    );
}

// ---------------------------------------------------------------------------
// The exact issue repro: float list literal through `Optional.Some(...)`.
// ---------------------------------------------------------------------------

#[test]
fn float_list_literal_positional_arg() {
    // ZAP4021 before the fix.
    assert_ok(
        "def take(Optional[list[float64]] xs):\n\
        \x20   pass\n\
        def main():\n\
        \x20   take(Optional.Some([2.0, 1.0]))\n",
    );
}

#[test]
fn float_list_literal_keyword_default_arg() {
    // The otel `create_histogram(Optional[list[float64]] boundaries = None)`
    // shape — a keyword call with `Optional.Some([...])` (ZAP4022 before fix).
    assert_ok(
        "def create(Optional[list[float64]] boundaries = None):\n\
        \x20   pass\n\
        def main():\n\
        \x20   create(boundaries=Optional.Some([5.0, 10.0, 25.0]))\n",
    );
}

#[test]
fn float_list_literal_typed_binding() {
    // ZAP4001 before the fix.
    assert_ok(
        "def main():\n\
        \x20   Optional[list[float64]] xs = Optional.Some([2.0, 1.0])\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn float_list_literal_return() {
    assert_ok(
        "def make() -> Optional[list[float64]]:\n\
        \x20   return Optional.Some([2.0, 1.0])\n",
    );
}

// ---------------------------------------------------------------------------
// Sibling shapes that share the defect — must all accept.
// ---------------------------------------------------------------------------

#[test]
fn int_list_literal() {
    // `[1, 2, 3]` is `list[int]` (UntypedInt); must concretize to int64 under
    // the Optional wrapper exactly as `list[int64] xs = [1, 2, 3]` does.
    assert_ok(
        "def take(Optional[list[int64]] xs):\n\
        \x20   pass\n\
        def main():\n\
        \x20   take(Optional.Some([1, 2, 3]))\n",
    );
}

#[test]
fn int_list_literal_narrower_width() {
    // An untyped int-literal list DOES adopt a narrow fixed width (int32) through
    // `Optional.Some(...)`, because lowering threads the declared `list[int32]`
    // element context into the `Some` argument's literal and coerces each element
    // to int32 (confirmed via `zap ir`: lowers with no `check_optional_payload`
    // backstop error). Sema must match — mirroring the direct `list[int32] xs =
    // [1, 2, 3]` acceptance.
    assert_ok(
        "def main():\n\
        \x20   Optional[list[int32]] xs = Optional.Some([1, 2, 3])\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn scalar_untyped_literal_same_width_payload() {
    // A scalar untyped literal into its DEFAULT-width Optional payload is fine
    // (the widths agree after the payload's eager default_type). This bounds the
    // fix: the collection-literal relaxation does not disturb the scalar path.
    assert_ok(
        "def main():\n\
        \x20   Optional[float64] f = Optional.Some(2.0)\n\
        \x20   Optional[int64] n = Optional.Some(5)\n\
        \x20   print(f.is_some(), n.is_some())\n",
    );
}

// NOTE (reported separately, NOT fixed in #2238): a scalar untyped literal does
// NOT adopt a NARROWER fixed width under the Optional wrapper —
// `Optional[float32] x = Optional.Some(2.0)` is rejected (ZAP4001) even though
// the direct `float32 x = 2.0` is accepted. That asymmetry is a different
// mechanism: `check_variant_construction` eagerly `default_type`s a SCALAR payload
// (`Some(2.0)` → `float64`) to stay in lock-step with mono monomorphization, so
// the literal is already concrete `float64` before assignability runs — unlike a
// collection literal, whose untyped leaf survives (`default_type` does not recurse
// into `list`/`dict`/`set`). Fixing it means not pre-defaulting the scalar payload,
// which touches the sema↔lowering lock-step path and is out of scope for this
// front-end type-relation fix. Pinned here as current behaviour (walled garden)
// so a future scalar fix flips this deliberately.
#[test]
fn scalar_narrowing_under_optional_still_rejected_separate_defect() {
    assert_code(
        "def main():\n\
        \x20   Optional[float32] x = Optional.Some(2.0)\n\
        \x20   print(x.is_some())\n",
        "ZAP4001",
    );
}

#[test]
fn dict_literal_payload() {
    assert_ok(
        "def main():\n\
        \x20   Optional[dict[str, float64]] m = Optional.Some({\"a\": 1.0, \"b\": 2.0})\n\
        \x20   print(m.is_some())\n",
    );
}

#[test]
fn set_literal_payload() {
    assert_ok(
        "def main():\n\
        \x20   Optional[set[int64]] s = Optional.Some({1, 2, 3})\n\
        \x20   print(s.is_some())\n",
    );
}

#[test]
fn empty_list_literal_payload() {
    // `[]` is `list[Unknown]`; the Unknown leaf is a wildcard and must match any
    // concrete element type under the Optional wrapper.
    assert_ok(
        "def main():\n\
        \x20   Optional[list[float64]] xs = Optional.Some([])\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn nested_list_literal_payload() {
    // `[[1.0], [2.0]]` → `list[list[float]]`; recursion must reach the inner
    // untyped leaf.
    assert_ok(
        "def main():\n\
        \x20   Optional[list[list[float64]]] xs = Optional.Some([[1.0], [2.0]])\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn nested_optional_list_literal_payload() {
    // `Optional[Optional[list[float64]]] = Some(Some([...]))` — the untyped leaf
    // sits two Optional levels deep.
    assert_ok(
        "def main():\n\
        \x20   Optional[Optional[list[float64]]] xs = Optional.Some(Optional.Some([2.0, 1.0]))\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn list_of_optional_list_literal() {
    assert_ok(
        "def main():\n\
        \x20   Optional[list[list[int64]]] xs = Optional.Some([[1, 2], [3]])\n\
        \x20   print(xs.is_some())\n",
    );
}

// ---------------------------------------------------------------------------
// Invariance on CONCRETE payloads must be preserved (#1452/#1379/#1407) — the
// walled garden: these must STILL reject, so the fix never reopens the unsound
// concrete-mismatch hole.
// ---------------------------------------------------------------------------

#[test]
fn concrete_int32_list_not_assignable_to_int64_list() {
    // A genuinely concrete `list[int32]` payload (bound via a typed local) must
    // NOT silently widen to `list[int64]` under the Optional wrapper.
    assert_code(
        "def main():\n\
        \x20   list[int32] a = [1, 2, 3]\n\
        \x20   Optional[list[int64]] xs = Optional.Some(a)\n\
        \x20   print(xs.is_some())\n",
        "ZAP4001",
    );
}

#[test]
fn concrete_float32_list_not_assignable_to_float64_list() {
    assert_code(
        "def main():\n\
        \x20   list[float32] a = [1.0, 2.0]\n\
        \x20   Optional[list[float64]] xs = Optional.Some(a)\n\
        \x20   print(xs.is_some())\n",
        "ZAP4001",
    );
}

#[test]
fn float_list_literal_not_assignable_to_int_list() {
    // A float literal list must not become an int64 list, even under Optional —
    // `assignable(float, int64)` is false, so the recursion rejects it.
    assert_code(
        "def take(Optional[list[int64]] xs):\n\
        \x20   pass\n\
        def main():\n\
        \x20   take(Optional.Some([2.0, 1.0]))\n",
        "ZAP4021",
    );
}

#[test]
fn scalar_concrete_payload_mismatch_still_rejected() {
    // The original #1452 reject: a concrete int32 payload into Optional[int64].
    assert_code(
        "def main():\n\
        \x20   int32 a = 5\n\
        \x20   Optional[int64] x = Optional.Some(a)\n\
        \x20   print(x.is_some())\n",
        "ZAP4001",
    );
}
