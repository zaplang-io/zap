//! `linalg.matrix_power` dtype policy (zaplang-io/zap#2142,
//! decisions/stdlib/2142-linalg-dtype.md).
//!
//! An integer base keeps its exact integer dtype (NumPy returns an integer array
//! for p >= 0), so `matrix_power(array[i64](...), 34)` is computed with exact
//! integer matmul rather than an f64 intermediate that loses the low bits. A
//! float base computes in f64 (f32 widens — a recorded decision). The dtype is
//! threaded to the runtime as the third argument of `zap_linalg_matrix_power`
//! (`out_dtype`, a `Dtype::code()`), which drives the identity + matmul.
//!
//! These host checks pin that the right `out_dtype` code is emitted per base
//! dtype; the exact-integer value (16677181699666569) is pinned by the
//! `array_linalg` golden (case mpow_int_exact), box-verified against NumPy.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "unexpected lower errors: {errs:?}");
    module
}

/// The `out_dtype` constant (last argument) threaded to the matrix_power call.
fn matrix_power_out_dtype(m: &Module) -> i64 {
    // Map every Value defined by an IConst to its literal.
    let mut consts = std::collections::HashMap::new();
    let mut last_arg = None;
    for f in &m.funcs {
        for b in &f.blocks {
            for inst in &b.insts {
                match inst {
                    Inst::IConst { dest, val } => {
                        consts.insert(*dest, *val);
                    }
                    Inst::Call { func, args, .. } | Inst::Invoke { func, args, .. }
                        if func == "zap_linalg_matrix_power" =>
                    {
                        last_arg = args.last().copied();
                    }
                    _ => {}
                }
            }
        }
    }
    let v = last_arg.expect("a zap_linalg_matrix_power call");
    *consts.get(&v).expect("out_dtype is an iconst")
}

fn out_dtype_for(base: &str) -> i64 {
    let m = lower_ok(&format!(
        "def main():\n    auto a = {base}\n    auto r = linalg.matrix_power(a, 3)\n    print(str(r[0, 0]))\n"
    ));
    matrix_power_out_dtype(&m)
}

#[test]
fn integer_base_keeps_its_dtype() {
    // Dtype::code(): I64 = 1, I32 = 5.
    assert_eq!(out_dtype_for("array[i64]([[3, 0], [0, 1]])"), 1);
    assert_eq!(out_dtype_for("array[i32]([[3, 0], [0, 1]])"), 5);
}

#[test]
fn float_base_is_f64_f32_widens() {
    // Dtype::code(): F64 = 0. An f32 base widens to f64 (recorded decision).
    assert_eq!(out_dtype_for("array[f64]([[2.0, 0.0], [0.0, 1.0]])"), 0);
    assert_eq!(out_dtype_for("array[f32]([[2.0, 0.0], [0.0, 1.0]])"), 0);
}
