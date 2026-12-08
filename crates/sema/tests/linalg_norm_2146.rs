//! `linalg` norm surface #2146 — sema for norm(axis/keepdims/string orders),
//! vector_norm, matrix_norm. Host-only; numeric readback is box-verified in the
//! `array_linalg` golden (norm_* cases).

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
    format!("import linalg\nimport math\ndef f():\n{body}\n")
}

const MAT: &str = "array[f64]([[3.0, 4.0], [6.0, 8.0]])";
const VEC: &str = "array[f64]([3.0, 4.0, 0.0])";

#[test]
fn norm_orders_axis_keepdims() {
    assert_ok(&prog(&format!("    float x = linalg.norm({VEC})\n")));
    assert_ok(&prog(&format!("    float x = linalg.norm({VEC}, 1.0)\n")));
    assert_ok(&prog(&format!(
        "    float x = linalg.norm({MAT}, \"fro\")\n"
    )));
    assert_ok(&prog(&format!(
        "    float x = linalg.norm({MAT}, \"nuc\")\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.norm({MAT}, axis=1)\n    print(str(r[0]))\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.norm({MAT}, axis=0, keepdims=True)\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.norm({MAT}, ord=1.0, axis=1)\n"
    )));
}

#[test]
fn vector_and_matrix_norm() {
    assert_ok(&prog(&format!("    float x = linalg.vector_norm({MAT})\n")));
    assert_ok(&prog(&format!(
        "    float x = linalg.vector_norm({VEC}, ord=1.0)\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.vector_norm({MAT}, axis=0)\n"
    )));
    assert_ok(&prog(&format!("    float x = linalg.matrix_norm({MAT})\n")));
    assert_ok(&prog(&format!(
        "    float x = linalg.matrix_norm({MAT}, ord=\"nuc\")\n"
    )));
    assert_ok(&prog(&format!(
        "    auto r = linalg.matrix_norm({MAT}, keepdims=True)\n"
    )));
}

#[test]
fn bad_order_and_keepdims_rejected() {
    assert_code(
        &prog(&format!("    auto r = linalg.norm({MAT}, \"bogus\")\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto r = linalg.norm({MAT}, keepdims=1.5)\n")),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!(
            "    auto r = linalg.matrix_norm({MAT}, ord=\"xyz\")\n"
        )),
        "ZAP4024",
    );
    assert_code(
        &prog(&format!("    auto r = linalg.norm({MAT}, uknown=1)\n")),
        "ZAP4023",
    );
}
