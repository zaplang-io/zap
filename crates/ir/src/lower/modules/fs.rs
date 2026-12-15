//! `fs` module — lowering facet (ticket #97, D-0056; filesystem gaps #968,
//! D-0211).
//!
//! Most entries lower to a single backing `zap_fs_*` runtime call. `fs.stat`
//! builds the prelude `Stat` value struct — `StructNew` then a `FieldSet` per
//! field, each fed by a `zap_fs_stat_<field>(path)` runtime getter (the `KeyInfo`
//! pattern, crypto #643). `size` is emitted first as a throwing call: it is the
//! validating gate, so a non-existent path raises a catchable error before any
//! other field is read.

use zapc_syntax::ast;

use super::support::{call_bool, call_ret, call_void, empty_str, line_reader_wrap, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, gen_opt_some, optional_layout, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "fs", lower };

pub(super) fn lower_makedirs(
    lowerer: &mut FnLower,
    mut args: Vec<Value>,
    symbol: &str,
    exist_ok: bool,
) -> (Value, Ty) {
    if args.len() == 1 {
        args.push(lowerer.iconst(Ty::I64, 0o777));
    }
    if args.len() == 2 {
        args.push(lowerer.iconst(Ty::I64, i64::from(exist_ok)));
    }
    call_void(lowerer, symbol, args, true)
}

/// `fs.rmtree(path, ignore_errors=False)` -> pad the optional `ignore_errors`
/// bool to the fixed 2-word runtime call (#2023). The bool arrives as `i64` via
/// `lower_args`, matching `zap_fs_rmtree(void*, int64_t)`. Throwing: a real
/// removal error (when `ignore_errors` is false) must reach try/except.
fn lower_rmtree(lowerer: &mut FnLower, mut args: Vec<Value>) -> (Value, Ty) {
    if args.len() == 1 {
        args.push(lowerer.iconst(Ty::I64, 0));
    }
    call_void(lowerer, "zap_fs_rmtree", args, true)
}

/// `fs.copytree(src, dst, symlinks=False, ignore_dangling_symlinks=False,
/// dirs_exist_ok=False)` -> the destination path (str). Pads the three optional
/// bools to the fixed 5-word runtime call (#2021); each arrives as `i64` via
/// `lower_args`, matching `zap_fs_copytree(void*, void*, int64_t, int64_t,
/// int64_t)`. The returned value is a `str` pointer. Throwing.
fn lower_copytree(lowerer: &mut FnLower, mut args: Vec<Value>) -> (Value, Ty) {
    while args.len() < 5 {
        args.push(lowerer.iconst(Ty::I64, 0));
    }
    call_ret(lowerer, "zap_fs_copytree", args, Ty::Ptr, true)
}

/// Build the prelude `Stat` value struct from ONE stat(2)/lstat(2) snapshot
/// (#1781). `zap_fs_stat_open(path, follow)` is the throwing/validating gate — it
/// performs the single syscall and caches the `struct stat` in an opaque handle,
/// raising a catchable error on a bad path. Every field is then read back from
/// that one snapshot by an infallible getter, so the struct can never mix fields
/// from different states of a concurrently-changing file (the pre-#1781 per-field
/// re-stat bug). `follow` selects stat (True) vs lstat (False). The field/getter
/// order below IS the `PRELUDE_SRC` `Stat` layout.
pub(super) fn lower_stat(
    lowerer: &mut FnLower,
    path: Value,
    follow: Value,
) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("Stat")
        .ok_or_else(|| err("Stat struct unavailable (built-in prelude missing)"))?;
    // The single syscall + validating gate.
    let handle = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(handle), "zap_fs_stat_open", vec![path, follow]);
    build_stat_from_handle(lowerer, sid, handle)
}

