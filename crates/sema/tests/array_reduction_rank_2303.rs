//! Static rank-drop for axis reductions — `m.sum(axis=k)` and friends
//! (#2303, RFC #2290 Phase 3 follow-up, layering on #2293 rank tracking).
//!
//! Phase 3 (#2293) typed the rank drop of a scalar index (`m[i]` drops one
//! axis) but left array REDUCTIONS loose: a reduction is a method call that
//! sema typed as `Unknown`, carrying no static rank. #2303 teaches sema to
//! type the rank drop of an AXIS reduction, statically, following Zap's actual
//! reduction convention (`crates/ir/src/lower/arrays.rs` `lower_array_reduce`,
//! #507 / D-0170):
//!
//! * The reduction methods are `sum`, `min`, `max`, `mean`, `prod`.
//! * Convention is NumPy's axis-**DROP**: `m.sum(axis=k)` on a rank-`n`
//!   (n ≥ 2) array collapses one axis → a rank-`(n-1)` array. There is no
//!   `keepdims` option and no multi-axis list in the language (the lowering
//!   accepts a single `axis=` keyword only), so the only axis form is a single
//!   dropped axis.
//! * A FULL reduction — no `axis=`, or `axis=` on a rank-1 array — collapses to
//!   a scalar. Its scalar *dtype* is a separate (out-of-scope) concern, so the
//!   full reduction stays loose (`Unknown`), exactly as before #2303.
//! * The rank drop is independent of the axis VALUE: a single `axis=` keyword
//!   drops exactly one axis whichever integer it names, so a DYNAMIC `axis=k`
//!   (a variable) is typed just as precisely as a literal.
//!
//! SCOPE IS RANK ONLY. The result dtype stays `None` (untracked) — the only new
//! information is the result RANK, which never gates `assignable` (sema_types
//! `assignable`: every `Ty::Array(..)` pairing is a wildcard unless BOTH dtypes
//! are known), so this is strictly more precise and never more restrictive. The
//! runtime/ZIR `Ty::Array(Dtype, rank)` stays authoritative (front-end only).
//!
//! RANK IS OBSERVED THROUGH BEHAVIOUR (mirrors `array_rank_2293.rs`). A
//! reduction result has dtype `None`, so a scalar-index chain bottoms out at
//! `<unknown>` (a dtype-`None` rank-1 index yields `Unknown`). A rank-`r'`
//! reduction result therefore stays `array` for `r' - 1` scalar-index steps and
//! becomes `<unknown>` at step `r'`. A rank-UNKNOWN array is `<unknown>` already
//! at step 1 — the contrast that pins the EXACT recovered rank.

use zapc_sema::{analyze_types, check_str};
use zapc_syntax::ast::{Expr, Item, Stmt};
use zapc_syntax::parser::parse_str;
use zapc_syntax::span::Span;

// ---------------------------------------------------------------------------
// Harness (mirrors array_rank_2293.rs)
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

/// Build a `def main()` whose `probe` is `expr` indexed by a scalar `[0]`
/// `steps` times — the behavioural rank probe (each `[0]` drops one axis).
fn probe_reduction(binding: &str, reduction: &str, steps: usize) -> String {
    let idx = "[0]".repeat(steps);
    main_of(&format!(
        "{binding}\n    auto base = {reduction}\n    auto probe = base{idx}\n    print(probe)\n"
    ))
}

/// The five reduction methods #2303 covers.
const REDUCTIONS: [&str; 5] = ["sum", "min", "max", "mean", "prod"];

// ---------------------------------------------------------------------------
// 1. Single static axis over a known-rank array → rank r-1
// ---------------------------------------------------------------------------

#[test]
fn single_axis_over_rank_2_yields_rank_1_for_every_reduction() {
    // `m.<reduce>(axis=0)` on a rank-2 array is a rank-1 array: it is still an
    // `array` at 0 index steps, and a scalar (dtype-unknown) at exactly 1.
    let base = "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])";
    for r in REDUCTIONS {
        let red = format!("m.{r}(axis=0)");
        assert_probe(&probe_reduction(base, &red, 0), "array");
        assert_probe(&probe_reduction(base, &red, 1), "<unknown>");
    }
}

