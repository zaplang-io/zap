//! First-class numeric array types in sema — `Ty::Array(Option<Dtype>)`,
//! "carry at leaves, decay on flow" (#2291, RFC #2290, epic #2294, Phase 1).
//!
//! These tests are **intent documentation** for the Phase-1 contract:
//!
//! 1. **Leaf precision.** The three leaf forms — an `array[d]([...])` literal and
//!    a binding/parameter/return annotated `array[d]` — give a known-dtype leaf
//!    `Array(Some(d))` for EVERY dtype in the closed `Dtype` set.
//! 2. **Decay on flow.** Every operation Phase 1 does not statically type —
//!    element-wise `a OP b` / `a OP scalar`, a comparison mask, a bitwise mask
//!    combinator, a unary op, a slice, a reduction — yields the dtype-unknown
//!    `Array(None)` (displayed `array`), and a scalar index `a[i]` yields the
//!    scalar `Ty` of the dtype. Every such form still type-checks.
//! 3. **The one new diagnostic.** A dtype MISMATCH between two known leaves at an
//!    annotated binding (`array[f64] a = array[i32]([...])`) is rejected exactly
//!    once (ZAP4001); array ARITHMETIC never fires it (it decays first).
//! 4. **No regression (strictly more precise, never more restrictive).** Every
//!    loose-array program that type-checked before #2291 still type-checks: the
//!    `Array(None)` decay state is interchangeable with the old `Unknown` array
//!    in every consumer (arithmetic, indexing, slicing, reductions, masks,
//!    iteration, `str`/f-string rendering, `pin`, assignment to a loose slot).
//!
//! The ZIR `Ty::Array(Dtype, rank)` stays authoritative; this is front-end
//! typing only (codegen/runtime unchanged), so the runtime behaviour of the
//! whole array corpus is pinned by the golden/conformance/diff suites, not here.

use zapc_sema::{analyze_types, check_str};
use zapc_syntax::ast::{Expr, Item, Stmt};
use zapc_syntax::parser::parse_str;
use zapc_syntax::span::Span;

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// The span of the subset of expression forms these tests probe.
fn span_of(e: &Expr) -> Span {
    match e {
        Expr::Int(_, s)
        | Expr::Float(_, s)
        | Expr::Name(_, s)
        | Expr::Attr { span: s, .. }
        | Expr::Call { span: s, .. }
        | Expr::Index { span: s, .. }
        | Expr::Slice { span: s, .. }
        | Expr::Tuple(_, s)
        | Expr::Binary { span: s, .. }
        | Expr::Unary { span: s, .. } => *s,
        other => panic!("span_of: unhandled expr variant {other:?}"),
    }
}

