//! `linalg.norm` ord=0 / NaN / empty / explicit-NaN-ord (zaplang-io/zap#2136).
//!
//! The numeric results (ord=0 -> non-zero count; a NaN element propagates for
//! ord=+/-inf vector and ord=1/-1/inf/-inf matrix; an empty vector with +/-inf
//! ord raises; an explicit `math.nan` ord is NOT the default) are pinned by the
//! box-verified `array_linalg` golden (cases norm_*). These host checks prove the
//! lowering wiring that makes the explicit-NaN fix possible: every ord form —
//! omitted, numeric, `None`, and an explicit `math.nan` — lowers without error
//! (no `ZAP6001`) and emits `zap_linalg_norm`, since the "default" signal is now
//! a separate `has_ord` flag rather than a NaN sentinel that collided with a
//! user value. Host-only, no LLVM.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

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

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    module
}

fn emits_norm(expr: &str) {
    let m = lower_ok(&format!(
        "def main():\n    auto v = array[f64]([3.0, 4.0, 0.0])\n    auto r = {expr}\n    print(str(r))\n"
    ));
    assert!(
        called_symbols(&m).iter().any(|s| s == "zap_linalg_norm"),
        "{expr} must emit zap_linalg_norm; got {:?}",
        called_symbols(&m)
    );
}

#[test]
fn every_ord_form_lowers_and_emits_norm() {
    emits_norm("linalg.norm(v)"); // default
    emits_norm("linalg.norm(v, None)"); // explicit None -> default
    emits_norm("linalg.norm(v, 0.0)"); // ord=0 (was pow(len, 1/0)=inf)
    emits_norm("linalg.norm(v, 1.0)");
    emits_norm("linalg.norm(v, 2.0)");
    emits_norm("linalg.norm(v, math.inf)");
    // The regression this issue names: an explicit `math.nan` ord used to be the
    // default sentinel. It must lower (no ZAP6001) and reach the kernel so the
    // runtime can treat it as a real ord, not "no ord".
    emits_norm("linalg.norm(v, math.nan)");
}
