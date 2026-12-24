//! `zap build-worker` — the hidden worker that runs a package's compute-only
//! build script confined by the build-time sandbox (FFI-7a-2, #2324; RFC #2321).
//!
//! The parent compiler (the build orchestrator) spawns this verb once per
//! fixpoint pass. The worker:
//!
//! 1. reads the user's build script and wraps it in a harness that constructs a
//!    `buildkit.BuildCtx` (embedding the target/paths as string literals) and
//!    calls the script's `build` entry;
//! 2. front-ends that harness — module-link (`import buildkit` resolves to the
//!    bundled module), decorator-desugar, type-check — into one merged module,
//!    and JIT-**compiles** its entry. All of this is the trusted compiler's own
//!    work, done *unconfined* (JIT compilation runs in-process and may read the
//!    host — CPU features, executable pages);
//! 3. **then** confines the process with the build-time sandbox (#2323: no exec,
//!    no network, filesystem limited to the package tree + probe dir for reading
//!    and one output dir for writing) and **calls** the compiled entry.
//!
//! Running the script in-process under the JIT (not an AOT `cc` build) is what
//! lets the one confined step execute Zap without the toolchain — the sandbox
//! denies `execve` outright, so there is no `cc` inside it. The script's
//! `BuildCtx` methods print `@@ZAPBUILD@@ <TAG> <payload>` lines on fd 1 that the
//! parent parses back out-of-sandbox; `probe_pkg_config` reads the per-probe
//! result files the parent drops into the probe dir between passes.
//!
//! Needs codegen (the JIT); a no-codegen build provides a refusing stub.

use std::process::ExitCode;

/// A parsed `zap build-worker` invocation. Pure host-safe parsing (no codegen),
/// exercised by the unit tests; the running worker is codegen-gated, and the
/// no-codegen stub refuses before parsing, so this is unused in a plain
/// no-codegen library build.
#[cfg(any(feature = "codegen", test))]
struct Args {
    /// The build script to run (absolute path to the package's `build.zap`).
    script: std::path::PathBuf,
    /// The package root — `BuildCtx.pkg_dir`, a sandbox read-path, and where the
    /// transient harness file is written so the script's relative imports resolve.
    pkg_dir: std::path::PathBuf,
    /// The one writable output directory — `BuildCtx.out_dir` and the sandbox
    /// `write_dir` (generated C lands here).
    out_dir: std::path::PathBuf,
    /// Where the parent drops `<name>.cflags` / `<name>.libs` probe results —
    /// `BuildCtx.probe_dir`, a sandbox read-path.
    probe_dir: std::path::PathBuf,
    /// Extra sandbox read-paths (e.g. dependency source trees). `pkg_dir`,
    /// `probe_dir` and `out_dir` are always readable and need not be listed.
    reads: Vec<std::path::PathBuf>,
    /// `BuildCtx.target_os` / `target_arch` / `profile`, embedded verbatim.
    os: String,
    arch: String,
    profile: String,
}

#[cfg(any(feature = "codegen", test))]
fn parse(args: &[String]) -> Result<Args, String> {
    let mut script: Option<std::path::PathBuf> = None;
    let mut pkg_dir: Option<std::path::PathBuf> = None;
    let mut out_dir: Option<std::path::PathBuf> = None;
    let mut probe_dir: Option<std::path::PathBuf> = None;
    let mut reads: Vec<std::path::PathBuf> = Vec::new();
    let mut os: Option<String> = None;
    let mut arch: Option<String> = None;
    let mut profile: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let need = |i: usize, flag: &str| -> Result<String, String> {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("`{flag}` needs a value"))
        };
        match args[i].as_str() {
            "--script" => script = Some(need(i, "--script")?.into()),
            "--pkg-dir" => pkg_dir = Some(need(i, "--pkg-dir")?.into()),
            "--out-dir" => out_dir = Some(need(i, "--out-dir")?.into()),
            "--probe-dir" => probe_dir = Some(need(i, "--probe-dir")?.into()),
            "--read" => reads.push(need(i, "--read")?.into()),
            "--os" => os = Some(need(i, "--os")?),
            "--arch" => arch = Some(need(i, "--arch")?),
            "--profile" => profile = Some(need(i, "--profile")?),
            other => return Err(format!("unexpected argument `{other}`")),
        }
        i += 2;
    }

    Ok(Args {
        script: script.ok_or("`--script` is required")?,
        pkg_dir: pkg_dir.ok_or("`--pkg-dir` is required")?,
        out_dir: out_dir.ok_or("`--out-dir` is required")?,
        probe_dir: probe_dir.ok_or("`--probe-dir` is required")?,
        reads,
        os: os.ok_or("`--os` is required")?,
        arch: arch.ok_or("`--arch` is required")?,
        profile: profile.ok_or("`--profile` is required")?,
    })
}

