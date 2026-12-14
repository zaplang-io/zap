//! `os` module — lowering facet (ticket #97, D-0056).

use zapc_syntax::ast;

use super::support::{call_bool, call_bool_throwing, call_ret, call_void, lower_args};
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, gen_opt_some, optional_layout, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "os", lower };

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "os",
    lower: const_lower,
};

/// Lower an `os.<name>` constant (#1784). The path/OS constants are compile-time
/// POSIX-portable `str` literals (D-0211 single-"/" policy extended to the whole
/// OS model): identical on every target, so a cross-built program sees the same
/// values. `altsep` is intentionally absent (Python's is `None` on POSIX). The
/// numeric flag/access/wait constants are lowered by their owning sub-issue and
/// MUST agree bit-for-bit with the Zap-stable codes the runtime translates.
fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    // os.access mode flags (#1780): Zap-stable codes; zap_os_access translates
    // them to the native access() bits (keep in sync with the runtime).
    // os.open flags + os.lseek whence (#1782): Zap-stable codes; zap_os_open
    // maps the O_* set to the native open(2) flags via the ZAP_OPEN_* macros
    // (keep these values bit-for-bit in sync with the runtime). SEEK_* are the
    // C-standard 0/1/2 and are passed to lseek(2) unchanged.
    if let Some(v) = match name {
        "F_OK" | "O_RDONLY" | "SEEK_SET" => Some(0),
        "X_OK" | "O_WRONLY" | "SEEK_CUR" => Some(1),
        "W_OK" | "O_RDWR" | "SEEK_END" => Some(2),
        "R_OK" => Some(4),
        "O_CREAT" => Some(64),
        "O_EXCL" => Some(128),
        "O_TRUNC" => Some(512),
        "O_APPEND" => Some(1024),
        "O_NONBLOCK" => Some(2048),
        "O_SYNC" => Some(4096),
        "O_CLOEXEC" => Some(524288),
        // os.waitpid options (#1783): Zap-stable WNOHANG; zap_os_waitpid_open
        // maps it to the native WNOHANG (keep in sync with the runtime).
        "WNOHANG" => Some(1),
        _ => None,
    } {
        return Some((lowerer.iconst(Ty::I64, v), Ty::I64));
    }
    // String path/OS constants (#1784).
    let s: &[u8] = match name {
        "name" => b"posix",
        "sep" => b"/",
        "extsep" => b".",
        "pathsep" => b":",
        "linesep" => b"\n",
        "curdir" => b".",
        "pardir" => b"..",
        "devnull" => b"/dev/null",
        "defpath" => b":/bin:/usr/bin",
        _ => return None,
    };
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest: d,
        bytes: s.to_vec(),
    });
    Some((d, Ty::Ptr))
}

/// Build a prelude struct `name` from an opaque runtime handle: the throwing
/// `open` call is the validating gate (a bad fd / unsupported platform raises
/// before any field is read), then each cached field is read back from the
/// handle by an infallible getter. Shared by `os.uname` and
/// `os.get_terminal_size` (the `fs.stat` snapshot pattern, #1781). `getters` is
/// the per-field `(runtime-symbol, field-type)` list, in declared field order.
fn build_from_handle(
    lowerer: &mut FnLower,
    struct_name: &str,
    open_sym: &str,
    open_args: Vec<Value>,
    getters: &[(&str, Ty)],
) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer.ctx.ids.get(struct_name).ok_or_else(|| {
        err(format!(
            "{struct_name} struct unavailable (built-in prelude missing)"
        ))
    })?;
    let handle = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(handle), open_sym, open_args);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, (sym, fty)) in getters.iter().enumerate() {
        let v = lowerer.new_value(*fty);
        lowerer.emit(Inst::Call {
            dest: Some(v),
            func: sym.to_string(),
            args: vec![handle],
        });
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val: v,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}

/// Build a `(str, str)` tuple from two path getters over `path` (#1030, D-0219)
/// — the `process.run` aggregate path (intern + StructNew + FieldSet), so
/// codegen needs no path-specific handling. Neither getter raises.
fn build_path_pair(lowerer: &mut FnLower, path: Value, first: &str, second: &str) -> (Value, Ty) {
    let a = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(a),
        func: first.to_string(),
        args: vec![path],
    });
    let b = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(b),
        func: second.to_string(),
        args: vec![path],
    });
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Ptr, Ty::Ptr]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: a,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: b,
    });
    (dest, Ty::Struct(sid))
}

