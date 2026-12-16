//! `fs` module — sema facet (ticket #97, D-0056).

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, expect_argc_range, expect_typed_args, ModuleCheck};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "fs", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // `_rmtree_quiet` / `_unlink_quiet` back the prelude `TempFile` /
    // `TemporaryDirectory` cleanup and are prelude-only (#2483): outside a
    // compiler-internal body fall through to `None` ("module 'fs' has no
    // function '…'"). `_path_parts` / `_purepath_norm` stay callable: the bundled
    // pure-Zap `pathlib` module (checked as ordinary user code) calls them, and
    // they are pure `str` -> `str` / `list[str]` functions with no handle.
    if method.starts_with('_')
        && !matches!(method, "_path_parts" | "_purepath_norm")
        && !checker.in_internal_fn
    {
        return None;
    }
    Some(match method {
        // fs.read_file(path, *, encoding, errors, newline) -> str (#2033, #2433):
        // the whole file decoded as text through the shared io decode path —
        // universal-newline translation (newline=None) by default, the
        // encoding/errors/newline keywords, and UTF-8 validation (invalid input
        // under the strict default raises UnicodeDecodeError ⊂ ValueError, so a
        // pre-existing `except ValueError` still catches it). The binder fills the
        // keyword-only optionals, so the checker always sees 1..=4 args.
        "read_file" => {
            // path + keyword-only encoding/errors/newline, all str; 1 required.
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                1,
                &[Ty::Str, Ty::Str, Ty::Str, Ty::Str],
                span,
            );
            Ty::Str
        }
        // fs.write_file(path, data) -> int64 (#2033): the number of bytes written
        // (Python `Path.write_text`/`write_bytes` return the count). A close error
        // is surfaced as OSError and the descriptor is not leaked on a write error.
        "write_file" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Int64
        }
        "exists" | "is_dir" | "is_file" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Bool
        }
        "size" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Int64
        }
        "listdir" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::List(Box::new(Ty::Str))
        }
        // fs.lines(path) -> list[str] (#969, D-0212): whole-file read split into
        // lines with the terminators stripped. Convenience for in-memory files;
        // stream larger inputs with io.reader + io.readline.
        "lines" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::List(Box::new(Ty::Str))
        }
        // fs.open_reader(path) -> LineReader (#1031, D-0223): open `path` for
        // reading and wrap it in the prelude `LineReader`, so `for line in
        // fs.open_reader(path)` streams the file a line at a time (lines keep
        // their trailing newline) via the D-0048 iterator protocol.
        "open_reader" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Named("LineReader".to_string(), vec![])
        }
        // Directory traversal (#1032, D-0224).
        // fs.scandir(path) -> list[DirEntry]: one directory level, each entry a
        // prelude `DirEntry` (name + is_dir/is_file) typed from readdir d_type.
        "scandir" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::List(Box::new(Ty::Named("DirEntry".to_string(), vec![])))
        }
        // fs.walk(root) -> list[(dirpath, dirs, files)]: os.walk-shaped, top-down,
        // `for (dirpath, dirs, files) in fs.walk(root)`. dirs/files are the
        // entry names at `dirpath` (sorted); the whole tree is materialised.
        "walk" => {
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                1,
                &[Ty::Str, Ty::Bool, Ty::Bool],
                span,
            );
            walk_type()
        }
        // fs.copytree(src, dst, symlinks=False, ignore_dangling_symlinks=False,
        // dirs_exist_ok=False) -> str (the destination path) — recursive directory
        // copy (shutil.copytree, #2021). A file source raises NotADirectoryError;
        // missing parents of dst are created; an existing dst raises
        // FileExistsError unless dirs_exist_ok. The callable `ignore` /
        // `copy_function` keywords of CPython are not provided (recorded in
        // docs/PYTHON_DIFFERENCES.md); data-safety fixes are #2016, metadata #2018.
        "copytree" => {
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                2,
                &[Ty::Str, Ty::Str, Ty::Bool, Ty::Bool, Ty::Bool],
                span,
            );
            Ty::Str
        }
        // Path matching (#1033, D-0216; code-point rewrite #2025).
        // fs.fnmatch(name, pattern) -> bool: shell-glob string match (whole name,
        // one code point per `?`/class, bounded time). fs.fnmatchcase is the
        // case-sensitive form (identical on Zap's single-separator POSIX model).
        "fnmatch" | "fnmatchcase" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Bool
        }
        // fs.filter(names, pattern) -> list[str]: the matching sublist of `names`
        // (CPython fnmatch.filter; input order preserved).
        "filter" => {
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                2,
                &[Ty::List(Box::new(Ty::Str)), Ty::Str],
                span,
            );
            Ty::List(Box::new(Ty::Str))
        }
        // fs.translate(pattern) -> str: the equivalent PCRE-style regex, anchored
        // to a full match (CPython fnmatch.translate). Informational — Zap's `=~`
        // takes a regex literal, not a string (see PYTHON_DIFFERENCES).
        "translate" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Str
        }
        // fs.glob(pattern, root_dir=".", include_hidden=False) -> list[str]
        // (#2027): matching paths relative to `root_dir`, sorted. The argument
        // order follows CPython `glob.glob`. `recursive` is implicit (`**` always
        // spans directories). Literal `.`/`..` segments resolve, a trailing `/`
        // matches directories only, and an absolute pattern returns absolute
        // paths. Symlinked directories are followed (cycle-safe).
        "glob" => {
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                1,
                &[Ty::Str, Ty::Str, Ty::Bool],
                span,
            );
            Ty::List(Box::new(Ty::Str))
        }
        // fs.escape(pathname) -> str: escape `glob` metacharacters (CPython
        // glob.escape), so the result matches `pathname` literally.
        "escape" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Str
        }
        // fs.mkdtemp([prefix, suffix, dir]) -> str (#2035): create a uniquely-named
        // temp DIRECTORY and return its ABSOLUTE path (Python `tempfile.mkdtemp`).
        // All three are optional trailing str kwargs — prefix defaults "tmp",
        // suffix "", dir => the platform temp dir. (prefix/suffix/dir order matches
        // the sibling `mkstemp`; Python's positional order is suffix/prefix/dir —
        // a kwarg-only divergence recorded in docs/PYTHON_DIFFERENCES.md.)
        "mkdtemp" => {
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                0,
                &[Ty::Str, Ty::Str, Ty::Str],
                span,
            );
            Ty::Str
        }
        // fs.temp_dir([prefix, suffix, dir]) -> TemporaryDirectory (#2035): a
        // context-managed temp directory (Python `tempfile.TemporaryDirectory`).
        // Builds on `mkdtemp`; the returned prelude `TemporaryDirectory` has a
        // public on-disk `name`, an idempotent `cleanup()`, and `with` support
        // that removes the whole tree on scope exit (even on unwind), without
        // following a symlink out of the tree. `with fs.temp_dir() as d:` binds
        // `d` to the path string (Python parity). Same optional prefix/suffix/dir.
        "temp_dir" => {
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                0,
                &[Ty::Str, Ty::Str, Ty::Str],
                span,
            );
            Ty::Named("TemporaryDirectory".to_string(), vec![])
        }
        // fs.which(cmd, mode=os.F_OK|os.X_OK, path="") -> ?str (#2034): the full
        // path of the first executable named `cmd`, or None when not found
        // (Python `shutil.which`). Honours PATH (the `path` argument, else $PATH),
        // the executable bit via `mode`, a `cmd` that contains a separator (tested
        // directly), and PATHEXT on Windows. The NULL-returning runtime is wrapped
        // in the niche `Optional[str]` (NULL <- None), like os.getenv.
        "which" => {
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                1,
                &[Ty::Str, Ty::Int64, Ty::Str],
                span,
            );
            Ty::Optional(Box::new(Ty::Str))
        }
        // fs.disk_usage(path) -> DiskUsage (#2034): total / used / free bytes of
        // the filesystem containing `path` (Python `shutil.disk_usage`). Returns
        // the prelude `DiskUsage` value struct, built from one statvfs snapshot.
        "disk_usage" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Named("DiskUsage".to_string(), vec![])
        }
        // Tempfile (#979, D-0239).
        // fs.mkstemp([prefix, suffix, dir]) -> (fd, path): create a uniquely-named
        // temp file (O_EXCL, no clobber) and return its raw fd and path. All three
        // are optional trailing str kwargs (prefix defaults "tmp", suffix "", dir
        // => the platform temp dir). Python `tempfile.mkstemp` / Go `os.CreateTemp`.
        "mkstemp" => {
            expect_argc_range(checker, "fs", method, args, 0, 3, span);
            Ty::Tuple(vec![Ty::Int64, Ty::Str])
        }
        // fs.gettempdir() -> str: the platform temp directory (Python
        // `tempfile.gettempdir` / Go `os.TempDir`).
        "gettempdir" => {
            expect_argc(checker, "fs", method, args, 0, span);
            Ty::Str
        }
        // fs.write_atomic(path, data) -> unit: write `data` to a sibling temp file
        // then rename it onto `path`, so a half-written file is never visible
        // (write-temp-then-rename). Raises on an I/O error.
        "write_atomic" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Unit
        }
        // fs.temp_file([prefix, suffix, dir, delete]) -> TempFile (#1077): a
        // named temporary file (Python `tempfile.NamedTemporaryFile`). Builds on
        // `mkstemp` (O_EXCL create) + `io.writer` (the `Writer` buffered file
        // object, #1071): the returned prelude `TempFile` has write/flush/close_
        // + `with` auto-close and a public on-disk `name`, and `delete=True` (the
        // default) unlinks the file on close. All four arguments are optional
        // (recommended keyword): prefix defaults "tmp", suffix "", dir => the
        // platform temp dir, delete True.
        // #2434: a 5th optional `binary` (default False) selects the raw-bytes
        // surface (read_bytes/write_bytes) and makes the file readable + seekable
        // (binary read+write), matching NamedTemporaryFile. The text default keeps
        // the D-0242 str `write` for back-compat.
        "temp_file" => {
            expect_argc_range(checker, "fs", method, args, 0, 5, span);
            Ty::Named("TempFile".to_string(), vec![])
        }
        // fs.temporary_file([binary]) -> File (#2434, CPython tempfile.Temporary-
        // File): an UNNAMED auto-deleted temp file (binary read+write by default).
        "temporary_file" => {
            expect_argc_range(checker, "fs", method, args, 0, 1, span);
            Ty::Named("File".to_string(), vec![])
        }
        // pathlib internal helpers (#2030). _purepath_norm(s) is the
        // PurePosixPath lexical normalization (collapse separators, drop '.',
        // keep '..'); _path_parts(s) returns the normalized parts (root first).
        // Internal (leading underscore) — positional, no seam row.
        "_purepath_norm" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Str
        }
        "_path_parts" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::List(Box::new(Ty::Str))
        }
        // fs._unlink_quiet(path) -> unit (#1077): internal delete-on-close helper
        // for the prelude `TempFile.close_`; unlinks `path`, tolerating an
        // already-gone file so a repeated close is a no-op. Not a public surface.
        "_unlink_quiet" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Unit
        }
        // fs._rmtree_quiet(path) -> unit (#2035): internal idempotent tree-removal
        // helper for the prelude `TemporaryDirectory.cleanup`/`__exit__`; removes
        // `path`, tolerating an already-gone root so a repeated cleanup is a no-op.
        // Not a public surface.
        "_rmtree_quiet" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Unit
        }
        // Filesystem gaps (#968, D-0211).
        // Metadata: `stat` returns the prelude `Stat` value struct; `mtime` an int.
        // `stat(path, follow_symlinks=True)` / `lstat(path)` take one snapshot
        // syscall (#1781); the optional bool selects stat vs lstat.
        "stat" => {
            expect_typed_args(checker, "fs", method, args, 1, &[Ty::Str, Ty::Bool], span);
            Ty::Named("Stat".to_string(), vec![])
        }
        "lstat" => {
            expect_typed_args(checker, "fs", method, args, 1, &[Ty::Str], span);
            Ty::Named("Stat".to_string(), vec![])
        }
        "mtime" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Int64
        }
        // Mutation. `rename` is unit-returning; `copy` / `copyfile` / `copy2` /
        // `move` return the DESTINATION path (shutil parity, #2021). When `dst`
        // is an existing directory, `copy` / `copy2` / `move` place the file
        // inside it as `dst/basename(src)`. `copy` preserves permission bits,
        // `copy2` also timestamps (#2018); `copyfile` copies contents only.
        "rename" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Unit
        }
        "move" | "copy" | "copyfile" | "copy2" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Str
        }
        // copymode / copystat (shutil): copy the permission bits (and, for
        // copystat, the access/modification timestamps) of src onto dst.
        "copymode" | "copystat" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Unit
        }
        "makedirs" => {
            expect_typed_args(
                checker,
                "fs",
                method,
                args,
                1,
                &[Ty::Str, Ty::Int64, Ty::Bool],
                span,
            );
            Ty::Unit
        }
        // fs.rmtree(path, ignore_errors=False) -> unit (shutil.rmtree, #2023). A
        // non-directory or a symlink argument raises and removes nothing; the
        // traversal never follows a symlink/junction out of the tree.
        "rmtree" => {
            expect_typed_args(checker, "fs", method, args, 1, &[Ty::Str, Ty::Bool], span);
            Ty::Unit
        }
        // Binary I/O.
        "read_bytes" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Bytes
        }
        // fs.write_bytes(path, data) / fs.append(path, data) -> int64 (#2033): the
        // number of bytes written. Same close-error / no-fd-leak guarantees as
        // write_file.
        "write_bytes" | "append" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Int64
        }
        _ => return None,
    })
}

pub(super) fn walk_type() -> Ty {
    Ty::List(Box::new(Ty::Tuple(vec![
        Ty::Str,
        Ty::List(Box::new(Ty::Str)),
        Ty::List(Box::new(Ty::Str)),
    ])))
}