/// Render `s` as a Zap double-quoted string literal, escaping the backslash and
/// double-quote (and control characters) so an embedded path can never break
/// out of the harness source.
#[cfg(any(feature = "codegen", test))]
fn zap_str_lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The identifier of the harness entry the worker compiles and calls. Double
/// underscores keep it clear of user names; it calls the script's `build`.
#[cfg(any(feature = "codegen", test))]
const ENTRY: &str = "__zap_build_entry";

/// The sentinel tag the harness prints when the build script raises. The
/// orchestrator turns a line `@@ZAPBUILD@@ ERROR <msg>` into a clean build
/// failure. Catching the exception *in Zap*, inside the merged module, reports a
/// script error over the line protocol rather than as a process exit, which is
/// the right shape regardless. (It also used to be load-bearing: before I#2333
/// the in-process JIT aborted when an uncaught exception unwound across the JIT
/// → C boundary for this non-`__repl_entry` entry; that defect is now fixed, so
/// `__zap_build_entry` carries the top-level landing pad like any JIT entry.)
#[cfg(any(feature = "codegen", test))]
pub(crate) const ERROR_TAG: &str = "@@ZAPBUILD@@";

/// Build the harness source: the user's script verbatim, then a `void` entry
/// that constructs the `BuildCtx` from the embedded target/paths and calls the
/// script's `build`, wrapped in a Zap `try/except` so a script error is reported
/// as a tagged line rather than unwinding out of the JIT. The script supplies
/// `import buildkit`.
#[cfg(any(feature = "codegen", test))]
fn harness_source(user_src: &str, a: &Args) -> String {
    format!(
        "{user_src}\n\n\
         def {ENTRY}():\n\
         \x20   auto __ctx = buildkit.BuildCtx({os}, {arch}, {profile}, {pkg}, {out}, {probe})\n\
         \x20   try:\n\
         \x20       build(__ctx)\n\
         \x20   except Exception as __zap_build_err:\n\
         \x20       print({tag}, \"ERROR\", __zap_build_err)\n",
        os = zap_str_lit(&a.os),
        arch = zap_str_lit(&a.arch),
        profile = zap_str_lit(&a.profile),
        pkg = zap_str_lit(&a.pkg_dir.to_string_lossy()),
        out = zap_str_lit(&a.out_dir.to_string_lossy()),
        probe = zap_str_lit(&a.probe_dir.to_string_lossy()),
        tag = zap_str_lit(ERROR_TAG),
    )
}

/// Whether a diagnostic's `file` is the transient harness the worker compiled.
#[cfg(any(feature = "codegen", test))]
fn is_harness(file: &str, harness: &str) -> bool {
    file == harness || std::path::Path::new(file) == std::path::Path::new(harness)
}

/// A span inside the user's script, or `None` for one that reaches into the
/// generated entry appended after it. The harness starts with the script
/// verbatim, so a span that ends within the script's `script_len` bytes is the
/// same byte range in the user's `build.zap`.
#[cfg(any(feature = "codegen", test))]
fn script_span(span: Option<(u32, u32)>, script_len: usize) -> Option<(u32, u32)> {
    span.filter(|&(_, end)| end as usize <= script_len)
}