/// Parse `src`, find the FIRST `auto probe = <expr>` (or `T probe = <expr>`)
/// binding in any function, and return the inferred type of its value
/// expression via `Ty::display()`. Asserts the program is error-free.
#[track_caller]
fn probe_type(src: &str) -> String {
    let (module, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let mut probe_span: Option<Span> = None;
    for item in &module.items {
        if let Item::Function(f) = item {
            for stmt in &f.body.stmts {
                if let Stmt::Let { name, value, .. } = stmt {
                    if name == "probe" && probe_span.is_none() {
                        probe_span = Some(span_of(value));
                    }
                }
            }
        }
    }
    let span = probe_span.expect("no `probe` binding found");
    let (errs, _warns, types) = analyze_types(&module);
    assert!(errs.is_empty(), "unexpected sema errors: {errs:?}");
    types
        .type_at(span)
        .unwrap_or_else(|| panic!("no type recorded for the probe expression"))
        .display()
}

/// Assert the `probe` binding's value infers to `expected` (by `Ty::display`).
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

/// Wrap a function body (4-space indented lines) in `def main():`.
fn main_of(body: &str) -> String {
    format!("def main():\n{body}")
}

// ---------------------------------------------------------------------------
// 1. Leaf precision — every dtype, both leaf forms
// ---------------------------------------------------------------------------

/// Every closed dtype, as (source spelling, displayed `Dtype::suffix`) pairs.
/// Covers the full matrix: floats, the signed tower, the unsigned tower, bool,
/// and complex — and both the Python-facing and short spellings map to the same
/// leaf. Literal-constructible with scalar elements (`complex` admits reals).
const DTYPES: &[(&str, &str)] = &[
    ("f64", "f64"),
    ("float64", "f64"),
    ("float", "f64"),
    ("f32", "f32"),
    ("float32", "f32"),
    ("i64", "i64"),
    ("int64", "i64"),
    ("int", "i64"),
    ("i32", "i32"),
    ("int32", "i32"),
    ("i16", "i16"),
    ("int16", "i16"),
    ("i8", "i8"),
    ("int8", "i8"),
    ("u8", "u8"),
    ("uint8", "u8"),
    ("u16", "u16"),
    ("uint16", "u16"),
    ("u32", "u32"),
    ("uint32", "u32"),
    ("u64", "u64"),
    ("uint64", "u64"),
    ("bool", "bool"),
    ("complex", "complex"),
];

#[test]
fn leaf_literal_carries_each_dtype() {
    // Leaf form 1: `array[d]([...])` literal → `Array(Some(d))` for every dtype.
    for (spelling, suffix) in DTYPES {
        let src = main_of(&format!(
            "    auto probe = array[{spelling}]([1, 2, 3])\n    print(len(probe))\n"
        ));
        assert_probe(&src, &format!("array[{suffix}]"));
    }
}

#[test]
fn leaf_annotated_parameter_carries_each_dtype() {
    // Leaf form 2 (parameter): a parameter annotated `array[d]` → `Array(Some(d))`
    // at every use. Probing `auto probe = a` reads the parameter's declared type.
    for (spelling, suffix) in DTYPES {
        let src = format!(
            "def f(array[{spelling}] a) -> int64:\n    auto probe = a\n    return len(probe)\n"
        );
        assert_probe(&src, &format!("array[{suffix}]"));
    }
}

#[test]
fn leaf_annotated_binding_carries_dtype() {
    // Leaf form 2 (binding): a local annotated `array[f64]` whose initializer is a
    // matching literal keeps the known-dtype leaf when read back.
    assert_probe(
        &main_of(
            "    array[f64] a = array[f64]([1.0, 2.0])\n    auto probe = a\n    print(len(probe))\n",
        ),
        "array[f64]",
    );
}

#[test]
fn bare_array_annotation_is_dtype_unknown() {
    // A bare `array` annotation (no dtype argument) is the decay state
    // `Array(None)`, displayed as the bare keyword `array`.
    assert_probe(
        "def f(array a) -> int64:\n    auto probe = a\n    return len(probe)\n",
        "array",
    );
}

#[test]
fn non_dtype_array_argument_decays() {
    // `array[str]` is not a numeric dtype, so the annotation decays to
    // `Array(None)` rather than inventing a leaf (the lowering still rejects a
    // non-numeric array dtype; sema stays loose, never MORE restrictive).
    assert_probe(
        "def f(array[str] a) -> int64:\n    auto probe = a\n    return len(probe)\n",
        "array",
    );
}

// ---------------------------------------------------------------------------
// 2. Decay on flow — each table row yields `Array(None)` (or a scalar), and
//    every form still type-checks.
// ---------------------------------------------------------------------------

#[test]
fn elementwise_array_array_op_now_promotes_in_phase2() {
    // SUPERSEDED BY PHASE 2 (#2292): `a OP b` on the SAME dtype used to decay to
    // `Array(None)` in Phase 1; Phase 2 now carries the dtype through the simple
    // arithmetic cases (`array[f64] + array[f64]` → `array[f64]`). The exhaustive
    // promotion matrix lives in `array_dtype_promote_2292.rs`; this pins only that
    // Phase 1's blanket "decay on every op" no longer holds for same-dtype `+`.
    assert_probe(
        &main_of(
            "    auto a = array[f64]([1.0, 2.0])\n    auto b = array[f64]([3.0, 4.0])\n\
             \x20   auto probe = a + b\n    print(sum(probe))\n",
        ),
        "array[f64]",
    );
}

#[test]
fn cross_family_mixed_dtype_op_still_decays() {
    // Cross-family `array[i32] * array[f64]` (int×float) is NOT a minimal
    // same-family case, so it keeps decaying to `Array(None)` even under Phase 2
    // (#2292) — the Phase-2 rule is deliberately minimal, not the full NumPy
    // promotion lattice (an explicit RFC non-goal). It must still type-check.
    assert_probe(
        &main_of(
            "    auto a = array[i32]([1, 2])\n    auto b = array[f64]([3.0, 4.0])\n\
             \x20   auto probe = a * b\n    print(sum(probe))\n",
        ),
        "array",
    );
}

#[test]
fn array_scalar_op_now_promotes_in_phase2() {
    // SUPERSEDED BY PHASE 2 (#2292): `float_array OP scalar` kept its float dtype
    // in Phase 2 (weak NEP-50 scalar), where Phase 1 decayed it. (Full scalar
    // matrix, including the int-array/int-division/sign-cross decays, is in
    // `array_dtype_promote_2292.rs`.)
    assert_probe(
        &main_of("    auto a = array[f64]([1.0, 2.0])\n    auto probe = a * 2.0\n    print(sum(probe))\n"),
        "array[f64]",
    );
}

#[test]
fn comparison_mask_decays_to_array() {
    // A comparison against an array is an element-wise boolean MASK, not a scalar
    // `bool` (#510) — it decays to `Array(None)` so it combines with `& | ~`.
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3])\n    auto probe = a > 2\n    print(sum(probe))\n",
        ),
        "array",
    );
}

