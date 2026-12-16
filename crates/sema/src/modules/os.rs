//! `os` module — sema facet (ticket #97, D-0056).

use zapc_diag::ErrorCode;
use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_typed_args, ModuleCheck, ModuleConst};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "os", check };

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "os",
    const_ty,
};

/// Type of an `os.<name>` constant attribute access (#1784). The path/OS
/// constants are `str` (compile-time POSIX-portable literals, D-0211). Adding
/// `os` here is also what lets the Python spelling `os.sep` resolve instead of
/// reporting the misleading "unknown name 'os'". The numeric flag/access/wait
/// constants (`O_*`, `F_OK`, `SEEK_*`, `WNOHANG`) are registered alongside their
/// owning sub-issue (#1782/#1780/#1783) so sema and the lowering const table
/// stay in lockstep.
fn const_ty(name: &str) -> Option<Ty> {
    match name {
        "name" | "sep" | "extsep" | "pathsep" | "linesep" | "curdir" | "pardir" | "devnull"
        | "defpath" => Some(Ty::Str),
        // os.access mode flags (#1780): Zap-stable codes translated in the
        // runtime (F_OK=0, X_OK=1, W_OK=2, R_OK=4).
        "F_OK" | "R_OK" | "W_OK" | "X_OK" => Some(Ty::Int64),
        // os.open flag + os.lseek whence constants (#1782): Zap-stable codes
        // translated in the runtime (O_* via ZAP_OPEN_* macros; SEEK_* are the
        // C-standard 0/1/2 and pass through unchanged).
        "O_RDONLY" | "O_WRONLY" | "O_RDWR" | "O_CREAT" | "O_EXCL" | "O_TRUNC" | "O_APPEND"
        | "O_NONBLOCK" | "O_SYNC" | "O_CLOEXEC" | "SEEK_SET" | "SEEK_CUR" | "SEEK_END" => {
            Some(Ty::Int64)
        }
        // os.waitpid options (#1783): Zap-stable WNOHANG translated in the runtime.
        "WNOHANG" => Some(Ty::Int64),
        _ => None,
    }
}

