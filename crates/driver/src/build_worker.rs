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
    let fe = crate::front_end_reports(&harness_path.to_string_lossy(), &target);
    let _ = std::fs::remove_file(&harness_path);

    let (merged, types, warnings) = match fe {
        Ok(x) => x,
        Err(reports) => {
            crate::report(reports);
            return ExitCode::from(1);
        }
    };
    // Surface any non-fatal diagnostics from the script, then proceed.
    if !warnings.is_empty() {
        crate::report_warnings(warnings);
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
            eprintln!("zap build-worker: compiling the build script failed: {e}");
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
