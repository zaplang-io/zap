//! `zap bindgen` — a `bindgen`-style C-header → Zap `-sys` binding generator
//! (C FFI, FFI-10 / #550; `docs/design/c-ffi.md` §15 item 11).
//!
//! The generator is a **text-to-text** transform: it reads a C header (via the
//! already-required `clang` as a subprocess — decision (A), ruled subprocess)
//! and emits a raw, UNSAFE `-sys` `.zap` module using only the FFI surface that
//! FFI-1..FFI-7 already shipped (`extern "c":`, `@repr(c)`, `cptr`/`cstr`/
//! `cvoid`/`c_*`, module-level `const`, a `link:` block). The output is
//! canonicalized through the shipped `zap fmt`, so it is formatter-stable by
//! construction and passes the `zap fmt --check` gate.
//!
//! It emits a **curated subset** (v1, a thin-spec stretch): C functions, simple
//! complete structs, enums, integer object-like `#define`s. Anything outside the
//! subset (unions, bitfields, varargs, function-like macros, by-value arrays,
//! function-pointer *typedefs* as `cfn`, real system-header breadth) is skipped
//! with a `# NOTE:` comment and tracked as a #539 follow-up (FFI-10a..e) — never
//! emitted unsoundly.
//!
//! ## Two entry points
//!
//! * [`generate`] is the live path: it runs clang and emits.
//! * [`generate_from_ast_json`] is pure (no subprocess): it takes clang's AST
//!   JSON + the already-extracted integer defines, so host tests run hermetically
//!   from committed clang-18 fixtures with no clang on the test machine.

mod clang;
mod ctype;
mod emit;
mod error;
mod glob;
mod model;

pub use emit::{Define, DefineValue, LinkDirective, LinkKind};
pub use error::{BindgenError, Fail};
pub use glob::GlobSet;

use std::path::{Path, PathBuf};

/// Everything `zap bindgen` needs to run.
#[derive(Clone, Debug)]
pub struct GenOptions {
    /// The C header to bind.
    pub header: PathBuf,
    /// The `clang` executable. `None` (the default) auto-resolves it (see
    /// [`clang::resolve`]): `$ZAP_BINDGEN_CLANG`, `$ZAP_LTO_CC`, then `clang`,
    /// `clang-18`, … — matching how the toolchain already finds clang (CI sets
    /// `ZAP_LTO_CC=clang-18` and ships no bare `clang`). `--clang` sets it
    /// explicitly, skipping resolution.
    pub clang: Option<String>,
    /// Extra args passed through to clang (e.g. `-I<dir>`, `-D<macro>`).
    pub clang_args: Vec<String>,
    /// Linkage directives for the emitted `link:` block.
    pub links: Vec<LinkDirective>,
    /// Name allowlist (`--only`); empty = everything in the main file.
    pub only: GlobSet,
    /// Module label for the generated-by comment (default `<stem>_sys`).
    pub module: Option<String>,
}

impl GenOptions {
    /// Default options for a header, with `clang` on `PATH` and no filtering.
    pub fn new(header: impl Into<PathBuf>) -> GenOptions {
        GenOptions {
            header: header.into(),
            clang: None,
            clang_args: Vec::new(),
            links: Vec::new(),
            only: GlobSet::empty(),
            module: None,
        }
    }

    /// The module label (`<stem>_sys`) derived from the header, unless overridden.
    fn module_label(&self) -> String {
        if let Some(m) = &self.module {
            return m.clone();
        }
        let stem = self
            .header
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("lib")
            .replace(['-', '.'], "_");
        format!("{stem}_sys")
    }

    fn header_label(&self) -> String {
        self.header
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("<header>")
            .to_string()
    }
}

/// Generate a `-sys` module from a C header by running clang. The returned
/// string is complete `.zap` source, `zap fmt`-canonical.
pub fn generate(opts: &GenOptions) -> Result<String, BindgenError> {
    // The header must exist and be readable before we spend a clang run on it.
    if !opts.header.is_file() {
        return Err(BindgenError::new(
            Fail::HeaderNotFound,
            format!("no readable header at `{}`", opts.header.display()),
        ));
    }
    let abs = std::fs::canonicalize(&opts.header).unwrap_or_else(|_| opts.header.clone());
    let clang = clang::resolve(opts.clang.as_deref());
    let ast = clang::ast_dump(&clang, &abs, &opts.clang_args)?;
    let defines = clang::defines(&clang, &abs, &opts.clang_args)?;
    emit_from_parts(&ast, defines, &abs, opts)
}

