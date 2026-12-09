//! Complex `@` / `dot` lowering (zaplang-io/zap#938, completing the #1719 stopgap).
//!
//! A `complex` array element is a 16-byte `(re, im)` pair. #1719 rejected complex
//! `@`/`dot` at lowering (the integer kernel would read the pointer-word as an
//! `int64` → corruption) until a real kernel existed; #938 adds it, so this walled
//! garden now pins the lowering contract:
//!
//!   - 1-D · 1-D (`a @ b`, `dot(a, b)`): `zap_array_dotc` (a scalar `complex`),
//!     NEVER the integer `zap_array_doti`.
//!   - 2-D and mixed-rank (≤ 2) products: `zap_array_matmul` with the complex dtype
//!     code (own `zap_matmul_c` kernel), for both the `a @ b` and `dot` spellings
//!     and every complex↔real mix (promote makes either-complex → Complex).
//!   - stacked (rank > 2) complex: still REJECTED (the batched driver has no complex
//!     kernel yet — a follow-up under #938), never mis-routed to the int/float
//!     batched path.
//!   - every real/int matmul must still lower exactly as before (guard stays narrow).
//!
//! Host-only checks (no LLVM).

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

/// The integer dot kernel a complex `@`/`dot` must NEVER emit (the #1719 mis-route).
const INT_DOT: &str = "zap_array_doti";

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

fn has(m: &Module, sym: &str) -> bool {
    called_symbols(m).iter().any(|s| s == sym)
}

/// Assert `src` lowers cleanly, emits `expect`, and never the integer dot kernel.
fn lowers_with(src: &str, expect: &str) {
    let (m, errs) = lower(src);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    let syms = called_symbols(&m);
    assert!(
        syms.iter().any(|s| s == expect),
        "expected {expect:?}; got {syms:?}"
    );
    assert!(
        !syms.iter().any(|s| s == INT_DOT),
        "a complex product must not emit the integer dot kernel; got {syms:?}"
    );
}

fn lower_err_contains(src: &str, needle: &str) {
    let (m, errs) = lower(src);
    assert!(
        errs.iter().any(|e| e.contains(needle)),
        "expected a lowering error containing {needle:?}; got errs={errs:?}, symbols={:?}",
        called_symbols(&m)
    );
}

// Source helpers -----------------------------------------------------------
const CX_VEC_A: &str = "array[complex]([complex(1.0, 1.0), complex(2.0, 0.0)])";
const CX_VEC_B: &str = "array[complex]([complex(0.0, 1.0), complex(1.0, 0.0)])";
const CX_MAT: &str = "array[complex]([[complex(1.0, 0.0), complex(0.0, 1.0)], \
                      [complex(0.0, -1.0), complex(1.0, 0.0)]])";
const F_VEC: &str = "array[float]([1.0, 2.0])";
const F_MAT: &str = "array[float]([[1.0, 2.0], [3.0, 4.0]])";

// --- 1-D · 1-D dot product -> zap_array_dotc -------------------------------

#[test]
fn complex_dot_at_operator_lowers_to_dotc() {
    lowers_with(
        &format!(
            "def main():\n    auto a = {CX_VEC_A}\n    auto b = {CX_VEC_B}\n    print(str((a @ b).real))\n"
        ),
        "zap_array_dotc",
    );
}

#[test]
fn complex_dot_function_spelling_lowers_to_dotc() {
    lowers_with(
        &format!(
            "def main():\n    auto a = {CX_VEC_A}\n    auto b = {CX_VEC_B}\n    print(str(dot(a, b).real))\n"
        ),
        "zap_array_dotc",
    );
}

// --- 2-D · 2-D matrix product -> zap_array_matmul --------------------------

#[test]
fn complex_matmul_2d_at_operator_lowers() {
    lowers_with(
        &format!("def main():\n    auto m = {CX_MAT}\n    print(str((m @ m).ndim))\n"),
        "zap_array_matmul",
    );
}