/// Build the `Stat` struct (sid) from a stat handle already produced by a
/// throwing `*_open` call. Shared by `fs.stat`/`os.stat`/`os.lstat` and
/// `os.fstat` (#1782).
pub(super) fn build_stat_from_handle(
    lowerer: &mut FnLower,
    sid: u32,
    handle: Value,
) -> Result<(Value, Ty), LowerError> {
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    // int64 fields (indices into the PRELUDE_SRC Stat layout).
    for (idx, func) in [
        (0u32, "zap_fs_stat_f_size"),
        (1, "zap_fs_stat_f_mtime"),
        (2, "zap_fs_stat_f_ctime"),
        (3, "zap_fs_stat_f_mode"),
        (7, "zap_fs_stat_f_atime"),
        (8, "zap_fs_stat_f_mtime_ns"),
        (9, "zap_fs_stat_f_ctime_ns"),
        (10, "zap_fs_stat_f_atime_ns"),
        (11, "zap_fs_stat_f_ino"),
        (12, "zap_fs_stat_f_dev"),
        (13, "zap_fs_stat_f_nlink"),
        (14, "zap_fs_stat_f_uid"),
        (15, "zap_fs_stat_f_gid"),
    ] {
        let v = lowerer.new_value(Ty::I64);
        lowerer.emit(Inst::Call {
            dest: Some(v),
            func: func.to_string(),
            args: vec![handle],
        });
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx,
            val: v,
        });
    }
    // bool fields (C int64 0/1 -> i1).
    for (idx, func) in [
        (4u32, "zap_fs_stat_f_is_dir"),
        (5, "zap_fs_stat_f_is_file"),
        (6, "zap_fs_stat_f_is_symlink"),
    ] {
        let (v, _) = call_bool(lowerer, func, vec![handle]);
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx,
            val: v,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}

/// `fs.open_reader(path)`: open `path` read-only and wrap the buffered reader in
/// the prelude `LineReader` (#1031, D-0223). Composes the existing `io.open` +
/// `io.reader` runtime entries — `open` is the validating gate, so a missing or
/// unreadable path raises a catchable error before the wrap.
fn lower_open_reader(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<(Value, Ty), LowerError> {
    let (path, _) = lowerer.expr(&arg.value)?;
    let mode = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest: mode,
        bytes: b"r".to_vec(),
    });
    let fd = lowerer.new_value(Ty::I64);
    lowerer.throwing_call(Some(fd), "zap_io_open", vec![path, mode]);
    let handle = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(handle),
        func: "zap_io_reader_new".to_string(),
        args: vec![fd],
    });
    line_reader_wrap(lowerer, handle)
}

/// `fs.mkstemp([prefix, suffix, dir])` -> `(fd, path)` (#979, D-0239). The three
/// optional str arguments are padded to a fixed 3-word runtime call — an omitted
/// `prefix` defaults to `"tmp"` (Python `tempfile`'s prefix), `suffix`/`dir` to
/// `""` (empty `dir` => the platform temp dir, resolved in the runtime). The
/// create is the throwing/validating call (a bad `dir`, no permission, etc.
/// raises a catchable error); the two getters then read the handle's fd and path
/// back into an `(int64, str)` tuple (the scandir/walk handle pattern, #1032).
/// Emit a `str` constant value (a pointer word).
fn str_const(lowerer: &mut FnLower, bytes: &[u8]) -> Value {
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest: d,
        bytes: bytes.to_vec(),
    });
    d
}

/// `fs.read_file(path, *, encoding="utf-8", errors="strict", newline=None)` -> str
/// (#2433), routed through the shared io text decode path `zap_fs_read_text`.
///
/// The seam binder reorders keyword arguments and fills *interior* holes, but it
/// deliberately leaves *trailing* omitted optionals absent (see
/// `reorder_seam_args`). `zap_fs_read_text` is a fixed 4-arg runtime function, so
/// `fs.read_file(path)` / `read_file(path, encoding=…)` would otherwise reach
/// codegen under-supplied and produce an invalid LLVM module ("Incorrect number
/// of arguments"). Pad the trailing `encoding`/`errors`/`newline` with their
/// string defaults here; the `newline` sentinel stands for Python's
/// `newline=None` (universal translation). The call can raise (open failure,
/// decode fault), so it is throwing.
fn lower_read_file(lowerer: &mut FnLower, a: Vec<Value>) -> Result<(Value, Ty), LowerError> {
    let path = a
        .first()
        .copied()
        .ok_or_else(|| err("fs.read_file expects a path argument"))?;
    let encoding = a
        .get(1)
        .copied()
        .unwrap_or_else(|| str_const(lowerer, b"utf-8"));
    let errors = a
        .get(2)
        .copied()
        .unwrap_or_else(|| str_const(lowerer, b"strict"));
    let newline = a
        .get(3)
        .copied()
        .unwrap_or_else(|| str_const(lowerer, b"__zap_newline_default__"));
    let dest = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(
        Some(dest),
        "zap_fs_read_text",
        vec![path, encoding, errors, newline],
    );
    Ok((dest, Ty::Ptr))
}

