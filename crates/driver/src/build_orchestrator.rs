//! The executable-`build.zap` orchestrator (FFI-7a-2, #2324; RFC #2321).
//!
//! When the package being built declares `build = "<script>.zap"` in its
//! manifest, the compiler runs that script — confined by the build-time sandbox
//! (#2323), in the hidden [`crate::build_worker`] subprocess — and folds the
//! native link inputs it declares into the link (as a [`LinkInputs`] the backend
//! merges with the static `link:` block, #2322).
//!
//! The script is **compute-only**: it never spawns the toolchain. This
//! orchestrator is the out-of-sandbox half of the protocol — it runs
//! `pkg-config` itself and hands results back to the (re-run) script through a
//! filesystem channel:
//!
//! * spawn `zap build-worker`, capture its `@@ZAPBUILD@@` lines from stdout;
//! * for each `PROBE <name>`, run `pkg-config` (unconfined) and drop
//!   `<probe_dir>/<name>.{cflags,libs}` so the next pass's `probe_pkg_config`
//!   can read them (`fs.lines`);
//! * re-run to a fixpoint (a script that only *declares* probes settles in one
//!   pass; one that *branches* on a probe result converges as results appear),
//!   bounded by [`MAX_PASSES`].
//!
//! **First-party only (v1).** The root package's own script runs; a *dependency*
//! that declares `build` fails the build, because running a dependency's script
//! needs the #2325 trust model, which is not in yet. This is the fail-closed
//! stance the sandbox design mandates: never run untrusted build code
//! unconfined or un-vetted.

use std::path::{Path, PathBuf};
use std::process::Command;

use zapc_codegen::LinkInputs;
use zapc_pkg::manifest::Manifest;

/// The sentinel every `BuildCtx` directive line starts with (see
/// `stdlib_zap/buildkit.zap`). A worker stdout line that does not start with it
/// (e.g. `cc` deprecation noise from engine init) is ignored.
const SENTINEL: &str = "@@ZAPBUILD@@";

/// The fixpoint cap: a build script is re-run at most this many times as
/// pkg-config results become available. A script whose probe set stops growing
/// settles well before this; the cap only bounds a pathological script.
const MAX_PASSES: usize = 8;

/// The outcome of parsing one worker pass's stdout.
#[derive(Default)]
struct Pass {
    system: Vec<String>,
    archives: Vec<String>,
    sources: Vec<String>,
    cflags: Vec<String>,
    generated: Vec<String>,
    probes: Vec<String>,
    /// The message of an `ERROR` line, if the script raised.
    error: Option<String>,
}

/// Run the executable `build.zap` of the package that contains `entry_file`, if
/// it declares one, returning the native link inputs it produced. Returns an
/// empty [`LinkInputs`] when there is no package or no `build` key. `debug`
/// selects the `profile` string handed to the script.
pub fn run_for_entry(entry_file: &str, debug: bool) -> Result<LinkInputs, String> {
    let Some(root) = package_root(Path::new(entry_file)) else {
        // Not inside a package (a bare `zap build file.zap`): no build script.
        return Ok(LinkInputs::default());
    };

    // A dependency that needs a build script is refused until the #2325 trust
    // model lands — fail-closed, before running anything.
    refuse_dependency_build_scripts(&root)?;

    let manifest = read_manifest(&root)?;
    let Some(script_rel) = manifest
        .package
        .build_script()
        .map_err(|e| format!("zap.toml: invalid `build` key: {e}"))?
    else {
        return Ok(LinkInputs::default());
    };
    let script = root.join(&script_rel);
    if !script.is_file() {
        return Err(format!(
            "zap.toml `build = {:?}` names a script that does not exist: {}",
            script_rel.display(),
            script.display()
        ));
    }

    let build_dir = root.join(".zap-build");
    let out_dir = build_dir.join("out");
    let probe_dir = build_dir.join("probes");
    // A fresh probe dir each build, so a stale pkg-config result never lingers.
    let _ = std::fs::remove_dir_all(&probe_dir);
    for d in [&out_dir, &probe_dir] {
        std::fs::create_dir_all(d)
            .map_err(|e| format!("cannot create build dir {}: {e}", d.display()))?;
    }

    let os = std::env::consts::OS.to_string();
    let arch = std::env::consts::ARCH.to_string();
    let profile = if debug { "debug" } else { "release" }.to_string();

    // Fixpoint: re-run until the probe set stops growing (or the cap is hit).
    let mut probed: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut last = Pass::default();
    for pass in 0..MAX_PASSES {
        last = run_once(&script, &root, &out_dir, &probe_dir, &os, &arch, &profile)?;
        if let Some(msg) = &last.error {
            return Err(format!("build script `{}`: {msg}", script_rel.display()));
        }
        // Resolve any newly-requested probe out-of-sandbox and drop its result
        // files for the next pass to read.
        let mut grew = false;
        for name in &last.probes {
            if probed.insert(name.clone()) {
                write_probe_result(&probe_dir, name)?;
                grew = true;
            }
        }
        if !grew {
            break;
        }
        if pass == MAX_PASSES - 1 {
            return Err(format!(
                "build script `{}` did not converge after {MAX_PASSES} passes \
                 (its pkg-config probe set keeps growing)",
                script_rel.display()
            ));
        }
    }

    directives_to_link_inputs(last, &root, &out_dir)
}