/// Point the front-end diagnostics of the harness at the user's script
/// (#2610). The harness file is deleted before anything is reported, and its
/// name means nothing to the user, so a diagnostic in it is relabelled to the
/// script and rendered against the script's own source: `build.zap:L:C:` with
/// the source line and caret. A span in the generated entry renders without a
/// location. Diagnostics in other files (an imported module) are unchanged.
#[cfg(any(feature = "codegen", test))]
fn script_reports(
    reports: Vec<crate::Report>,
    harness: &str,
    script: &str,
    script_len: usize,
) -> Vec<crate::Report> {
    reports
        .into_iter()
        .map(|mut r| {
            if is_harness(&r.file, harness) {
                r.file = script.to_string();
                r.span = script_span(r.span, script_len);
            }
            r
        })
        .collect()
}

/// The stderr lines for a build script that type-checked but did not compile
/// (#2608). Lowering diagnostics render like `zap build` renders them
/// ([`crate::format_lower_errors`]): code, location in the user's script,
/// source line and caret, one per error. A span in the generated entry renders
/// without a location. A real backend failure (LLVM, JIT engine) keeps the
/// worker's own `compiling the build script failed:` line.
#[cfg(any(feature = "codegen", test))]
fn build_script_failure_lines(
    e: zapc_ir::BuildError,
    script: &str,
    script_len: usize,
) -> Vec<String> {
    match e {
        zapc_ir::BuildError::Lower(errs) => {
            let errs = errs
                .into_iter()
                .map(|mut e| {
                    e.span = e.span.filter(|s| s.end as usize <= script_len);
                    e
                })
                .collect();
            crate::format_lower_errors(script, errs)
        }
        zapc_ir::BuildError::Backend(msg) => {
            vec![format!(
                "zap build-worker: compiling the build script failed: {msg}"
            )]
        }
    }
}

#[cfg(feature = "codegen")]
pub fn worker_main(args: &[String]) -> ExitCode {
    use zapc_codegen::jit::ReplJit;
    use zapc_syntax::cfg::Target;

    let a = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("zap build-worker: {e}");
            return ExitCode::from(2);
        }
    };

    let user_src = match std::fs::read_to_string(&a.script) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "zap build-worker: cannot read build script {}: {e}",
                a.script.display()
            );
            return ExitCode::from(1);
        }
    };

    // Write the harness beside the script (in the package dir) so the script's
    // own relative imports resolve from the package root. A dotfile keyed on the
    // pid keeps concurrent workers from colliding; it is removed after the merged
    // module is in memory, win or lose.
    let harness_path = a
        .pkg_dir
        .join(format!(".zapbuild-harness-{}.zap", std::process::id()));
    if let Err(e) = std::fs::write(&harness_path, harness_source(&user_src, &a)) {
        eprintln!(
            "zap build-worker: cannot stage build harness in {}: {e}",
            a.pkg_dir.display()
        );
        return ExitCode::from(1);
    }

    // The build runs natively (Phase 1: the build target is the compiler host).
    let target = Target::host();
    let harness_name = harness_path.to_string_lossy().into_owned();
    let fe = crate::front_end_reports(&harness_name, &target);
    let _ = std::fs::remove_file(&harness_path);
    // Diagnostics in the (now deleted) harness are reported against the user's
    // script, which the harness starts with verbatim (#2610).
    let script_name = a.script.to_string_lossy().into_owned();
    let script_len = user_src.len();

    let (merged, types, warnings) = match fe {
        Ok(x) => x,
        Err(reports) => {
            crate::report(script_reports(
                reports,
                &harness_name,
                &script_name,
                script_len,
            ));
            return ExitCode::from(1);
        }
    };
    // Surface any non-fatal diagnostics from the script, then proceed.
    if !warnings.is_empty() {
        crate::report_warnings(script_reports(
            warnings,
            &harness_name,
            &script_name,
            script_len,
        ));
    }

    // Build the JIT engine and compile the entry UNCONFINED: engine init shells
    // out to `cc` to build the runtime, and JIT compilation touches the host.
    let mut jit = match ReplJit::new() {
        Ok(j) => j,
        Err(e) => {
            eprintln!("zap build-worker: JIT engine init failed: {e}");
            return ExitCode::from(1);
        }
    };
    let addr = match jit.compile_entry_with_types(&merged, &types, ENTRY) {
        Ok(a) => a,
        Err(e) => {
            for line in build_script_failure_lines(e, &script_name, script_len) {
                eprintln!("{line}");
            }
            return ExitCode::from(1);
        }
    };

    // Confine THIS process, then run the (now untrusted) build logic. The policy
    // reads the package tree + probe dir + any dependency sources, and writes
    // only the output dir.
    let mut read_paths = vec![a.pkg_dir.clone(), a.probe_dir.clone(), a.out_dir.clone()];
    read_paths.extend(a.reads.iter().cloned());
    let policy = crate::sandbox::Policy {
        read_paths,
        write_dir: a.out_dir.clone(),
    };
    if let Err(e) = crate::sandbox::apply(&policy) {
        eprintln!("zap build-worker: cannot confine the build (sandbox unavailable): {e}");
        return ExitCode::from(1);
    }

    // SAFETY: `addr` is the `void()` `ENTRY` just compiled into `jit`, which is
    // still alive; nothing between here and the call unloads the module.
    match unsafe { jit.call_entry(addr) } {
        Ok(o) => match o.runtime_error {
            None => ExitCode::SUCCESS,
            Some(msg) => {
                eprintln!("zap build-worker: the build script raised: {msg}");
                ExitCode::from(1)
            }
        },
        Err(e) => {
            eprintln!("zap build-worker: running the build script failed: {e}");
            ExitCode::from(1)
        }
    }
}

