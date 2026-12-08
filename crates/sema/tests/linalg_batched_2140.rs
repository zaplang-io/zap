//! Batched / stacked linalg (#2140) — sema acceptance. `@` over equal-rank
//! stacks type-checks; `det` of a stack is an array (indexable), `inv` a stack.
//! Host-only; numerics are box-verified in the golden.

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

fn prog(body: &str) -> String {
    format!("import linalg\ndef f():\n{body}\n")
}

const STACK: &str = "array[f64]([[[1.0, 0.0], [0.0, 2.0]], [[2.0, 0.0], [0.0, 4.0]]])";

#[test]
fn batched_matmul_type_checks() {
    assert_ok(&prog(&format!(
        "    auto a = {STACK}\n    auto r = a @ a\n"
    )));
    assert_ok(&prog(&format!(
        "    auto a = {STACK}\n    auto r = linalg.matmul(a, a)\n"
    )));
}

#[test]
fn batched_det_is_array_inv_is_stack() {
    // det of a stack is an array -> indexable; a 2-D det is a scalar float.
    assert_ok(&prog(&format!(
        "    auto a = {STACK}\n    auto d = linalg.det(a)\n    print(str(d[0]))\n"
    )));
    assert_ok(&prog(
        "    auto m = array[f64]([[1.0, 2.0], [3.0, 4.0]])\n    float d = linalg.det(m)\n",
    ));
    assert_ok(&prog(&format!(
        "    auto a = {STACK}\n    auto iv = linalg.inv(a)\n    print(iv.ndim)\n"
    )));
}