/// Run the build worker once and parse its stdout into a [`Pass`].
fn run_once(
    script: &Path,
    pkg_dir: &Path,
    out_dir: &Path,
    probe_dir: &Path,
    os: &str,
    arch: &str,
    profile: &str,
) -> Result<Pass, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("cannot locate the zap compiler to run the build worker: {e}"))?;
    let output = Command::new(exe)
        .arg("build-worker")
        .arg("--script")
        .arg(script)
        .arg("--pkg-dir")
        .arg(pkg_dir)
        .arg("--out-dir")
        .arg(out_dir)
        .arg("--probe-dir")
        .arg(probe_dir)
        .arg("--os")
        .arg(os)
        .arg("--arch")
        .arg(arch)
        .arg("--profile")
        .arg(profile)
        .output()
        .map_err(|e| format!("failed to spawn the build worker: {e}"))?;

    if !output.status.success() {
        // A clean script error is reported via an ERROR line with exit 0; a
        // non-zero exit is a worker/sandbox failure, so surface its stderr.
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .find(|l| l.contains("build-worker:"))
            .unwrap_or_else(|| stderr.trim());
        return Err(format!("the build worker failed: {detail}"));
    }

    Ok(parse_pass(&String::from_utf8_lossy(&output.stdout)))
}

/// Parse `@@ZAPBUILD@@ <TAG> <payload>` lines; ignore everything else.
fn parse_pass(stdout: &str) -> Pass {
    let mut p = Pass::default();
    for line in stdout.lines() {
        let Some(rest) = line.strip_prefix(SENTINEL) else {
            continue;
        };
        let rest = rest.trim_start();
        let (tag, payload) = match rest.split_once(' ') {
            Some((t, v)) => (t, v.to_string()),
            None => (rest, String::new()),
        };
        match tag {
            "SYSTEM" => p.system.push(payload),
            "ARCHIVE" => p.archives.push(payload),
            "SOURCE" => p.sources.push(payload),
            "CFLAG" => p.cflags.push(payload),
            "GENSOURCE" => p.generated.push(payload),
            "PROBE" => p.probes.push(payload),
            "ERROR" => p.error = Some(payload),
            _ => {} // An unknown tag from a newer script: ignore forward-compatibly.
        }
    }
    p
}

