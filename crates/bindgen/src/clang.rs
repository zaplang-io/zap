//! Driving the already-required `clang` as a subprocess — the v1 parse engine
//! (maintainer ruling on #550 decision (A): subprocess, not libclang, zero new
//! dependency). Two invocations:
//!
//! * `clang -x c -Xclang -ast-dump=json -fsyntax-only <header>` → the AST JSON
//!   (read with `zapc_json`);
//! * `clang -x c -dM -E <header>` → the macro dump, from which we keep the
//!   object-like **integer** `#define`s, after subtracting the compiler's own
//!   baseline macros.
//!
//! `clang` is a runtime-at-generate-time requirement only; it is never needed to
//! build the `zap` compiler or to build a project that *uses* a generated
//! binding (that binding is committed source).

use crate::emit::IntDefine;
use crate::error::{BindgenError, Fail};
use std::path::Path;
use std::process::Command;

/// Resolve the `clang` executable to use.
///
/// An explicit `--clang` is honored as-is. Otherwise we try, in order,
/// `$ZAP_BINDGEN_CLANG`, `$ZAP_LTO_CC` (the toolchain's own LTO clang — CI sets
/// it to `clang-18`), then `clang` and common versioned names, returning the
/// first that actually runs (`<name> --version` spawns). This matches how the
/// rest of the toolchain finds clang and makes `zap bindgen` work out of the box
/// on images that ship `clang-18` but no bare `clang`. If none run, we fall back
/// to `clang` so the usual ZAP5171 "clang could not be run" error still fires
/// with a helpful message.
pub fn resolve(explicit: Option<&str>) -> String {
    if let Some(c) = explicit {
        return c.to_string();
    }
    let mut candidates: Vec<String> = Vec::new();
    for var in ["ZAP_BINDGEN_CLANG", "ZAP_LTO_CC"] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() {
                candidates.push(v);
            }
        }
    }
    for name in ["clang", "clang-18", "clang-19", "clang-17", "clang-16"] {
        candidates.push(name.to_string());
    }
    for cand in &candidates {
        if runs(cand) {
            return cand.clone();
        }
    }
    "clang".to_string()
}

/// True if `<cand> --version` spawns and exits (i.e. the program exists).
fn runs(cand: &str) -> bool {
    Command::new(cand)
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

/// Run clang to dump the translation unit's AST as JSON.
pub fn ast_dump(clang: &str, header: &Path, extra: &[String]) -> Result<String, BindgenError> {
    let mut cmd = Command::new(clang);
    cmd.args(["-x", "c", "-Xclang", "-ast-dump=json", "-fsyntax-only"]);
    cmd.args(extra);
    cmd.arg(header);
    run_capture(&mut cmd, clang).map(|(stdout, _)| stdout)
}

/// Run clang to dump all active macros, and return the object-like integer
/// `#define`s declared by the header (baseline compiler/CLI macros subtracted).
pub fn int_defines(
    clang: &str,
    header: &Path,
    extra: &[String],
) -> Result<Vec<IntDefine>, BindgenError> {
    // Header macros.
    let mut cmd = Command::new(clang);
    cmd.args(["-x", "c", "-dM", "-E"]);
    cmd.args(extra);
    cmd.arg(header);
    let (header_dump, _) = run_capture(&mut cmd, clang)?;

    // Baseline: the same invocation over an empty TU gives the builtin + CLI
    // macros, which we subtract so only the header's own macros remain.
    let mut base = Command::new(clang);
    base.args(["-x", "c", "-dM", "-E"]);
    base.args(extra);
    base.arg("-");
    base.stdin(std::process::Stdio::null());
    let baseline = run_capture(&mut base, clang)
        .map(|(o, _)| o)
        .unwrap_or_default();

    Ok(parse_defines(&header_dump, &baseline))
}

/// Parse `#define` lines, keeping object-like integer macros not in `baseline`.
pub fn parse_defines(header_dump: &str, baseline: &str) -> Vec<IntDefine> {
    let base_names: std::collections::BTreeSet<&str> =
        baseline.lines().filter_map(define_name).collect();

    let mut out = Vec::new();
    for line in header_dump.lines() {
        let Some(name) = define_name(line) else {
            continue;
        };
        if base_names.contains(name) {
            continue;
        }
        // Object-like only: `#define NAME ...` with a space before the body,
        // never `#define NAME(` (function-like).
        let Some(rest) = line.strip_prefix("#define ") else {
            continue;
        };
        let rest = rest.trim_start();
        let (nm, body) = match rest.split_once(char::is_whitespace) {
            Some((nm, body)) => (nm, body.trim()),
            None => continue, // a bare `#define NAME` with no value
        };
        if nm.contains('(') {
            continue; // function-like macro
        }
        if let Some(v) = parse_int_literal(body) {
            out.push(IntDefine {
                name: nm.to_string(),
                value: v,
            });
        }
    }
    out
}

/// The macro name of a `#define NAME ...` line (object- or function-like),
/// without resolving its body.
fn define_name(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("#define ")?.trim_start();
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '(')
        .unwrap_or(rest.len());
    let name = &rest[..end];
    (!name.is_empty()).then_some(name)
}

