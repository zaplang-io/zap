//! `fs` module — sema facet (ticket #97, D-0056).

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, expect_argc_range, expect_typed_args, ModuleCheck};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "fs", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    Some(match method {
        "read_file" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::Str
        }
        "write_file" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Unit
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
            Ty::Named("LineReader".to_string())
        }
        // Directory traversal (#1032, D-0224).
        // fs.scandir(path) -> list[DirEntry]: one directory level, each entry a
        // prelude `DirEntry` (name + is_dir/is_file) typed from readdir d_type.
        "scandir" => {
            expect_argc(checker, "fs", method, args, 1, span);
            Ty::List(Box::new(Ty::Named("DirEntry".to_string())))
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
        "mkdtemp" => {
            expect_argc(checker, "fs", method, args, 0, span);
            Ty::Str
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
        "temp_file" => {
            expect_argc_range(checker, "fs", method, args, 0, 4, span);
            Ty::Named("TempFile".to_string())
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
        // Filesystem gaps (#968, D-0211).
        // Metadata: `stat` returns the prelude `Stat` value struct; `mtime` an int.
        // `stat(path, follow_symlinks=True)` / `lstat(path)` take one snapshot
        // syscall (#1781); the optional bool selects stat vs lstat.
        "stat" => {
            expect_typed_args(checker, "fs", method, args, 1, &[Ty::Str, Ty::Bool], span);
            Ty::Named("Stat".to_string())
        }
        "lstat" => {
            expect_typed_args(checker, "fs", method, args, 1, &[Ty::Str], span);
            Ty::Named("Stat".to_string())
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
        "write_bytes" | "append" => {
            expect_argc(checker, "fs", method, args, 2, span);
            Ty::Unit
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
