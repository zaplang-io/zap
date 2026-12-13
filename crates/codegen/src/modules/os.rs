//! `os` module — runtime-symbol declarations (ticket #97, D-0056).
//!
//! Environment, working directory, directory entries and path helpers. `str`
//! flows as `ptr` (a `ZapStr*`); booleans flow as `int64` (`!= 0`), normalized
//! to `i1` by the lowerer. See the "os / sys / io / fs / process" section of
//! `zaprt.c`.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let f = cg.ctx.f64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    cg.declare_rt("zap_os_getenv", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_os_unsetenv", &[p.into()], None);
    cg.declare_rt("zap_os_hasenv", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_setenv", &[p.into(), p.into()], None);
    cg.declare_rt("zap_os_putenv", &[p.into(), p.into()], None);
    cg.declare_rt("zap_os_strerror", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_os_getpid", &[], Some(i.into()));
    cg.declare_rt("zap_os_getcwd", &[], Some(p.into()));
    cg.declare_rt("zap_os_chdir", &[p.into()], None);
    cg.declare_rt("zap_os_mkdir", &[p.into(), i.into()], None);
    cg.declare_rt("zap_os_makedirs", &[p.into(), i.into(), i.into()], None);
    cg.declare_rt(
        "zap_os_walk",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    for symbol in ["zap_os_rename", "zap_os_replace", "zap_os_renames"] {
        cg.declare_rt(symbol, &[p.into(), p.into()], None);
    }
    cg.declare_rt("zap_os_removedirs", &[p.into()], None);
    cg.declare_rt("zap_os_remove", &[p.into()], None);
    cg.declare_rt("zap_os_rmdir", &[p.into()], None);
    cg.declare_rt("zap_os_listdir", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_join", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_exists", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_path_basename", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_dirname", &[p.into()], Some(p.into()));
    // Tuple-returning path decomposition (#1030, D-0219): each half is a getter
    // the lowerer assembles into a (str, str) tuple.
    cg.declare_rt("zap_os_path_split_head", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_split_tail", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_splitext_root", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_splitext_ext", &[p.into()], Some(p.into()));
    // Filesystem gaps (#968, D-0211): environment enumeration + the path helpers.
    cg.declare_rt("zap_os_environ", &[], Some(p.into()));
    cg.declare_rt("zap_os_sep", &[], Some(p.into()));
    cg.declare_rt("zap_os_path_isabs", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_path_expanduser", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_normpath", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_abspath", &[p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_os_path_realpath",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_os_path_relpath", &[p.into(), p.into()], Some(p.into()));
    // os.path additions (#2029): predicates + metadata + common-path + expandvars
    // + splitroot getters. normcase / splitdrive are identity / inline (no symbol).
    cg.declare_rt("zap_os_path_isdir", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_path_isfile", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_path_islink", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_path_lexists", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_path_getsize", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_path_getmtime", &[p.into()], Some(f.into()));
    cg.declare_rt("zap_os_path_getatime", &[p.into()], Some(f.into()));
    cg.declare_rt("zap_os_path_getctime", &[p.into()], Some(f.into()));
    cg.declare_rt(
        "zap_os_path_samefile",
        &[p.into(), p.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_os_path_commonprefix", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_commonpath", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_expandvars", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_splitroot_root", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_path_splitroot_tail", &[p.into()], Some(p.into()));
    // System queries (#1784). uname / get_terminal_size return an opaque handle
    // the lowerer reads into the prelude UnameResult / TerminalSize struct.
    cg.declare_rt("zap_os_cpu_count", &[], Some(i.into()));
    cg.declare_rt("zap_os_process_cpu_count", &[], Some(i.into()));
    cg.declare_rt("zap_os_urandom", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_os_uname", &[], Some(p.into()));
    for symbol in [
        "zap_os_uname_sysname",
        "zap_os_uname_nodename",
        "zap_os_uname_release",
        "zap_os_uname_version",
        "zap_os_uname_machine",
    ] {
        cg.declare_rt(symbol, &[p.into()], Some(p.into()));
    }
    cg.declare_rt("zap_os_term_open", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_os_term_columns", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_term_lines", &[p.into()], Some(i.into()));
    // Permission / ownership / link / timestamp (#1780).
    cg.declare_rt("zap_os_chmod", &[p.into(), i.into()], None);
    cg.declare_rt("zap_os_access", &[p.into(), i.into()], Some(i.into()));
    cg.declare_rt("zap_os_chown", &[p.into(), i.into(), i.into()], None);
    cg.declare_rt("zap_os_umask", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_os_symlink", &[p.into(), p.into()], None);
    cg.declare_rt("zap_os_readlink", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_os_link", &[p.into(), p.into()], None);
    cg.declare_rt(
        "zap_os_utime",
        &[p.into(), i.into(), i.into(), i.into()],
        None,
    );
    cg.declare_rt("zap_os_truncate", &[p.into(), i.into()], None);
    // File-descriptor operations (#1782). read/pread hand back a bytes ZapStr*
    // (ptr); open/write/lseek/dup/dup2/pwrite return an int64 fd or count; the
    // void ops close/fsync/ftruncate return nothing. os.pipe() opens an opaque
    // two-fd handle, then reads the read/write ends back by getter.
    cg.declare_rt(
        "zap_os_open",
        &[p.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_os_read", &[i.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_os_write", &[i.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_os_close", &[i.into()], None);
    cg.declare_rt(
        "zap_os_lseek",
        &[i.into(), i.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_os_pipe_open", &[], Some(p.into()));
    cg.declare_rt("zap_os_pipe_r", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_pipe_w", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_dup", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_os_dup2", &[i.into(), i.into()], Some(i.into()));
    cg.declare_rt("zap_os_fsync", &[i.into()], None);
    cg.declare_rt("zap_os_ftruncate", &[i.into(), i.into()], None);
    cg.declare_rt("zap_os_isatty", &[i.into()], Some(i.into()));
    cg.declare_rt(
        "zap_os_pread",
        &[i.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_os_pwrite",
        &[i.into(), p.into(), i.into()],
        Some(i.into()),
    );
    // os.fstat (#1782) builds a Stat from the shared fs stat handle; its runtime
    // symbol zap_fs_fstat_open is declared by the fs facet.
    // Process identity / signalling / wait (#1783). The identity reads return an
    // int64 id; getgroups returns a list[int64] (ptr); getlogin a str (ptr); the
    // setters/kill return nothing; os.waitpid opens a two-int64 handle read back
    // by getter. _exit/abort never return (declared void).
    for symbol in [
        "zap_os_getppid",
        "zap_os_getuid",
        "zap_os_geteuid",
        "zap_os_getgid",
        "zap_os_getegid",
        "zap_os_setsid",
    ] {
        cg.declare_rt(symbol, &[], Some(i.into()));
    }
    cg.declare_rt("zap_os_getgroups", &[], Some(p.into()));
    cg.declare_rt("zap_os_getlogin", &[], Some(p.into()));
    cg.declare_rt("zap_os_getpgid", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_os_setuid", &[i.into()], None);
    cg.declare_rt("zap_os_setgid", &[i.into()], None);
    cg.declare_rt("zap_os_kill", &[i.into(), i.into()], None);
    cg.declare_rt("zap_os_waitpid_open", &[i.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_os_waitpid_pid", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_waitpid_status", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_os_abort", &[], None);
    cg.declare_rt("zap_os_exit", &[i.into()], None);
    // System / spawn / exec (#1789). system(cmd) -> raw status; posix_spawn(path,
    // argv, env) -> pid; the exec* family takes (path/file, argv[, env]) as
    // ptrs (str + list[str] + dict[str,str]) and returns nothing (they replace
    // the image or raise).
    cg.declare_rt("zap_os_system", &[p.into()], Some(i.into()));
    cg.declare_rt(
        "zap_os_posix_spawn",
        &[p.into(), p.into(), p.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_os_execv", &[p.into(), p.into()], None);
    cg.declare_rt("zap_os_execvp", &[p.into(), p.into()], None);
    cg.declare_rt("zap_os_execve", &[p.into(), p.into(), p.into()], None);
}
