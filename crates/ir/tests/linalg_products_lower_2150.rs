//! `linalg` #2150 products / tensor ops lower to the right entry points
//! (matmul/multi_dot/tensordot reuse the `@` kernel; inner/vecdot dispatch by
//! rank; einsum routes scalar vs array by the spec's output rank). Host-only;
//! values are box-verified in the golden.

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

fn count(m: &Module, s: &str) -> usize {
    called_symbols(m).iter().filter(|x| *x == s).count()
}

const M: &str = "array[f64]([[1.0, 2.0], [3.0, 4.0]])";
const V: &str = "array[f64]([1.0, 2.0, 3.0])";
const V3: &str = "array[f64]([1.0, 0.0, 0.0])";

fn lower_stmt(stmt: &str) -> Module {
    lower_ok(&format!("def main():\n    {stmt}\n"))
}

#[test]
fn products_route_to_kernels() {
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.matmul({M}, {M})")),
        "zap_array_matmul"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.outer({V}, {V})")),
        "zap_linalg_outer"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.cross({V3}, {V3})")),
        "zap_linalg_cross"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.kron({M}, {M})")),
        "zap_linalg_kron"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.vdot({V}, {V})")),
        "zap_linalg_vdot"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.matrix_transpose({M})")),
        "zap_linalg_matrix_transpose"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.tensorinv({M})")),
        "zap_linalg_tensorinv"
    ));
    assert!(has(
        &lower_stmt(&format!(
            "auto r = linalg.tensorsolve({M}, array[f64]([1.0, 2.0]))"
        )),
        "zap_linalg_tensorsolve"
    ));
}

#[test]
fn inner_vecdot_dispatch_by_rank() {
    // 1-D -> scalar dot (vdot); 2-D -> dedicated kernels.
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.inner({V}, {V})")),
        "zap_linalg_vdot"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.inner({M}, {M})")),
        "zap_linalg_inner"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.vecdot({V}, {V})")),
        "zap_linalg_vdot"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.vecdot({M}, {M})")),
        "zap_linalg_vecdot"
    ));
}

#[test]
fn tensordot_and_multi_dot_reuse_matmul() {
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.tensordot({M}, {M}, 1)")),
        "zap_array_matmul"
    ));
    assert!(has(
        &lower_stmt(&format!("auto r = linalg.tensordot({M}, {M}, 2)")),
        "zap_linalg_vdot"
    ));
    // multi_dot([A, B, C]) folds to two matmuls.
    let m = lower_stmt(&format!("auto r = linalg.multi_dot([{M}, {M}, {M}])"));
    assert_eq!(
        count(&m, "zap_array_matmul"),
        2,
        "multi_dot of 3 -> 2 matmuls"
    );
}

#[test]
fn einsum_scalar_vs_array_by_output_rank() {
    // "ij->ji" has a rank-2 output -> array entry; "ii->" has rank 0 -> scalar.
    let m = lower_stmt(&format!("auto r = linalg.einsum(\"ij->ji\", {M})"));
    assert!(has(&m, "zap_linalg_einsum") && !has(&m, "zap_linalg_einsum_scalar"));
    let m = lower_stmt(&format!("auto r = linalg.einsum(\"ii->\", {M})"));
    assert!(
        has(&m, "zap_linalg_einsum_scalar"),
        "trace spec -> scalar; got {:?}",
        called_symbols(&m)
    );
    // two-operand matmul spec.
    let m = lower_stmt(&format!("auto r = linalg.einsum(\"ij,jk->ik\", {M}, {M})"));
    assert!(has(&m, "zap_linalg_einsum"));
}