fn lower_mkstemp(lowerer: &mut FnLower, a: Vec<Value>) -> (Value, Ty) {
    let prefix = match a.first().copied() {
        Some(v) => v,
        None => {
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::StrConst {
                dest: d,
                bytes: b"tmp".to_vec(),
            });
            d
        }
    };
    let suffix = a.get(1).copied().unwrap_or_else(|| empty_str(lowerer));
    let dir = a.get(2).copied().unwrap_or_else(|| empty_str(lowerer));
    let handle = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(handle), "zap_fs_mkstemp", vec![prefix, suffix, dir]);
    let fd = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(fd),
        func: "zap_fs_mkstemp_fd".to_string(),
        args: vec![handle],
    });
    let path = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(path),
        func: "zap_fs_mkstemp_path".to_string(),
        args: vec![handle],
    });
    // Intern the (int64, str) tuple with the real field types — str stays a
    // pointer word (`Ty::Ptr`), matching how `fs.walk` interns its tuple (#1032).
    let tuple_sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::I64, Ty::Ptr]);
    let tup = lowerer.new_value(Ty::Struct(tuple_sid));
    lowerer.emit(Inst::StructNew {
        dest: tup,
        sid: tuple_sid,
    });
    lowerer.emit(Inst::FieldSet {
        base: tup,
        sid: tuple_sid,
        idx: 0,
        val: fd,
    });
    lowerer.emit(Inst::FieldSet {
        base: tup,
        sid: tuple_sid,
        idx: 1,
        val: path,
    });
    (tup, Ty::Struct(tuple_sid))
}

/// `fs.temp_file([prefix, suffix, dir, delete])` -> `TempFile` (#1077). A named
/// temporary file (Python `tempfile.NamedTemporaryFile`), composed from existing
/// primitives: `zap_fs_mkstemp` (O_EXCL create → fd + path, the throwing gate)
/// then `zap_io_writer_new(fd)` (the #1071 buffered `Writer` handle, which owns
/// the fd's lifetime). The three str arguments are padded exactly like
/// `mkstemp`; `delete` is a bool padded to `True` (Python's default) and is kept
/// an `i1` — it feeds the struct's `bool` field directly, so it must NOT go
/// through `lower_args` (which coerces integer/bool words to `i64`). The prelude
/// `TempFile` (field 0 = the writer handle `_h`, 1 = the on-disk `name`, 2 = the
/// `_delete` flag) carries the write/flush/close_ + `with` surface.
fn lower_temp_file(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("TempFile")
        .ok_or_else(|| err("TempFile struct unavailable (built-in prelude missing)"))?;

    // prefix: default "tmp"; suffix/dir: default "" (empty dir => temp dir).
    let prefix = match args.first() {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => {
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::StrConst {
                dest: d,
                bytes: b"tmp".to_vec(),
            });
            d
        }
    };
    let suffix = match args.get(1) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => empty_str(lowerer),
    };
    let dir = match args.get(2) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => empty_str(lowerer),
    };
    // delete: a `bool` (kept `i1`); default `True`. Any interior hole before it
    // is already materialised by the seam, so a present arg at index 3 means
    // prefix/suffix/dir are present too.
    let delete = match args.get(3) {
        Some(a) => {
            let (v, vt) = lowerer.expr(&a.value)?;
            lowerer.coerce(v, vt, Ty::I1)
        }
        None => lowerer.iconst(Ty::I1, 1),
    };
    // #2434: `binary` (default False) selects the raw-bytes read/write surface
    // (read_bytes / write_bytes), matching NamedTemporaryFile's binary default;
    // the text default (False) keeps the D-0242 str `write` for back-compat.
    let binary = match args.get(4) {
        Some(a) => {
            let (v, vt) = lowerer.expr(&a.value)?;
            lowerer.coerce(v, vt, Ty::I64)
        }
        None => lowerer.iconst(Ty::I64, 0),
    };

    // Create the uniquely-named file (throwing: a bad dir / permission error
    // must reach try/except), then wrap its read+write fd in a file handle
    // (#2434: readable, unlike the old write-only Writer handle).
    let handle = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(handle), "zap_fs_mkstemp", vec![prefix, suffix, dir]);
    let fd = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(fd),
        func: "zap_fs_mkstemp_fd".to_string(),
        args: vec![handle],
    });
    let path = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(path),
        func: "zap_fs_mkstemp_path".to_string(),
        args: vec![handle],
    });
    let fh = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(fh),
        func: "zap_io_file_wrap_fd".to_string(),
        args: vec![fd, binary],
    });

    // Build the prelude `TempFile`: _h(0) = file handle, name(1) = path,
    // _delete(2) = the flag. The struct roots the handle and the path.
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [(0u32, fh), (1, path), (2, delete)] {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx,
            val,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}