/// Without codegen the toolchain cannot execute Zap, so the build worker — like
/// `zap run` and the playground — is unavailable.
#[cfg(not(feature = "codegen"))]
pub fn worker_main(_args: &[String]) -> ExitCode {
    eprintln!("zap build-worker: this build has no codegen, so it cannot run a build script");
    eprintln!("(rebuild with --features zapc/llvm, which requires an LLVM toolchain)");
    ExitCode::from(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args_of(pairs: &[(&str, &str)]) -> Vec<String> {
        pairs
            .iter()
            .flat_map(|(k, v)| [k.to_string(), v.to_string()])
            .collect()
    }

    #[test]
    fn parse_requires_all_mandatory_flags() {
        assert!(parse(&args_of(&[("--script", "b.zap")])).is_err());
        let full = args_of(&[
            ("--script", "/p/build.zap"),
            ("--pkg-dir", "/p"),
            ("--out-dir", "/p/.zap-build"),
            ("--probe-dir", "/p/.zap-build/probes"),
            ("--os", "linux"),
            ("--arch", "x86_64"),
            ("--profile", "debug"),
        ]);
        let a = parse(&full).expect("full args parse");
        assert_eq!(a.script, std::path::PathBuf::from("/p/build.zap"));
        assert_eq!(a.os, "linux");
        assert_eq!(a.profile, "debug");
        assert!(a.reads.is_empty());
    }

    #[test]
    fn parse_collects_repeated_reads() {
        let mut v = args_of(&[
            ("--script", "/p/build.zap"),
            ("--pkg-dir", "/p"),
            ("--out-dir", "/o"),
            ("--probe-dir", "/pr"),
            ("--os", "linux"),
            ("--arch", "aarch64"),
            ("--profile", "release"),
        ]);
        v.extend(args_of(&[("--read", "/dep/a"), ("--read", "/dep/b")]));
        let a = parse(&v).expect("parse");
        assert_eq!(
            a.reads,
            vec![
                std::path::PathBuf::from("/dep/a"),
                std::path::PathBuf::from("/dep/b")
            ]
        );
    }

    #[test]
    fn zap_str_lit_escapes_quote_and_backslash() {
        assert_eq!(zap_str_lit("a/b"), "\"a/b\"");
        assert_eq!(zap_str_lit("a\"b"), "\"a\\\"b\"");
        assert_eq!(zap_str_lit("a\\b"), "\"a\\\\b\"");
    }

    #[test]
    fn harness_calls_build_with_a_constructed_ctx() {
        let a = parse(&args_of(&[
            ("--script", "/p/build.zap"),
            ("--pkg-dir", "/p"),
            ("--out-dir", "/o"),
            ("--probe-dir", "/pr"),
            ("--os", "linux"),
            ("--arch", "x86_64"),
            ("--profile", "debug"),
        ]))
        .unwrap();
        let h = harness_source(
            "import buildkit\ndef build(buildkit.BuildCtx ctx):\n    pass\n",
            &a,
        );
        assert!(h.contains("def __zap_build_entry():"));
        assert!(h.contains(
            "buildkit.BuildCtx(\"linux\", \"x86_64\", \"debug\", \"/p\", \"/o\", \"/pr\")"
        ));
        // The call is wrapped in a Zap try/except that reports a script error as
        // a tagged line, so nothing unwinds across the JIT boundary.
        assert!(h.contains("try:\n"));
        assert!(h.contains("build(__ctx)"));
        assert!(h.contains("except Exception as __zap_build_err:"));
        assert!(h.contains("print(\"@@ZAPBUILD@@\", \"ERROR\", __zap_build_err)"));
    }
}

/// Build-script diagnostics name the user's `build.zap`, with its location,
/// never the deleted transient harness (#2610), and lowering diagnostics keep
/// their code (#2608).
#[cfg(test)]
mod diag_tests {
    use super::*;
    use crate::Report;
    use zapc_diag::ErrorCode;
    use zapc_ir::{BuildError, LowerError};
    use zapc_syntax::span::Span;

    const HARNESS: &str = "/p/.zapbuild-harness-42.zap";

    /// What `crate::front_end_reports` returns.
    type FrontEnd =
        Result<(zapc_syntax::ast::Module, zapc_sema::TypeMap, Vec<Report>), Vec<Report>>;

    fn report(file: &str, span: Option<(u32, u32)>) -> Report {
        Report {
            file: file.to_string(),
            code: ErrorCode::ZAP4001,
            message: "m".to_string(),
            span,
        }
    }

    /// A package dir holding `build.zap` with `script`, plus the parsed worker
    /// args for it. Removed on drop.
    struct Pkg {
        dir: std::path::PathBuf,
        args: Args,
    }

    impl Pkg {
        fn new(script: &str) -> Pkg {
            let dir = crate::testutil::unique_temp_path("zap-buildworker-diag", "");
            std::fs::create_dir_all(&dir).unwrap();
            let script_path = dir.join("build.zap");
            std::fs::write(&script_path, script).unwrap();
            let s = |p: &std::path::Path| p.to_string_lossy().into_owned();
            let args = parse(&[
                "--script".into(),
                s(&script_path),
                "--pkg-dir".into(),
                s(&dir),
                "--out-dir".into(),
                s(&dir.join("out")),
                "--probe-dir".into(),
                s(&dir.join("probe")),
                "--os".into(),
                "linux".into(),
                "--arch".into(),
                "x86_64".into(),
                "--profile".into(),
                "debug".into(),
            ])
            .unwrap();
            Pkg { dir, args }
        }

        fn script(&self) -> String {
            self.args.script.to_string_lossy().into_owned()
        }

        /// Front-end the harness exactly as `worker_main` does: write it, link and
        /// type-check it, then delete it before anything is reported.
        fn front_end(&self, script: &str) -> (String, FrontEnd) {
            let harness = self.dir.join(".zapbuild-harness-test.zap");
            std::fs::write(&harness, harness_source(script, &self.args)).unwrap();
            let name = harness.to_string_lossy().into_owned();
            let fe = crate::front_end_reports(&name, &zapc_syntax::cfg::Target::host());
            std::fs::remove_file(&harness).unwrap();
            (name, fe)
        }
    }

    impl Drop for Pkg {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    // ---- relabelling (#2610) ---------------------------------------------

    #[test]
    fn a_harness_diagnostic_is_relabelled_to_the_script_keeping_its_span() {
        let out = script_reports(
            vec![report(HARNESS, Some((3, 7)))],
            HARNESS,
            "/p/build.zap",
            100,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].file, "/p/build.zap");
        assert_eq!(out[0].span, Some((3, 7)));
        assert_eq!(out[0].code, ErrorCode::ZAP4001);
        assert_eq!(out[0].message, "m");
    }

    #[test]
    fn a_span_ending_exactly_at_the_end_of_the_script_is_kept() {
        let out = script_reports(vec![report(HARNESS, Some((90, 100)))], HARNESS, "b", 100);
        assert_eq!(out[0].span, Some((90, 100)));
    }

    #[test]
    fn a_span_in_the_generated_entry_loses_its_location_only() {
        // Starts past the script, or crosses into the generated tail.
        for span in [(150, 160), (100, 101), (95, 120)] {
            let out = script_reports(vec![report(HARNESS, Some(span))], HARNESS, "b", 100);
            assert_eq!(out[0].file, "b", "{span:?}");
            assert_eq!(out[0].span, None, "{span:?}");
        }
    }

    #[test]
    fn a_spanless_harness_diagnostic_is_relabelled() {
        let out = script_reports(vec![report(HARNESS, None)], HARNESS, "b", 100);
        assert_eq!(out[0].file, "b");
        assert_eq!(out[0].span, None);
    }

    #[test]
    fn a_diagnostic_in_another_file_is_untouched() {
        let out = script_reports(
            vec![report("/p/helpers.zap", Some((150, 160)))],
            HARNESS,
            "/p/build.zap",
            100,
        );
        assert_eq!(out[0].file, "/p/helpers.zap");
        assert_eq!(out[0].span, Some((150, 160)));
    }

    #[test]
    fn harness_match_is_by_path_not_just_bytes() {
        assert!(is_harness(HARNESS, HARNESS));
        assert!(is_harness("/p//.zapbuild-harness-42.zap", HARNESS));
        assert!(!is_harness("/p/build.zap", HARNESS));
        assert!(!is_harness("/q/.zapbuild-harness-42.zap", HARNESS));
    }

    #[test]
    fn several_diagnostics_keep_their_order() {
        let out = script_reports(
            vec![
                report(HARNESS, Some((1, 2))),
                report("/p/other.zap", Some((1, 2))),
                report(HARNESS, Some((500, 501))),
            ],
            HARNESS,
            "b",
            100,
        );
        let got: Vec<_> = out.iter().map(|r| (r.file.as_str(), r.span)).collect();
        assert_eq!(
            got,
            vec![
                ("b", Some((1, 2))),
                ("/p/other.zap", Some((1, 2))),
                ("b", None)
            ]
        );
    }

    #[test]
    fn a_type_error_in_build_zap_renders_against_the_script_with_a_caret() {
        // End to end through the real front end, with the harness deleted
        // before reporting, exactly as the worker does.
        let script = "import buildkit\ndef build(buildkit.BuildCtx ctx):\n    int64 x = \"nope\"\n";
        let pkg = Pkg::new(script);
        let (harness, fe) = pkg.front_end(script);
        let reports = match fe {
            Err(r) => r,
            Ok(_) => panic!("the script must fail to type-check"),
        };
        let lines = crate::format_reports(script_reports(
            reports,
            &harness,
            &pkg.script(),
            script.len(),
        ));
        assert!(!lines.is_empty());
        let all = lines.join("\n");
        assert!(
            lines[0].starts_with(&format!("{}:3:", pkg.script())),
            "{all}"
        );
        assert!(lines[0].contains(": error[ZAP"), "{all}");
        assert!(lines[0].contains("\n    int64 x = \"nope\"\n"), "{all}");
        assert!(!all.contains(".zapbuild-harness"), "{all}");
    }

    // ---- lowering diagnostics (#2608) ------------------------------------

    fn lower_err(code: ErrorCode, message: &str, span: Option<(u32, u32)>) -> LowerError {
        LowerError {
            code,
            message: message.to_string(),
            derive: None,
            span: span.map(|(start, end)| Span { start, end }),
        }
    }

    #[test]
    fn lowering_errors_render_against_the_script_with_code_and_caret() {
        let script = "import buildkit\ndef build(buildkit.BuildCtx ctx):\n    print(1)\n";
        let pkg = Pkg::new(script);
        // `print(1)` is bytes 54..62 (line 3, column 5).
        let lines = build_script_failure_lines(
            BuildError::Lower(vec![
                lower_err(ErrorCode::ZAP6001, "first", Some((54, 62))),
                lower_err(ErrorCode::ZAP4021, "second", None),
            ]),
            &pkg.script(),
            script.len(),
        );
        assert_eq!(
            lines,
            vec![
                format!(
                    "{}:3:5: error[ZAP6001]: first\n    print(1)\n    ^~~~~~~~",
                    pkg.script()
                ),
                format!("{}: error[ZAP4021]: second", pkg.script()),
            ]
        );
    }

    #[test]
    fn a_lowering_error_in_the_generated_entry_renders_without_a_location() {
        let script = "import buildkit\ndef build(buildkit.BuildCtx ctx):\n    print(1)\n";
        let pkg = Pkg::new(script);
        let len = script.len() as u32;
        let lines = build_script_failure_lines(
            BuildError::Lower(vec![lower_err(
                ErrorCode::ZAP6001,
                "in the entry",
                Some((len + 5, len + 9)),
            )]),
            &pkg.script(),
            script.len(),
        );
        assert_eq!(
            lines,
            vec![format!("{}: error[ZAP6001]: in the entry", pkg.script())]
        );
    }

    #[test]
    fn a_backend_failure_keeps_the_worker_line() {
        // BACKEND: not a diagnostic; the orchestrator picks this line up.
        let lines = build_script_failure_lines(
            BuildError::Backend("failed to add the entry module to the JIT engine".into()),
            "/p/build.zap",
            10,
        );
        assert_eq!(
            lines,
            vec![
                "zap build-worker: compiling the build script failed: failed to add the entry \
                 module to the JIT engine"
                    .to_string()
            ]
        );
    }

    #[test]
    fn polymorphic_recursion_in_build_zap_renders_zap6001_at_the_script() {
        // End to end: the real front end, then the lowering call the JIT makes
        // (no entry source), rendered as the worker renders it.
        let script = "import buildkit\n\
                      def depth[T](T value, int64 n) -> int64:\n    if n == 0:\n        return 0\n    \
                      return 1 + depth[list[T]]([value], n - 1)\n\n\
                      def build(buildkit.BuildCtx ctx):\n    print(depth[int64](1, 3))\n";
        let pkg = Pkg::new(script);
        let (_harness, fe) = pkg.front_end(script);
        let (module, types, _warnings) = match fe {
            Ok(x) => x,
            Err(r) => panic!("front end must pass: {:?}", crate::format_reports(r)),
        };
        let (_zir, errs) =
            zapc_ir::lower_module_opts_with_types_located(&module, false, &types, None);
        assert!(!errs.is_empty(), "the script must fail in lowering");
        let lines =
            build_script_failure_lines(BuildError::Lower(errs), &pkg.script(), script.len());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with(&format!(
                "{}:2:1: error[ZAP6001]: generic specialization limit exceeded for 'depth'",
                pkg.script()
            )),
            "{}",
            lines[0]
        );
        assert!(
            lines[0].contains("\ndef depth[T](T value, int64 n) -> int64:\n^~~"),
            "{}",
            lines[0]
        );
    }
}
