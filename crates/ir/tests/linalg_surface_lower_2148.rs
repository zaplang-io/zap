//! `linalg` #2148 surface lowers to the right runtime entry points.
//!
//! Host-only. slogdet assembles a (sign, logabsdet) tuple from two entry points;
//! trace dispatches to an exact integer sum for an integer matrix and an f64 sum
//! for a float matrix (#2142 dtype policy). Numeric results are pinned by the
//! box-verified `array_linalg` golden.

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

const MAT: &str = "array[f64]([[3.0, 4.0], [1.0, 2.0]])";
const IMAT: &str = "array[i64]([[3, 4], [1, 2]])";

#[test]
fn slogdet_emits_both_entry_points() {
    let m = lower_ok(&format!(
        "def main():\n    auto s, l = linalg.slogdet({MAT})\n    print(str(s))\n    print(str(l))\n"
    ));
    assert!(has(&m, "zap_linalg_slogdet_sign"));
    assert!(has(&m, "zap_linalg_slogdet_logabs"));
}

#[test]
fn svdvals_rank_cond_diagonal_emit_symbols() {
    let m = lower_ok(&format!(
        "def main():\n    auto s = linalg.svdvals({MAT})\n    print(str(len(s)))\n"
    ));
    assert!(has(&m, "zap_linalg_svdvals"));
    let m = lower_ok(&format!(
        "def main():\n    auto r = linalg.matrix_rank({MAT})\n    print(r)\n"
    ));
    assert!(has(&m, "zap_linalg_matrix_rank"));
    let m = lower_ok(&format!(
        "def main():\n    auto c = linalg.cond({MAT})\n    print(str(c))\n"
    ));
    assert!(has(&m, "zap_linalg_cond"));
    let m = lower_ok(&format!(
        "def main():\n    auto d = linalg.diagonal({MAT})\n    print(str(len(d)))\n"
    ));
    assert!(has(&m, "zap_linalg_diagonal"));
}

#[test]
fn trace_dispatches_by_dtype() {
    // float matrix -> f64 sum
    let m = lower_ok(&format!(
        "def main():\n    auto t = linalg.trace({MAT})\n    print(str(t))\n"
    ));
    assert!(
        has(&m, "zap_linalg_trace_f"),
        "float trace -> trace_f; got {:?}",
        called_symbols(&m)
    );
    assert!(!has(&m, "zap_linalg_trace_i"));
    // integer matrix -> exact i64 sum
    let m = lower_ok(&format!(
        "def main():\n    auto t = linalg.trace({IMAT})\n    print(t)\n"
    ));
    assert!(
        has(&m, "zap_linalg_trace_i"),
        "int trace -> trace_i; got {:?}",
        called_symbols(&m)
    );
    assert!(!has(&m, "zap_linalg_trace_f"));
}
