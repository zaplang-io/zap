//! Rank tracking in the numeric array type — `Ty::Array(Option<Dtype>,
//! Option<u8>)`, "carry at leaves, decay on flow" extended to the axis COUNT
//! (#2293, RFC #2290, epic #2294, Phase 3 — the final phase, layering on the
//! Phase-1 dtype #2291 and Phase-2 promotion #2292).
//!
//! These tests are **intent documentation** for the Phase-3 contract:
//!
//! 1. **Known-rank leaves.** An N-D `array[d]([...])` literal carries its rank =
//!    the list nesting depth (flat → 1, `[[…]]` → 2, …), independently of the
//!    dtype.
//! 2. **Rank-preserving ops.** Element-wise arithmetic and comparison masks carry
//!    the NumPy *broadcast* rank (the `max` of the operand ranks); a unary op, a
//!    basic single-axis slice, and the `abs`/`math.*` element-wise maps keep the
//!    operand's rank.
//! 3. **Rank-dropping ops.** A single scalar index drops ONE axis: on a rank-1
//!    array it reaches a scalar element (typed as the dtype's scalar `Ty`); on a
//!    rank-`n` (n ≥ 2) array it is a rank-`(n-1)` sub-array keeping the dtype.
//! 4. **Decay to rank-unknown.** A `reshape` to a runtime shape, a mask / fancy
//!    (array-index) gather, a multi-axis tuple subscript, and any array whose
//!    rank was never established are rank-unknown — and still type-check
//!    (strictly more precise, never more restrictive). (Phase 3 also left array
//!    REDUCTIONS rank-unknown; #2303 — `array_reduction_rank_2303.rs` — later
//!    types the axis-reduction rank drop statically, superseding that.)
//! 5. **Rank never gates.** Rank is invisible to `display` and to `assignable`,
//!    so a known-rank array flows into any `array[d]` slot and the Phase-1/2
//!    dtype behaviour is unchanged.
//!
//! RANK IS OBSERVED THROUGH BEHAVIOUR, not through `display` (which shows only
//! the dtype): a single scalar index drops one axis, so iterating `a[0][0]…`
//! reaches a concrete scalar `Ty` at EXACTLY the array's rank-many steps. A
//! rank-`n` array therefore shows `array[d]` after `< n` index steps and the
//! scalar dtype after exactly `n`. The runtime behaviour of the whole array
//! corpus is pinned by the golden/conformance/diff suites (the ZIR
//! `Ty::Array(Dtype, rank)` stays authoritative); this is front-end typing only.

use zapc_sema::{analyze_types, check_str};
use zapc_syntax::ast::{Expr, Item, Stmt};
use zapc_syntax::parser::parse_str;
use zapc_syntax::span::Span;

// ---------------------------------------------------------------------------
// Harness (mirrors array_dtype_2291.rs)
// ---------------------------------------------------------------------------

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

/// Infer the type (`Ty::display`) of the FIRST `auto probe = <expr>` binding.
/// Asserts the program type-checks with no errors.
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

#[track_caller]
fn assert_probe(src: &str, expected: &str) {
    assert_eq!(probe_type(src), expected, "probe type mismatch for:\n{src}");
}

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

fn main_of(body: &str) -> String {
    format!("def main():\n{body}")
}

/// Build a `def main()` whose `probe` is `base` indexed by a scalar `[0]`
/// `steps` times — the behavioural rank probe (each `[0]` drops one axis).
fn probe_indexed(binding: &str, steps: usize) -> String {
    let idx = "[0]".repeat(steps);
    main_of(&format!(
        "{binding}\n    auto probe = base{idx}\n    print(probe)\n"
    ))
}

// ---------------------------------------------------------------------------
// 1. Known-rank leaves — N-D literals, every rank, dtype-independent
// ---------------------------------------------------------------------------

#[test]
fn literal_rank_1_scalar_index_reaches_scalar() {
    // A flat literal is rank 1; one scalar index reaches the element.
    assert_probe(
        &probe_indexed("    auto base = array[f64]([1.0, 2.0, 3.0])", 1),
        "float64",
    );
    assert_probe(
        &probe_indexed("    auto base = array[i64]([1, 2, 3])", 1),
        "int64",
    );
}

