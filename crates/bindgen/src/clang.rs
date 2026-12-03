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

use crate::emit::{Define, DefineValue};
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

/// Run clang to dump all active macros, and return the object-like `#define`s
/// declared by the header whose body is a single integer / string / float
/// literal (baseline compiler/CLI macros subtracted).
pub fn defines(clang: &str, header: &Path, extra: &[String]) -> Result<Vec<Define>, BindgenError> {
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

/// Parse `#define` lines, keeping object-like macros (not in `baseline`) whose
/// body is a single integer, string, or float literal (FFI-10c / #2275).
/// Function-like macros, multi-token/expression bodies, and bodies that are not
/// a single literal are dropped.
pub fn parse_defines(header_dump: &str, baseline: &str) -> Vec<Define> {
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
        if let Some(value) = parse_define_value(body) {
            out.push(Define {
                name: nm.to_string(),
                value,
            });
        }
    }
    out
}

/// Classify a `#define` body as a single integer / string / float literal, or
/// `None` for a function-like, multi-token, or expression body. Integer is tried
/// first (so `0x10` is an int, not mis-read), then string, then float.
fn parse_define_value(body: &str) -> Option<DefineValue> {
    if let Some(v) = parse_int_literal(body) {
        return Some(DefineValue::Int(v));
    }
    if let Some(lit) = parse_str_literal(body) {
        return Some(DefineValue::Str(lit));
    }
    if let Some(lit) = parse_float_literal(body) {
        return Some(DefineValue::Float(lit));
    }
    None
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

/// Recognize a C body that is a **single** string literal (`"text"`), returning
/// it verbatim **with** its surrounding quotes for direct re-emission as a Zap
/// string literal (C and Zap share the `\n`/`\t`/`\\`/`\"` escape basics). A
/// prefixed (`L"…"`, `u8"…"`), concatenated (`"a" "b"`), or otherwise non-single
/// literal body is rejected (returns `None`) rather than mis-emitted.
fn parse_str_literal(body: &str) -> Option<String> {
    let s = body.trim();
    // Must be a bare double-quoted literal: starts and ends with an *unescaped*
    // `"`, with no unescaped `"` in between (which would be concatenation or a
    // trailing token). No `L`/`u`/`U`/`u8` encoding prefix in v1.
    if s.len() < 2 || !s.starts_with('"') || !s.ends_with('"') {
        return None;
    }
    let inner = &s[1..s.len() - 1];
    let bytes = inner.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,     // skip an escape pair
            b'"' => return None, // an unescaped inner quote ⇒ not a single literal
            _ => i += 1,
        }
    }
    // A trailing backslash would have consumed the closing quote in the scan
    // above (odd length run); guard it so the literal is well-formed.
    if inner.ends_with('\\') && !inner.ends_with("\\\\") {
        return None;
    }
    Some(s.to_string())
}

/// Recognize a C body that is a **single** floating-point literal (`3.14`,
/// `1.5e-3`, `.5`, `2.`, `6.022e23`, with an optional `f`/`F`/`l`/`L` suffix),
/// returning its spelling with the suffix stripped (Zap's `FLOAT` grammar accepts
/// the same forms). A hex float, an integer (handled earlier), or a multi-token
/// expression is rejected.
fn parse_float_literal(body: &str) -> Option<String> {
    let s = body.trim();
    if s.is_empty() {
        return None;
    }
    // A leading sign is allowed; everything else must be digits, one dot, and an
    // optional decimal exponent — no spaces, operators, or hex.
    let core = s.strip_prefix(['-', '+']).unwrap_or(s);
    // Strip a single float suffix.
    let stripped = core.strip_suffix(['f', 'F', 'l', 'L']).unwrap_or(core);
    if stripped.contains(['x', 'X']) {
        return None; // hex float — out of scope
    }
    let has_dot = stripped.contains('.');
    let has_exp = stripped.contains(['e', 'E']);
    if !has_dot && !has_exp {
        return None; // an integer (already tried) or a bare identifier
    }
    // Validate it parses as an f64 (rejects `1.2.3`, `1e`, stray chars, …).
    let sign = if s.starts_with('-') { "-" } else { "" };
    let candidate = format!("{sign}{stripped}");
    candidate.parse::<f64>().ok()?;
    Some(candidate)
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
    fn keeps_int_string_and_float_object_like_defines() {
        let header = "#define __STDC__ 1\n#define WIDTH 10\n#define NAME \"hi\"\n\
                      #define MAX(a,b) ((a)>(b)?(a):(b))\n#define HEX 0x1F\n\
                      #define NEG -3\n#define OCT 0777\n#define EXPR (1+2)\n\
                      #define PI 3.14159\n#define SCALE 1.5e-3\n#define VER \"1.2.0\"\n\
                      #define CONCAT \"a\" \"b\"\n#define BIG 2.0f\n";
        let baseline = "#define __STDC__ 1\n";
        let mut got = parse_defines(header, baseline);
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(
            got,
            vec![
                Define {
                    name: "BIG".into(),
                    value: DefineValue::Float("2.0".into())
                },
                Define {
                    name: "HEX".into(),
                    value: DefineValue::Int(31)
                },
                Define {
                    name: "NAME".into(),
                    value: DefineValue::Str("\"hi\"".into())
                },
                Define {
                    name: "NEG".into(),
                    value: DefineValue::Int(-3)
                },
                Define {
                    name: "OCT".into(),
                    value: DefineValue::Int(0o777)
                },
                Define {
                    name: "PI".into(),
                    value: DefineValue::Float("3.14159".into())
                },
                Define {
                    name: "SCALE".into(),
                    value: DefineValue::Float("1.5e-3".into())
                },
                Define {
                    name: "VER".into(),
                    value: DefineValue::Str("\"1.2.0\"".into())
                },
                Define {
                    name: "WIDTH".into(),
                    value: DefineValue::Int(10)
                },
            ],
            "int/string/float literals kept; function-like, expression, \
             concatenated-string, and baseline macros all dropped"
        );
    }

    #[test]
    fn str_literal_forms() {
        assert_eq!(parse_str_literal("\"hi\""), Some("\"hi\"".into()));
        assert_eq!(
            parse_str_literal("\"with \\\"quote\\\"\""),
            Some("\"with \\\"quote\\\"\"".into())
        );
        // Not single literals / unsupported.
        assert_eq!(parse_str_literal("\"a\" \"b\""), None); // concatenation
        assert_eq!(parse_str_literal("L\"wide\""), None); // encoding prefix
        assert_eq!(parse_str_literal("\"a\" x"), None); // trailing token
        assert_eq!(parse_str_literal("notquoted"), None);
    }

    #[test]
    fn float_literal_forms() {
        assert_eq!(parse_float_literal("3.14159"), Some("3.14159".into()));
        assert_eq!(parse_float_literal("1.5e-3"), Some("1.5e-3".into()));
        assert_eq!(parse_float_literal(".5"), Some(".5".into()));
        assert_eq!(parse_float_literal("2."), Some("2.".into()));
        assert_eq!(parse_float_literal("6.022e23"), Some("6.022e23".into()));
        assert_eq!(parse_float_literal("2.0f"), Some("2.0".into()));
        assert_eq!(parse_float_literal("-1.5"), Some("-1.5".into()));
        // Not floats.
        assert_eq!(parse_float_literal("10"), None); // integer
        assert_eq!(parse_float_literal("0x1p4"), None); // hex float, out of scope
        assert_eq!(parse_float_literal("1.0 + 2.0"), None); // expression
        assert_eq!(parse_float_literal("scale"), None); // identifier with 'e'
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