/// `fs.temporary_file([binary])` -> `File` (#2434, CPython tempfile.TemporaryFile).
/// An UNNAMED auto-deleted temp file: mkstemp, then unlink the path at once so
/// only the open descriptor keeps the inode alive (the OS reclaims it on close).
/// Returns a plain `File` (binary read+write by default, matching CPython) with
/// an empty `name` — there is no path to expose.
fn lower_temporary_file(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("File")
        .ok_or_else(|| err("File struct unavailable (built-in prelude missing)"))?;
    // binary: default True (CPython TemporaryFile default mode is 'w+b').
    let binary = match args.first() {
        Some(a) => {
            let (v, vt) = lowerer.expr(&a.value)?;
            lowerer.coerce(v, vt, Ty::I64)
        }
        None => lowerer.iconst(Ty::I64, 1),
    };
    let prefix = {
        let d = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::StrConst {
            dest: d,
            bytes: b"tmp".to_vec(),
        });
        d
    };
    let suffix = empty_str(lowerer);
    let dir = empty_str(lowerer);
    let handle = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(handle), "zap_fs_mkstemp", vec![prefix, suffix, dir]);
    let fd = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(fd),
        func: "zap_fs_mkstemp_fd".to_string(),
        args: vec![handle],
    });
    let path = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(path),
        func: "zap_fs_mkstemp_path".to_string(),
        args: vec![handle],
    });
    // Unlink immediately: the fd keeps the file alive, and close reclaims it.
    lowerer.emit(Inst::Call {
        dest: None,
        func: "zap_fs_unlink_quiet".to_string(),
        args: vec![path],
    });
    let fh = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(fh),
        func: "zap_io_file_wrap_fd".to_string(),
        args: vec![fd, binary],
    });
    let name = empty_str(lowerer);
    let mode = {
        let d = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::StrConst {
            dest: d,
            bytes: b"w+b".to_vec(),
        });
        d
    };
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [(0u32, fh), (1, name), (2, mode)] {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx,
            val,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}

/// Pad the optional `[prefix, suffix, dir]` str arguments shared by `mkdtemp`
/// and `temp_dir` (#2035) to a fixed 3-word runtime call: an omitted `prefix`
/// defaults to `"tmp"` (Python `tempfile`'s prefix), `suffix`/`dir` to `""` (an
/// empty `dir` => the platform temp dir, resolved in the runtime). Mirrors the
/// `mkstemp` padding.
fn lower_temp_names(
    lowerer: &mut FnLower,
    args: &[ast::Arg],
) -> Result<(Value, Value, Value), LowerError> {
    let prefix = match args.first() {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => {
            let d = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::StrConst {
                dest: d,
                bytes: b"tmp".to_vec(),
            });
            d
        }
    };
    let suffix = match args.get(1) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => empty_str(lowerer),
    };
    let dir = match args.get(2) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => empty_str(lowerer),
    };
    Ok((prefix, suffix, dir))
}