#[test]
fn literal_rank_2_drops_one_axis_per_index() {
    // A 2-D literal is rank 2: `m` is an array, `m[0]` is a rank-1 array (dtype
    // preserved), `m[0][0]` is the scalar element.
    let base = "    auto base = array[i64]([[1, 2, 3], [4, 5, 6]])";
    assert_probe(&probe_indexed(base, 0), "array[i64]");
    assert_probe(&probe_indexed(base, 1), "array[i64]");
    assert_probe(&probe_indexed(base, 2), "int64");
}

#[test]
fn literal_rank_3_drops_one_axis_per_index() {
    // A 3-D literal is rank 3: three scalar indices reach the element, and each
    // intermediate step is still an array of the same dtype.
    let base = "    auto base = array[f64]([[[1.0, 2.0], [3.0, 4.0]], [[5.0, 6.0], [7.0, 8.0]]])";
    assert_probe(&probe_indexed(base, 0), "array[f64]");
    assert_probe(&probe_indexed(base, 1), "array[f64]");
    assert_probe(&probe_indexed(base, 2), "array[f64]");
    assert_probe(&probe_indexed(base, 3), "float64");
}

#[test]
fn literal_rank_is_dtype_independent() {
    // Rank comes from nesting depth, not the dtype — a 2-D leaf of any dtype
    // reaches that dtype's scalar after exactly two indices.
    for (spelling, scalar) in [
        ("f32", "float32"),
        ("i32", "int32"),
        ("i16", "int16"),
        ("i8", "int8"),
        ("u8", "uint8"),
        ("u16", "uint16"),
        ("u32", "uint32"),
        ("u64", "uint64"),
    ] {
        let base = format!("    auto base = array[{spelling}]([[1, 2], [3, 4]])");
        assert_probe(&probe_indexed(&base, 1), &format!("array[{spelling}]"));
        assert_probe(&probe_indexed(&base, 2), scalar);
    }
}

#[test]
fn empty_flat_literal_is_rank_1() {
    // An empty flat literal is still 1-D (depth 1), so one index reaches a scalar.
    assert_probe(&probe_indexed("    auto base = array[i64]([])", 1), "int64");
}

// ---------------------------------------------------------------------------
// 2. Rank-preserving ops — arithmetic / mask / unary / slice / abs / math
// ---------------------------------------------------------------------------

#[test]
fn elementwise_arith_same_rank_preserves_rank_and_dtype() {
    // Same-dtype `+` carries the dtype (#2292) AND the rank (#2293): a rank-2
    // sum is a rank-2 array, reached as a scalar after two indices.
    let base = "    auto p = array[i64]([[1, 2], [3, 4]])\n\
         \x20   auto q = array[i64]([[5, 6], [7, 8]])\n    auto base = p + q";
    assert_probe(&probe_indexed(base, 1), "array[i64]");
    assert_probe(&probe_indexed(base, 2), "int64");
}

#[test]
fn elementwise_broadcast_takes_the_larger_rank() {
    // NumPy broadcasting: rank-2 ⊗ rank-1 → rank 2 (the larger). Reached as a
    // scalar after exactly two indices.
    let base = "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
         \x20   auto v = array[i64]([10, 20, 30])\n    auto base = m + v";
    assert_probe(&probe_indexed(base, 1), "array[i64]");
    assert_probe(&probe_indexed(base, 2), "int64");
}

#[test]
fn array_scalar_op_keeps_the_array_rank() {
    // `array ⊗ scalar` keeps the array's own rank (and, for the Phase-2 subset,
    // its dtype).
    let base = "    auto m = array[i64]([[1, 2], [3, 4]])\n    auto base = m * 2";
    assert_probe(&probe_indexed(base, 1), "array[i64]");
    assert_probe(&probe_indexed(base, 2), "int64");
}

#[test]
fn comparison_mask_preserves_broadcast_rank() {
    // A comparison mask has the broadcast shape, so it keeps rank (dtype decays
    // to the loose boolean mask). A rank-2 mask is still an array after one
    // index and (dtype-unknown) decays at the scalar depth.
    let base = "    auto m = array[i64]([[1, 2], [3, 4]])\n    auto base = m > 2";
    assert_probe(&probe_indexed(base, 0), "array");
    assert_probe(&probe_indexed(base, 1), "array");
}

