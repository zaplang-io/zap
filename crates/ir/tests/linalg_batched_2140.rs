//! Batched / stacked linalg (zaplang-io/zap#2140): `@`, `dot`, `linalg.matmul`
//! over equal-rank N-D stacks, and `linalg.det` / `linalg.inv` over a stack of
//! matrices. Host-only; the numeric results are box-verified in the golden.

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

const STACK: &str = "array[f64]([[[1.0, 0.0], [0.0, 2.0]], [[2.0, 0.0], [0.0, 4.0]]])";

#[test]
fn batched_matmul_via_operator_and_fn() {
    // The issue's example: a @ a on a rank-3 stack.
    let m = lower_ok(&format!(
        "def main():\n    auto a = {STACK}\n    auto r = a @ a\n    print(r.ndim)\n"
    ));
    assert!(
        has(&m, "zap_array_matmul_batched"),
        "a @ a (3-D) -> batched; got {:?}",
        called_symbols(&m)
    );
    let m = lower_ok(&format!(
        "def main():\n    auto a = {STACK}\n    auto r = linalg.matmul(a, a)\n    print(r.ndim)\n"
    ));
    assert!(has(&m, "zap_array_matmul_batched"));
    // 2-D still uses the plain matmul kernel (guard is rank-gated).
    let m = lower_ok(
        "def main():\n    auto a = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n    auto r = a @ a\n    print(r.ndim)\n",
    );
    assert!(has(&m, "zap_array_matmul") && !has(&m, "zap_array_matmul_batched"));
}

#[test]
fn batched_det_and_inv() {
    let m = lower_ok(&format!(
        "def main():\n    auto a = {STACK}\n    auto d = linalg.det(a)\n    print(len(d))\n"
    ));
    assert!(
        has(&m, "zap_linalg_det_batched"),
        "det of a stack -> batched; got {:?}",
        called_symbols(&m)
    );
    let m = lower_ok(&format!(
        "def main():\n    auto a = {STACK}\n    auto iv = linalg.inv(a)\n    print(iv.ndim)\n"
    ));
    assert!(has(&m, "zap_linalg_inv_batched"));
    // 2-D det is still the scalar path.
    let m = lower_ok(
        "def main():\n    auto a = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n    auto d = linalg.det(a)\n    print(str(d))\n",
    );
    assert!(has(&m, "zap_linalg_det") && !has(&m, "zap_linalg_det_batched"));
}
