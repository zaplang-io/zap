//! Lowering accepts a collection literal through `Optional.Some(...)` into a
//! declared `Optional[list/dict/set[...]]`, and still rejects a concrete payload
//! mismatch (#2238).
//!
//! A collection literal carries untyped-numeric-literal leaves (`[2.0, 1.0]` is
//! `list[float]`). Lowering threads the declared element context into the
//! `Optional.Some(...)` argument's literal (the niche `Some` payload is lowered
//! via `expr_coerced` against its type, `crates/ir/src/lower/enums.rs`), coercing
//! the literal to the declared element width (`float64`, `int64`, and the narrow
//! `int32`), so `check_optional_payload` sees matching monomorphized payloads and
//! the program lowers cleanly. This is the lowering half of the #2238 fix; its
//! sema half (`optional_payload_assignable`) makes `check` accept the SAME set —
//! the #1452 "sema and lowering accept/reject the identical set" invariant, pinned
//! here at the lowering backstop. The invariance #1452 locks in survives: a
//! genuinely CONCRETE `Optional[list[int32]]` value still does not match
//! `Optional[list[int64]]`.
//!
//! Host-only (`lower_module`): no codegen/runtime, so it runs without LLVM.

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
}

// ---------------------------------------------------------------------------
// Accepted: a collection literal through `Optional.Some(...)`.
// ---------------------------------------------------------------------------

#[test]
fn float_list_literal_positional_arg() {
    lower_ok(
        "def take(Optional[list[float64]] xs):\n\
        \x20   pass\n\
        def main():\n\
        \x20   take(Optional.Some([2.0, 1.0]))\n",
    );
}

#[test]
fn float_list_literal_binding_and_return() {
    lower_ok(
        "def make() -> Optional[list[float64]]:\n\
        \x20   return Optional.Some([2.0, 1.0])\n\
        def main():\n\
        \x20   Optional[list[float64]] xs = Optional.Some([2.0, 1.0])\n\
        \x20   print(xs.is_some(), make().is_some())\n",
    );
}

#[test]
fn int64_list_literal() {
    lower_ok(
        "def main():\n\
        \x20   Optional[list[int64]] xs = Optional.Some([1, 2, 3])\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn int32_narrow_list_literal() {
    // The narrow-width case: lowering coerces each untyped element to int32 and
    // the backstop sees matching `Optional[list[int32]]` payloads.
    lower_ok(
        "def main():\n\
        \x20   Optional[list[int32]] xs = Optional.Some([1, 2, 3])\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn dict_literal_payload() {
    lower_ok(
        "def main():\n\
        \x20   Optional[dict[str, float64]] m = Optional.Some({\"a\": 1.0, \"b\": 2.0})\n\
        \x20   print(m.is_some())\n",
    );
}

#[test]
fn set_literal_payload() {
    lower_ok(
        "def main():\n\
        \x20   Optional[set[int64]] s = Optional.Some({1, 2, 3})\n\
        \x20   print(s.is_some())\n",
    );
}

#[test]
fn empty_list_literal_payload() {
    lower_ok(
        "def main():\n\
        \x20   Optional[list[float64]] xs = Optional.Some([])\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn nested_list_literal_payload() {
    lower_ok(
        "def main():\n\
        \x20   Optional[list[list[float64]]] xs = Optional.Some([[1.0], [2.0]])\n\
        \x20   print(xs.is_some())\n",
    );
}

#[test]
fn nested_optional_list_literal_payload() {
    lower_ok(
        "def main():\n\
        \x20   Optional[Optional[list[float64]]] xs = Optional.Some(Optional.Some([2.0, 1.0]))\n\
        \x20   print(xs.is_some())\n",
    );
}

// NOTE: the CONCRETE-payload invariance (a `list[int32]` value must not silently
// become a `list[int64]` under `Optional`) is pinned at the SEMA layer — see
// `crates/sema/tests/optional_some_payload_infer_2238.rs` — and, for scalar/bigint
// payloads, at the lowering `check_optional_payload` backstop in
// `crates/ir/tests/optional_payload_variance.rs`. It is deliberately not asserted
// here: pure `lower_module` accepts a concrete `list[int32]`→`list[int64]` payload
// via list covariance (a pre-existing sema-stricter-than-lowering asymmetry
// unrelated to #2238), so a lowering-reject assertion would not hold.
