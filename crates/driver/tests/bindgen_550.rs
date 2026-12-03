//! FFI-10 (#550) — the generated `-sys` binding must type-check against the
//! real front end. `zap bindgen` only ever emits shipped FFI constructs, so the
//! module it produces for the committed curated header parses and sema-checks
//! clean (no error-severity diagnostics). This is the host-provable crux the
//! design flagged: generate → parse → sema-check, no LLVM needed.
//!
//! The generator itself (mapping, emission, filtering) is unit-tested in
//! `zapc_bindgen`; this test guards the *integration* with the compiler
//! front end and that `zap bindgen`'s hard errors carry their stable codes.

use zapc::mcp::check::check_source;
use zapc_bindgen::{
    generate_from_ast_json, Define, DefineValue, GenOptions, LinkDirective, LinkKind,
};

const AST: &str = include_str!("../../bindgen/tests/fixtures/demo.ast.json");

fn generated() -> String {
    let mut o = GenOptions::new("demo.h");
    o.module = Some("demo_sys".into());
    o.links = vec![LinkDirective {
        kind: LinkKind::System,
        value: "demo".into(),
    }];
    generate_from_ast_json(
        AST,
        vec![
            Define {
                name: "DEMO_VERSION".into(),
                value: DefineValue::Int(3),
            },
            Define {
                name: "DEMO_FLAG".into(),
                value: DefineValue::Int(16),
            },
        ],
        std::path::Path::new("demo.h"),
        &o,
    )
    .expect("generate the binding")
}

#[test]
fn generated_binding_type_checks_clean() {
    let src = generated();
    let result = check_source(&src);
    let errors: Vec<String> = result
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, zapc::mcp::check::Severity::Error))
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect();
    assert!(
        result.ok,
        "generated binding did not sema-check; errors: {errors:?}"
    );
}

#[test]
fn generated_binding_plus_a_call_site_type_checks() {
    // The binding is usable: reference a bound function and a bound const.
    let mut src = generated();
    src.push_str("\ndef main():\n    print(demo_add(2, 3))\n    print(DEMO_ERR)\n");
    let result = check_source(&src);
    assert!(
        result.ok,
        "binding + call site did not sema-check: {:?}",
        result.diagnostics
    );
}

#[test]
fn missing_header_reports_zap5170() {
    let err = zapc_bindgen::generate(&GenOptions::new("/no/such/path/xyzzy.h")).unwrap_err();
    assert_eq!(err.code(), zapc_diag::ErrorCode::ZAP5170);
    // Renders with its stable code for the CLI.
    assert!(err.to_string().starts_with("error[ZAP5170]:"), "got {err}");
}
