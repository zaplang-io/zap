//! `linalg` argument type-checking (zaplang-io/zap#2133).
//!
//! Before this fix every `linalg` arm only inferred its arguments and never
//! checked their types, so a non-array operand (`int`, `str`, `dict`, a nested
//! `list`, a `complex` scalar, …) passed sema and lowering and was blind-cast to
//! `ZapArray *` by the runtime — a memory-safety hole (the same root pattern as
//! #1770 for `math`). Now a concretely non-array matrix operand is rejected with
//! a spanned `ZAP4024`; `matrix_power`'s exponent must be a fixed-width integer;
//! and `norm`'s `ord` must be numeric or `None` (a string order such as `"fro"`
//! arrives with #2146). `Ty::Unknown` stays permissive (an inference gap).
//!
//! This is the walled garden: EVERY function, EVERY matrix-operand position must
//! reject each non-array scalar/collection, while real/int/f32 arrays of the
//! right rank must still type-check. Host-only (parse + sema), no LLVM.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}",
    );
}

fn prog(body: &str) -> String {
    format!("import linalg\nimport math\ndef f():\n{body}\n")
}

// A 2-D / 1-D real matrix the positive controls reuse.
const MAT: &str = "array[f64]([[1.0, 2.0], [3.0, 4.0]])";
const VEC: &str = "array[f64]([1.0, 2.0, 3.0])";
const IMAT: &str = "array[int64]([[1, 2], [3, 4]])";
const FMAT: &str = "array[f32]([[1.0, 2.0], [3.0, 4.0]])";

// Concrete non-array operands that must be rejected in every matrix position.
const NON_ARRAY: &[&str] = &[
    "5",                   // int
    "5.0",                 // float
    "\"abc\"",             // str
    "{\"a\": 1.0}",        // dict
    "[1.0, 2.0]",          // list (1-D nested-list literal)
    "[[1.0, 2.0], [3.0]]", // list of lists
    "complex(1.0, 2.0)",   // complex scalar
    "True",                // bool
];

// Single-array-operand functions: operand position 0 must reject a non-array.
const SINGLE_ARG_FNS: &[&str] = &[
    "inv", "det", "cholesky", "qr", "svd", "eigvals", "eig", "eigh", "eigvalsh", "pinv",
];

#[test]
fn single_operand_functions_reject_every_non_array() {
    for f in SINGLE_ARG_FNS {
        for bad in NON_ARRAY {
            assert_code(
                &prog(&format!("    auto r = linalg.{f}({bad})\n")),
                "ZAP4024",
            );
        }
    }
}

#[test]
fn norm_rejects_every_non_array_in_x() {
    for bad in NON_ARRAY {
        assert_code(
            &prog(&format!("    auto r = linalg.norm({bad})\n")),
            "ZAP4024",
        );
    }
}

#[test]
fn solve_rejects_non_array_in_either_position() {
    for bad in NON_ARRAY {
        // a bad
        assert_code(
            &prog(&format!("    auto r = linalg.solve({bad}, {VEC})\n")),
            "ZAP4024",
        );
        // b bad
        assert_code(
            &prog(&format!("    auto r = linalg.solve({MAT}, {bad})\n")),
            "ZAP4024",
        );
    }
}

#[test]
fn lstsq_rejects_non_array_in_either_position() {
    for bad in NON_ARRAY {
        assert_code(
            &prog(&format!("    auto r = linalg.lstsq({bad}, {VEC})\n")),
            "ZAP4024",
        );
        assert_code(
            &prog(&format!("    auto r = linalg.lstsq({MAT}, {bad})\n")),
            "ZAP4024",
        );
    }
}

#[test]
fn matrix_power_rejects_non_array_base() {
    for bad in NON_ARRAY {
        assert_code(
            &prog(&format!("    auto r = linalg.matrix_power({bad}, 2)\n")),
            "ZAP4024",
        );
    }
}

// --- matrix_power exponent: must be a fixed-width integer ------------------

#[test]
fn matrix_power_rejects_float_exponent() {
    assert_code(
        &prog(&format!("    auto r = linalg.matrix_power({MAT}, 2.7)\n")),
        "ZAP4024",
    );
}

#[test]
fn matrix_power_rejects_bigint_exponent() {
    // A literal above int64 max is typed `bigint` (no arbitrary-precision path).
    assert_code(
        &prog(&format!(
            "    auto r = linalg.matrix_power({MAT}, 99999999999999999999)\n"
        )),
        "ZAP4024",
    );
}

#[test]
fn matrix_power_accepts_integer_exponent() {
    assert_ok(&prog(&format!(
        "    auto r = linalg.matrix_power({MAT}, 3)\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.matrix_power({MAT}, -2)\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.matrix_power({IMAT}, 4)\n"
    )));
}

// --- norm ord: numeric, None, or a valid string order ("fro"/"nuc", #2146);
// an INVALID string order is rejected. ("fro"/"nuc" acceptance is pinned by the
// #2146 norm tests.)

#[test]
fn norm_rejects_invalid_string_ord() {
    assert_code(
        &prog(&format!("    auto r = linalg.norm({MAT}, \"bogus\")\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto r = linalg.norm({MAT}, \"xyz\")\n")),
        "ZAP4024",
    );
}

#[test]
fn norm_rejects_complex_ord() {
    assert_code(
        &prog(&format!(
            "    auto r = linalg.norm({VEC}, complex(1.0, 0.0))\n"
        )),
        "ZAP4024",
    );
}

#[test]
fn norm_accepts_numeric_and_none_ord() {
    assert_ok(&prog(&format!("    auto r = linalg.norm({VEC})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.norm({VEC}, None)\n")));
    assert_ok(&prog(&format!("    auto r = linalg.norm({VEC}, 0.0)\n")));
    assert_ok(&prog(&format!("    auto r = linalg.norm({VEC}, 1)\n")));
    assert_ok(&prog(&format!("    auto r = linalg.norm({VEC}, 2.0)\n")));
    assert_ok(&prog(&format!(
        "    auto r = linalg.norm({VEC}, math.inf)\n"
    )));
    assert_ok(&prog(&format!("    auto r = linalg.norm({MAT}, -1.0)\n")));
}

// --- positive controls: real / int / f32 arrays of the right rank accepted --

#[test]
fn real_arrays_type_check_everywhere() {
    for f in SINGLE_ARG_FNS {
        assert_ok(&prog(&format!("    auto r = linalg.{f}({MAT})\n")));
        assert_ok(&prog(&format!("    auto r = linalg.{f}({IMAT})\n")));
        assert_ok(&prog(&format!("    auto r = linalg.{f}({FMAT})\n")));
    }
    assert_ok(&prog(&format!("    auto r = linalg.solve({MAT}, {VEC})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.lstsq({MAT}, {VEC})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.norm({MAT})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.norm({VEC})\n")));
}
