//! Lowering of the complex part accessors (zaplang-io/zap#2153,
//! decisions/lang/2153-complex-parts.md): scalar `complex` `.real`/`.imag`/
//! `.conjugate()`/`.conj()`/`abs()`/`.angle()`, and `array[complex]`
//! `.real`/`.imag`/`.angle()`/`.conjugate()`.
//!
//! Host-only lowering checks (no LLVM), the analog of
//! `array_complex_op_guards_1721.rs`: a lowered program must emit the right
//! runtime helper. `zap ir` proves lowering only — the actual values are pinned
//! by `tests/golden/array.zap` (array cases) and `tests/golden/complex.zap`
//! (scalar cases).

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

/// Assert `src` lowers with no errors and emits `expect`.
#[track_caller]
fn lowers_with(src: &str, expect: &str) {
    let (m, errs) = lower(src);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    let syms = called_symbols(&m);
    assert!(
        syms.iter().any(|s| s == expect),
        "expected {expect:?} to be emitted; got {syms:?}"
    );
}

/// Assert `src` lowers with no errors and does NOT emit any of `forbidden`.
#[track_caller]
fn lowers_without(src: &str, forbidden: &[&str]) {
    let (m, errs) = lower(src);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    let syms = called_symbols(&m);
    for bad in forbidden {
        assert!(
            !syms.iter().any(|s| s == bad),
            "did not expect {bad:?}; got {syms:?}"
        );
    }
}

fn prog(body: &str) -> String {
    format!("def main():\n{body}")
}

const C: &str = "    auto c = complex(3.0, 4.0)\n";
const CA: &str = "    auto a = array[complex]([complex(1.0, 2.0), complex(3.0, -4.0)])\n";
const FA: &str = "    auto a = array[f64]([1.0, -2.0, 3.0])\n";

// ---- scalar complex --------------------------------------------------------

#[test]
fn scalar_real_emits_runtime() {
    lowers_with(
        &prog(&format!("{C}    print(str(c.real))\n")),
        "zap_complex_real",
    );
}

#[test]
fn scalar_imag_emits_runtime() {
    lowers_with(
        &prog(&format!("{C}    print(str(c.imag))\n")),
        "zap_complex_imag",
    );
}

#[test]
fn scalar_conjugate_emits_runtime() {
    lowers_with(
        &prog(&format!("{C}    print(str(c.conjugate()))\n")),
        "zap_complex_conjugate",
    );
}

#[test]
fn scalar_conj_alias_emits_runtime() {
    lowers_with(
        &prog(&format!("{C}    print(str(c.conj()))\n")),
        "zap_complex_conjugate",
    );
}

#[test]
fn scalar_abs_emits_runtime() {
    lowers_with(
        &prog(&format!("{C}    print(str(abs(c)))\n")),
        "zap_complex_abs",
    );
}

#[test]
fn scalar_angle_emits_runtime() {
    lowers_with(
        &prog(&format!("{C}    print(str(c.angle()))\n")),
        "zap_complex_angle",
    );
}

#[test]
fn scalar_angle_deg_emits_runtime() {
    lowers_with(
        &prog(&format!("{C}    print(str(c.angle(deg=True)))\n")),
        "zap_complex_angle",
    );
}

// ---- array[complex] --------------------------------------------------------

#[test]
fn array_real_emits_runtime() {
    lowers_with(
        &prog(&format!("{CA}    print(str(a.real[0]))\n")),
        "zap_array_real",
    );
}

#[test]
fn array_imag_emits_runtime() {
    lowers_with(
        &prog(&format!("{CA}    print(str(a.imag[0]))\n")),
        "zap_array_imag",
    );
}

#[test]
fn array_angle_emits_runtime() {
    lowers_with(
        &prog(&format!("{CA}    print(str(a.angle()[0]))\n")),
        "zap_array_angle",
    );
}

#[test]
fn array_angle_deg_emits_runtime() {
    lowers_with(
        &prog(&format!("{CA}    print(str(a.angle(deg=True)[0]))\n")),
        "zap_array_angle",
    );
}

#[test]
fn array_conjugate_alias_emits_runtime() {
    lowers_with(
        &prog(&format!("{CA}    print(str(a.conjugate()[0]))\n")),
        "zap_array_conj",
    );
}

// ---- real-dtype array ------------------------------------------------------

#[test]
fn real_array_imag_emits_zeros_like() {
    lowers_with(
        &prog(&format!("{FA}    print(str(a.imag[0]))\n")),
        "zap_array_zeros_like",
    );
}

#[test]
fn real_array_real_is_identity() {
    // `.real` on a real array is the receiver itself — no part-extraction call.
    lowers_without(
        &prog(&format!("{FA}    print(str(a.real[0]))\n")),
        &["zap_array_real", "zap_array_imag", "zap_array_zeros_like"],
    );
}

#[test]
fn real_array_angle_emits_runtime() {
    lowers_with(
        &prog(&format!("{FA}    print(str(a.angle()[0]))\n")),
        "zap_array_angle",
    );
}