#[test]
fn single_axis_over_rank_3_yields_rank_2_for_every_reduction() {
    // Rank-3 reduced over one axis → rank 2: `array` at steps 0 and 1, scalar
    // (dtype-unknown) at exactly 2. The step-1 `array` is what distinguishes the
    // recovered rank-2 result from the pre-#2303 loose `Unknown` (which would be
    // `<unknown>` already at step 1).
    let base = "    auto t = array[f64]([[[1.0, 2.0], [3.0, 4.0]], \
                [[5.0, 6.0], [7.0, 8.0]]])";
    for r in REDUCTIONS {
        let red = format!("t.{r}(axis=1)");
        assert_probe(&probe_reduction(base, &red, 0), "array");
        assert_probe(&probe_reduction(base, &red, 1), "array");
        assert_probe(&probe_reduction(base, &red, 2), "<unknown>");
    }
}

#[test]
fn axis_value_does_not_change_the_recovered_rank() {
    // The rank drop depends only on the PRESENCE of `axis=`, not on which axis:
    // every valid axis of a rank-3 array still drops exactly one → rank 2.
    let base = "    auto t = array[i64]([[[1, 2], [3, 4]], [[5, 6], [7, 8]]])";
    for axis in ["0", "1", "2"] {
        let red = format!("t.sum(axis={axis})");
        assert_probe(&probe_reduction(base, &red, 1), "array");
        assert_probe(&probe_reduction(base, &red, 2), "<unknown>");
    }
}

#[test]
fn recovered_rank_1_row_has_array_attributes() {
    // A rank-2 reduction result is a bona-fide rank-1 array: `.ndim`, `len`, and
    // a scalar index all work (it is not a scalar), exactly like any rank-1 row.
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n    auto c0 = m.sum(axis=0)\n\
         \x20   print(c0.ndim, len(c0), c0[0], c0[2])\n",
    ));
}

// ---------------------------------------------------------------------------
// 2. Full reduction (no axis, or axis on rank-1) → scalar, stays loose
// ---------------------------------------------------------------------------

#[test]
fn full_reduction_without_axis_stays_loose() {
    // No `axis=` collapses the whole array to a scalar. Its scalar dtype is the
    // separate (out-of-scope) reduction-dtype concern, so the result stays loose
    // (`<unknown>`), exactly as before #2303 — never more restrictive.
    let base = "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])";
    for r in REDUCTIONS {
        assert_probe(&probe_reduction(base, &format!("m.{r}()"), 0), "<unknown>");
    }
}

#[test]
fn axis_on_rank_1_is_a_full_scalar_reduction_and_stays_loose() {
    // `axis=0` on a rank-1 array is the full (scalar) reduction, not a rank drop
    // to rank 0 — it stays loose (`<unknown>`), matching the lowering.
    let base = "    auto v = array[f64]([1.0, 2.0, 3.0])";
    for r in REDUCTIONS {
        assert_probe(
            &probe_reduction(base, &format!("v.{r}(axis=0)"), 0),
            "<unknown>",
        );
    }
}

// ---------------------------------------------------------------------------
// 3. Chained reductions keep precision
// ---------------------------------------------------------------------------

#[test]
fn chained_axis_reductions_keep_rank_precision() {
    // rank-3 → sum(axis) → rank-2 → sum(axis) → rank-1 (`array`, scalar at the
    // next index step). Each reduction drops exactly one axis.
    let base = "    auto t = array[i64]([[[1, 2], [3, 4]], [[5, 6], [7, 8]]])";
    // Two chained single-axis reductions leave a rank-1 array.
    assert_probe(
        &probe_reduction(base, "t.sum(axis=0).sum(axis=0)", 0),
        "array",
    );
    assert_probe(
        &probe_reduction(base, "t.sum(axis=0).sum(axis=0)", 1),
        "<unknown>",
    );
}

#[test]
fn reduction_then_scalar_index_bottoms_out_at_scalar() {
    // rank-3 → sum(axis) → rank-2, then a scalar index → rank-1, then another →
    // scalar. The reduction result threads through the Phase-3 scalar-index drop.
    let base = "    auto t = array[i64]([[[1, 2], [3, 4]], [[5, 6], [7, 8]]])";
    assert_probe(&probe_reduction(base, "t.max(axis=2)", 0), "array"); // rank 2
    assert_probe(&probe_reduction(base, "t.max(axis=2)", 1), "array"); // rank 1
    assert_probe(&probe_reduction(base, "t.max(axis=2)", 2), "<unknown>"); // scalar
}

