//! `linalg` decomposition options #2144 — sema for svd(full_matrices/compute_uv/
//! hermitian), cholesky(upper), eigh/eigvalsh(UPLO).
//!
//! Host-only. The runtime shapes/values (full vs reduced svd, upper cholesky,
//! UPLO eigh) are pinned by the box-verified `array_linalg` golden. These checks
//! pin the keyword typing and that `svd(compute_uv=False)` is typed as a single
//! array while the default is the (U, S, Vt) tuple.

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

const MAT: &str = "array[f64]([[4.0, 2.0], [2.0, 5.0]])";
const REC: &str = "array[f64]([[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]])";

#[test]
fn svd_keywords_and_result_shapes() {
    // Default and full_matrices=False both return the (U, S, Vt) tuple.
    assert_ok(&prog(&format!("    auto u, s, vt = linalg.svd({REC})\n")));
    assert_ok(&prog(&format!(
        "    auto u, s, vt = linalg.svd({REC}, full_matrices=False)\n"
    )));
    assert_ok(&prog(&format!(
        "    auto u, s, vt = linalg.svd({REC}, compute_uv=True)\n"
    )));
}

#[test]
fn svd_compute_uv_false_and_hermitian_rejected() {
    // compute_uv=False -> use linalg.svdvals; hermitian=True -> use linalg.eigh.
    assert_code(
        &prog(&format!(
            "    auto s = linalg.svd({REC}, compute_uv=False)\n"
        )),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!(
            "    auto u, s, vt = linalg.svd({MAT}, hermitian=True)\n"
        )),
        "ZAP4024",
    );
}

#[test]
fn cholesky_eigh_uplo_keywords() {
    assert_ok(&prog(&format!("    auto l = linalg.cholesky({MAT})\n")));
    assert_ok(&prog(&format!(
        "    auto u = linalg.cholesky({MAT}, upper=True)\n"
    )));
    assert_ok(&prog(&format!(
        "    auto w, v = linalg.eigh({MAT}, UPLO=\"U\")\n"
    )));
    assert_ok(&prog(&format!(
        "    auto w = linalg.eigvalsh({MAT}, UPLO=\"L\")\n"
    )));
}

#[test]
fn bad_option_types_rejected() {
    assert_code(
        &prog(&format!("    auto l = linalg.cholesky({MAT}, upper=1.5)\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!(
            "    auto u, s, vt = linalg.svd({REC}, full_matrices=1)\n"
        )),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto w, v = linalg.eigh({MAT}, UPLO=5)\n")),
        "ZAP4024",
    );
    // An invalid UPLO string literal is rejected (must be "L"/"U").
    assert_code(
        &prog(&format!(
            "    auto w = linalg.eigvalsh({MAT}, UPLO=\"X\")\n"
        )),
        "ZAP4024",
    );
}

#[test]
fn unknown_keyword_rejected() {
    assert_code(
        &prog(&format!(
            "    auto l = linalg.cholesky({MAT}, uppper=True)\n"
        )),
        "ZAP4023",
    );
    assert_code(
        &prog(&format!("    auto w, v = linalg.eigh({MAT}, uplo=\"U\")\n")),
        "ZAP4023",
    );
}
