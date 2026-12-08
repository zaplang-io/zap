//! Stacked (N-D) linalg completion (zaplang-io/zap#2358): general matmul
//! broadcasting (unequal leading dims, a 2-D operand against a stack, 1-D
//! promotion) and the remaining batched solvers (solve / cholesky / qr / svd /
//! eig* / pinv / matrix_power). Lowering-level: the right `*_batched` runtime
//! symbol is emitted for a rank > 2 operand and the plain kernel for 1-D/2-D.
//! Runtime numerics are box-verified in tests/golden/array_linalg.zap.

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

fn lower_errs(src: &str) -> Vec<String> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (_m, errs) = lower_module(&ast);
    errs.iter().map(|e| e.message.clone()).collect()
}

fn has(m: &Module, s: &str) -> bool {
    called_symbols(m).iter().any(|x| x == s)
}

// A (2,2,2) float stack and a plain (2,2) matrix / (2,) vector used throughout.
const STACK: &str = "array[f64]([[[1.0, 0.0], [0.0, 2.0]], [[2.0, 0.0], [0.0, 4.0]]])";
const MAT2D: &str = "array[f64]([[1.0, 0.0], [0.0, 1.0]])";

fn with(prelude: &str, body: &str) -> String {
    format!("def main():\n    auto a = {prelude}\n{body}")
}

// ---- general matmul broadcasting (#2358) ----------------------------------

#[test]
fn matmul_2d_against_stack_broadcasts() {
    // Previously a clear compile error; now routes to the broadcast kernel.
    let m = lower_ok(&format!(
        "def main():\n    auto a = {STACK}\n    auto b = {MAT2D}\n    auto r = a @ b\n    print(r.ndim)\n"
    ));
    assert!(
        has(&m, "zap_array_matmul_batched"),
        "(k,m,m) @ (m,m) -> batched; got {:?}",
        called_symbols(&m)
    );
}

#[test]
fn matmul_stack_against_2d_broadcasts() {
    let m = lower_ok(&format!(
        "def main():\n    auto a = {MAT2D}\n    auto b = {STACK}\n    auto r = a @ b\n    print(r.ndim)\n"
    ));
    assert!(has(&m, "zap_array_matmul_batched"));
}

#[test]
fn matmul_stack_against_vector_broadcasts() {
    // A 1-D operand against a stack still goes through the broadcast kernel
    // (NumPy promotes/drops the singleton axis).
    let m = lower_ok(&format!(
        "def main():\n    auto a = {STACK}\n    auto v = array[f64]([1.0, 1.0])\n    auto r = a @ v\n    print(r.ndim)\n"
    ));
    assert!(has(&m, "zap_array_matmul_batched"));
}

#[test]
fn matmul_2d_and_1d_stay_on_plain_kernel() {
    // No operand above rank 2 -> the verified plain kernels, unchanged.
    let m = lower_ok(&format!(
        "def main():\n    auto a = {MAT2D}\n    auto r = a @ a\n    print(r.ndim)\n"
    ));
    assert!(has(&m, "zap_array_matmul") && !has(&m, "zap_array_matmul_batched"));
    let m = lower_ok(
        "def main():\n    auto a = array[f64]([1.0, 2.0])\n    auto r = a @ a\n    print(str(r))\n",
    );
    assert!(has(&m, "zap_array_dotf") && !has(&m, "zap_array_matmul_batched"));
}

// ---- stacked solve --------------------------------------------------------

#[test]
fn stacked_solve_routes_to_batched() {
    let m = lower_ok(&with(
        STACK,
        "    auto b = array[f64]([[2.0, 8.0], [1.0, 10.0]])\n    auto x = linalg.solve(a, b)\n    print(x.ndim)\n",
    ));
    assert!(
        has(&m, "zap_linalg_solve_batched") && !has(&m, "zap_linalg_solve"),
        "got {:?}",
        called_symbols(&m)
    );
    // 2-D a / 2-D b stays on the plain solve.
    let m = lower_ok(&format!(
        "def main():\n    auto a = {MAT2D}\n    auto b = array[f64]([1.0, 2.0])\n    auto x = linalg.solve(a, b)\n    print(x.ndim)\n"
    ));
    assert!(has(&m, "zap_linalg_solve") && !has(&m, "zap_linalg_solve_batched"));
}