#[test]
fn complex_matmul_2d_function_spelling_lowers() {
    lowers_with(
        &format!("def main():\n    auto m = {CX_MAT}\n    print(str(dot(m, m).ndim))\n"),
        "zap_array_matmul",
    );
}

// --- mixed rank: 1-D · 2-D and 2-D · 1-D -> zap_array_matmul ---------------

#[test]
fn complex_matmul_1d_2d_lowers() {
    lowers_with(
        &format!(
            "def main():\n    auto v = {CX_VEC_A}\n    auto m = {CX_MAT}\n    print(str((v @ m).ndim))\n"
        ),
        "zap_array_matmul",
    );
}

#[test]
fn complex_matmul_2d_1d_lowers() {
    lowers_with(
        &format!(
            "def main():\n    auto v = {CX_VEC_A}\n    auto m = {CX_MAT}\n    print(str((m @ v).ndim))\n"
        ),
        "zap_array_matmul",
    );
}

// --- mixed complex <-> real (promote makes either-complex -> Complex) ------

#[test]
fn complex_at_real_dot_lowers_to_dotc() {
    lowers_with(
        &format!(
            "def main():\n    auto a = {CX_VEC_A}\n    auto b = {F_VEC}\n    print(str((a @ b).real))\n"
        ),
        "zap_array_dotc",
    );
}

#[test]
fn real_at_complex_dot_lowers_to_dotc() {
    lowers_with(
        &format!(
            "def main():\n    auto a = {F_VEC}\n    auto b = {CX_VEC_B}\n    print(str((a @ b).real))\n"
        ),
        "zap_array_dotc",
    );
}

#[test]
fn complex_at_real_2d_lowers() {
    lowers_with(
        &format!(
            "def main():\n    auto a = {CX_MAT}\n    auto b = {F_MAT}\n    print(str((a @ b).ndim))\n"
        ),
        "zap_array_matmul",
    );
}

// --- stacked (rank > 2) complex is still rejected (follow-up) --------------

#[test]
fn complex_stacked_matmul_rejects() {
    // A rank-3 complex stack @ rank-3 complex stack: the batched driver has no
    // complex kernel yet, so this must be a clean lowering error, not a mis-route.
    let stack = "array[complex]([[[complex(1.0, 0.0), complex(0.0, 1.0)], \
                 [complex(0.0, -1.0), complex(1.0, 0.0)]], \
                 [[complex(2.0, 0.0), complex(0.0, 0.0)], \
                 [complex(0.0, 0.0), complex(2.0, 0.0)]]])";
    lower_err_contains(
        &format!("def main():\n    auto s = {stack}\n    print(str((s @ s).ndim))\n"),
        "stacked (rank > 2) complex arrays is \
         not yet supported",
    );
}

// --- positive controls: real/int matmul must still lower -------------------

#[test]
fn real_matmul_2d_still_lowers() {
    let (m, errs) = lower(&format!(
        "def main():\n    auto c = {F_MAT} @ {F_MAT}\n    print(str(c.ndim))\n"
    ));
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    assert!(
        has(&m, "zap_array_matmul"),
        "a real 2-D matmul must still emit zap_array_matmul; got {:?}",
        called_symbols(&m)
    );
}

#[test]
fn real_dot_1d_still_lowers() {
    let (m, errs) = lower(&format!(
        "def main():\n    auto a = {F_VEC}\n    auto b = {F_VEC}\n    print(str(a @ b))\n"
    ));
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    assert!(
        has(&m, "zap_array_dotf"),
        "a real 1-D dot must still emit zap_array_dotf; got {:?}",
        called_symbols(&m)
    );
}

#[test]
fn int_matmul_2d_still_lowers() {
    let src = "def main():\n    auto a = array[int64]([[1, 2], [3, 4]])\n    \
               auto b = array[int64]([[5, 6], [7, 8]])\n    print(str((a @ b).ndim))\n";
    let (m, errs) = lower(src);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    assert!(
        has(&m, "zap_array_matmul"),
        "an int 2-D matmul must still emit zap_array_matmul; got {:?}",
        called_symbols(&m)
    );
}