#[test]
fn bitwise_mask_combinator_decays() {
    // `(a > 2) & (a < 5)` — bitwise combine of two masks stays an array mask.
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3, 4, 5])\n\
             \x20   auto probe = (a > 2) & (a < 5)\n    print(sum(probe))\n",
        ),
        "array",
    );
}

#[test]
fn unary_neg_and_bitnot_decay() {
    // `-a` (element-wise negate) and `~m` (mask invert) both decay to `Array(None)`.
    assert_probe(
        &main_of(
            "    auto a = array[f64]([1.0, 2.0])\n    auto probe = -a\n    print(sum(probe))\n",
        ),
        "array",
    );
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3])\n    auto m = a > 1\n    auto probe = ~m\n\
             \x20   print(sum(probe))\n",
        ),
        "array",
    );
}

#[test]
fn slice_decays_to_array() {
    // `a[i:j]` / strided `a[::2]` is a view — rank/shape not static → `Array(None)`.
    assert_probe(
        &main_of("    auto a = array[i64]([1, 2, 3, 4])\n    auto probe = a[1:3]\n    print(sum(probe))\n"),
        "array",
    );
    assert_probe(
        &main_of("    auto a = array[i64]([1, 2, 3, 4])\n    auto probe = a[::2]\n    print(sum(probe))\n"),
        "array",
    );
}

#[test]
fn plain_index_on_known_rank_1_reaches_a_scalar_2293() {
    // SUPERSEDED BY #2293 (Phase 3 rank tracking). In Phase 1 a plain index on a
    // rank-1 literal was deliberately left `<unknown>` because the type carried no
    // rank. Now the rank-1 literal is a known-rank leaf, so a single scalar index
    // DROPS the only axis and reaches a scalar element — typed as the dtype's
    // scalar `Ty` (NOT the decayed `<unknown>`). The full dtype×rank matrix lives
    // in `array_rank_2293.rs`; here we pin the headline float/int scalar results.
    assert_probe(
        &main_of("    auto a = array[f64]([1, 2])\n    auto probe = a[0]\n    print(probe)\n"),
        "float64",
    );
    assert_probe(
        &main_of("    auto a = array[i64]([1, 2])\n    auto probe = a[0]\n    print(probe)\n"),
        "int64",
    );
    // The N-D-partial-index regression the Phase-1 conservatism guarded against is
    // STILL safe: `m[1]` is now a rank-1 `array[i64]` (not a scalar), so attribute
    // access (`.ndim`), `len`, and a further scalar index all type-check.
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n    auto row = m[1]\n\
         \x20   print(row.ndim, len(row), row[2])\n",
    ));
}

#[test]
fn mask_and_fancy_index_decay_to_array() {
    // An index that is ITSELF an array — a boolean mask (`a[a > 3]`) or a fancy
    // integer-array gather (`a[array[i64]([...])]`) — provably yields an array at
    // ANY rank, so it soundly decays to `Array(None)` (displayed `array`).
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3, 4])\n    auto m = a > 2\n\
             \x20   auto probe = a[m]\n    print(sum(probe))\n",
        ),
        "array",
    );
    assert_probe(
        &main_of(
            "    auto a = array[i64]([10, 20, 30, 40])\n\
             \x20   auto probe = a[array[i64]([0, 2])]\n    print(sum(probe))\n",
        ),
        "array",
    );
}

#[test]
fn multi_axis_index_stays_loose_pending_rank() {
    // A multi-axis subscript is scalar-or-array depending on rank/kind (`m[i, j]`
    // is a scalar, `m[:, j]` is a column) and the index is not itself an array, so
    // Phase 1 leaves it `<unknown>` rather than guess. Still type-checks loosely.
    assert_probe(
        &main_of(
            "    auto m = array[i64]([[1, 2], [3, 4]])\n    auto probe = m[:, 1]\n\
             \x20   print(sum(probe))\n",
        ),
        "<unknown>",
    );
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2], [3, 4]])\n    print(m[0, 0], m[1, 1])\n",
    ));
}

