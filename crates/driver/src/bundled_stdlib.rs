//! Bundled pure-Zap stdlib modules (Option B, a D-0081 extension).
//!
//! A *bundled* stdlib module is ordinary pure-Zap source that ships **embedded in
//! the compiler** and is resolved by `import <name>` as a built-in — one blessed,
//! version-coherent implementation for the whole ecosystem, with no `zap add` and
//! no dependency-graph fan-in. Unlike the Rust **seam** stdlib modules (`math`,
//! `os`, …, [`zapc_sema::is_builtin_module`]), a bundled module is real Zap: the
//! module linker parses its embedded source and merges it into the program like
//! any other module (with a mangle prefix), so it carries interfaces, generics,
//! and `comptime` reflection — exactly what a seam cannot.
//!
//! The module linker ([`crate::modlink`]) resolves a bundled name to a synthetic
//! path label ([`synthetic_path`]); `load_file` recognizes that label and sources
//! the embedded text ([`source_for_label`]) instead of reading the filesystem.
//!
//! The first bundled module is `serde` (epic #1552) — the serialization
//! foundation, which must be a single blessed version because a large fraction of
//! the package ecosystem depends on it.

/// The embedded source of a bundled pure-Zap stdlib module, by its import name,
/// or `None` if `name` is not a bundled module.
pub fn bundled_source(name: &str) -> Option<&'static str> {
    match name {
        "serde" => Some(include_str!("../stdlib_zap/serde.zap")),
        "buildkit" => Some(include_str!("../stdlib_zap/buildkit.zap")),
        "queue" => Some(include_str!("../stdlib_zap/queue.zap")),
        "pathlib" => Some(include_str!("../stdlib_zap/pathlib.zap")),
        "tarfile" => Some(include_str!("../stdlib_zap/tarfile.zap")),
        "zipfile" => Some(include_str!("../stdlib_zap/zipfile.zap")),
        "shutil" => Some(include_str!("../stdlib_zap/shutil.zap")),
        // #2057: POSIX shell quoting for `process.run_shell` (CPython `shlex`).
        "shlex" => Some(include_str!("../stdlib_zap/shlex.zap")),
        _ => None,
    }
}

/// Whether `name` is a bundled pure-Zap stdlib module.
pub fn is_bundled(name: &str) -> bool {
    bundled_source(name).is_some()
}

/// The synthetic module path a bundled module loads under. Stable and unique, so
/// it serves as both the linker's dedup key and the diagnostic file label. It is
/// never a real filesystem path (it cannot be `canonicalize`d, which is why the
/// linker's `canonical` falls back to the path unchanged).
pub fn synthetic_path(name: &str) -> String {
    format!("<stdlib-zap:{name}>")
}

/// If `label` is a bundled synthetic path (from [`synthetic_path`]), the embedded
/// source it refers to; otherwise `None`.
pub fn source_for_label(label: &str) -> Option<&'static str> {
    let name = label.strip_prefix("<stdlib-zap:")?.strip_suffix('>')?;
    bundled_source(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_is_a_nonempty_bundled_module() {
        assert!(is_bundled("serde"));
        let src = bundled_source("serde").expect("serde source embedded");
        assert!(src.contains("def serialize[T, S: Serializer]"));
        assert!(src.contains("interface Deserializer:"));
    }

    #[test]
    fn buildkit_is_a_nonempty_bundled_module() {
        // `buildkit`, not `build`, so a build script's entry `def build(...)` does
        // not clash with the module name (a module and a value cannot share a
        // name — ZAP3015).
        assert!(is_bundled("buildkit"));
        assert!(!is_bundled("build"));
        let src = bundled_source("buildkit").expect("buildkit source embedded");
        assert!(src.contains("struct BuildCtx:"));
        assert!(src.contains("def probe_pkg_config(self, str name) -> ProbeResult:"));
    }

    #[test]
    fn pathlib_is_a_nonempty_bundled_module() {
        // `pathlib` (zaplang-io/zap#2030 / #2032): the PurePath object path type
        // plus its `Path` / `cwd` / `home` constructors.
        assert!(is_bundled("pathlib"));
        let src = bundled_source("pathlib").expect("pathlib source embedded");
        assert!(src.contains("value struct PurePath:"));
        assert!(src.contains("def Path(str s) -> PurePath:"));
        assert!(src.contains("def __truediv__(self, str other) -> PurePath:"));
    }

    #[test]
    fn tarfile_is_a_nonempty_bundled_module() {
        // `tarfile` (zaplang-io/zap#2439): the ustar read/write container plus
        // its `open` constructor and the `TarInfo` member type.
        assert!(is_bundled("tarfile"));
        let src = bundled_source("tarfile").expect("tarfile source embedded");
        assert!(src.contains("struct TarFile:"));
        assert!(src.contains("struct TarInfo:"));
        assert!(src.contains("def open(str name, str mode"));
        // `close` is a Zap keyword, so the method is `close_` (not `close`).
        assert!(src.contains("def close_(self):"));
    }

    #[test]
    fn shlex_is_a_nonempty_bundled_module() {
        // `shlex` (zaplang-io/zap#2057): CPython's quote / split / join.
        assert!(is_bundled("shlex"));
        let src = bundled_source("shlex").expect("shlex source embedded");
        assert!(src.contains("def quote(str s) -> str:"));
        assert!(src.contains("def join(list[str] split_command) -> str:"));
        assert!(src
            .contains("def split(str s, bool comments = False, bool posix = True) -> list[str]:"));
        assert!(!is_bundled("subprocess"), "subprocess is spelled `process`");
    }

    #[test]
    fn zipfile_is_a_nonempty_bundled_module() {
        // `zipfile` (zaplang-io/zap#2440): STORE + DEFLATE read/write with the
        // `ZipFile` handle and `ZipInfo` member type.
        assert!(is_bundled("zipfile"));
        let src = bundled_source("zipfile").expect("zipfile source embedded");
        assert!(src.contains("struct ZipFile:"));
        assert!(src.contains("struct ZipInfo:"));
        assert!(src.contains("const int64 STORED = 0"));
        assert!(src.contains("const int64 DEFLATED = 8"));
    }

    #[test]
    fn shutil_is_a_nonempty_bundled_module() {
        // `shutil` (zaplang-io/zap#2432): the archive orchestration over
        // `tarfile` + `zipfile`, matching CPython's `shutil.make_archive`.
        assert!(is_bundled("shutil"));
        let src = bundled_source("shutil").expect("shutil source embedded");
        assert!(src.contains("def make_archive("));
        assert!(src.contains("def unpack_archive(str filename"));
        assert!(src.contains("def get_archive_formats() -> list[(str, str)]:"));
        assert!(src.contains("def get_unpack_formats() -> list[(str, str)]:"));
    }

    #[test]
    fn unknown_names_are_not_bundled() {
        assert!(!is_bundled("math"));
        assert!(!is_bundled("definitely_not_a_module"));
        assert!(bundled_source("nope").is_none());
    }

    #[test]
    fn synthetic_path_round_trips_to_its_source() {
        let label = synthetic_path("serde");
        assert_eq!(label, "<stdlib-zap:serde>");
        assert!(source_for_label(&label).is_some());
        assert!(source_for_label("/some/real/path.zap").is_none());
        assert!(source_for_label("<stdlib-zap:nope>").is_none());
    }
}