#[test]
fn unary_neg_preserves_rank() {
    // Unary negation is element-wise: rank preserved, dtype decays.
    let base = "    auto m = array[i64]([[1, 2], [3, 4]])\n    auto base = -m";
    assert_probe(&probe_indexed(base, 0), "array");
    assert_probe(&probe_indexed(base, 1), "array");
}

#[test]
fn basic_slice_preserves_rank() {
    // A basic single-axis slice `a[i:j]` never adds or drops an axis. A slice of
    // a rank-1 array is rank 1 (one index → scalar, dtype-unknown); a slice of a
    // rank-2 array is rank 2 (still an array after one index).
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3, 4])\n    auto s = a[1:3]\n\
             \x20   auto probe = s\n    print(probe)\n",
        ),
        "array",
    );
    let base = "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n    auto base = m[0:2]";
    assert_probe(&probe_indexed(base, 0), "array");
    assert_probe(&probe_indexed(base, 1), "array");
}

#[test]
fn abs_and_math_map_preserve_rank() {
    // `abs` and the `math.*` element-wise maps keep the operand's rank (dtype
    // decays). A rank-2 operand stays an array after one scalar index.
    let base = "    auto m = array[i64]([[1, 2], [3, 4]])\n    auto base = abs(m)";
    assert_probe(&probe_indexed(base, 1), "array");
    // `math.sqrt(m)[0]` on a rank-2 operand is a rank-1 array (rank preserved).
    assert_probe(
        "import math\ndef main():\n\
         \x20   auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n\
         \x20   auto probe = math.sqrt(m)[0]\n    print(probe)\n",
        "array",
    );
}

// ---------------------------------------------------------------------------
// 3. Rank-dropping — a single scalar index drops exactly one axis
// ---------------------------------------------------------------------------

#[test]
fn scalar_index_on_rank_2_is_a_rank_1_array() {
    // `m[1]` on a 2-D array is a rank-1 ROW (SPEC §15), NOT a scalar — so
    // attribute access, `len`, and a further scalar index all work.
    assert_probe(
        &main_of(
            "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
             \x20   auto probe = m[1]\n    print(probe)\n",
        ),
        "array[i64]",
    );
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n    auto row = m[1]\n\
         \x20   print(row.ndim, len(row), row[0], row[2])\n",
    ));
}

#[test]
fn scalar_index_on_decayed_rank_stays_loose() {
    // A plain index on a RANK-UNKNOWN array (e.g. an annotated `array[i64]`
    // parameter, which carries no rank) is ambiguous (scalar on 1-D, sub-array on
    // N-D), so it stays loose — never narrowed without a known rank.
    assert_probe(
        &main_of(
            "    array[i64] a = array[i64]([1, 2, 3])\n\
             \x20   auto probe = a[0]\n    print(probe)\n",
        ),
        "<unknown>",
    );
}

// ---------------------------------------------------------------------------
// 4. Decay to rank-unknown — reshape, mask/fancy gather, multi-axis, reductions
// ---------------------------------------------------------------------------

#[test]
fn reshape_to_runtime_shape_decays_rank() {
    // `reshape` takes a RUNTIME shape, so the result's rank is NOT static (RFC
    // non-goal: shape stays runtime). It is typed loosely (the fully-decayed
    // array ≡ the pre-#2291 `Unknown`), so it still type-checks everywhere.
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3, 4, 5, 6])\n\
             \x20   auto probe = a.reshape(2, 3)\n    print(probe.ndim)\n",
        ),
        "<unknown>",
    );
    assert_ok(&main_of(
        "    auto a = array[i64]([1, 2, 3, 4, 5, 6])\n    auto m = a.reshape(2, 3)\n\
         \x20   print(m.ndim, m.shape[0], m[0, 2], sum(m))\n",
    ));
}

#[test]
fn mask_and_fancy_gather_are_rank_unknown() {
    // An index that is ITSELF an array — a boolean mask or a fancy integer-array
    // gather — yields an array whose rank is not statically known (`None`), so it
    // decays to the loose `array` and a following scalar index stays loose.
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3, 4])\n    auto m = a > 2\n\
             \x20   auto probe = a[m]\n    print(sum(probe))\n",
        ),
        "array",
    );
    // The gather is rank-unknown: a further scalar index does NOT narrow to a
    // concrete scalar (it stays loose), unlike a known-rank-1 array.
    assert_probe(
        &main_of(
            "    auto a = array[i64]([10, 20, 30, 40])\n\
             \x20   auto probe = a[array[i64]([0, 2])][0]\n    print(probe)\n",
        ),
        "<unknown>",
    );
}

