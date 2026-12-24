//! How `zap build` / `zap run` / `zap test` render a failed build (#2602).
//!
//! Lowering diagnostics are errors in the user's program. On the build path they
//! must look exactly like `zap ir` prints them (and like sema prints its own):
//! `file:line:col: error[ZAPnnnn]: message`, the source line and a caret, one
//! diagnostic per entry. Before #2602 the build path flattened them into one
//! `file: codegen error: <msg>; <msg>` line with no code and no caret.
//!
//! Only a real backend failure (LLVM, runtime compile, link) keeps the
//! `codegen error:` label. Those cases are marked "BACKEND" below.
//!
//! The codegen path itself needs LLVM, so these tests pin the pure renderers the
//! driver's LLVM-gated `backend` and `zap test` harness call
//! ([`format_build_error`], [`build_failure_message`]). The pipeline tests at the
//! end feed them the `LowerError`s real programs produce, through the same
//! lowering entry point the build path uses.

use super::{build_failure_message, format_build_error, format_lower_errors};
use zapc_diag::ErrorCode;
use zapc_ir::{BuildError, DeriveErrorInfo, LowerError};
use zapc_syntax::span::Span;

/// A throwaway source file under the OS temp dir, removed on drop.
struct TmpFile {
    path: std::path::PathBuf,
}

impl TmpFile {
    fn new(src: &str) -> TmpFile {
        let path = crate::testutil::unique_temp_path("zap-build-diag", ".zap");
        std::fs::write(&path, src).unwrap();
        TmpFile { path }
    }

    fn name(&self) -> String {
        self.path.display().to_string()
    }
}

impl Drop for TmpFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn lower_err(code: ErrorCode, message: &str, span: Option<(u32, u32)>) -> LowerError {
    LowerError {
        code,
        message: message.to_string(),
        derive: None,
        span: span.map(|(start, end)| Span { start, end }),
    }
}

const SRC: &str = "def main():\n    print(depth(1))\n    print(width(2))\n";
// `depth(1)` is bytes 22..30 (line 2, column 11).
const DEPTH: (u32, u32) = (22, 30);
// `width(2)` is bytes 42..50 (line 3, column 11).
const WIDTH: (u32, u32) = (42, 50);

// ---- lowering diagnostics: same renderer as `zap ir` ----------------------

#[test]
fn spanned_lowering_error_renders_code_location_source_line_and_caret() {
    let f = TmpFile::new(SRC);
    let out = format_build_error(
        &f.name(),
        BuildError::Lower(vec![lower_err(
            ErrorCode::ZAP6001,
            "generic specialization limit exceeded for 'depth'",
            Some(DEPTH),
        )]),
    );
    assert_eq!(
        out,
        vec![format!(
            "{}:2:11: error[ZAP6001]: generic specialization limit exceeded for 'depth'\n    \
             print(depth(1))\n          ^~~~~~~~",
            f.name()
        )]
    );
}

#[test]
fn spanless_lowering_error_renders_code_without_location() {
    // A lowering error that knows no span (e.g. the generic `__getitem__`
    // argument check, ZAP4021) still carries its code; it just has no
    // `line:col`, source line or caret.
    let f = TmpFile::new(SRC);
    let out = format_build_error(
        &f.name(),
        BuildError::Lower(vec![lower_err(
            ErrorCode::ZAP4021,
            "argument 1 to `Box$str.__getitem__` has type `i64`",
            None,
        )]),
    );
    assert_eq!(
        out,
        vec![format!(
            "{}: error[ZAP4021]: argument 1 to `Box$str.__getitem__` has type `i64`",
            f.name()
        )]
    );
}

#[test]
fn several_lowering_errors_render_one_entry_each_in_order() {
    let f = TmpFile::new(SRC);
    let out = format_build_error(
        &f.name(),
        BuildError::Lower(vec![
            lower_err(ErrorCode::ZAP6001, "first", Some(DEPTH)),
            lower_err(ErrorCode::ZAP4021, "second", None),
            lower_err(ErrorCode::ZAP5076, "third", Some(WIDTH)),
        ]),
    );
    assert_eq!(
        out,
        vec![
            format!(
                "{}:2:11: error[ZAP6001]: first\n    print(depth(1))\n          ^~~~~~~~",
                f.name()
            ),
            format!("{}: error[ZAP4021]: second", f.name()),
            format!(
                "{}:3:11: error[ZAP5076]: third\n    print(width(2))\n          ^~~~~~~~",
                f.name()
            ),
        ]
    );
    // Never the old one-line `; `-joined, `codegen error:`-labelled form.
    for line in &out {
        assert!(!line.contains("codegen error"), "{line}");
        assert!(!line.contains("; "), "{line}");
    }
}