/// Turn a settled [`Pass`] into validated [`LinkInputs`]. Every path is resolved
/// and bounded (vendored `source`/`static` within the package tree, generated C
/// within the output dir) so an orchestrator-produced input is as trustworthy as
/// a modlink-validated static `link:` directive; cflags are bounded to `-I`/`-D`
/// as pkg-config tokens are.
fn directives_to_link_inputs(p: Pass, root: &Path, out_dir: &Path) -> Result<LinkInputs, String> {
    let mut li = LinkInputs {
        system: p.system,
        pkg_config: p.probes,
        ..Default::default()
    };

    for raw in &p.cflags {
        if is_bounded_cflag(raw) {
            li.cflags.push(raw.clone());
        } else {
            return Err(format!(
                "build script: refusing cflag {raw:?} — only `-I<dir>` and `-D<name>[=val]` \
                 are allowed (as for pkg-config tokens)"
            ));
        }
    }
    for raw in &p.archives {
        li.archives.push(resolve_in(root, raw, "static archive")?);
    }
    for raw in &p.sources {
        li.sources.push(resolve_in(root, raw, "C source")?);
    }
    for rel in &p.generated {
        li.sources.push(resolve_generated(out_dir, rel)?);
    }
    Ok(li)
}

/// Resolve `raw` (absolute, or relative to `root`) and require it to exist
/// inside the package tree — a first-party script cannot name a file outside its
/// own package to compile/link.
fn resolve_in(root: &Path, raw: &str, what: &str) -> Result<PathBuf, String> {
    let joined = {
        let p = Path::new(raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        }
    };
    let canon = joined
        .canonicalize()
        .map_err(|e| format!("build script: {what} {raw:?} does not exist: {e}"))?;
    let root_canon = root
        .canonicalize()
        .map_err(|e| format!("cannot canonicalize package root {}: {e}", root.display()))?;
    if !canon.starts_with(&root_canon) {
        return Err(format!(
            "build script: refusing {what} {raw:?} — it resolves outside the package tree ({})",
            canon.display()
        ));
    }
    Ok(canon)
}

/// Resolve a generated C path (relative to the output dir) and require it to
/// exist inside that dir — the script wrote it there via `generated_source`.
fn resolve_generated(out_dir: &Path, rel: &str) -> Result<PathBuf, String> {
    let joined = out_dir.join(rel);
    let canon = joined.canonicalize().map_err(|e| {
        format!("build script: generated source {rel:?} was not written to the output dir: {e}")
    })?;
    let out_canon = out_dir
        .canonicalize()
        .map_err(|e| format!("cannot canonicalize output dir {}: {e}", out_dir.display()))?;
    if !canon.starts_with(&out_canon) {
        return Err(format!(
            "build script: refusing generated source {rel:?} — it resolves outside the output dir"
        ));
    }
    Ok(canon)
}

/// `true` for a bounded `-I<dir>` / `-D<name>[=val]` flag (a non-empty value
/// after the two-char prefix), matching the pkg-config `--cflags` token rule.
fn is_bounded_cflag(tok: &str) -> bool {
    (tok.starts_with("-I") || tok.starts_with("-D")) && tok.len() > 2
}

/// Probe pkg-config for `name` out-of-sandbox and write its validated cflags and
/// libs (one per line) into `<probe_dir>/<name>.{cflags,libs}` for the next
/// pass's `probe_pkg_config` to read.
fn write_probe_result(probe_dir: &Path, name: &str) -> Result<(), String> {
    if !is_pkg_config_name(name) {
        return Err(format!(
            "build script: refusing pkg-config probe {name:?} — not a bare module name"
        ));
    }
    let (cflags, libs) = zapc_codegen::run_pkg_config_probe("pkg_config", name, false)?;
    std::fs::write(
        probe_dir.join(format!("{name}.cflags")),
        join_lines(&cflags),
    )
    .map_err(|e| format!("cannot write probe result for {name:?}: {e}"))?;
    std::fs::write(probe_dir.join(format!("{name}.libs")), join_lines(&libs))
        .map_err(|e| format!("cannot write probe result for {name:?}: {e}"))?;
    Ok(())
}

fn join_lines(v: &[String]) -> String {
    let mut s = v.join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    s
}

/// A conservative pkg-config module name: letters, digits, and `._+-` (the
/// characters real `.pc` names use). Keeps a probe name from being anything odd.
fn is_pkg_config_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

