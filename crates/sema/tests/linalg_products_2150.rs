//! `linalg` #2150 products / tensor ops — sema acceptance + argument typing.
//! Host-only; numeric readback is box-verified in the `array_linalg` golden.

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

const M: &str = "array[f64]([[1.0, 2.0], [3.0, 4.0]])";
const V: &str = "array[f64]([1.0, 2.0, 3.0])";

#[test]
fn products_type_check() {
    assert_ok(&prog(&format!("    auto r = linalg.matmul({M}, {M})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.outer({V}, {V})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.cross({V}, {V})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.kron({M}, {M})\n")));
    assert_ok(&prog(&format!("    float d = linalg.vdot({V}, {V})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.inner({M}, {M})\n")));
    assert_ok(&prog(&format!("    auto r = linalg.vecdot({M}, {M})\n")));
    assert_ok(&prog(&format!(
        "    auto r = linalg.tensordot({M}, {M}, 1)\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.matrix_transpose({M})\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.multi_dot([{M}, {M}, {M}])\n"
    )));
    assert_ok(&prog(&format!("    auto r = linalg.tensorinv({M})\n")));
    assert_ok(&prog(&format!(
        "    auto r = linalg.tensorsolve({M}, array[f64]([1.0, 2.0]))\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.einsum(\"ij->ji\", {M})\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.einsum(\"ij,jk->ik\", {M}, {M})\n"
    )));
}

#[test]
fn products_reject_bad_operands() {
    assert_code(
        &prog(&format!("    auto r = linalg.outer(5, {V})\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto r = linalg.matmul({M}, \"x\")\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto r = linalg.tensordot({M}, {M}, 2.5)\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto r = linalg.tensorinv({M}, 2.5)\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto r = linalg.einsum(5, {M})\n")),
        "ZAP4024",
    );
}
