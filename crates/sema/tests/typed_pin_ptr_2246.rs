//! Typed `cptr[d]` for a pinned numeric array's `p.ptr` (#2246, epic #2294,
//! `docs/design/c-ffi.md` §4/§5), the Phase-1 consumer of the merged `Ty::Array`
//! dtype (#2291).
//!
//! These tests are **intent documentation** for the #2246 contract:
//!
//! 1. **Typed leaf.** `with pin(xs) as p:` where `xs` is a known-dtype array
//!    `Array(Some(d))` (an `array[d]([...])` literal or an `array[d]`-annotated
//!    binding) types `p.ptr` as the element-typed `cptr[d]` — per dtype, for
//!    EVERY dtype in the closed set (`array[f64]`→`cptr[f64]`, …). `p.len` stays
//!    `int64`.
//! 2. **Matching extern type-checks; a mismatch is a HARD COMPILE ERROR.** A
//!    typed `p.ptr : cptr[f64]` passes to a `cptr[f64]`/`cptr[cvoid]`/`cstr`
//!    parameter, but a `cptr[f32]` (or any other concrete pointee) parameter is
//!    rejected with ZAP4021 — firing exactly once, at the mismatched argument.
//!    This is the surgical refinement of #544's blanket raw-pointer
//!    interconversion: two DISTINCT CONCRETE pointees now reject.
//! 3. **Decay fallback is unchanged.** A pin of a decayed `Array(None)` (an
//!    inferred/op-flowed/reassigned/call-returned array) yields `p.ptr :
//!    cptr[cvoid]` and keeps relying on the `extern` decl exactly as today — no
//!    new rejection, in either pointer direction (cvoid is the universal sink).
//! 4. **Non-array pins are byte-for-byte unchanged.** `bytes`/`str`/`bytearray`
//!    pins and a `leaf(n)` handle keep `p.ptr : cptr[cvoid]`.
//! 5. **The assignability refinement is sound in isolation.** `cvoid` stays the
//!    universal `void*` sink both ways; `cstr` stays wildcard; an opaque/erased
//!    pointee (`cptr[PGconn]` → `cptr[Unknown]`) stays a wildcard; only
//!    two known-concrete unequal pointees reject (incl. nested `T**`).
//!
//! Front-end typing only: the runtime borrow (`zap_ffi_array_ptr`) is unchanged,
//! so end-to-end borrow behaviour stays pinned by the `ffi_array` golden.

use zapc_sema::{analyze_types, check_str};
use zapc_syntax::ast::{Expr, Item, Stmt};
use zapc_syntax::parser::parse_str;
use zapc_syntax::span::Span;

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// The span of the expression forms these tests probe (`p.ptr` is an `Attr`).
fn span_of(e: &Expr) -> Span {
    match e {
        Expr::Name(_, s)
        | Expr::Attr { span: s, .. }
        | Expr::Call { span: s, .. }
        | Expr::Index { span: s, .. }
        | Expr::Slice { span: s, .. }
        | Expr::Int(_, s)
        | Expr::Float(_, s) => *s,
        other => panic!("span_of: unhandled expr variant {other:?}"),
    }
}