/// The nearest ancestor of `entry` (inclusive of its own directory) that holds a
/// `zap.toml`, or `None` if the entry is not inside a package.
fn package_root(entry: &Path) -> Option<PathBuf> {
    let start = entry.parent()?;
    let mut dir = start
        .canonicalize()
        .ok()
        .or_else(|| Some(start.to_path_buf()))?;
    loop {
        if dir.join("zap.toml").is_file() {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn read_manifest(root: &Path) -> Result<Manifest, String> {
    let path = root.join("zap.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Manifest::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Fail the build if any resolved dependency declares a `build` key: running a
/// dependency's build script needs the #2325 trust model (not yet in), so until
/// then we refuse rather than silently skip it (which would mis-link) or run it
/// (which would be unvetted). First-party root scripts are unaffected.
fn refuse_dependency_build_scripts(root: &Path) -> Result<(), String> {
    let pkg_dir = zapc_pkg::zenv::pkg_dir(root);
    let Ok(entries) = std::fs::read_dir(&pkg_dir) else {
        return Ok(()); // No materialized dependencies.
    };
    for entry in entries.flatten() {
        let dep = entry.path();
        let toml = dep.join("zap.toml");
        if !toml.is_file() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&toml) else {
            continue;
        };
        let Ok(m) = Manifest::parse(&text) else {
            continue;
        };
        if matches!(m.package.build_script(), Ok(Some(_))) {
            let dep_name = dep
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("<dependency>");
            return Err(format!(
                "dependency `{dep_name}` declares a `build` script, which cannot be run yet: \
                 running a dependency's build script needs the trust model tracked by \
                 zaplang-io/zap#2325. Only the root package's build script runs for now."
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_pass_buckets_tags_and_ignores_noise() {
        let out = "\
cc: warning: something deprecated\n\
@@ZAPBUILD@@ SYSTEM z\n\
@@ZAPBUILD@@ CFLAG -I/usr/include/foo\n\
@@ZAPBUILD@@ SOURCE src/helper.c\n\
@@ZAPBUILD@@ GENSOURCE gen.c\n\
@@ZAPBUILD@@ PROBE zlib\n\
some other line\n";
        let p = parse_pass(out);
        assert_eq!(p.system, vec!["z"]);
        assert_eq!(p.cflags, vec!["-I/usr/include/foo"]);
        assert_eq!(p.sources, vec!["src/helper.c"]);
        assert_eq!(p.generated, vec!["gen.c"]);
        assert_eq!(p.probes, vec!["zlib"]);
        assert!(p.error.is_none());
    }

    #[test]
    fn parse_pass_captures_error_with_spaces() {
        let p = parse_pass("@@ZAPBUILD@@ ERROR fs.write_file: Permission denied: /x\n");
        assert_eq!(
            p.error.as_deref(),
            Some("fs.write_file: Permission denied: /x")
        );
    }

    #[test]
    fn bounded_cflags_only() {
        assert!(is_bounded_cflag("-I/usr/include"));
        assert!(is_bounded_cflag("-DHAVE_X=1"));
        assert!(!is_bounded_cflag("-I")); // empty value
        assert!(!is_bounded_cflag("-O2")); // not a cflag we allow
        assert!(!is_bounded_cflag("-Wl,-rpath")); // not -I/-D
    }

    #[test]
    fn pkg_config_name_is_conservative() {
        assert!(is_pkg_config_name("zlib"));
        assert!(is_pkg_config_name("python3-embed"));
        assert!(is_pkg_config_name("gtk+-3.0"));
        assert!(!is_pkg_config_name(""));
        assert!(!is_pkg_config_name("a b"));
        assert!(!is_pkg_config_name("a;rm -rf"));
        assert!(!is_pkg_config_name("$(x)"));
    }

    #[test]
    fn join_lines_trailing_newline_or_empty() {
        assert_eq!(join_lines(&[]), "");
        assert_eq!(
            join_lines(&["-lz".to_string(), "-lm".to_string()]),
            "-lz\n-lm\n"
        );
    }
}