// ---- stacked decompositions / eigensolvers / pinv / matrix_power ----------

#[test]
fn stacked_single_output_ops_route_to_batched() {
    let cases = [
        ("linalg.cholesky(a)", "zap_linalg_cholesky_batched"),
        ("linalg.eigvals(a)", "zap_linalg_eigvals_batched"),
        ("linalg.eigvalsh(a)", "zap_linalg_eigh_w_batched"),
        ("linalg.pinv(a)", "zap_linalg_pinv_batched"),
        (
            "linalg.matrix_power(a, 3)",
            "zap_linalg_matrix_power_batched",
        ),
    ];
    for (call, sym) in cases {
        let m = lower_ok(&with(
            STACK,
            &format!("    auto r = {call}\n    print(r.ndim)\n"),
        ));
        assert!(
            has(&m, sym),
            "{call} should emit {sym}; got {:?}",
            called_symbols(&m)
        );
    }
}

#[test]
fn stacked_tuple_ops_route_to_batched() {
    let m = lower_ok(&with(
        STACK,
        "    auto q, r = linalg.qr(a)\n    print(q.ndim)\n",
    ));
    assert!(has(&m, "zap_linalg_qr_q_batched") && has(&m, "zap_linalg_qr_r_batched"));
    let m = lower_ok(&with(
        STACK,
        "    auto u, s, vt = linalg.svd(a)\n    print(s.ndim)\n",
    ));
    assert!(
        has(&m, "zap_linalg_svd_u_batched")
            && has(&m, "zap_linalg_svd_s_batched")
            && has(&m, "zap_linalg_svd_vt_batched")
    );
    let m = lower_ok(&with(
        STACK,
        "    auto w, v = linalg.eig(a)\n    print(w.ndim)\n",
    ));
    assert!(has(&m, "zap_linalg_eig_w_batched") && has(&m, "zap_linalg_eig_v_batched"));
    let m = lower_ok(&with(
        STACK,
        "    auto w, v = linalg.eigh(a)\n    print(w.ndim)\n",
    ));
    assert!(has(&m, "zap_linalg_eigh_w_batched") && has(&m, "zap_linalg_eigh_v_batched"));
}

#[test]
fn two_d_decompositions_stay_on_plain_kernels() {
    let m = lower_ok(&format!(
        "def main():\n    auto a = {MAT2D}\n    auto r = linalg.cholesky(a)\n    print(r.ndim)\n"
    ));
    assert!(has(&m, "zap_linalg_cholesky") && !has(&m, "zap_linalg_cholesky_batched"));
    let m = lower_ok(&format!(
        "def main():\n    auto a = {MAT2D}\n    auto q, r = linalg.qr(a)\n    print(q.ndim)\n"
    ));
    assert!(has(&m, "zap_linalg_qr_q") && !has(&m, "zap_linalg_qr_q_batched"));
}

// ---- lstsq is deliberately NOT stacked (NumPy parity, #2358 ADR) -----------

#[test]
fn stacked_lstsq_is_rejected() {
    let errs = lower_errs(&format!(
        "def main():\n    auto a = {STACK}\n    auto b = {STACK}\n    auto t = linalg.lstsq(a, b)\n"
    ));
    assert!(
        errs.iter()
            .any(|e| e.contains("lstsq") && e.contains("stacked")),
        "stacked lstsq should be a clear compile error; got {errs:?}"
    );
    // A 2-D lstsq still lowers.
    let m = lower_ok(
        "def main():\n    auto a = array[f64]([[1.0, 0.0], [0.0, 1.0]])\n    auto b = array[f64]([1.0, 2.0])\n    auto t = linalg.lstsq(a, b)\n    print(\"ok\")\n",
    );
    assert!(has(&m, "zap_linalg_lstsq_x"));
}