#[test]
fn reduction_feeds_elementwise_and_keeps_rank() {
    // A rank-2 reduction result (rank-1 array) flows into element-wise arithmetic,
    // which PRESERVES rank (#2293): `m.sum(axis=0) + v` is still a rank-1 array.
    let base = "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
         \x20   auto v = array[i64]([10, 20, 30])";
    assert_probe(&probe_reduction(base, "m.sum(axis=0) + v", 0), "array");
    assert_probe(&probe_reduction(base, "m.sum(axis=0) + v", 1), "<unknown>");
}

// ---------------------------------------------------------------------------
// 4. Decay — dynamic axis still precise; rank-unknown receiver stays loose
// ---------------------------------------------------------------------------

#[test]
fn dynamic_axis_is_typed_just_as_precisely() {
    // A dynamic (variable) axis still drops exactly one axis, so a rank-2
    // reduction over `axis=k` is a rank-1 array — the rank drop does not depend
    // on the axis being a literal.
    let base = "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n    int64 k = 0";
    assert_probe(&probe_reduction(base, "m.sum(axis=k)", 0), "array");
    assert_probe(&probe_reduction(base, "m.sum(axis=k)", 1), "<unknown>");
}

#[test]
fn reduction_over_rank_unknown_receiver_stays_loose() {
    // An annotated `array[i64]` parameter/binding carries NO rank, so there is
    // no axis count to drop — the reduction stays loose (`<unknown>`), exactly as
    // before #2303. (Contrast: a known-rank receiver recovers a rank above.)
    let base = "    array[i64] a = array[i64]([[1, 2, 3], [4, 5, 6]])";
    assert_probe(&probe_reduction(base, "a.sum(axis=0)", 0), "<unknown>");
    // And a following index does not narrow, confirming it is rank-unknown.
    assert_probe(&probe_reduction(base, "a.sum(axis=0)", 1), "<unknown>");
}

#[test]
fn reduction_over_a_decayed_array_stays_loose() {
    // A reshape decays rank to unknown (#2293); a reduction over that result has
    // no static rank to drop and stays loose.
    assert_probe(
        &main_of(
            "    auto a = array[i64]([1, 2, 3, 4, 5, 6])\n    auto r = a.reshape(2, 3)\n\
             \x20   auto base = r.sum(axis=0)\n    auto probe = base\n    print(probe)\n",
        ),
        "<unknown>",
    );
}

// ---------------------------------------------------------------------------
// 5. Rank never gates — assignability & dtype behaviour unchanged, no regressions
// ---------------------------------------------------------------------------

#[test]
fn reduction_result_flows_into_any_array_slot() {
    // The recovered rank never gates assignability: a rank-1 reduction result
    // assigns into an `array[i64]` slot (dtype is `None`, a wildcard), just as a
    // loose `Unknown` did before #2303.
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
         \x20   array[i64] c0 = m.sum(axis=0)\n    print(c0.ndim)\n",
    ));
    // It also flows into a scalar slot (array↔non-array is a wildcard), exactly
    // like the pre-#2303 loose result — no new rejection.
    assert_ok(&main_of(
        "    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])\n\
         \x20   int64 total = m.sum()\n    print(total)\n",
    ));
}

#[test]
fn reduction_result_displays_dtype_only() {
    // The result carries no dtype (reduction dtype is untracked, #2303 scope),
    // so it displays as the bare `array` — rank stays invisible to every
    // diagnostic string, and no dtype is asserted.
    assert_probe(
        &main_of(
            "    auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n\
             \x20   auto probe = m.sum(axis=0)\n    print(probe.ndim)\n",
        ),
        "array",
    );
}

#[test]
fn nd_reduction_corpus_program_still_type_checks() {
    // A representative program mixing axis reductions, chained reductions, full
    // reductions, element-wise flow and scalar indexing — the
    // strictly-more-precise / never-more-restrictive guard in miniature.
    assert_ok(&main_of(
        "    auto t = array[i64]([[[1, 2], [3, 4]], [[5, 6], [7, 8]]])\n\
         \x20   auto plane = t.sum(axis=0)\n\
         \x20   auto row = plane.max(axis=1)\n\
         \x20   auto total = t.prod()\n\
         \x20   auto m = array[f64]([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]])\n\
         \x20   auto col = m.mean(axis=0)\n\
         \x20   auto shifted = col + array[f64]([1.0, 2.0, 3.0])\n\
         \x20   print(plane.ndim, row.ndim, col.ndim, shifted.ndim)\n\
         \x20   print(row[0], col[2], shifted[1], t.min())\n",
    ));
}
