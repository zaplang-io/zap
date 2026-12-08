//! `linalg` must reject a complex array operand at lowering (zaplang-io/zap#2134).
//!
//! linalg's LAPACK kernels read real (f64) lanes via `mm_load_f`, which has no
//! `DTYPE_COMPLEX` case and falls through to the `int64` default — a complex
//! input was read as the raw bits of its f64 lanes and returned garbage (about
//! `4.6e18`), with no error. As in the #1719 `@`/`dot` guard, a complex operand
//! to ANY `linalg` function is now rejected cleanly at lowering, before any
//! `zap_linalg_*` runtime call is emitted. The real complex kernels (LAPACK `z*`
//! routines) are deferred to the complex-array epic #938, which removes this
//! guard. Host-only (parse + lower), no LLVM.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

/// The guard's message substring. #938's real complex kernels remove the guard;
/// these tests then fail loudly, flagging that they must flip to value checks.
const NEEDLE: &str = "complex arrays are not yet supported";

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

/// Assert a lowering error containing `NEEDLE`, and that NO `zap_linalg_*` call
/// was emitted (a guard that errored but still lowered the corrupting call would
/// be no fix).
fn rejects(src: &str) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(
        errs.iter().any(|e| format!("{e:?}").contains(NEEDLE)),
        "expected a lowering error containing {NEEDLE:?}; got errs={errs:?}, symbols={:?}",
        called_symbols(&module)
    );
    assert!(
        !called_symbols(&module)
            .iter()
            .any(|s| s.starts_with("zap_linalg_")),
        "a complex operand must emit no zap_linalg_* call; got {:?}",
        called_symbols(&module)
    );
}

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    module
}

fn has(m: &Module, sym: &str) -> bool {
    called_symbols(m).iter().any(|s| s == sym)
}

const CX_MAT: &str = "array[complex]([[complex(1.0, 0.0), complex(0.0, 1.0)], \
                      [complex(0.0, -1.0), complex(1.0, 0.0)]])";
const CX_VEC: &str = "array[complex]([complex(1.0, 1.0), complex(2.0, 0.0)])";
const F_MAT: &str = "array[f64]([[1.0, 2.0], [3.0, 4.0]])";
const F_VEC: &str = "array[f64]([1.0, 2.0])";

fn call1(method: &str) -> String {
    format!(
        "def main():\n    auto m = {CX_MAT}\n    auto r = linalg.{method}(m)\n    print(\"x\")\n"
    )
}

#[test]
fn single_operand_functions_reject_complex() {
    for f in [
        "inv", "det", "cholesky", "qr", "svd", "eigvals", "eig", "eigh", "eigvalsh", "pinv",
    ] {
        rejects(&call1(f));
    }
}

#[test]
fn norm_rejects_complex_vector_and_matrix() {
    rejects(&format!(
        "def main():\n    auto v = {CX_VEC}\n    auto r = linalg.norm(v)\n    print(\"x\")\n"
    ));
    rejects(&format!(
        "def main():\n    auto m = {CX_MAT}\n    auto r = linalg.norm(m)\n    print(\"x\")\n"
    ));
}

#[test]
fn matrix_power_rejects_complex_base() {
    rejects(&format!(
        "def main():\n    auto m = {CX_MAT}\n    auto r = linalg.matrix_power(m, 2)\n    print(\"x\")\n"
    ));
}

#[test]
fn solve_rejects_complex_in_either_position() {
    // complex a, real b
    rejects(&format!(
        "def main():\n    auto a = {CX_MAT}\n    auto b = {F_VEC}\n    auto r = linalg.solve(a, b)\n    print(\"x\")\n"
    ));
    // real a, complex b
    rejects(&format!(
        "def main():\n    auto a = {F_MAT}\n    auto b = {CX_VEC}\n    auto r = linalg.solve(a, b)\n    print(\"x\")\n"
    ));
}

#[test]
fn lstsq_rejects_complex_in_either_position() {
    rejects(&format!(
        "def main():\n    auto a = {CX_MAT}\n    auto b = {F_VEC}\n    auto t = linalg.lstsq(a, b)\n    print(\"x\")\n"
    ));
    rejects(&format!(
        "def main():\n    auto a = {F_MAT}\n    auto b = {CX_VEC}\n    auto t = linalg.lstsq(a, b)\n    print(\"x\")\n"
    ));
}

// --- positive controls: real operands still lower and emit the kernel --------

#[test]
fn real_operands_still_lower() {
    let m = lower_ok(&format!(
        "def main():\n    auto a = {F_MAT}\n    auto d = linalg.det(a)\n    print(str(d))\n"
    ));
    assert!(
        has(&m, "zap_linalg_det"),
        "real det must still emit zap_linalg_det"
    );

    let m = lower_ok(&format!(
        "def main():\n    auto a = {F_MAT}\n    auto iv = linalg.inv(a)\n    print(str(iv[0, 0]))\n"
    ));
    assert!(
        has(&m, "zap_linalg_inv"),
        "real inv must still emit zap_linalg_inv"
    );

    let m = lower_ok(&format!(
        "def main():\n    auto v = {F_VEC}\n    auto nr = linalg.norm(v)\n    print(str(nr))\n"
    ));
    assert!(
        has(&m, "zap_linalg_norm"),
        "real norm must still emit zap_linalg_norm"
    );

    // Integer input promotes to f64 and must still lower (not caught by the guard).
    let m = lower_ok(
        "def main():\n    auto a = array[int64]([[1, 2], [3, 4]])\n    auto d = linalg.det(a)\n    print(str(d))\n",
    );
    assert!(
        has(&m, "zap_linalg_det"),
        "int det must still emit zap_linalg_det"
    );
}
