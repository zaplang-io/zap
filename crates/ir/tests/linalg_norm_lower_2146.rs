//! `linalg` norm #2146 lowers to the right entry points (scalar vs axis vs
//! flattened vector norm). Host-only; values are box-verified in the golden.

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

fn has(m: &Module, s: &str) -> bool {
    called_symbols(m).iter().any(|x| x == s)
}

const MAT: &str = "array[f64]([[3.0, 4.0], [6.0, 8.0]])";
const VEC: &str = "array[f64]([3.0, 4.0, 0.0])";

fn lower_expr(expr: &str) -> Module {
    lower_ok(&format!(
        "def main():\n    auto r = {expr}\n    print(\"x\")\n"
    ))
}

#[test]
fn norm_scalar_vs_axis() {
    assert!(has(
        &lower_expr(&format!("linalg.norm({VEC})")),
        "zap_linalg_norm"
    ));
    assert!(has(
        &lower_expr(&format!("linalg.norm({MAT}, \"fro\")")),
        "zap_linalg_norm"
    ));
    let m = lower_expr(&format!("linalg.norm({MAT}, axis=1)"));
    assert!(
        has(&m, "zap_linalg_norm_axis"),
        "axis norm -> norm_axis; got {:?}",
        called_symbols(&m)
    );
    let m = lower_expr(&format!("linalg.norm({MAT}, axis=0, keepdims=True)"));
    assert!(has(&m, "zap_linalg_norm_axis"));
}

#[test]
fn vector_norm_flatten_vs_axis() {
    assert!(has(
        &lower_expr(&format!("linalg.vector_norm({MAT})")),
        "zap_linalg_vector_norm"
    ));
    let m = lower_expr(&format!("linalg.vector_norm({MAT}, axis=0)"));
    assert!(
        has(&m, "zap_linalg_norm_axis"),
        "vector_norm axis -> norm_axis; got {:?}",
        called_symbols(&m)
    );
}

#[test]
fn matrix_norm_scalar_vs_keepdims() {
    assert!(has(
        &lower_expr(&format!("linalg.matrix_norm({MAT})")),
        "zap_linalg_norm"
    ));
    let m = lower_expr(&format!("linalg.matrix_norm({MAT}, keepdims=True)"));
    assert!(
        has(&m, "zap_linalg_norm_axis"),
        "matrix_norm keepdims -> norm_axis; got {:?}",
        called_symbols(&m)
    );
}