/// Parse a C integer literal body (`10`, `-3`, `0x1F`, `0777`, `1UL`), rejecting
/// anything that is not a single integer constant.
fn parse_int_literal(body: &str) -> Option<i64> {
    let s = body.trim();
    // Reject obvious non-integers early (strings, floats, multi-token exprs).
    if s.is_empty() || s.contains(['"', '\'', '.', ' ', '+', '/', '*']) {
        // A leading sign is handled below; `+`/`*`/`/` inside means an expression.
        if !(s.starts_with('-') && !s[1..].contains(['+', '-', '*', '/', ' '])) {
            return None;
        }
    }
    let (neg, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest.trim()),
        None => (false, s),
    };
    // Strip C integer suffixes (u/U/l/L combinations).
    let core: String = s
        .chars()
        .take_while(|c| !matches!(c, 'u' | 'U' | 'l' | 'L'))
        .collect();
    if core.is_empty() {
        return None;
    }
    let mag: i64 = if let Some(hex) = core.strip_prefix("0x").or_else(|| core.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).ok()?
    } else if core.len() > 1 && core.starts_with('0') && core.bytes().all(|b| b.is_ascii_digit()) {
        i64::from_str_radix(&core, 8).ok()?
    } else {
        core.parse::<i64>().ok()?
    };
    Some(if neg { -mag } else { mag })
}

/// Spawn `cmd`, capturing stdout/stderr; map failures to the tool's codes.
fn run_capture(cmd: &mut Command, clang: &str) -> Result<(String, String), BindgenError> {
    let output = cmd.output().map_err(|e| {
        BindgenError::new(
            Fail::ClangSpawn,
            format!("could not run `{clang}`: {e}. Install clang (the C-FFI toolchain already needs it) or pass --clang <path>."),
        )
    })?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        return Err(BindgenError::new(
            Fail::ClangParse,
            format!("clang failed to parse the header:\n{}", stderr.trim_end()),
        ));
    }
    Ok((stdout, stderr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_header_int_defines_only() {
        let header = "#define __STDC__ 1\n#define WIDTH 10\n#define NAME \"hi\"\n\
                      #define MAX(a,b) ((a)>(b)?(a):(b))\n#define HEX 0x1F\n\
                      #define NEG -3\n#define OCT 0777\n#define EXPR (1+2)\n";
        let baseline = "#define __STDC__ 1\n";
        let mut got = parse_defines(header, baseline);
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(
            got,
            vec![
                IntDefine {
                    name: "HEX".into(),
                    value: 31
                },
                IntDefine {
                    name: "NEG".into(),
                    value: -3
                },
                IntDefine {
                    name: "OCT".into(),
                    value: 0o777
                },
                IntDefine {
                    name: "WIDTH".into(),
                    value: 10
                },
            ],
            "string/function-like/expression/baseline macros all dropped"
        );
    }

    #[test]
    fn resolve_honors_explicit_and_falls_back() {
        // An explicit choice is used verbatim, no probing.
        assert_eq!(resolve(Some("my-clang")), "my-clang");
        // Auto-resolution returns some candidate string (the local `clang`, a
        // versioned name, or the `clang` fallback) — never empty.
        assert!(!resolve(None).is_empty());
    }

    #[test]
    fn int_literal_forms() {
        assert_eq!(parse_int_literal("10"), Some(10));
        assert_eq!(parse_int_literal("0x1F"), Some(31));
        assert_eq!(parse_int_literal("0777"), Some(0o777));
        assert_eq!(parse_int_literal("1UL"), Some(1));
        assert_eq!(parse_int_literal("-3"), Some(-3));
        assert_eq!(parse_int_literal("\"hi\""), None);
        assert_eq!(parse_int_literal("1.5"), None);
        assert_eq!(parse_int_literal("(1+2)"), None);
    }
}