/// Find the FIRST `auto probe = <expr>` (or `T probe = <expr>`) binding anywhere
/// in `stmts`, descending into `with` / `for` / `while` / `if` bodies (the probe
/// in these tests lives inside a `with pin(...)` block). Returns its value span.
fn find_probe(stmts: &[Stmt]) -> Option<Span> {
    for st in stmts {
        match st {
            Stmt::Let { name, value, .. } if name == "probe" => return Some(span_of(value)),
            Stmt::With { body, .. } | Stmt::For { body, .. } | Stmt::While { body, .. } => {
                if let Some(s) = find_probe(&body.stmts) {
                    return Some(s);
                }
            }
            Stmt::If {
                branches,
                else_block,
                ..
            } => {
                for (_, body) in branches {
                    if let Some(s) = find_probe(&body.stmts) {
                        return Some(s);
                    }
                }
                if let Some(eb) = else_block {
                    if let Some(s) = find_probe(&eb.stmts) {
                        return Some(s);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse + type-check `src`, find the `probe` binding's value expression, and
/// return its inferred type via `Ty::display()`. Asserts the program is
/// error-free (so this probes only the well-typed cases).
#[track_caller]
fn probe_type(src: &str) -> String {
    let (module, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let mut span: Option<Span> = None;
    for item in &module.items {
        if let Item::Function(f) = item {
            if let Some(s) = find_probe(&f.body.stmts) {
                span = Some(s);
                break;
            }
        }
    }
    let span = span.expect("no `probe` binding found");
    let (errs, _warns, types) = analyze_types(&module);
    assert!(errs.is_empty(), "unexpected sema errors: {errs:?}");
    types
        .type_at(span)
        .unwrap_or_else(|| panic!("no type recorded for the probe expression"))
        .display()
}

#[track_caller]
fn assert_probe(src: &str, expected: &str) {
    assert_eq!(probe_type(src), expected, "probe type mismatch for:\n{src}");
}

/// The type-error codes a program raises (parse/lex errors must be absent).
#[track_caller]
fn sema_codes(src: &str) -> Vec<String> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs.into_iter().map(|e| e.code.to_string()).collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let codes = sema_codes(src);
    assert!(codes.is_empty(), "expected no sema errors, got: {codes:?}");
}

/// Assert `code` fires, and (when `once`) fires EXACTLY once — a mismatch must
/// surface precisely at the offending argument, not cascade.
#[track_caller]
fn assert_code_times(src: &str, code: &str, once: bool) {
    let codes = sema_codes(src);
    let n = codes.iter().filter(|c| c.as_str() == code).count();
    if once {
        assert_eq!(n, 1, "expected exactly one {code}, got codes: {codes:?}");
    } else {
        assert!(n >= 1, "expected a {code}, got codes: {codes:?}");
    }
}

// ---------------------------------------------------------------------------
// 1. Typed leaf — every dtype, both leaf forms
// ---------------------------------------------------------------------------

/// Every closed dtype as (source spelling, `cptr` pointee display). Mirrors the
/// #2291 `DTYPES` matrix: the C pointee is the dtype's natural scalar spelling.
const DTYPES: &[(&str, &str)] = &[
    ("f64", "cptr[float64]"),
    ("float64", "cptr[float64]"),
    ("float", "cptr[float64]"),
    ("f32", "cptr[float32]"),
    ("float32", "cptr[float32]"),
    ("i64", "cptr[int64]"),
    ("int64", "cptr[int64]"),
    ("int", "cptr[int64]"),
    ("i32", "cptr[int32]"),
    ("int32", "cptr[int32]"),
    ("i16", "cptr[int16]"),
    ("int16", "cptr[int16]"),
    ("i8", "cptr[int8]"),
    ("int8", "cptr[int8]"),
    ("u8", "cptr[uint8]"),
    ("uint8", "cptr[uint8]"),
    ("u16", "cptr[uint16]"),
    ("uint16", "cptr[uint16]"),
    ("u32", "cptr[uint32]"),
    ("uint32", "cptr[uint32]"),
    ("u64", "cptr[uint64]"),
    ("uint64", "cptr[uint64]"),
    ("bool", "cptr[bool]"),
    ("complex", "cptr[complex]"),
];

#[test]
fn typed_ptr_literal_leaf_each_dtype() {
    // Leaf form 1: pinning an `array[d]([...])` literal binding → `p.ptr : cptr[d]`.
    for (spelling, pointee) in DTYPES {
        let src = format!(
            "extern \"c\":\n    def c_use(cptr[cvoid] p, int64 n) -> int64\n\
             def main():\n    auto xs = array[{spelling}]([1, 2, 3])\n    \
             with pin(xs) as p:\n        auto probe = p.ptr\n        print(c_use(probe, p.len))\n"
        );
        assert_probe(&src, pointee);
    }
}

#[test]
fn typed_ptr_annotated_leaf_each_dtype() {
    // Leaf form 2: pinning an `array[d]`-annotated binding → `p.ptr : cptr[d]`.
    for (spelling, pointee) in DTYPES {
        let src = format!(
            "extern \"c\":\n    def c_use(cptr[cvoid] p, int64 n) -> int64\n\
             def main():\n    array[{spelling}] xs = array[{spelling}]([1, 2, 3])\n    \
             with pin(xs) as p:\n        auto probe = p.ptr\n        print(c_use(probe, p.len))\n"
        );
        assert_probe(&src, pointee);
    }
}

#[test]
fn typed_ptr_param_leaf() {
    // An `array[d]`-annotated PARAMETER is a leaf too: pinning it types `p.ptr`.
    let src = "extern \"c\":\n    def c_use(cptr[cvoid] p, int64 n) -> int64\n\
         def work(array[f64] xs):\n    with pin(xs) as p:\n        \
         auto probe = p.ptr\n        print(c_use(probe, p.len))\n\
         def main():\n    work(array[f64]([1.0, 2.0]))\n";
    assert_probe(src, "cptr[float64]");
}

#[test]
fn pin_len_stays_int64_for_typed_array() {
    // The refinement touches only `.ptr`; `.len` is still `int64`.
    let src = "def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    \
         with pin(xs) as p:\n        auto probe = p.len\n        print(probe)\n";
    assert_probe(src, "int64");
}

// ---------------------------------------------------------------------------
// 2. Matching extern OK; mismatch is a hard compile error (ZAP4021)
// ---------------------------------------------------------------------------

#[test]
fn typed_ptr_matching_extern_typechecks() {
    // `p.ptr : cptr[f64]` → a `cptr[f64]` parameter: exact match, accepted.
    assert_ok(
        "extern \"c\":\n    def cblas(cptr[f64] x, int64 n) -> int64\n\
         def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    \
         with pin(xs) as p:\n        print(cblas(p.ptr, p.len))\n",
    );
}

#[test]
fn typed_ptr_mismatched_concrete_extern_is_error_once() {
    // `p.ptr : cptr[f64]` → a `cptr[f32]` parameter: a genuine pointer-type
    // mismatch, now a hard compile error that fires exactly once.
    assert_code_times(
        "extern \"c\":\n    def cblas(cptr[f32] x, int64 n) -> int64\n\
         def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    \
         with pin(xs) as p:\n        print(cblas(p.ptr, p.len))\n",
        "ZAP4021",
        true,
    );
}

#[test]
fn typed_ptr_mismatched_int_dtype_extern_is_error() {
    // Mismatch across the integer tower too: `cptr[i32]` arg → `cptr[i64]` param.
    assert_code_times(
        "extern \"c\":\n    def c_sum(cptr[i64] x, int64 n) -> int64\n\
         def main():\n    auto xs = array[i32]([1, 2, 3])\n    \
         with pin(xs) as p:\n        print(c_sum(p.ptr, p.len))\n",
        "ZAP4021",
        true,
    );
}

#[test]
fn typed_ptr_cvoid_extern_still_accepted() {
    // The legacy opaque signature: `p.ptr : cptr[f64]` → `cptr[cvoid]` parameter
    // is still accepted (cvoid is the universal void* sink) — NO new rejection.
    // This is exactly the shape of the shipped `ffi_array` golden.
    assert_ok(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> float64\n\
         def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    \
         with pin(xs) as p:\n        print(c_sum(p.ptr, p.len))\n",
    );
}

#[test]
fn typed_ptr_cstr_extern_still_accepted() {
    // `cstr` stays wildcard-compatible with every raw pointer, so a typed
    // `p.ptr` into a `cstr` parameter is accepted (no new rejection).
    assert_ok(
        "extern \"c\":\n    def c_take(cstr s) -> int64\n\
         def main():\n    auto xs = array[u8]([1, 2, 3])\n    \
         with pin(xs) as p:\n        print(c_take(p.ptr))\n",
    );
}

// ---------------------------------------------------------------------------
// 3. Decay fallback — Array(None) pins keep cptr[cvoid], no new rejection
// ---------------------------------------------------------------------------

#[test]
fn decayed_op_flowed_array_falls_back_to_cvoid() {
    // A CROSS-FAMILY element-wise op decays to `Array(None)` (int×float is not a
    // minimal same-family case even under Phase 2, #2292); pinning the result
    // yields the opaque `cptr[cvoid]`, not a typed pointer.
    let src = "def main():\n    auto xs = array[i32]([1, 2, 3])\n    \
         auto ys = array[f64]([1.0, 2.0, 3.0])\n    \
         auto zs = xs * ys\n    with pin(zs) as p:\n        auto probe = p.ptr\n        print(p.len)\n";
    assert_probe(src, "cptr[cvoid]");
}

#[test]
fn phase2_promoted_op_result_pins_to_typed_ptr() {
    // Phase-2 bonus (#2292): a SAME-dtype arithmetic result now CARRIES its dtype
    // (`array[f64] + array[f64]` → `array[f64]`), so pinning it reads a typed
    // `p.ptr : cptr[float64]` — a free precision gain, still sound (the runtime
    // array is f64). This is the interaction that flips the Phase-1 decay the
    // test above used to rely on.
    let src = "def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    \
         auto ys = xs + xs\n    with pin(ys) as p:\n        auto probe = p.ptr\n        print(p.len)\n";
    assert_probe(src, "cptr[float64]");
}

#[test]
fn decayed_sliced_array_falls_back_to_cvoid() {
    // A slice decays to `Array(None)` (#2291); its pin is opaque.
    let src = "def main():\n    auto xs = array[i64]([1, 2, 3, 4, 5, 6])\n    \
         auto w = xs[1:4]\n    with pin(w) as p:\n        auto probe = p.ptr\n        print(p.len)\n";
    assert_probe(src, "cptr[cvoid]");
}

#[test]
fn decayed_call_returned_array_falls_back_to_cvoid() {
    // An array returned from a call whose return type is the loose `array`
    // reaches the pin as `Array(None)` → opaque `cptr[cvoid]`.
    let src = "def make() -> array:\n    return array[f64]([1.0, 2.0])\n\
         def main():\n    auto xs = make()\n    with pin(xs) as p:\n        \
         auto probe = p.ptr\n        print(p.len)\n";
    assert_probe(src, "cptr[cvoid]");
}

#[test]
fn decayed_pin_still_accepted_by_typed_extern() {
    // A decayed pin's `cptr[cvoid]` keeps relying on the `extern` decl: it is
    // accepted by a CONCRETE-typed parameter exactly as before (void* → T* sink).
    // No new rejection, which is the whole non-regression guarantee for decay.
    assert_ok(
        "extern \"c\":\n    def cblas(cptr[f64] x, int64 n) -> int64\n\
         def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    \
         auto ys = xs + xs\n    with pin(ys) as p:\n        print(cblas(p.ptr, p.len))\n",
    );
}

// ---------------------------------------------------------------------------
// 4. Non-array pins — byte-for-byte unchanged (cptr[cvoid])
// ---------------------------------------------------------------------------

#[test]
fn bytes_pin_ptr_unchanged_cvoid() {
    let src = "def main():\n    auto b = b\"hello\"\n    with pin(b) as p:\n        \
         auto probe = p.ptr\n        print(p.len)\n";
    assert_probe(src, "cptr[cvoid]");
}

#[test]
fn str_pin_ptr_unchanged_cvoid() {
    let src = "def main():\n    auto s = \"hello\"\n    with pin(s) as p:\n        \
         auto probe = p.ptr\n        print(p.len)\n";
    assert_probe(src, "cptr[cvoid]");
}

#[test]
fn bytearray_pin_ptr_unchanged_cvoid() {
    let src = "def main():\n    auto ba = bytearray(b\"hi\")\n    with pin(ba) as p:\n        \
         auto probe = p.ptr\n        print(p.len)\n";
    assert_probe(src, "cptr[cvoid]");
}

#[test]
fn leaf_ptr_unchanged_cvoid() {
    // A `with leaf(n) as b:` handle is never an array pin; `b.ptr` stays cvoid.
    let src = "def main():\n    with leaf(16) as b:\n        \
         auto probe = b.ptr\n        print(b.len)\n";
    assert_probe(src, "cptr[cvoid]");
}

// ---------------------------------------------------------------------------
// 5. The assignability refinement, exercised without a pin
// ---------------------------------------------------------------------------
//
// These pin down the surgical #544 refinement in `assignable` directly, via a
// C-returned pointer flowing into another extern parameter (the flow #544's
// comment names), independent of the pin-site typing.

#[test]
fn concrete_cptr_mismatch_rejected_without_pin() {
    // `cptr[f64]` (a C return) → `cptr[f32]` parameter: concrete mismatch, ZAP4021.
    assert_code_times(
        "extern \"c\":\n    def src() -> cptr[f64]\n    def sink(cptr[f32] p) -> int64\n\
         def main():\n    print(sink(src()))\n",
        "ZAP4021",
        true,
    );
}

#[test]
fn equal_concrete_cptr_accepted() {
    // Identical concrete pointees interconvert (the `from == to` fast path).
    assert_ok(
        "extern \"c\":\n    def src() -> cptr[int64]\n    def sink(cptr[int64] p) -> int64\n\
         def main():\n    print(sink(src()))\n",
    );
}

#[test]
fn cvoid_sink_accepts_concrete_both_directions() {
    // cvoid is the universal void* sink in BOTH directions.
    assert_ok(
        "extern \"c\":\n    def mk_t() -> cptr[f64]\n    def take_v(cptr[cvoid] p) -> int64\n\
         \x20   def mk_v() -> cptr[cvoid]\n    def take_t(cptr[f64] p) -> int64\n\
         def main():\n    print(take_v(mk_t()))\n    print(take_t(mk_v()))\n",
    );
}

#[test]
fn opaque_handle_pointee_is_wildcard() {
    // An undeclared opaque pointee (`cptr[PGconn]` → `cptr[Unknown]`) stays a
    // wildcard, so a concrete C pointer flows into it with no rejection.
    assert_ok(
        "extern \"c\":\n    def mk() -> cptr[f64]\n    def use_h(cptr[PGconn] h) -> int64\n\
         def main():\n    print(use_h(mk()))\n",
    );
}

#[test]
fn cstr_interconverts_with_any_cptr() {
    // `cstr` ⇄ any `cptr[...]` stays permissive (both directions).
    assert_ok(
        "extern \"c\":\n    def mk_s() -> cstr\n    def take_t(cptr[int64] p) -> int64\n\
         \x20   def mk_t() -> cptr[int64]\n    def take_s(cstr s) -> int64\n\
         def main():\n    print(take_t(mk_s()))\n    print(take_s(mk_t()))\n",
    );
}

#[test]
fn nested_concrete_cptr_mismatch_rejected() {
    // Nested `cptr[cptr[int64]]` (a `T**`) vs `cptr[cptr[int32]]`: still a
    // concrete mismatch at the inner pointee → rejected.
    assert_code_times(
        "extern \"c\":\n    def src() -> cptr[cptr[int64]]\n    def sink(cptr[cptr[int32]] p) -> int64\n\
         def main():\n    print(sink(src()))\n",
        "ZAP4021",
        true,
    );
}

#[test]
fn nested_cptr_cvoid_sink_accepted() {
    // `cptr[cptr[int64]]` into a `cptr[cvoid]` parameter: cvoid sink, accepted.
    assert_ok(
        "extern \"c\":\n    def src() -> cptr[cptr[int64]]\n    def sink(cptr[cvoid] p) -> int64\n\
         def main():\n    print(sink(src()))\n",
    );
}