/// `fs.mkdtemp([prefix, suffix, dir])` -> str (#2035): a uniquely-named temp
/// directory, absolute path. Throwing (a bad dir / permission error must reach
/// try/except). `zap_fs_mkdtemp(prefix, suffix, dir)`.
fn lower_mkdtemp(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (prefix, suffix, dir) = lower_temp_names(lowerer, args)?;
    Ok(call_ret(
        lowerer,
        "zap_fs_mkdtemp",
        vec![prefix, suffix, dir],
        Ty::Ptr,
        true,
    ))
}

/// `fs.temp_dir([prefix, suffix, dir])` -> `TemporaryDirectory` (#2035): the
/// context-managed temp directory (Python `tempfile.TemporaryDirectory`). Creates
/// the directory via the throwing `zap_fs_mkdtemp` gate, then builds the prelude
/// `TemporaryDirectory` (field 0 = the on-disk `name`), whose `with`/`cleanup`
/// surface removes the tree on scope exit.
fn lower_temp_dir(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let sid =
        *lowerer.ctx.ids.get("TemporaryDirectory").ok_or_else(|| {
            err("TemporaryDirectory struct unavailable (built-in prelude missing)")
        })?;
    let (prefix, suffix, dir) = lower_temp_names(lowerer, args)?;
    let name = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(name), "zap_fs_mkdtemp", vec![prefix, suffix, dir]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: name,
    });
    Ok((dest, Ty::Struct(sid)))
}

/// `fs.which(cmd, mode=1, path="")` -> `?str` (#2034). Pads the optional `mode`
/// (int, default `os.F_OK | os.X_OK` = 1) and `path` (str, default "" => $PATH),
/// calls the NULL-returning runtime, and wraps the pointer in the niche
/// `Optional[str]` (NULL <- None), exactly like `os.getenv`. Not throwing — a
/// missing executable is None, not an error.
fn lower_which(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let cmd = lowerer
        .expr(
            &args
                .first()
                .ok_or_else(|| err("fs.which expects cmd"))?
                .value,
        )?
        .0;
    let mode = match args.get(1) {
        Some(a) => {
            let (v, vt) = lowerer.expr(&a.value)?;
            lowerer.coerce(v, vt, Ty::I64)
        }
        None => lowerer.iconst(Ty::I64, 1),
    };
    let path = match args.get(2) {
        Some(a) => lowerer.expr(&a.value)?.0,
        None => empty_str(lowerer),
    };
    let (value, _) = call_ret(
        lowerer,
        "zap_fs_which",
        vec![cmd, mode, path],
        Ty::Ptr,
        false,
    );
    let sid = *lowerer
        .ctx
        .ids
        .get("Optional$str")
        .ok_or_else(|| err("fs.which requires the Optional[str] instance"))?;
    let ty = Ty::Struct(sid);
    let opt = optional_layout(lowerer.ctx, ty)
        .filter(|opt| opt.niche)
        .ok_or_else(|| err("fs.which requires the nullable Optional[str] layout"))?;
    Ok((gen_opt_some(lowerer, &opt, value), ty))
}