#[test]
fn identical_lowering_errors_at_different_sites_are_all_kept() {
    // Two spanless errors with the same text come from two different call
    // sites; `zap ir` prints both, so the build path does too.
    let f = TmpFile::new(SRC);
    let e = || lower_err(ErrorCode::ZAP4021, "same", None);
    let out = format_build_error(&f.name(), BuildError::Lower(vec![e(), e()]));
    assert_eq!(out.len(), 2);
    assert_eq!(out[0], out[1]);
}

#[test]
fn build_path_lowering_output_is_identical_to_zap_ir_output() {
    // `zap ir` prints lowering errors through `format_lower_errors`; the build
    // path must produce the very same lines for the same errors.
    let f = TmpFile::new(SRC);
    let errs = || {
        vec![
            lower_err(ErrorCode::ZAP6001, "first", Some(DEPTH)),
            lower_err(ErrorCode::ZAP4021, "second", None),
        ]
    };
    assert_eq!(
        format_build_error(&f.name(), BuildError::Lower(errs())),
        format_lower_errors(&f.name(), errs())
    );
}

#[test]
fn spanned_lowering_error_with_unreadable_source_keeps_its_code() {
    // The source cannot be read back (deleted between compile and report): the
    // diagnostic degrades to the location-free header but keeps its code.
    let missing = crate::testutil::unique_temp_path("zap-build-diag-missing", ".zap");
    let name = missing.display().to_string();
    let out = format_build_error(
        &name,
        BuildError::Lower(vec![lower_err(ErrorCode::ZAP6001, "gone", Some(DEPTH))]),
    );
    assert_eq!(out, vec![format!("{name}: error[ZAP6001]: gone")]);
}

#[test]
fn derive_failure_on_the_build_path_renders_the_consumer_zap7003_form() {
    // A comptime `@derive` failure used to reach the build path as its bare
    // cause message. It now renders exactly as under `zap ir`: the ZAP7003
    // consumer header at the user's field, with the backtrace and root cause.
    let src = "struct Bag:\n    list[Widget] items\n";
    let f = TmpFile::new(src);
    // `list[Widget] items` is bytes 16..34 (line 2, column 5).
    let field = Span { start: 16, end: 34 };
    let di = DeriveErrorInfo {
        trait_and_type: Some(("Ser".to_string(), "Bag".to_string())),
        cause_message: "`Ser`: list element type is not serializable".to_string(),
        cause_span: field,
        cause_is_user: true,
        instantiation_span: None,
        frames: vec![("field `items` of `Bag`".to_string(), field)],
    };
    let err = LowerError {
        code: ErrorCode::ZAP7003,
        message: "`Ser`: list element type is not serializable".to_string(),
        derive: Some(Box::new(di)),
        span: None,
    };
    let errs = || vec![err.clone()];
    let out = format_build_error(&f.name(), BuildError::Lower(errs()));
    assert_eq!(out.len(), 1);
    assert!(
        out[0].starts_with(&format!(
            "{}:2:5: error[ZAP7003]: cannot derive `Ser` for `Bag`",
            f.name()
        )),
        "{}",
        out[0]
    );
    assert!(
        out[0].contains("list element type is not serializable"),
        "{}",
        out[0]
    );
    assert!(
        out[0].contains("note: required because of field `items` of `Bag`"),
        "{}",
        out[0]
    );
    assert!(!out[0].contains("codegen error"), "{}", out[0]);
    assert_eq!(out, format_lower_errors(&f.name(), errs()));
}

// ---- BACKEND failures keep the `codegen error:` label ---------------------

#[test]
fn backend_failure_keeps_the_codegen_error_label() {
    let out = format_build_error(
        "prog.zap",
        BuildError::Backend("linker (cc) failed: exit status: 1".to_string()),
    );
    assert_eq!(
        out,
        vec!["prog.zap: codegen error: linker (cc) failed: exit status: 1".to_string()]
    );
}