/// Build an `(int64, int64)` tuple from a snapshot handle that packs two int64
/// results of one syscall, read back by infallible getters (the `fs.stat`
/// handle pattern). The opening throwing call must already have produced
/// `handle`. Used by `os.pipe()` (read/write fds, #1782) and `os.waitpid()`
/// (reaped pid + wait status, #1783).
fn build_i64_pair(lowerer: &mut FnLower, handle: Value, first: &str, second: &str) -> (Value, Ty) {
    let a = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(a),
        func: first.to_string(),
        args: vec![handle],
    });
    let b = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(b),
        func: second.to_string(),
        args: vec![handle],
    });
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::I64, Ty::I64]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 0,
        val: a,
    });
    lowerer.emit(Inst::FieldSet {
        base: dest,
        sid,
        idx: 1,
        val: b,
    });
    (dest, Ty::Struct(sid))
}

/// Build a tuple of `str` (pointer-word) fields from already-lowered values —
/// the `process.run` aggregate shape (intern + StructNew + FieldSet), so codegen
/// needs no special handling. Used by `os.path_splitdrive` / `path_splitroot`
/// (#2029), whose POSIX drive is an empty-string constant.
fn build_ptr_tuple(lowerer: &mut FnLower, vals: &[Value]) -> (Value, Ty) {
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::Ptr; vals.len()]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in vals.iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val: *val,
        });
    }
    (dest, Ty::Struct(sid))
}

fn os_empty_str(lowerer: &mut FnLower) -> Value {
    let d = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::StrConst {
        dest: d,
        bytes: Vec::new(),
    });
    d
}