#[test]
fn reductions_and_shape_ops_stay_loose() {
    // Reductions (`a.sum()`, axis reductions), `transpose`/`reshape`, and an array
    // returned from a non-annotated call all stay loose (the method/call path
    // returns `Unknown`, interchangeable with `Array(None)`). This pins that they
    // type-check — the precise shapes/dtypes are a runtime/ZIR concern.
    assert_ok(&main_of(
        "    auto a = array[i64]([3, 1, 2])\n    print(a.sum(), a.min(), a.max())\n\
         \x20   auto m = array[i64]([[1, 2], [3, 4]])\n    auto c = m.sum(axis=0)\n\
         \x20   print(len(c), c.ndim)\n    auto r = m.reshape(4)\n    print(len(r))\n",
    ));
}

// ---------------------------------------------------------------------------
// 3. The one new diagnostic — dtype mismatch at an annotated binding, exactly
//    once, and NEVER inside array arithmetic.
// ---------------------------------------------------------------------------

#[test]
fn annotated_binding_dtype_mismatch_fires_once() {
    // `array[f64] a = array[i32]([...])` is a genuine mismatch between two KNOWN
    // leaves — the one new diagnostic. It fires exactly once (ZAP4001).
    let codes = sema_codes(&main_of(
        "    array[f64] a = array[i32]([1, 2, 3])\n    print(len(a))\n",
    ));
    assert_eq!(
        codes.iter().filter(|c| *c == "ZAP4001").count(),
        1,
        "expected exactly one ZAP4001 dtype mismatch, got: {codes:?}"
    );
}

#[test]
fn matching_annotated_binding_is_ok() {
    // The same dtype on both sides is fine (no mismatch).
    assert_ok(&main_of(
        "    array[f64] a = array[f64]([1.0, 2.0, 3.0])\n    print(len(a))\n",
    ));
}

#[test]
fn every_crossdtype_annotated_binding_mismatch_is_rejected() {
    // Two DIFFERENT known dtypes at an annotated binding always mismatch; two
    // spellings of the SAME dtype (`i32` vs `int32`) never do.
    assert_eq!(
        sema_codes(&main_of(
            "    array[i64] a = array[f64]([1.0])\n    print(len(a))\n"
        ))
        .iter()
        .filter(|c| *c == "ZAP4001")
        .count(),
        1,
    );
    assert_eq!(
        sema_codes(&main_of(
            "    array[u32] a = array[i32]([1])\n    print(len(a))\n"
        ))
        .iter()
        .filter(|c| *c == "ZAP4001")
        .count(),
        1,
    );
    // Same dtype, different spelling — NOT a mismatch.
    assert_ok(&main_of(
        "    array[int32] a = array[i32]([1, 2])\n    print(len(a))\n",
    ));
}

#[test]
fn decayed_array_arithmetic_never_fires_a_dtype_mismatch() {
    // The no-false-positive invariant for every result that DECAYS: a decayed
    // `Array(None)` is produced BEFORE any assignability check and widens freely,
    // so it never raises the known-leaf mismatch. Cross-family (`a * b`), a
    // comparison mask (`a > 1`), and (under Phase 2) integer true division
    // (`a / a` → f64, a dtype change we decay) all decay.
    assert_ok(&main_of(
        "    auto a = array[i32]([1, 2, 3])\n    auto b = array[f64]([1.0, 2.0, 3.0])\n\
         \x20   auto c = a * b\n    auto e = a > 1\n    auto q = a / a\n    print(sum(c), sum(e), sum(q))\n",
    ));
    // A DECAYED arithmetic result assigned into ANY annotated array binding is
    // accepted (decay → known-leaf widening): `a * b` is cross-family → decays.
    assert_ok(&main_of(
        "    auto a = array[i32]([1, 2, 3])\n    auto b = array[f64]([1.0, 2.0, 3.0])\n\
         \x20   array[f64] r = a * b\n    print(len(r))\n",
    ));
    // Phase-2 NOTE: a result that now CARRIES a dtype (`a + a` → `array[i32]`)
    // assigned into a MISMATCHED annotation IS the RFC's sanctioned one new
    // diagnostic (ZAP4001) — covered in `array_dtype_promote_2292.rs`. A MATCHING
    // annotation stays clean:
    assert_ok(&main_of(
        "    auto a = array[i32]([1, 2, 3])\n    array[i32] r = a + a\n    print(len(r))\n",
    ));
}