/// The Python `os` process-launch names Zap deliberately does NOT provide
/// (#1789), each mapped to the Zap replacement a user should reach for instead.
/// `os.system` / `os.posix_spawn` / `os.execv` / `os.execvp` / `os.execve` are
/// provided; everything else in the launch surface is omitted with a hint so
/// the diagnostic names the replacement rather than a bare "no such function".
/// The full rationale lives in docs/PYTHON_DIFFERENCES.md.
fn omitted_launch_hint(name: &str) -> Option<&'static str> {
    Some(match name {
        // fork() cannot be made safe under Zap's M:N scheduler and moving GC
        // (it would duplicate only the calling thread, leaving runtime locks and
        // the collector mid-flight).
        "fork" => {
            "os.fork is not available in Zap: forking is unsafe under the \
                   threaded runtime and moving GC. Use os.posix_spawn to launch a \
                   program, or process.Popen / process.run for a managed subprocess"
        }
        // popen returns a CPython text file object; Zap streams through Popen.
        "popen" => {
            "os.popen is not available in Zap. Use process.Popen for a \
                    streaming pipe, or process.run_shell(cmd) to run a shell \
                    command and capture its output"
        }
        // The exec* convenience forms (variadic / PATH+env combos).
        "execl" | "execle" | "execlp" | "execlpe" => {
            "this os.execl* form is not available in Zap. Use os.execv(path, args), \
             os.execvp(file, args) or os.execve(path, args, env) with an explicit \
             argument list"
        }
        "execvpe" => {
            "os.execvpe is not available in Zap. Use os.execve(path, args, \
                      env) with a resolved path, or os.execvp(file, args) to search \
                      PATH with the inherited environment"
        }
        // The spawn* family (P_WAIT / P_NOWAIT modes).
        "spawnl" | "spawnle" | "spawnlp" | "spawnlpe" | "spawnv" | "spawnve" | "spawnvp"
        | "spawnvpe" => {
            "the os.spawn* family is not available in Zap. Use os.posix_spawn(path, \
             args, env) to start a child (then os.waitpid to wait), or process.run \
             for a managed subprocess"
        }
        _ => return None,
    })
}

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    // Deliberately-omitted launch functions (#1789): emit a replacement hint
    // instead of the bare "module has no function" so the fix is obvious.
    if let Some(hint) = omitted_launch_hint(method) {
        checker.error(ErrorCode::ZAP3003, hint.to_owned(), span);
        return Some(Ty::Unknown);
    }
    if method == "getenv" {
        let optional = Ty::Optional(Box::new(Ty::Str));
        let actual = expect_typed_args(
            checker,
            "os",
            method,
            args,
            1,
            &[Ty::Str, optional.clone()],
            span,
        );
        return Some(if args.len() == 2 && actual == Ty::Str {
            Ty::Str
        } else {
            optional
        });
    }
    // os.utime(path) sets times to now; os.utime(path, atime, mtime) sets whole
    // seconds (#1780). Arity is 1 or 3 — a 2-argument form is a mistake (it would
    // silently ignore the lone time), so reject it explicitly.
    if method == "utime" {
        if args.len() != 1 && args.len() != 3 {
            checker.error(
                ErrorCode::ZAP4025,
                format!(
                    "os.utime() takes 1 or 3 argument(s) (path[, atime, mtime]), found {}",
                    args.len()
                ),
                span,
            );
        }
        expect_typed_args(
            checker,
            "os",
            "utime",
            args,
            1,
            &[Ty::Str, Ty::Int64, Ty::Int64],
            span,
        );
        return Some(Ty::Unit);
    }
    // os.path_join is variadic (CPython posixpath.join): at least 2 str
    // arguments, folded pairwise in lowering. Positional only — no seam row, so
    // extra arguments are not capped by the keyword binder (#2028).
    if method == "path_join" {
        if args.len() < 2 {
            checker.error(
                ErrorCode::ZAP4025,
                format!(
                    "os.path_join() takes at least 2 argument(s), found {}",
                    args.len()
                ),
                span,
            );
        }
        for a in args {
            checker.infer(&a.value);
        }
        return Some(Ty::Str);
    }
    let (result, types, min): (Ty, &[Ty], usize) = match method {
        "strerror" => (Ty::Str, &[Ty::Int64], 1),
        "hasenv" => (Ty::Bool, &[Ty::Str], 1),
        "unsetenv" => (Ty::Unit, &[Ty::Str], 1),
        "setenv" | "putenv" => (Ty::Unit, &[Ty::Str, Ty::Str], 2),
        "getpid" => (Ty::Int64, &[], 0),
        "getcwd" | "sep" => (Ty::Str, &[], 0),
        "chdir" | "remove" | "unlink" | "rmdir" | "removedirs" => (Ty::Unit, &[Ty::Str], 1),
        "mkdir" => (Ty::Unit, &[Ty::Str, Ty::Int64], 1),
        "makedirs" => (Ty::Unit, &[Ty::Str, Ty::Int64, Ty::Bool], 1),
        "rename" | "replace" | "renames" => (Ty::Unit, &[Ty::Str, Ty::Str], 2),
        // Permission / ownership / link / timestamp (#1780). All positional.
        "chmod" => (Ty::Unit, &[Ty::Str, Ty::Int64], 2),
        "access" => (Ty::Bool, &[Ty::Str, Ty::Int64], 2),
        "chown" => (Ty::Unit, &[Ty::Str, Ty::Int64, Ty::Int64], 3),
        "umask" => (Ty::Int64, &[Ty::Int64], 1),
        "symlink" | "link" => (Ty::Unit, &[Ty::Str, Ty::Str], 2),
        "readlink" => (Ty::Str, &[Ty::Str], 1),
        "truncate" => (Ty::Unit, &[Ty::Str, Ty::Int64], 2),
        // File-descriptor operations (#1782). All positional.
        "open" => (Ty::Int64, &[Ty::Str, Ty::Int64, Ty::Int64], 2),
        "read" => (Ty::Bytes, &[Ty::Int64, Ty::Int64], 2),
        "write" => (Ty::Int64, &[Ty::Int64, Ty::Bytes], 2),
        "close" | "fsync" => (Ty::Unit, &[Ty::Int64], 1),
        "lseek" => (Ty::Int64, &[Ty::Int64, Ty::Int64, Ty::Int64], 3),
        "pipe" => (Ty::Tuple(vec![Ty::Int64, Ty::Int64]), &[], 0),
        "dup" => (Ty::Int64, &[Ty::Int64], 1),
        "dup2" => (Ty::Int64, &[Ty::Int64, Ty::Int64], 2),
        "ftruncate" => (Ty::Unit, &[Ty::Int64, Ty::Int64], 2),
        "isatty" => (Ty::Bool, &[Ty::Int64], 1),
        "pread" => (Ty::Bytes, &[Ty::Int64, Ty::Int64, Ty::Int64], 3),
        "pwrite" => (Ty::Int64, &[Ty::Int64, Ty::Bytes, Ty::Int64], 3),
        // Process identity / signalling / wait (#1783). POSIX-only; the
        // credential and session calls raise on Windows. Signal numbers are the
        // raw POSIX numbers (0 is a liveness probe), the same ints `process`
        // uses for terminate(15) / kill(9).
        "getppid" | "getuid" | "geteuid" | "getgid" | "getegid" | "setsid" => (Ty::Int64, &[], 0),
        "getgroups" => (Ty::List(Box::new(Ty::Int64)), &[], 0),
        "getlogin" => (Ty::Str, &[], 0),
        "getpgid" => (Ty::Int64, &[Ty::Int64], 1),
        "setuid" | "setgid" => (Ty::Unit, &[Ty::Int64], 1),
        "kill" => (Ty::Unit, &[Ty::Int64, Ty::Int64], 2),
        "waitpid" => (
            Ty::Tuple(vec![Ty::Int64, Ty::Int64]),
            &[Ty::Int64, Ty::Int64],
            2,
        ),
        "abort" => (Ty::Unit, &[], 0),
        "_exit" => (Ty::Unit, &[Ty::Int64], 1),
        // System / spawn / exec (#1789). os.system runs a shell command and
        // returns its raw wait status. os.posix_spawn launches a program without
        // forking (the sanctioned fork replacement) and returns the child pid.
        // The exec* family replaces the current process image and never returns
        // on success. env is a dict[str,str]; an empty dict inherits the parent
        // environment (the Zap `process` convention, documented divergence from
        // CPython's empty-environment meaning).
        "system" => (Ty::Int64, &[Ty::Str], 1),
        "posix_spawn" => (
            Ty::Int64,
            &[
                Ty::Str,
                Ty::List(Box::new(Ty::Str)),
                Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str)),
            ],
            3,
        ),
        "execv" | "execvp" => (Ty::Unit, &[Ty::Str, Ty::List(Box::new(Ty::Str))], 2),
        "execve" => (
            Ty::Unit,
            &[
                Ty::Str,
                Ty::List(Box::new(Ty::Str)),
                Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str)),
            ],
            3,
        ),
        "listdir" => (Ty::List(Box::new(Ty::Str)), &[Ty::Str], 0),
        // os.stat(path, follow_symlinks=True) / os.lstat(path) (#1781): one
        // snapshot syscall; the optional trailing bool selects stat vs lstat.
        "stat" => (
            Ty::Named("Stat".to_owned(), vec![]),
            &[Ty::Str, Ty::Bool],
            1,
        ),
        "lstat" => (Ty::Named("Stat".to_owned(), vec![]), &[Ty::Str], 1),
        "fstat" => (Ty::Named("Stat".to_owned(), vec![]), &[Ty::Int64], 1),
        "scandir" => (
            Ty::List(Box::new(Ty::Named("DirEntry".to_owned(), vec![]))),
            &[Ty::Str],
            0,
        ),
        "walk" => (super::fs::walk_type(), &[Ty::Str, Ty::Bool, Ty::Bool], 1),
        "path_relpath" => (Ty::Str, &[Ty::Str, Ty::Str], 2),
        "path_exists" | "path_isabs" => (Ty::Bool, &[Ty::Str], 1),
        "path_basename" | "path_dirname" | "path_expanduser" | "path_normpath" | "path_abspath" => {
            (Ty::Str, &[Ty::Str], 1)
        }
        // os.path_realpath(path, strict=False) (#2028): strict is an optional bool.
        "path_realpath" => (Ty::Str, &[Ty::Str, Ty::Bool], 1),
        "path_split" | "path_splitext" | "path_splitdrive" => {
            (Ty::Tuple(vec![Ty::Str, Ty::Str]), &[Ty::Str], 1)
        }
        // os.path additions (#2029). Predicates return False (never raise) for a
        // missing path; getsize/get{a,m,c}time/samefile raise OSError like Python.
        "path_isdir" | "path_isfile" | "path_islink" | "path_lexists" => (Ty::Bool, &[Ty::Str], 1),
        "path_getsize" => (Ty::Int64, &[Ty::Str], 1),
        "path_getmtime" | "path_getatime" | "path_getctime" => (Ty::Float64, &[Ty::Str], 1),
        "path_samefile" => (Ty::Bool, &[Ty::Str, Ty::Str], 2),
        "path_commonprefix" | "path_commonpath" => (Ty::Str, &[Ty::List(Box::new(Ty::Str))], 1),
        "path_expandvars" | "path_normcase" => (Ty::Str, &[Ty::Str], 1),
        "path_splitroot" => (Ty::Tuple(vec![Ty::Str, Ty::Str, Ty::Str]), &[Ty::Str], 1),
        "environ" => (Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str)), &[], 0),
        // System queries (#1784). cpu_count/process_cpu_count take no argument
        // and return int64 (0 when indeterminable; Zap has no None scalar).
        "cpu_count" | "process_cpu_count" => (Ty::Int64, &[], 0),
        "urandom" => (Ty::Bytes, &[Ty::Int64], 1),
        "uname" => (Ty::Named("UnameResult".to_owned(), vec![]), &[], 0),
        // os.get_terminal_size(fd=1): the fd is an optional trailing int64.
        "get_terminal_size" => (
            Ty::Named("TerminalSize".to_owned(), vec![]),
            &[Ty::Int64],
            0,
        ),
        _ => return None,
    };
    expect_typed_args(checker, "os", method, args, min, types, span);
    Some(result)
}
