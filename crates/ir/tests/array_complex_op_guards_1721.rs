//! Complex array comparisons and reductions (zaplang-io/zap#938, completing the
//! #1721 stopgap). A `complex` array element is a 16-byte `(re, im)` pair; several
//! array ops dispatch on `is_float()` / dtype. #1721 rejected the whole family at
//! lowering until the complex kernels existed; #938 adds those kernels, so this
//! walled garden now pins the DIVIDED contract:
//!
//!   - ordering `< <= > >=` and `min`/`max`: complex has **no ordering** (Zap's
//!     choice, same as `sort`/`argsort` reject) — a **permanent** rejection.
//!   - `==` / `!=`: lower to `zap_array_ceq` (array⊗array) / `zap_array_ceq_scalar`
//!     (array⊗scalar), an `array[bool]` mask.
//!   - full `sum`/`prod`/`mean`: lower to `zap_array_{sum,prod,mean}_complex`
//!     (a scalar `complex`).
//!   - axis `sum`/`prod`: `zap_array_reduce_axis`; axis `mean`: `zap_array_mean_axis`.
//!
//! The rejected (ordering) cases must STILL emit no comparison/reduction kernel, and
//! the supported cases must emit exactly the complex entry point — never the
//! int/float kernel (the #1721 mis-route). Host-only lowering checks (no LLVM).

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

/// Runtime symbols that must NOT be emitted for a rejected complex op (emitting one
/// means a mis-route is back).
const CMP: &[&str] = &["zap_array_cmp", "zap_array_cmp_scalar"];
const REDUCE_AXIS: &[&str] = &["zap_array_reduce_axis", "zap_array_mean_axis"];

fn lower(src: &str) -> (Module, Vec<String>) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    let errs: Vec<String> = errs.iter().map(|e| format!("{e:?}")).collect();
    (module, errs)
}

fn called_symbols(m: &Module) -> Vec<String> {
    let mut out = Vec::new();
    for f in &m.funcs {
        for b in &f.blocks {
            for inst in &b.insts {
                match inst {
                    Inst::Call { func, .. } | Inst::Invoke { func, .. } => out.push(func.clone()),
                    _ => {}
                }
            }
        }
    }
    out
}

/// Assert `src` is rejected at lowering with an error containing `needle`, and that
/// none of `forbidden` runtime symbols were emitted.
fn rejects(src: &str, needle: &str, forbidden: &[&str]) {
    let (m, errs) = lower(src);
    assert!(
        errs.iter().any(|e| e.contains(needle)),
        "expected a lowering error containing {needle:?}; got errs={errs:?}, symbols={:?}",
        called_symbols(&m)
    );
    let syms = called_symbols(&m);
    for bad in forbidden {
        assert!(
            !syms.iter().any(|s| s == bad),
            "a rejected complex op must not emit {bad:?}; got {syms:?}"
        );
    }
}

/// Assert `src` lowers with no errors and emits `expect` (and never `forbidden`).
fn lowers_with(src: &str, expect: &str, forbidden: &[&str]) {
    let (m, errs) = lower(src);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    let syms = called_symbols(&m);
    assert!(
        syms.iter().any(|s| s == expect),
        "expected {expect:?} to be emitted; got {syms:?}"
    );
    for bad in forbidden {
        assert!(
            !syms.iter().any(|s| s == bad),
            "a complex op must not emit the real-kernel {bad:?}; got {syms:?}"
        );
    }
}

// Source helpers.
const CA: &str = "array[complex]([complex(1.0, 1.0), complex(2.0, 0.0)])";
const CB: &str = "array[complex]([complex(0.0, 1.0), complex(1.0, 0.0)])";
const CM: &str = "array[complex]([[complex(1.0, 0.0), complex(0.0, 1.0)], \
                  [complex(0.0, -1.0), complex(1.0, 0.0)]])";
const FA: &str = "array[float]([1.0, 2.0])";
const FM: &str = "array[float]([[1.0, 2.0], [3.0, 4.0]])";

fn prog(body: &str) -> String {
    format!("def main():\n{body}")
}

// ---- comparisons: ordering has no complex ordering (PERMANENT) -------------

#[test]
fn complex_array_ordering_all_preds_reject() {
    for op in ["<", "<=", ">", ">="] {
        rejects(
            &prog(&format!(
                "    auto a = {CA}\n    auto b = {CB}\n    print(str((a {op} b).ndim))\n"
            )),
            "no ordering",
            CMP,
        );
    }
}

#[test]
fn complex_array_ordering_vs_real_scalar_rejects() {
    rejects(
        &prog(&format!(
            "    auto a = {CA}\n    print(str((a > 1.0).ndim))\n"
        )),
        "no ordering",
        CMP,
    );
}

// ---- comparisons: equality now lowers to the complex mask kernels (#938) ---

#[test]
fn complex_array_eq_lowers_to_ceq() {
    lowers_with(
        &prog(&format!(
            "    auto a = {CA}\n    auto b = {CB}\n    print(str((a == b).ndim))\n"
        )),
        "zap_array_ceq",
        CMP,
    );
}

