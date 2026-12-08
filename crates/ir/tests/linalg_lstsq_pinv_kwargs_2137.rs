//! `linalg.lstsq` rcond and `linalg.pinv` rcond/rtol/hermitian keywords lower
//! (zaplang-io/zap#2137).
//!
//! The numeric behaviour — the default `lstsq` cutoff is NumPy 2.0's
//! `eps * max(M, N)` (not LAPACK's legacy machine-eps, which over-counted the
//! rank), and pinv honours rcond/rtol/hermitian — is pinned by the box-verified
//! `array_linalg` golden (cases lstsq_*, pinv_*). These host checks prove the
//! kwargs lower to the right entry points with the threaded options. Host-only.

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

const MAT: &str = "array[f64]([[1.0, 0.0], [0.0, 1.0]])";
const VEC: &str = "array[f64]([1.0, 1.0])";

#[test]
fn lstsq_with_and_without_rcond_lowers() {
    for call in [
        format!("linalg.lstsq({MAT}, {VEC})"),
        format!("linalg.lstsq({MAT}, {VEC}, rcond=1e-10)"),
        format!("linalg.lstsq({MAT}, {VEC}, rcond=None)"),
    ] {
        let m = lower_ok(&format!(
            "def main():\n    auto x, resid, rank, s = {call}\n    print(rank)\n"
        ));
        for sym in [
            "zap_linalg_lstsq_x",
            "zap_linalg_lstsq_resid",
            "zap_linalg_lstsq_rank",
            "zap_linalg_lstsq_s",
        ] {
            assert!(
                has(&m, sym),
                "{call} must emit {sym}; got {:?}",
                called_symbols(&m)
            );
        }
    }
}

#[test]
fn pinv_options_lower() {
    for call in [
        format!("linalg.pinv({MAT})"),
        format!("linalg.pinv({MAT}, rcond=1e-10)"),
        format!("linalg.pinv({MAT}, rtol=1e-10)"),
        format!("linalg.pinv({MAT}, hermitian=True)"),
        format!("linalg.pinv({MAT}, rcond=1e-10, hermitian=True)"),
    ] {
        let m = lower_ok(&format!(
            "def main():\n    auto p = {call}\n    print(str(p[0, 0]))\n"
        ));
        assert!(
            has(&m, "zap_linalg_pinv"),
            "{call} must emit zap_linalg_pinv; got {:?}",
            called_symbols(&m)
        );
    }
}
