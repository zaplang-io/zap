//! Complex → real conversion decision 3 (zaplang-io/zap#2352,
//! decisions/lang/2352-complex-to-real.md): NO `a.astype(dtype)` method is
//! added. `.astype` is a broad general-array dtype-conversion feature (every
//! dtype pair), not complex-specific, and is filed as its own follow-up.
//!
//! Arrays are typed loosely in sema (#24), so an unsupported array method is a
//! LOCATED lowering rejection — these host-only lowering checks (no LLVM) pin
//! that `a.astype(...)` is rejected and emits no runtime symbol, and that the
//! existing `.real` accessor (#2153, the recommended replacement) still lowers
//! to `zap_array_real`. No complex→real cast runtime symbol exists.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower(src: &str) -> (Module, Vec<String>) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    let errs: Vec<String> = errs.iter().map(|e| format!("{e:?}")).collect();
    (module, errs)
}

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

const CA: &str = "array[complex]([complex(1.0, 2.0), complex(3.0, 4.0)])";
const FA: &str = "array[float]([1.0, 2.0])";

fn prog(body: &str) -> String {
    format!("def main():\n    auto a = {CA}\n{body}")
}

/// `a.astype(dtype)` must be rejected at lowering (no such method), and emit no
/// runtime symbol — on a complex array and on a real array alike.
#[test]
fn astype_on_complex_array_is_rejected() {
    let (m, errs) = lower(&prog("    auto r = a.astype(f64)\n"));
    assert!(
        errs.iter()
            .any(|e| e.contains("astype") && e.contains("not an array method")),
        "expected an `astype is not an array method` lowering error; got {errs:?}"
    );
    // No invented cast symbol leaked in.
    let syms = called_symbols(&m);
    assert!(
        !syms
            .iter()
            .any(|s| s.contains("astype") || s.contains("cast")),
        "a rejected astype must emit no cast symbol; got {syms:?}"
    );
}

#[test]
fn astype_on_real_array_is_rejected_too() {
    // `.astype` is not complex-specific; it does not exist for any dtype.
    let (_m, errs) = lower(&format!(
        "def main():\n    auto a = {FA}\n    auto r = a.astype(i64)\n"
    ));
    assert!(
        errs.iter().any(|e| e.contains("astype")),
        "expected an astype lowering error on a real array; got {errs:?}"
    );
}

/// The recommended replacement — `.real` (#2153) — still lowers cleanly to the
/// real-part copy helper. (Decision 2's steer points here.)
#[test]
fn real_accessor_still_lowers_to_zap_array_real() {
    let (m, errs) = lower(&prog("    auto r = a.real\n"));
    assert!(errs.is_empty(), "`a.real` must lower cleanly; got {errs:?}");
    let syms = called_symbols(&m);
    assert!(
        syms.iter().any(|s| s == "zap_array_real"),
        "expected zap_array_real; got {syms:?}"
    );
}

/// There is no complex→real array/scalar cast runtime symbol anywhere: a valid
/// complex program lowers without emitting one. Guards against a future PR
/// wiring a silent lossy cast without updating this decision.
#[test]
fn no_complex_to_real_cast_symbol_is_emitted() {
    let (m, errs) = lower(&prog("    auto r = a.real\n    auto i = a.imag\n"));
    assert!(errs.is_empty(), "program must lower cleanly; got {errs:?}");
    let syms = called_symbols(&m);
    for bad in [
        "zap_array_astype",
        "zap_complex_to_real",
        "zap_array_to_real",
    ] {
        assert!(
            !syms.iter().any(|s| s == bad),
            "no complex→real cast symbol must exist; found {bad:?} in {syms:?}"
        );
    }
}
