//! `zapc_ir::BuildError` (#2602): the build path's failure type, which keeps
//! lowering diagnostics (structured, rendered by the driver with code, location
//! and caret) apart from backend failures (plain text, `codegen error:`).
//!
//! These pin the conversions the LLVM-only codegen crate relies on: `?` on a
//! backend helper's `String` error must become `Backend`, and the REPL JIT's
//! `String` channel must keep seeing the pre-#2602 text.

use zapc_diag::ErrorCode;
use zapc_ir::{BuildError, LowerError};
use zapc_syntax::span::Span;

fn lower_err(code: ErrorCode, message: &str, span: Option<Span>) -> LowerError {
    LowerError {
        code,
        message: message.to_string(),
        derive: None,
        span,
    }
}

#[test]
fn a_backend_string_error_converts_to_backend() {
    match BuildError::from("linker (cc) failed".to_string()) {
        BuildError::Backend(m) => assert_eq!(m, "linker (cc) failed"),
        other => panic!("expected Backend, got {other:?}"),
    }
}

#[test]
fn question_mark_on_a_string_error_yields_backend() {
    fn backend_step() -> Result<(), String> {
        Err("failed to write object file: x".to_string())
    }
    fn build() -> Result<(), BuildError> {
        backend_step()?;
        Ok(())
    }
    match build() {
        Err(BuildError::Backend(m)) => assert_eq!(m, "failed to write object file: x"),
        other => panic!("expected Backend, got {other:?}"),
    }
}

#[test]
fn lowering_errors_stay_structured_with_code_and_span() {
    let errs = vec![
        lower_err(ErrorCode::ZAP6001, "a", Some(Span { start: 3, end: 7 })),
        lower_err(ErrorCode::ZAP4021, "b", None),
    ];
    match BuildError::Lower(errs.clone()) {
        BuildError::Lower(got) => assert_eq!(got, errs),
        other => panic!("expected Lower, got {other:?}"),
    }
}

#[test]
fn flattening_a_backend_error_is_its_message_verbatim() {
    let s: String = BuildError::Backend("internal error: invalid LLVM module".into()).into();
    assert_eq!(s, "internal error: invalid LLVM module");
}

#[test]
fn flattening_one_lowering_error_is_its_bare_message() {
    // The REPL JIT has no source file to render against; it keeps the text it
    // printed before #2602 (no code, no location).
    let s: String = BuildError::Lower(vec![lower_err(
        ErrorCode::ZAP6001,
        "limit exceeded",
        Some(Span { start: 0, end: 1 }),
    )])
    .into();
    assert_eq!(s, "limit exceeded");
}

#[test]
fn flattening_several_lowering_errors_joins_them_with_semicolons() {
    let s: String = BuildError::Lower(vec![
        lower_err(ErrorCode::ZAP6001, "one", None),
        lower_err(ErrorCode::ZAP4021, "two", None),
        lower_err(ErrorCode::ZAP5076, "three", None),
    ])
    .into();
    assert_eq!(s, "one; two; three");
}

#[test]
fn question_mark_flattens_into_a_string_channel() {
    // The JIT's `Result<_, String>` functions call the module builder with `?`.
    fn module_builder() -> Result<(), BuildError> {
        Err(BuildError::Lower(vec![lower_err(
            ErrorCode::ZAP6001,
            "x",
            None,
        )]))
    }
    fn jit() -> Result<(), String> {
        module_builder()?;
        Ok(())
    }
    assert_eq!(jit(), Err("x".to_string()));
}