fn lower_getenv(lowerer: &mut FnLower, args: &[ast::Arg]) -> Result<(Value, Ty), LowerError> {
    let (key, _) = lowerer.expr(&args[0].value)?;
    let (fallback, has_string_default) = match args.get(1) {
        Some(arg) if !matches!(arg.value, ast::Expr::None(_)) => {
            let (fallback, ty) = lowerer.expr(&arg.value)?;
            (fallback, ty == Ty::Ptr)
        }
        _ => {
            let fallback = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::NullConst { dest: fallback });
            (fallback, false)
        }
    };
    let (value, ty) = call_ret(lowerer, "zap_os_getenv", vec![key, fallback], Ty::Ptr, true);
    if has_string_default {
        return Ok((value, ty));
    }
    let sid = *lowerer
        .ctx
        .ids
        .get("Optional$str")
        .ok_or_else(|| err("os.getenv requires the Optional[str] instance"))?;
    let ty = Ty::Struct(sid);
    let opt = optional_layout(lowerer.ctx, ty)
        .filter(|opt| opt.niche)
        .ok_or_else(|| err("os.getenv requires the nullable Optional[str] layout"))?;
    Ok((gen_opt_some(lowerer, &opt, value), ty))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    if method == "getenv" {
        return lower_getenv(lowerer, args).map(Some);
    }
    let mut a = lower_args(lowerer, args)?;
    if a.is_empty() && matches!(method, "listdir" | "scandir") {
        let current = lowerer.new_value(Ty::Ptr);
        lowerer.emit(Inst::StrConst {
            dest: current,
            bytes: vec![b'.'],
        });
        a.push(current);
    }
    Ok(Some(match method {
        "strerror" => call_ret(lowerer, "zap_os_strerror", a, Ty::Ptr, true),
        "hasenv" => call_bool(lowerer, "zap_os_hasenv", a),
        "unsetenv" => call_void(lowerer, "zap_os_unsetenv", a, true),
        "setenv" => call_void(lowerer, "zap_os_setenv", a, true),
        "putenv" => call_void(lowerer, "zap_os_putenv", a, true),
        "getpid" => call_ret(lowerer, "zap_os_getpid", a, Ty::I64, false),
        "getcwd" => call_ret(lowerer, "zap_os_getcwd", a, Ty::Ptr, true),
        "chdir" => call_void(lowerer, "zap_os_chdir", a, true),
        "mkdir" => {
            if a.len() == 1 {
                a.push(lowerer.iconst(Ty::I64, 0o777));
            }
            call_void(lowerer, "zap_os_mkdir", a, true)
        }
        "makedirs" => super::fs::lower_makedirs(lowerer, a, "zap_os_makedirs", false),
        "rename" => call_void(lowerer, "zap_os_rename", a, true),
        "replace" => call_void(lowerer, "zap_os_replace", a, true),
        "renames" => call_void(lowerer, "zap_os_renames", a, true),
        "removedirs" => call_void(lowerer, "zap_os_removedirs", a, true),
        "stat" => {
            let follow = a
                .get(1)
                .copied()
                .unwrap_or_else(|| lowerer.iconst(Ty::I64, 1));
            super::fs::lower_stat(lowerer, a[0], follow)?
        }
        "lstat" => {
            let no_follow = lowerer.iconst(Ty::I64, 0);
            super::fs::lower_stat(lowerer, a[0], no_follow)?
        }
        // os.fstat(fd) (#1782): the stat of an open descriptor, same snapshot
        // handle as os.stat, keyed off fstat(2) instead of a path.
        "fstat" => {
            let sid = *lowerer
                .ctx
                .ids
                .get("Stat")
                .ok_or_else(|| err("Stat struct unavailable (built-in prelude missing)"))?;
            let handle = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(handle), "zap_fs_fstat_open", vec![a[0]]);
            super::fs::build_stat_from_handle(lowerer, sid, handle)?
        }
        "scandir" => lowerer.lower_fs_scandir(a[0]),
        "walk" => lowerer.lower_fs_walk("zap_os_walk", a),
        "remove" | "unlink" => call_void(lowerer, "zap_os_remove", a, true),
        "rmdir" => call_void(lowerer, "zap_os_rmdir", a, true),
        "listdir" => call_ret(lowerer, "zap_os_listdir", a, Ty::List(Elem::Ptr), true),
        // os.path_join is variadic (#2028): fold left pairwise through the binary
        // runtime join (an absolute later operand resets, matching posixpath).
        "path_join" => {
            let mut acc = a[0];
            for &next in &a[1..] {
                let r = lowerer.new_value(Ty::Ptr);
                lowerer.emit(Inst::Call {
                    dest: Some(r),
                    func: "zap_os_path_join".to_string(),
                    args: vec![acc, next],
                });
                acc = r;
            }
            (acc, Ty::Ptr)
        }
        "path_exists" => call_bool(lowerer, "zap_os_path_exists", a),
        "path_basename" => call_ret(lowerer, "zap_os_path_basename", a, Ty::Ptr, false),
        "path_dirname" => call_ret(lowerer, "zap_os_path_dirname", a, Ty::Ptr, false),
        // Filesystem gaps (#968, D-0211). environ() builds a dict[str,str]
        // (key + value are plain str reference words -> Elem::Ptr).
        "environ" => call_ret(
            lowerer,
            "zap_os_environ",
            a,
            Ty::Dict(Elem::Ptr, Elem::Ptr),
            true,
        ),
        "sep" => call_ret(lowerer, "zap_os_sep", a, Ty::Ptr, false),
        "path_isabs" => call_bool(lowerer, "zap_os_path_isabs", a),
        "path_expanduser" => call_ret(lowerer, "zap_os_path_expanduser", a, Ty::Ptr, false),
        "path_normpath" => call_ret(lowerer, "zap_os_path_normpath", a, Ty::Ptr, false),
        "path_abspath" => call_ret(lowerer, "zap_os_path_abspath", a, Ty::Ptr, true),
        // os.path_realpath(path, strict=False) (#2028): pad the strict flag.
        "path_realpath" => {
            if a.len() == 1 {
                a.push(lowerer.iconst(Ty::I64, 0));
            }
            call_ret(lowerer, "zap_os_path_realpath", a, Ty::Ptr, true)
        }
        "path_relpath" => call_ret(lowerer, "zap_os_path_relpath", a, Ty::Ptr, true),
        // Tuple-returning decomposition (#1030, D-0219).
        "path_split" => build_path_pair(
            lowerer,
            a[0],
            "zap_os_path_split_head",
            "zap_os_path_split_tail",
        ),
        "path_splitext" => build_path_pair(
            lowerer,
            a[0],
            "zap_os_path_splitext_root",
            "zap_os_path_splitext_ext",
        ),
        // os.path additions (#2029). Predicates never raise; getsize/get*time/
        // samefile take the throwing path (they raise OSError on a missing path).
        "path_isdir" => call_bool(lowerer, "zap_os_path_isdir", a),
        "path_isfile" => call_bool(lowerer, "zap_os_path_isfile", a),
        "path_islink" => call_bool(lowerer, "zap_os_path_islink", a),
        "path_lexists" => call_bool(lowerer, "zap_os_path_lexists", a),
        "path_getsize" => call_ret(lowerer, "zap_os_path_getsize", a, Ty::I64, true),
        "path_getmtime" => call_ret(lowerer, "zap_os_path_getmtime", a, Ty::F64, true),
        "path_getatime" => call_ret(lowerer, "zap_os_path_getatime", a, Ty::F64, true),
        "path_getctime" => call_ret(lowerer, "zap_os_path_getctime", a, Ty::F64, true),
        "path_samefile" => call_bool_throwing(lowerer, "zap_os_path_samefile", a),
        "path_commonprefix" => call_ret(lowerer, "zap_os_path_commonprefix", a, Ty::Ptr, false),
        "path_commonpath" => call_ret(lowerer, "zap_os_path_commonpath", a, Ty::Ptr, true),
        "path_expandvars" => call_ret(lowerer, "zap_os_path_expandvars", a, Ty::Ptr, false),
        // normcase is identity on Zap's POSIX model — reuse the input value.
        "path_normcase" => (a[0], Ty::Ptr),
        // splitdrive is always ("", path) on POSIX; splitroot reads root/tail
        // from the runtime, with an empty-string drive.
        "path_splitdrive" => {
            let empty = os_empty_str(lowerer);
            build_ptr_tuple(lowerer, &[empty, a[0]])
        }
        "path_splitroot" => {
            let empty = os_empty_str(lowerer);
            let root = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::Call {
                dest: Some(root),
                func: "zap_os_path_splitroot_root".to_string(),
                args: vec![a[0]],
            });
            let tail = lowerer.new_value(Ty::Ptr);
            lowerer.emit(Inst::Call {
                dest: Some(tail),
                func: "zap_os_path_splitroot_tail".to_string(),
                args: vec![a[0]],
            });
            build_ptr_tuple(lowerer, &[empty, root, tail])
        }
        // Permission / ownership / link / timestamp (#1780).
        "chmod" => call_void(lowerer, "zap_os_chmod", a, true),
        // access never raises — any failure (bad path included) is False.
        "access" => call_bool(lowerer, "zap_os_access", a),
        "chown" => call_void(lowerer, "zap_os_chown", a, true),
        "umask" => call_ret(lowerer, "zap_os_umask", a, Ty::I64, false),
        "symlink" => call_void(lowerer, "zap_os_symlink", a, true),
        "readlink" => call_ret(lowerer, "zap_os_readlink", a, Ty::Ptr, true),
        "link" => call_void(lowerer, "zap_os_link", a, true),
        "truncate" => call_void(lowerer, "zap_os_truncate", a, true),
        // os.utime(path) sets both times to now; os.utime(path, atime, mtime)
        // sets whole-second times. The runtime takes (path, atime, mtime, now).
        "utime" => {
            let path = a[0];
            let (atime, mtime, now) = if a.len() >= 3 {
                (a[1], a[2], lowerer.iconst(Ty::I64, 0))
            } else {
                let z = lowerer.iconst(Ty::I64, 0);
                (z, z, lowerer.iconst(Ty::I64, 1))
            };
            call_void(lowerer, "zap_os_utime", vec![path, atime, mtime, now], true)
        }
        // File-descriptor operations (#1782). open validates and may create the
        // file (throwing); mode defaults to 0o777 (511), masked by the umask like
        // CPython. read/pread return bytes; the rest return an int64 fd/offset or
        // void. Every call that touches a descriptor can raise OSError, so all
        // but isatty go through the throwing path.
        "open" => {
            if a.len() == 2 {
                a.push(lowerer.iconst(Ty::I64, 0o777));
            }
            call_ret(lowerer, "zap_os_open", a, Ty::I64, true)
        }
        "read" => call_ret(lowerer, "zap_os_read", a, Ty::Bytes, true),
        "write" => call_ret(lowerer, "zap_os_write", a, Ty::I64, true),
        "close" => call_void(lowerer, "zap_os_close", a, true),
        "lseek" => call_ret(lowerer, "zap_os_lseek", a, Ty::I64, true),
        "pipe" => {
            let handle = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(handle), "zap_os_pipe_open", vec![]);
            build_i64_pair(lowerer, handle, "zap_os_pipe_r", "zap_os_pipe_w")
        }
        "dup" => call_ret(lowerer, "zap_os_dup", a, Ty::I64, true),
        "dup2" => call_ret(lowerer, "zap_os_dup2", a, Ty::I64, true),
        "fsync" => call_void(lowerer, "zap_os_fsync", a, true),
        "ftruncate" => call_void(lowerer, "zap_os_ftruncate", a, true),
        // isatty never raises: a bad fd is simply "not a tty" (False).
        "isatty" => call_bool(lowerer, "zap_os_isatty", a),
        "pread" => call_ret(lowerer, "zap_os_pread", a, Ty::Bytes, true),
        "pwrite" => call_ret(lowerer, "zap_os_pwrite", a, Ty::I64, true),
        // Process identity / signalling / wait (#1783). POSIX-only: on Windows
        // each raises OSError (zap_os_not_on_windows), so every call takes the
        // throwing path even though on POSIX the identity reads never fail.
        "getppid" => call_ret(lowerer, "zap_os_getppid", a, Ty::I64, true),
        "getuid" => call_ret(lowerer, "zap_os_getuid", a, Ty::I64, true),
        "geteuid" => call_ret(lowerer, "zap_os_geteuid", a, Ty::I64, true),
        "getgid" => call_ret(lowerer, "zap_os_getgid", a, Ty::I64, true),
        "getegid" => call_ret(lowerer, "zap_os_getegid", a, Ty::I64, true),
        "getgroups" => call_ret(lowerer, "zap_os_getgroups", a, Ty::List(Elem::I64), true),
        "getlogin" => call_ret(lowerer, "zap_os_getlogin", a, Ty::Ptr, true),
        "getpgid" => call_ret(lowerer, "zap_os_getpgid", a, Ty::I64, true),
        "setsid" => call_ret(lowerer, "zap_os_setsid", a, Ty::I64, true),
        "setuid" => call_void(lowerer, "zap_os_setuid", a, true),
        "setgid" => call_void(lowerer, "zap_os_setgid", a, true),
        "kill" => call_void(lowerer, "zap_os_kill", a, true),
        "waitpid" => {
            let handle = lowerer.new_value(Ty::Ptr);
            lowerer.throwing_call(Some(handle), "zap_os_waitpid_open", a);
            build_i64_pair(
                lowerer,
                handle,
                "zap_os_waitpid_pid",
                "zap_os_waitpid_status",
            )
        }
        // os._exit(code) and os.abort() never return and never raise; a plain
        // call is correct (control after it is dead).
        "abort" => call_void(lowerer, "zap_os_abort", a, false),
        "_exit" => call_void(lowerer, "zap_os_exit", a, false),
        // System / spawn / exec (#1789). system returns the raw wait status and
        // never raises; posix_spawn raises on failure and returns the child pid;
        // the exec* family replaces the process image (throwing — they only
        // return on failure, which raises OSError).
        "system" => call_ret(lowerer, "zap_os_system", a, Ty::I64, false),
        "posix_spawn" => call_ret(lowerer, "zap_os_posix_spawn", a, Ty::I64, true),
        "execv" => call_void(lowerer, "zap_os_execv", a, true),
        "execvp" => call_void(lowerer, "zap_os_execvp", a, true),
        "execve" => call_void(lowerer, "zap_os_execve", a, true),
        // System queries (#1784). cpu_count/process_cpu_count never raise;
        // urandom raises ValueError on a negative size (throwing).
        "cpu_count" => call_ret(lowerer, "zap_os_cpu_count", a, Ty::I64, false),
        "process_cpu_count" => call_ret(lowerer, "zap_os_process_cpu_count", a, Ty::I64, false),
        "urandom" => call_ret(lowerer, "zap_os_urandom", a, Ty::Bytes, true),
        "uname" => build_from_handle(
            lowerer,
            "UnameResult",
            "zap_os_uname",
            vec![],
            &[
                ("zap_os_uname_sysname", Ty::Ptr),
                ("zap_os_uname_nodename", Ty::Ptr),
                ("zap_os_uname_release", Ty::Ptr),
                ("zap_os_uname_version", Ty::Ptr),
                ("zap_os_uname_machine", Ty::Ptr),
            ],
        )?,
        "get_terminal_size" => {
            // fd defaults to 1 (stdout), matching CPython.
            let fd = a
                .into_iter()
                .next()
                .unwrap_or_else(|| lowerer.iconst(Ty::I64, 1));
            build_from_handle(
                lowerer,
                "TerminalSize",
                "zap_os_term_open",
                vec![fd],
                &[
                    ("zap_os_term_columns", Ty::I64),
                    ("zap_os_term_lines", Ty::I64),
                ],
            )?
        }
        _ => return Ok(None),
    }))
}