#[test]
fn complex_array_ne_lowers_to_ceq() {
    lowers_with(
        &prog(&format!(
            "    auto a = {CA}\n    auto b = {CB}\n    print(str((a != b).ndim))\n"
        )),
        "zap_array_ceq",
        CMP,
    );
}

#[test]
fn complex_array_eq_complex_scalar_lowers_to_ceq_scalar() {
    lowers_with(
        &prog(&format!(
            "    auto a = {CA}\n    print(str((a == complex(2.0, 0.0)).ndim))\n"
        )),
        "zap_array_ceq_scalar",
        CMP,
    );
}

#[test]
fn real_scalar_lhs_vs_complex_array_eq_lowers_to_ceq_scalar() {
    // scalar-vs-array path with the complex array on the right; the real scalar is
    // boxed to a complex (zap_complex_from_f64) then compared.
    lowers_with(
        &prog(&format!(
            "    auto b = {CB}\n    print(str((1.0 == b).ndim))\n"
        )),
        "zap_array_ceq_scalar",
        CMP,
    );
}

// ---- reductions: min/max have no ordering (PERMANENT) ----------------------

#[test]
fn complex_min_max_method_reject_no_ordering() {
    for m in ["min", "max"] {
        rejects(
            &prog(&format!("    auto a = {CA}\n    print(str(a.{m}()))\n")),
            "no ordering",
            REDUCE_AXIS,
        );
    }
}

#[test]
fn complex_min_max_axis_reject_no_ordering() {
    for m in ["min", "max"] {
        rejects(
            &prog(&format!(
                "    auto a = {CM}\n    print(str(a.{m}(axis=0).ndim))\n"
            )),
            "no ordering",
            REDUCE_AXIS,
        );
    }
}

// ---- reductions: prod/mean now lower to the complex kernels (#938) ---------

#[test]
fn complex_prod_method_lowers() {
    lowers_with(
        &prog(&format!("    auto a = {CA}\n    print(str(a.prod()))\n")),
        "zap_array_prod_complex",
        &[],
    );
}

#[test]
fn complex_mean_method_lowers() {
    lowers_with(
        &prog(&format!("    auto a = {CA}\n    print(str(a.mean()))\n")),
        "zap_array_mean_complex",
        // never the real f64 mean kernel.
        &["zap_array_mean_f64"],
    );
}

#[test]
fn complex_mean_axis_lowers() {
    lowers_with(
        &prog(&format!(
            "    auto a = {CM}\n    print(str(a.mean(axis=0).ndim))\n"
        )),
        "zap_array_mean_axis",
        &[],
    );
}

#[test]
fn complex_prod_axis_lowers() {
    lowers_with(
        &prog(&format!(
            "    auto a = {CM}\n    print(str(a.prod(axis=0).ndim))\n"
        )),
        "zap_array_reduce_axis",
        &[],
    );
}

// ---- reductions: full and axis sum both lower (#938) -----------------------

#[test]
fn complex_sum_full_method_lowers() {
    lowers_with(
        &prog(&format!("    auto a = {CA}\n    print(str(a.sum()))\n")),
        "zap_array_sum_complex",
        &[],
    );
}

#[test]
fn complex_sum_builtin_lowers() {
    lowers_with(
        &prog(&format!("    auto a = {CA}\n    print(str(sum(a)))\n")),
        "zap_array_sum_complex",
        &[],
    );
}

#[test]
fn complex_sum_axis_lowers() {
    lowers_with(
        &prog(&format!(
            "    auto a = {CM}\n    print(str(a.sum(axis=0).ndim))\n"
        )),
        "zap_array_reduce_axis",
        &[],
    );
}

// ---- positive controls: real/int ops are untouched (guards stay narrow) ----

#[test]
fn real_array_eq_still_lowers() {
    lowers_with(
        &prog(&format!(
            "    auto a = {FA}\n    auto b = {FA}\n    print(str((a == b).ndim))\n"
        )),
        "zap_array_cmp",
        &["zap_array_ceq"],
    );
}

#[test]
fn real_array_ordering_still_lowers() {
    lowers_with(
        &prog(&format!(
            "    auto a = {FA}\n    auto b = {FA}\n    print(str((a < b).ndim))\n"
        )),
        "zap_array_cmp",
        &[],
    );
}

#[test]
fn real_min_method_still_lowers() {
    lowers_with(
        &prog(&format!("    auto a = {FA}\n    print(str(a.min()))\n")),
        "zap_array_min_f64",
        &[],
    );
}

#[test]
fn real_prod_method_still_lowers() {
    lowers_with(
        &prog(&format!("    auto a = {FA}\n    print(str(a.prod()))\n")),
        "zap_array_prod_f64",
        &["zap_array_prod_complex"],
    );
}

#[test]
fn real_sum_axis_still_lowers() {
    lowers_with(
        &prog(&format!(
            "    auto a = {FM}\n    print(str(a.sum(axis=0).ndim))\n"
        )),
        "zap_array_reduce_axis",
        &[],
    );
}

#[test]
fn real_mean_axis_still_lowers() {
    lowers_with(
        &prog(&format!(
            "    auto a = {FM}\n    print(str(a.mean(axis=0).ndim))\n"
        )),
        "zap_array_mean_axis",
        &[],
    );
}
