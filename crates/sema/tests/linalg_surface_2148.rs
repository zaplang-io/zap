//! `linalg` new surface #2148 — sema shape/type checks for slogdet, svdvals,
//! matrix_rank, cond, trace, diagonal.
//!
//! Host-only (parse + sema). The numeric results are pinned by the
//! `array_linalg` golden (cases slogdet_* / svdvals_* / rank_* / cond_* /
//! trace_* / diagonal_*), box-verified against NumPy. These checks pin the
//! result types (slogdet -> (f64, f64); matrix_rank -> int; cond -> f64) and the
//! argument typing.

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
        "expected a {code} error, got: {errs:?}"
    );
}

fn prog(body: &str) -> String {
    format!("import linalg\ndef f():\n{body}\n")
}

const MAT: &str = "array[f64]([[3.0, 4.0], [1.0, 2.0]])";
const IMAT: &str = "array[i64]([[3, 4], [1, 2]])";

#[test]
fn slogdet_returns_two_floats() {
    assert_ok(&prog(&format!(
        "    auto sign, logabs = linalg.slogdet({MAT})\n    float s = sign\n    float l = logabs\n"
    )));
}

#[test]
fn matrix_rank_returns_int() {
    assert_ok(&prog(&format!("    int r = linalg.matrix_rank({MAT})\n")));
    assert_ok(&prog(&format!(
        "    int r = linalg.matrix_rank({MAT}, tol=1e-9)\n"
    )));
    assert_ok(&prog(&format!(
        "    int r = linalg.matrix_rank({MAT}, hermitian=True)\n"
    )));
    assert_ok(&prog(&format!(
        "    int r = linalg.matrix_rank({MAT}, rtol=1e-9)\n"
    )));
}

#[test]
fn cond_returns_float() {
    assert_ok(&prog(&format!("    float c = linalg.cond({MAT})\n")));
    assert_ok(&prog(&format!("    float c = linalg.cond({MAT}, 1.0)\n")));
    assert_ok(&prog(&format!(
        "    float c = linalg.cond({MAT}, p=None)\n"
    )));
}

#[test]
fn svdvals_trace_diagonal_type_check() {
    assert_ok(&prog(&format!("    auto s = linalg.svdvals({MAT})\n")));
    assert_ok(&prog(&format!("    auto t = linalg.trace({MAT})\n")));
    assert_ok(&prog(&format!(
        "    auto t = linalg.trace({MAT}, offset=1)\n"
    )));
    assert_ok(&prog(&format!("    auto d = linalg.diagonal({IMAT})\n")));
    assert_ok(&prog(&format!("    auto d = linalg.diagonal({MAT}, -1)\n")));
}

#[test]
fn argument_type_errors() {
    assert_code(
        &prog(&format!(
            "    auto r = linalg.matrix_rank({MAT}, hermitian=1.5)\n"
        )),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!(
            "    auto r = linalg.matrix_rank({MAT}, tol=\"x\")\n"
        )),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto c = linalg.cond({MAT}, \"fro\")\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto t = linalg.trace({MAT}, offset=1.5)\n")),
        "ZAP4024",
    );
    // non-array operands rejected (shared #2133 machinery).
    assert_code(&prog("    auto r = linalg.matrix_rank(5)\n"), "ZAP4024");
    assert_code(&prog("    auto s = linalg.svdvals(\"x\")\n"), "ZAP4024");
}