#[test]
fn multi_axis_subscript_stays_loose() {
    // A multi-axis tuple subscript `m[i, j]` / `m[:, 1]` is scalar-or-array by the
    // mix of integer vs slice axes, which Phase 3 does not analyse (no shape) —
    // it stays `<unknown>`, exactly the pre-#2291 loose result, and does not
    // falsely reject either scalar or array consumers.
    assert_probe(
        &main_of(
            "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
             \x20   auto probe = m[0, 1]\n    print(probe)\n",
        ),
        "<unknown>",
    );
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
         \x20   auto col = m[1]\n    print(col[0], m[0, 2])\n",
    ));
}

#[test]
fn reductions_type_check() {
    // A reduction (`m.sum(axis=0)`) type-checks and supports the array surface.
    // Phase 3 (this file) left reductions rank-UNKNOWN; the axis-reduction rank
    // DROP is now typed statically by #2303 (see `array_reduction_rank_2303.rs`),
    // which supersedes the earlier "reductions are rank-unknown" assertion. This
    // test keeps the never-more-restrictive guard: the result still works with
    // `.ndim` / `len` / a scalar index, whatever its recovered rank.
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n    auto c0 = m.sum(axis=0)\n\
         \x20   print(c0.ndim, len(c0), c0[0])\n",
    ));
    // A full reduction (no axis) stays loose — its scalar dtype is a separate
    // (out-of-#2303-scope) concern.
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n    auto s = m.sum()\n    print(s)\n",
    ));
}

// ---------------------------------------------------------------------------
// 5. Rank never gates — dtype behaviour & assignability unchanged, no regressions
// ---------------------------------------------------------------------------

#[test]
fn rank_is_invisible_to_display() {
    // A known-rank array displays with its dtype only (no rank), so every
    // diagnostic string is identical to the pre-#2293 spelling.
    assert_probe(
        &main_of("    auto probe = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n    print(probe.ndim)\n"),
        "array[f64]",
    );
    assert_probe(
        &main_of("    auto probe = array[f64]([1.0, 2.0])\n    print(probe.ndim)\n"),
        "array[f64]",
    );
}

#[test]
fn rank_never_gates_assignability() {
    // A known-rank array flows into any `array[d]` slot (rank is not compared) —
    // both a rank-1 and a rank-2 same-dtype literal assign into `array[i64]`.
    assert_ok(&main_of(
        "    array[i64] a = array[i64]([1, 2, 3])\n\
         \x20   array[i64] m = array[i64]([[1, 2], [3, 4]])\n    print(a.ndim, m.ndim)\n",
    ));
    // The Phase-1 dtype mismatch still fires regardless of rank.
    let codes = sema_codes(&main_of(
        "    array[f64] bad = array[i64]([[1, 2], [3, 4]])\n    print(bad.ndim)\n",
    ));
    assert_eq!(codes, vec!["ZAP4001".to_string()], "got {codes:?}");
}

#[test]
fn nd_array_corpus_programs_still_type_check() {
    // A representative N-D program exercising literals, broadcasting, scalar &
    // multi-axis indexing, slices, masks, reshape and reductions all together —
    // the strictly-more-precise / never-more-restrictive guard in miniature.
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
         \x20   auto row = m[1]\n\
         \x20   auto sub = m[0:2]\n\
         \x20   auto bc = m + array[i64]([10, 20, 30])\n\
         \x20   auto mask = m > 3\n\
         \x20   auto neg = -m\n\
         \x20   auto sel = m[m > 3]\n\
         \x20   auto flat = m.reshape(6)\n\
         \x20   auto c0 = m.sum(axis=0)\n\
         \x20   print(row.ndim, sub.ndim, bc.ndim, sum(mask), sum(neg))\n\
         \x20   print(len(sel), flat.ndim, c0.ndim, m[0, 1], row[0])\n",
    ));
}