#[test]
fn backend_failure_text_is_never_reinterpreted_as_a_diagnostic() {
    // A backend message that happens to mention a code or a location is still
    // a backend failure: printed verbatim, once, with its label.
    let msg = "internal error: invalid LLVM module:\nfoo.zap:1:1: error[ZAP6001]: x";
    let out = format_build_error("prog.zap", BuildError::Backend(msg.to_string()));
    assert_eq!(out, vec![format!("prog.zap: codegen error: {msg}")]);
}

#[test]
fn backend_failure_with_empty_message_still_labelled() {
    let out = format_build_error("prog.zap", BuildError::Backend(String::new()));
    assert_eq!(out, vec!["prog.zap: codegen error: ".to_string()]);
}

// ---- `zap test`: one failure message per test file ------------------------

#[test]
fn zap_test_lowering_failure_message_is_the_rendered_diagnostics_one_per_line() {
    let f = TmpFile::new(SRC);
    let msg = build_failure_message(
        &f.name(),
        BuildError::Lower(vec![
            lower_err(ErrorCode::ZAP6001, "first", Some(DEPTH)),
            lower_err(ErrorCode::ZAP4021, "second", None),
        ]),
    );
    assert_eq!(
        msg,
        format!(
            "{n}:2:11: error[ZAP6001]: first\n    print(depth(1))\n          ^~~~~~~~\n\
             {n}: error[ZAP4021]: second",
            n = f.name()
        )
    );
}

#[test]
fn zap_test_backend_failure_message_keeps_the_bare_codegen_error_text() {
    // BACKEND: the test report already names the file, so no file prefix.
    let msg = build_failure_message(
        "t.zap",
        BuildError::Backend("failed to write object file: disk full".to_string()),
    );
    assert_eq!(msg, "codegen error: failed to write object file: disk full");
}

// ---- real programs, through the build path's own lowering entry point -----

/// Front-end `src` like `zap build` does, then lower it exactly as the codegen
/// backend does (`lower_module_opts_with_types_located` with the entry source),
/// and render the failure as the driver's `backend` would print it.
fn build_path_render(src: &str) -> (TmpFile, Vec<String>) {
    let f = TmpFile::new(src);
    let name = f.name();
    let (module, types, _warnings) = crate::front_end_reports(&name, &crate::build_target(&[]))
        .unwrap_or_else(|errs| panic!("front end must pass: {:?}", crate::format_reports(errs)));
    let loc = zapc_ir::SourceLoc {
        file: name.as_str(),
        src,
    };
    let (_zir, errs) =
        zapc_ir::lower_module_opts_with_types_located(&module, false, &types, Some(loc));
    assert!(!errs.is_empty(), "the program must fail in lowering");
    let out = format_build_error(&name, BuildError::Lower(errs));
    (f, out)
}

#[test]
fn polymorphic_recursion_renders_zap6001_with_location_and_caret() {
    let src = "def depth[T](T value, int64 n) -> int64:\n    if n == 0:\n        return 0\n    \
               return 1 + depth[list[T]]([value], n - 1)\n\ndef main():\n    \
               print(depth[int64](1, 3))\n";
    let (f, out) = build_path_render(src);
    assert_eq!(out.len(), 1, "{out:?}");
    let first_line = out[0].lines().next().unwrap();
    assert!(
        first_line.starts_with(&format!(
            "{}:1:1: error[ZAP6001]: generic specialization limit exceeded for 'depth'",
            f.name()
        )),
        "{first_line}"
    );
    assert!(
        out[0].ends_with(
            "\ndef depth[T](T value, int64 n) -> int64:\n^~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~"
        ),
        "{}",
        out[0]
    );
}

#[test]
fn several_real_lowering_errors_render_one_coded_entry_per_site() {
    // Two generic `__getitem__` index type mismatches at two sites: lowering
    // reports both (ZAP4021, no span), and each renders as its own entry.
    let src = "struct Box[K]:\n    dict[str, int64] d\n\n    def __getitem__(self, K key) -> int64:\n        \
               return 0\n\ndef first(Box[str] b) -> int64:\n    return b[3]\n\ndef main():\n    \
               Box[str] b = Box({\"a\": 1})\n    print(first(b))\n    print(b[4])\n";
    let (f, out) = build_path_render(src);
    assert_eq!(out.len(), 2, "{out:?}");
    for line in &out {
        assert!(
            line.starts_with(&format!(
                "{}: error[ZAP4021]: argument 1 to `Box$str.__getitem__` has type `i64`",
                f.name()
            )),
            "{line}"
        );
        assert!(!line.contains('\n'), "a spanless error is one line: {line}");
    }
}
