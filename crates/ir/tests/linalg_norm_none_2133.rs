//! `linalg.norm(a, None)` must lower to the default-ord path (zaplang-io/zap#2133).
//!
//! Before the fix an explicit `None` ord reached `coerce(None -> f64)`, which had
//! no conversion and raised `ZAP6001 this expression is not supported by codegen
//! yet`. NumPy's `norm(x, ord=None)` means "use the default". Now `None` (like an
//! omitted `ord`) lowers to the default sentinel, so `norm(a)` and `norm(a, None)`
//! lower identically and both emit `zap_linalg_norm`. Host-only, no LLVM.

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

const VEC: &str = "array[f64]([3.0, 4.0, 0.0])";

#[test]
fn norm_none_ord_lowers_like_default() {
    let m = lower_ok(&format!(
        "def main():\n    auto v = {VEC}\n    print(str(linalg.norm(v, None)))\n"
    ));
    assert!(
        called_symbols(&m).iter().any(|s| s == "zap_linalg_norm"),
        "norm(v, None) must emit zap_linalg_norm; got {:?}",
        called_symbols(&m)
    );
}

#[test]
fn norm_default_still_lowers() {
    let m = lower_ok(&format!(
        "def main():\n    auto v = {VEC}\n    print(str(linalg.norm(v)))\n"
    ));
    assert!(
        called_symbols(&m).iter().any(|s| s == "zap_linalg_norm"),
        "norm(v) must emit zap_linalg_norm; got {:?}",
        called_symbols(&m)
    );
}

#[test]
fn norm_numeric_ord_lowers() {
    let m = lower_ok(&format!(
        "def main():\n    auto v = {VEC}\n    print(str(linalg.norm(v, 1.0)))\n"
    ));
    assert!(
        called_symbols(&m).iter().any(|s| s == "zap_linalg_norm"),
        "norm(v, 1.0) must emit zap_linalg_norm; got {:?}",
        called_symbols(&m)
    );
}