#[test]
fn decayed_array_assigns_into_any_leaf_and_a_leaf_into_loose() {
    // Assignability both directions: a decayed `Array(None)` flows into a
    // known-dtype binding, and a known leaf flows into a bare `array` binding.
    assert_ok(&main_of(
        "    auto a = array[f64]([1.0, 2.0])\n    array[f64] r = a[1:2]\n    print(len(r))\n",
    ));
    assert_ok(&main_of(
        "    array a = array[f64]([1.0, 2.0])\n    print(len(a))\n",
    ));
}

// ---------------------------------------------------------------------------
// 4. No-regression smoke — loose-array ergonomics #24 protects, still accepted.
// ---------------------------------------------------------------------------

#[test]
fn loose_array_program_still_type_checks() {
    // A compact tour of the operations the array goldens exercise: construction,
    // element-wise ops, scalar broadcast, reductions, indexing, slicing, masks,
    // fancy index, `where`, `str`/f-string rendering, and iteration — none may be
    // newly rejected.
    assert_ok(&main_of(
        "    auto a = array[f64]([1.0, 2.0, 3.0, 4.0, 5.0])\n\
         \x20   auto b = array[f64]([5.0, 4.0, 3.0, 2.0, 1.0])\n\
         \x20   print(sum(a + b), sum(a * b), sum(a * 2.0), sum(a + 1.0))\n\
         \x20   print(a[2], str(a), f\"{a}\")\n\
         \x20   auto m = a > 3.0\n    print(sum(m), sum(~m), sum((a > 1.0) & (a < 5.0)))\n\
         \x20   auto sel = a[a > 3.0]\n    print(len(sel))\n\
         \x20   auto g = a[array[i64]([0, 2, 4])]\n    print(len(g))\n\
         \x20   print(sum(a[::2]), sum(a[1:4]))\n\
         \x20   auto w = where(a > 2.0, a, 0.0)\n    print(sum(w))\n\
         \x20   auto total = 0.0\n    for x in a:\n        total = total + x\n    print(total)\n",
    ));
}

#[test]
fn array_pin_still_accepted() {
    // A numeric array stays pinnable for the C FFI boundary (#2237) — the leaf
    // dtype is exactly the read a typed `p.ptr` (#2246) will build on.
    assert_ok(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> float64\n\
         def main():\n    auto xs = array[f64]([1.0, 2.0, 3.0])\n    with pin(xs) as p:\n\
         \x20       print(c_sum(p.ptr, p.len))\n",
    );
}

#[test]
fn array_broadcasting_consumers_stay_loose() {
    // The array-broadcasting builtins/stdlib that accepted the pre-#2291
    // `Unknown` array must keep accepting `Ty::Array(_)` and stay loose — a
    // no-regression set the golden/conformance corpus exercises (array_math,
    // array_nd, array.zap): `math.*` element-wise maps preserve shape (so
    // `math.sqrt(m).ndim` type-checks), `abs` maps over an array, and
    // `sum`/`min`/`max` reduce an array iterable.
    assert_ok(&main_of(
        "    auto m = array[f64]([[4.0, 9.0], [16.0, 25.0]])\n    auto r = math.sqrt(m)\n\
         \x20   print(r.ndim, sum(r))\n",
    ));
    assert_ok(&main_of(
        "    auto a = array[i64]([-2, 3])\n    print(sum(math.fabs(a)), sum(abs(a)))\n",
    ));
    assert_ok(&main_of(
        "    auto a = array[i64]([3, 1, 2])\n    print(min(a), max(a), sum(a))\n",
    ));
    // `math.sqrt(array)` is an array, not a scalar float64 (shape preserved).
    assert_probe(
        &main_of(
            "    auto a = array[f64]([1.0, 4.0])\n    auto probe = math.sqrt(a)\n    print(sum(probe))\n",
        ),
        "array",
    );
    // A scalar math call is unaffected (still float64).
    assert_probe(
        &main_of("    auto probe = math.sqrt(2.0)\n    print(probe)\n"),
        "float64",
    );
}

#[test]
fn array_as_untyped_literal_builds_without_error() {
    // Nested (N-D) and empty literals keep working; dtype still carried.
    assert_probe(
        &main_of("    auto probe = array[i64]([[1, 2], [3, 4]])\n    print(len(probe))\n"),
        "array[i64]",
    );
    assert_probe(
        &main_of("    auto probe = array[f64]([])\n    print(len(probe))\n"),
        "array[f64]",
    );
}
