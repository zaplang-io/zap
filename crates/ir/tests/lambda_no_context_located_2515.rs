//! #2515 — a lambda with no function-typed context is a ZAP6001 from
//! lowering (sema leaves lambdas untyped, #2259). It was reported with no
//! position; it now carries the lambda's span. Host-only.

use zapc_ir::lower_module;
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lambda_error_span(src: &str) -> (usize, usize) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
    let (_, errs) = lower_module(&ast);
    let e = errs
        .iter()
        .find(|e| e.message.contains("cannot infer this lambda's type"))
        .unwrap_or_else(|| panic!("no lambda error in {errs:?}"));
    let span = e.span.expect("the lambda error is located (#2515)");
    (span.start as usize, span.end as usize)
}

#[test]
fn auto_binding_of_a_lambda_is_located_at_the_lambda() {
    let src = "def main():\n    auto g = lambda: 1\n    print(g())\n";
    let (start, end) = lambda_error_span(src);
    assert_eq!(&src[start..end], "lambda: 1");
}

#[test]
fn called_lambda_display_is_located() {
    let src = "def main():\n    print((lambda: 1)())\n";
    let (start, end) = lambda_error_span(src);
    assert_eq!(&src[start..end], "lambda: 1");
}

#[test]
fn lambda_list_element_is_located() {
    let src = "def main():\n    auto l = [lambda x: x + 1]\n    print(len(l))\n";
    let (start, end) = lambda_error_span(src);
    assert_eq!(&src[start..end], "lambda x: x + 1");
}

#[test]
fn a_typed_context_still_lowers() {
    let (ast, _, _) = parse_str("def main():\n    fn() -> int64 g = lambda: 1\n    print(g())\n");
    let (_, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "{errs:?}");
}