/// `fs.disk_usage(path)` -> `DiskUsage` (#2034): build the prelude `DiskUsage`
/// value struct from ONE statvfs snapshot. `zap_fs_disk_usage_open(path)` is the
/// throwing/validating gate; the three infallible getters read total/used/free
/// back (the `Stat` `*_open` + getter pattern). Field order (total, used, free)
/// IS the `PRELUDE_SRC` `DiskUsage` layout.
fn lower_disk_usage(lowerer: &mut FnLower, arg: &ast::Arg) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("DiskUsage")
        .ok_or_else(|| err("DiskUsage struct unavailable (built-in prelude missing)"))?;
    let path = lowerer.expr(&arg.value)?.0;
    let handle = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(handle), "zap_fs_disk_usage_open", vec![path]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, func) in [
        (0u32, "zap_fs_disk_usage_total"),
        (1, "zap_fs_disk_usage_used"),
        (2, "zap_fs_disk_usage_free"),
    ] {
        let v = lowerer.new_value(Ty::I64);
        lowerer.emit(Inst::Call {
            dest: Some(v),
            func: func.to_string(),
            args: vec![handle],
        });
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx,
            val: v,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // open_reader composes io.open + io.reader and wraps the handle in the
    // prelude `LineReader` iterable (#1031, D-0223) — not a single flat call.
    if method == "open_reader" {
        let arg = args
            .first()
            .ok_or_else(|| err("fs.open_reader expects 1 argument"))?;
        return Ok(Some(lower_open_reader(lowerer, arg)?));
    }
    // temp_file builds the prelude `TempFile` from mkstemp + io.writer; its
    // `delete` bool must stay an i1, so it bypasses the i64-coercing lower_args
    // path (#1077).
    if method == "temp_file" {
        return Ok(Some(lower_temp_file(lowerer, args)?));
    }
    // #2434: temporary_file builds an unnamed auto-deleted `File` (mkstemp +
    // unlink + file-handle wrap); its bool bypasses lower_args like temp_file.
    if method == "temporary_file" {
        return Ok(Some(lower_temporary_file(lowerer, args)?));
    }
    // #2035/#2034: these pad optional args or build a prelude struct, so they take
    // the raw `&[ast::Arg]` (temp_dir/which keep a bool/int from being i64-coerced
    // the wrong way; disk_usage/temp_dir build a struct). mkdtemp pads its 3 str
    // args; temp_dir/disk_usage build their prelude value structs.
    match method {
        "mkdtemp" => return Ok(Some(lower_mkdtemp(lowerer, args)?)),
        "temp_dir" => return Ok(Some(lower_temp_dir(lowerer, args)?)),
        "which" => return Ok(Some(lower_which(lowerer, args)?)),
        "disk_usage" => {
            let arg = args
                .first()
                .ok_or_else(|| err("fs.disk_usage expects 1 argument"))?;
            return Ok(Some(lower_disk_usage(lowerer, arg)?));
        }
        _ => {}
    }
    let a = lower_args(lowerer, args)?;
    Ok(Some(match method {
        // #2433: the binder fills only interior holes, so pad the trailing
        // encoding/errors/newline defaults to the fixed 4-arg runtime signature.
        "read_file" => lower_read_file(lowerer, a)?,
        // #2033: write_file/write_bytes/append now return the byte count (int64).
        "write_file" => call_ret(lowerer, "zap_fs_write_file", a, Ty::I64, true),
        "exists" => call_bool(lowerer, "zap_fs_exists", a),
        "is_dir" => call_bool(lowerer, "zap_fs_is_dir", a),
        "is_file" => call_bool(lowerer, "zap_fs_is_file", a),
        "size" => call_ret(lowerer, "zap_fs_size", a, Ty::I64, true),
        "listdir" => call_ret(lowerer, "zap_os_listdir", a, Ty::List(Elem::Ptr), true),
        // Tempfile (#979, D-0239). mkstemp pads/builds its (fd, path) tuple;
        // gettempdir never raises; write_atomic is a throwing void call (an I/O
        // error must reach try/except, so throwing_call/invoke, not plain Call).
        "mkstemp" => lower_mkstemp(lowerer, a),
        "gettempdir" => call_ret(lowerer, "zap_fs_gettempdir", a, Ty::Ptr, false),
        "write_atomic" => call_void(lowerer, "zap_fs_write_atomic", a, true),
        // pathlib internal helpers (#2030): pure string transforms, non-throwing.
        "_purepath_norm" => call_ret(lowerer, "zap_fs_purepath_norm", a, Ty::Ptr, false),
        "_path_parts" => call_ret(lowerer, "zap_fs_path_parts", a, Ty::List(Elem::Ptr), false),
        // temp_file's delete-on-close helper (#1077): unlink, tolerating an
        // already-gone file. A real error must reach try/except, so it is a
        // throwing void call (not a plain Call).
        "_unlink_quiet" => call_void(lowerer, "zap_fs_unlink_quiet", a, true),
        // TemporaryDirectory cleanup helper (#2035): idempotent rmtree (tolerates a
        // gone root). A real error must reach try/except, so a throwing void call.
        "_rmtree_quiet" => call_void(lowerer, "zap_fs_rmtree_quiet", a, true),
        // Filesystem gaps (#968, D-0211); one-syscall snapshot + lstat (#1781).
        "stat" => {
            let follow = a
                .get(1)
                .copied()
                .unwrap_or_else(|| lowerer.iconst(Ty::I64, 1));
            lower_stat(lowerer, a[0], follow)?
        }
        "lstat" => {
            let no_follow = lowerer.iconst(Ty::I64, 0);
            lower_stat(lowerer, a[0], no_follow)?
        }
        "mtime" => call_ret(lowerer, "zap_fs_mtime", a, Ty::I64, true),
        "rename" => call_void(lowerer, "zap_fs_rename", a, true),
        // copy / copyfile / copy2 / move return the DESTINATION path (a str
        // pointer word), so they lower throwing `call_ret` with Ty::Ptr (#2021).
        "move" => call_ret(lowerer, "zap_fs_move", a, Ty::Ptr, true),
        "copy" => call_ret(lowerer, "zap_fs_copy", a, Ty::Ptr, true),
        "copyfile" => call_ret(lowerer, "zap_fs_copyfile", a, Ty::Ptr, true),
        "copy2" => call_ret(lowerer, "zap_fs_copy2", a, Ty::Ptr, true),
        "copymode" => call_void(lowerer, "zap_fs_copymode", a, true),
        "copystat" => call_void(lowerer, "zap_fs_copystat", a, true),
        "makedirs" => lower_makedirs(lowerer, a, "zap_fs_makedirs", true),
        "rmtree" => lower_rmtree(lowerer, a),
        "read_bytes" => call_ret(lowerer, "zap_fs_read_bytes", a, Ty::Bytes, true),
        // #2033: write_bytes/append return the byte count (int64).
        "write_bytes" => call_ret(lowerer, "zap_fs_write_bytes", a, Ty::I64, true),
        "append" => call_ret(lowerer, "zap_fs_append", a, Ty::I64, true),
        // Line-oriented input (#969, D-0212): whole-file read split into lines.
        "lines" => call_ret(lowerer, "zap_fs_lines", a, Ty::List(Elem::Ptr), true),
        // Path matching (#1033, D-0216; #2025). fnmatch/fnmatchcase work on
        // length-aware strings (code-point matching, bounded time). filter keeps
        // the matching sublist; translate/escape are pure string transforms.
        "fnmatch" => call_bool(lowerer, "zap_fs_fnmatch", a),
        "fnmatchcase" => call_bool(lowerer, "zap_fs_fnmatchcase", a),
        "filter" => call_ret(lowerer, "zap_fs_filter", a, Ty::List(Elem::Ptr), false),
        "translate" => call_ret(lowerer, "zap_fs_translate", a, Ty::Ptr, false),
        "escape" => call_ret(lowerer, "zap_fs_escape", a, Ty::Ptr, false),
        // fs.glob(pattern, root_dir=".", include_hidden=False) (#2027): pad the
        // optional root (".") and the include_hidden flag (0). Raises ValueError
        // for an embedded NUL; an unreadable directory yields no matches.
        "glob" => {
            let pattern = a[0];
            let root = a.get(1).copied().unwrap_or_else(|| {
                let d = lowerer.new_value(Ty::Ptr);
                lowerer.emit(Inst::StrConst {
                    dest: d,
                    bytes: vec![b'.'],
                });
                d
            });
            let hidden = a
                .get(2)
                .copied()
                .unwrap_or_else(|| lowerer.iconst(Ty::I64, 0));
            call_ret(
                lowerer,
                "zap_fs_glob",
                vec![pattern, root, hidden],
                Ty::List(Elem::Ptr),
                true,
            )
        }
        // Directory traversal (#1032, D-0224). scandir / walk call the runtime for
        // an opaque handle, then enumerate it into a list[DirEntry] / list of
        // (dirpath, dirs, files) tuples (the req_headers pattern). copytree is a
        // plain throwing void call.
        "scandir" => lowerer.lower_fs_scandir(a[0]),
        "walk" => lowerer.lower_fs_walk("zap_fs_walk", a),
        "copytree" => lower_copytree(lowerer, a),
        _ => return Ok(None),
    }))
}