/// Pure generation path for host-hermetic tests: no subprocess. `ast_json` is
/// clang's `-ast-dump=json` output; `defines` are the pre-extracted integer
/// macros; `main_file` is the header path clang recorded in that AST.
pub fn generate_from_ast_json(
    ast_json: &str,
    defines: Vec<Define>,
    main_file: &Path,
    opts: &GenOptions,
) -> Result<String, BindgenError> {
    emit_from_parts(ast_json, defines, main_file, opts)
}

fn emit_from_parts(
    ast_json: &str,
    defines: Vec<Define>,
    main_file: &Path,
    opts: &GenOptions,
) -> Result<String, BindgenError> {
    let unit = model::parse_ast(ast_json, &main_file.to_string_lossy()).map_err(|e| {
        BindgenError::new(
            Fail::ClangParse,
            format!("could not read clang's AST JSON: {e}"),
        )
    })?;
    let module_label = opts.module_label();
    let header_label = opts.header_label();
    let eopts = emit::EmitOptions {
        header_label: &header_label,
        module_label: &module_label,
        defines,
        links: opts.links.clone(),
        only: opts.only.clone(),
    };
    emit::emit(&unit, &eopts).map_err(|e| {
        // A formatter failure means we emitted text the parser rejects — a
        // generator bug, surfaced as a parse-class failure rather than silently.
        BindgenError::new(
            Fail::ClangParse,
            format!("generated module failed to format: {e}"),
        )
    })
}

/// Parse a `--link KIND:VALUE` argument (`system:z`, `static:pq`,
/// `source:csrc/shim.c`). Returns `None` for an unknown kind.
pub fn parse_link_arg(arg: &str) -> Option<LinkDirective> {
    let (kind, value) = arg.split_once(':')?;
    let kind = match kind {
        "system" => LinkKind::System,
        "static" => LinkKind::Static,
        "source" => LinkKind::Source,
        _ => return None,
    };
    if value.is_empty() {
        return None;
    }
    Some(LinkDirective {
        kind,
        value: value.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_AST: &str = r#"{
      "kind": "TranslationUnitDecl",
      "inner": [
        { "kind": "TypedefDecl", "isImplicit": true, "name": "__int128_t",
          "type": {"qualType": "__int128"} },
        { "kind": "FunctionDecl", "loc": {"file": "/sample.h"}, "name": "add",
          "type": {"qualType": "int (int, int)"},
          "inner": [
            {"kind": "ParmVarDecl", "name": "a", "type": {"qualType": "int"}},
            {"kind": "ParmVarDecl", "name": "b", "type": {"qualType": "int"}}
          ] },
        { "kind": "RecordDecl", "loc": {"line": 2}, "tagUsed": "struct",
          "completeDefinition": true, "name": "P",
          "inner": [
            {"kind": "FieldDecl", "name": "x", "type": {"qualType": "int"}},
            {"kind": "FieldDecl", "name": "name", "type": {"qualType": "const char *"}}
          ] }
      ]
    }"#;

    #[test]
    fn end_to_end_pure_path() {
        let mut opts = GenOptions::new("/sample.h");
        opts.links = vec![LinkDirective {
            kind: LinkKind::System,
            value: "sample".into(),
        }];
        let out = generate_from_ast_json(
            SAMPLE_AST,
            vec![Define {
                name: "WIDTH".into(),
                value: DefineValue::Int(10),
            }],
            Path::new("/sample.h"),
            &opts,
        )
        .expect("generates");
        assert!(out.contains("const c_int WIDTH = 10"));
        assert!(out.contains("@repr(c)"));
        assert!(out.contains("struct P:"));
        assert!(out.contains("def add(c_int a, c_int b) -> c_int"));
        assert!(out.contains("system \"sample\""));
        assert!(out.contains("sample_sys"), "module label from header stem");
        // Canonical.
        assert_eq!(zapc_fmt::format_source(&out).unwrap(), out);
    }

    #[test]
    fn missing_header_is_zap5170() {
        let err = generate(&GenOptions::new("/no/such/header.h")).unwrap_err();
        assert_eq!(err.code(), zapc_diag::ErrorCode::ZAP5170);
    }

    #[test]
    fn link_arg_parsing() {
        assert_eq!(
            parse_link_arg("system:z"),
            Some(LinkDirective {
                kind: LinkKind::System,
                value: "z".into()
            })
        );
        assert_eq!(
            parse_link_arg("source:csrc/a.c").map(|l| l.kind),
            Some(LinkKind::Source)
        );
        assert!(parse_link_arg("bogus:x").is_none());
        assert!(parse_link_arg("system:").is_none());
    }
}
