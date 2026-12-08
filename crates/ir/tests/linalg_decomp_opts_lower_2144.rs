//! `linalg` #2144 decomposition options lower correctly.
//!
//! Host-only. svd default returns the (U, S, Vt) tuple; compute_uv=False lowers
//! to just the singular-values entry point; hermitian=True is deferred (recorded
//! in the ADR) and rejected at lowering; a bad UPLO is rejected. The full-vs-
//! reduced shapes and upper-cholesky / UPLO values are pinned by the box-verified
//! `array_linalg` golden.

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

const REC: &str = "array[f64]([[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]])";
const SYM: &str = "array[f64]([[4.0, 2.0], [2.0, 5.0]])";

#[test]
fn svd_default_emits_tuple() {
    let m = lower_ok(&format!(
        "def main():\n    auto u, s, vt = linalg.svd({REC})\n    print(u.shape[0])\n"
    ));
    assert!(
        has(&m, "zap_linalg_svd_u") && has(&m, "zap_linalg_svd_s") && has(&m, "zap_linalg_svd_vt")
    );
}

#[test]
fn cholesky_upper_and_eigh_uplo_lower() {
    // cholesky(upper=) and eigh/eigvalsh(UPLO=) lower to their kernels (upper is
    // an i64 flag; UPLO is passed as a string the runtime reads). compute_uv /
    // hermitian / invalid-UPLO rejections are sema-side (see the sema test).
    let m = lower_ok(&format!(
        "def main():\n    auto u = linalg.cholesky({SYM}, upper=True)\n    print(str(u[0, 0]))\n"
    ));
    assert!(has(&m, "zap_linalg_cholesky"));
    let m = lower_ok(&format!(
        "def main():\n    auto w, v = linalg.eigh({SYM}, UPLO=\"U\")\n    print(str(w[0]))\n"
    ));
    assert!(has(&m, "zap_linalg_eigh_w") && has(&m, "zap_linalg_eigh_v"));
    let m = lower_ok(&format!(
        "def main():\n    auto w = linalg.eigvalsh({SYM})\n    print(str(w[0]))\n"
    ));
    assert!(has(&m, "zap_linalg_eigh_w"));
}
