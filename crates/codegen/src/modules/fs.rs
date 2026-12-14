//! `fs` module — runtime-symbol declarations (ticket #97, D-0056).
//!
//! Path-oriented file convenience + metadata: whole-file read/write, existence
//! and type/size queries, and `mkdtemp`. Directory listing reuses the `os`
//! module's `zap_os_listdir`. Booleans flow as `int64`. See `zaprt.c`.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    cg.declare_rt("zap_fs_read_file", &[p.into()], Some(p.into()));
    // #2433: fs.read_file(path, encoding, errors, newline) -> str via the shared
    // io text decode path (universal newlines + encoding/errors).
    cg.declare_rt(
        "zap_fs_read_text",
        &[p.into(), p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    // #2033: write_file returns the byte count (int64), not unit.
    cg.declare_rt("zap_fs_write_file", &[p.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_exists", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_is_dir", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_is_file", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_size", &[p.into()], Some(i.into()));
    // #2035: mkdtemp now takes (prefix, suffix, dir) and returns an absolute path.
    cg.declare_rt(
        "zap_fs_mkdtemp",
        &[p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    // Tempfile (#979, D-0239). mkstemp returns an opaque handle the lowering
    // reads into an (fd, path) tuple via the two getters (the scandir/walk
    // handle pattern); gettempdir -> str; write_atomic -> unit (may raise).
    cg.declare_rt(
        "zap_fs_mkstemp",
        &[p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_fs_mkstemp_fd", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_mkstemp_path", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_gettempdir", &[], Some(p.into()));
    cg.declare_rt("zap_fs_write_atomic", &[p.into(), p.into()], None);
    // temp_file (#1077): delete-on-close helper for the prelude `TempFile`.
    // Unlinks `path`, tolerating an already-gone file so close_ is idempotent;
    // may raise on a real error, so the prelude calls it via a throwing call.
    // The fd is wrapped via `zap_io_writer_new` (declared by the `io` module,
    // whose `declare_rt` always runs before this one) — no redeclaration here.
    cg.declare_rt("zap_fs_unlink_quiet", &[p.into()], None);
    // temp_dir cleanup helper (#2035): idempotent rmtree (tolerates a gone root);
    // may raise on a real error, so the prelude calls it via a throwing call.
    cg.declare_rt("zap_fs_rmtree_quiet", &[p.into()], None);
    // shutil extras (#2034). which(cmd, mode, path) -> str|NULL (None niche);
    // disk_usage builds the `DiskUsage` struct from an opaque handle + 3 getters
    // (the Stat `*_open` pattern); the open call is the throwing/validating gate.
    cg.declare_rt(
        "zap_fs_which",
        &[p.into(), i.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_fs_disk_usage_open", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_disk_usage_total", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_disk_usage_used", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_disk_usage_free", &[p.into()], Some(i.into()));
    // pathlib internal helpers (#2030): PurePosixPath normalization + parts.
    cg.declare_rt("zap_fs_purepath_norm", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_path_parts", &[p.into()], Some(p.into()));
    // Filesystem gaps (#968, D-0211). Stat getters (one per `Stat` field):
    // str -> int64 (size/mtime/ctime/mode) or int64 bool (is_dir/is_file/
    // is_symlink); `size`/`is_symlink` and friends raise on a bad path.
    cg.declare_rt("zap_fs_stat_size", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_stat_mtime", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_stat_ctime", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_stat_mode", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_stat_is_dir", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_stat_is_file", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_stat_is_symlink", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_mtime", &[p.into()], Some(i.into()));
    // One-syscall Stat snapshot (#1781): `*_open` builds an opaque handle (the
    // throwing/validating gate), and each `f_*` getter reads one cached field
    // back (infallible). follow=1 -> stat, follow=0 -> lstat; fstat keys off fd.
    cg.declare_rt("zap_fs_stat_open", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_fs_fstat_open", &[i.into()], Some(p.into()));
    for getter in [
        "zap_fs_stat_f_size",
        "zap_fs_stat_f_mtime",
        "zap_fs_stat_f_ctime",
        "zap_fs_stat_f_atime",
        "zap_fs_stat_f_mode",
        "zap_fs_stat_f_nlink",
        "zap_fs_stat_f_uid",
        "zap_fs_stat_f_gid",
        "zap_fs_stat_f_ino",
        "zap_fs_stat_f_dev",
        "zap_fs_stat_f_mtime_ns",
        "zap_fs_stat_f_ctime_ns",
        "zap_fs_stat_f_atime_ns",
        "zap_fs_stat_f_is_dir",
        "zap_fs_stat_f_is_file",
        "zap_fs_stat_f_is_symlink",
    ] {
        cg.declare_rt(getter, &[p.into()], Some(i.into()));
    }
    // Mutation (all may raise). `rename` / `copymode` / `copystat` return unit;
    // `copy` / `copyfile` / `copy2` / `move` return the destination path (a str
    // pointer, #2021). `rmtree` takes an `ignore_errors` bool as int64 (#2023).
    cg.declare_rt("zap_fs_rename", &[p.into(), p.into()], None);
    cg.declare_rt("zap_fs_move", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_copy", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_copyfile", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_copy2", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_copymode", &[p.into(), p.into()], None);
    cg.declare_rt("zap_fs_copystat", &[p.into(), p.into()], None);
    cg.declare_rt("zap_fs_makedirs", &[p.into(), i.into(), i.into()], None);
    cg.declare_rt("zap_fs_rmtree", &[p.into(), i.into()], None);
    // Binary I/O: read_bytes -> bytes (ptr); write_bytes/append take a bytes/str.
    cg.declare_rt("zap_fs_read_bytes", &[p.into()], Some(p.into()));
    // #2033: write_bytes/append return the byte count (int64).
    cg.declare_rt("zap_fs_write_bytes", &[p.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_append", &[p.into(), p.into()], Some(i.into()));
    // Line-oriented input (#969, D-0212): whole-file read split into lines.
    cg.declare_rt("zap_fs_lines", &[p.into()], Some(p.into()));
    // Path matching (#1033, D-0216): fnmatch -> int64 bool; glob -> list[str].
    cg.declare_rt("zap_fs_fnmatch", &[p.into(), p.into()], Some(i.into()));
    // Code-point matcher surface (#2025): fnmatchcase (== fnmatch on POSIX);
    // filter(names, pattern) -> list[str]; translate(pattern) -> regex str.
    cg.declare_rt("zap_fs_fnmatchcase", &[p.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_filter", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_translate", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_escape", &[p.into()], Some(p.into()));
    // glob (#2027): (pattern, root_dir, include_hidden) -> list[str].
    cg.declare_rt(
        "zap_fs_glob",
        &[p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    // Directory traversal (#1032, D-0224). copytree may raise (unit). scandir /
    // walk return an opaque handle the lowering enumerates via count + indexed
    // getters (the req_headers pattern): the getters are infallible pointer /
    // int64 reads over the already-materialised handle.
    // copytree(src, dst, symlinks, ignore_dangling_symlinks, dirs_exist_ok) ->
    // the destination path (#2021); the three trailing bools flow as int64.
    cg.declare_rt(
        "zap_fs_copytree",
        &[p.into(), p.into(), i.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_fs_scandir", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_fs_scandir_count", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_scandir_name", &[p.into(), i.into()], Some(p.into()));
    // #1781: the entry's full path + whether it is itself a symlink.
    cg.declare_rt("zap_fs_scandir_path", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_fs_scandir_is_symlink",
        &[p.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_fs_scandir_is_dir",
        &[p.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_fs_scandir_is_file",
        &[p.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_fs_walk",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_fs_walk_count", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_fs_walk_dirpath", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_fs_walk_dirs", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_fs_walk_files", &[p.into(), i.into()], Some(p.into()));
}
