/* zap runtime fragment: os_fs.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * os / sys / io / fs / process (ticket #97, D-0056). The system, I/O and
 * process core of the bundled stdlib, dispatched by flat name through the
 * module seam (#121): `os`/`sys`/`io`/`fs`/`process` are compiler-known
 * namespaced modules (`import` accepted but not required), exactly like
 * `signal`/`gc`/`runtime`.
 *
 * Design (flagged in the PR):
 *   - Files are raw int64 fds (no handle object / prelude type); the stdio
 *     handles `sys.std{in,out,err}_fd()` are the constants 0/1/2 (lowered
 *     inline, no runtime call here).
 *   - `fs.stat`-style queries are separate scalar/bool entry points
 *     (`fs.size/is_dir/is_file/exists`) so no stat struct is needed.
 *   - `process.run(list[str])` captures stdout/stderr into temp files (NOT
 *     pipes) and `waitpid`s, so there is no pipe-buffer deadlock and no fork;
 *     it returns a GC `ZapProc` whose three fields the lowerer reads back into
 *     a `(int64, str, str)` tuple = (exit_code, stdout, stderr).
 *   - Fallible calls raise a catchable Zap exception via `zap_panic` (the
 *     message is "<op>: <errno text>"), matching the rest of the runtime.
 *
 * GC safety: a collection only ever runs at a compiled-code safepoint (see
 * zapgc.inc.c), never inside a runtime C call, so GC objects built here and
 * held in C locals stay live for the duration of the call without rooting.
 * The one blocking point (`waitpid`) is wrapped in zap_enter/leave_blocking so
 * a concurrent stop-the-world GC need not wait for this thread (its roots are
 * already flushed; no un-flushed Zap temporaries are live across the wait).
 * ========================================================================== */
#include <dirent.h> /* MinGW-w64 ships a dirent shim over FindFirstFile          */
#include <errno.h>
#include <fcntl.h>
#include <limits.h> /* INT_MIN / INT_MAX: os.strerror range check, env UTF-8 size */
#include <stddef.h> /* offsetof */
#include <wchar.h>
#include <sys/stat.h>
#if defined(ZAP_PLATFORM_POSIX)
#include <poll.h>         /* poll: process streaming no-netpoller fallback       */
#include <pwd.h>          /* getpwnam / getpwuid: os.path_expanduser (#2028)     */
#include <signal.h>       /* kill / SIGTERM / SIGKILL: process.run + os.kill     */
#include <spawn.h>        /* posix_spawn: process.run + os.posix_spawn (POSIX)   */
#include <sys/ioctl.h>    /* TIOCGWINSZ: os.get_terminal_size (#1784)            */
#include <sys/statvfs.h>  /* statvfs: fs.disk_usage (#2034)                      */
#include <sys/time.h>     /* utimes fallback: os.utime (#1780)                   */
#include <sys/utsname.h>  /* uname: os.uname (#1784)                             */
#include <sys/wait.h>     /* waitpid: os.waitpid (#1783)                         */
#include <termios.h>      /* tcgetattr / tcsetattr: sys.getpass echo toggle      */
#include <time.h>         /* nanosleep: process.run timeout poll                 */
#include <unistd.h>       /* fd ops, process identity (#1782/#1783)              */
#endif
#if defined(__APPLE__)
#include <crt_externs.h> /* _NSGetArgc / _NSGetArgv */
#include <mach-o/dyld.h> /* _NSGetExecutablePath */
#endif
#if defined(ZAP_PLATFORM_WINDOWS)
#include <shellapi.h>  /* CommandLineToArgvW */
#include <io.h>        /* _chmod / _access / _chsize / _umask (#1780/#1782)       */
#include <sys/utime.h> /* _utime / struct _utimbuf: os.utime (#1780)              */
#endif

#if defined(ZAP_PLATFORM_POSIX)
extern char **environ; /* process.run passes it to posix_spawnp (Windows inherits
                        * the environment via CreateProcessW, so it is unused) */
#endif

/* Windows opens file descriptors in TEXT mode by default, translating CRLF and
 * stopping at ^Z — corrupting binary data and byte counts. Zap's io/fs surface is
 * byte-exact (Python-faithful binary-safe strings), so every open() ORs in
 * O_BINARY on Windows; it is a no-op (0) on POSIX, keeping those paths unchanged. */
#if defined(ZAP_PLATFORM_WINDOWS)
#define ZAP_O_BINARY O_BINARY
#else
#define ZAP_O_BINARY 0
#endif

/* NUL-terminated copy of a ZapStr for the C-string syscall APIs (ZapStr data is
 * length-prefixed, not NUL-terminated). The buffer is a GC leaf; no safepoint
 * runs inside a runtime call, so holding it in a C local is safe. */
static char *zap_sys_cstr_copy(const ZapStr *s) {
    char *buf = (char *)zap_buf((int64_t)s->len + 1);
    if (s->len > 0) {
        memcpy(buf, s->data, (size_t)s->len);
    }
    buf[s->len] = '\0';
    return buf;
}

/* Raise a catchable Zap exception "<op>: <detail>" (never returns). */
static void zap_sys_fail(const char *op, const char *detail) {
    char buf[512];
    int n = snprintf(buf, sizeof buf, "%s: %s", op, detail);
    if (n < 0) {
        n = 0;
    }
    if (n >= (int)sizeof buf) {
        n = (int)sizeof buf - 1;
    }
    zap_panic(zap_str_new(buf, (int64_t)n));
}

/* Raise a TYPED error "<op>: <detail>" (never returns). The typed companion to
 * `zap_sys_fail`: the os/fs/io surface raises a specific subclass of `Exception`
 * so a caller can tell a missing path from a permission error from an allocation
 * failure, while `except Exception` still catches every one (#1311 introduced
 * the read path; #1320 generalized it across the surface,
 * decisions/lang/1320-os-fs-typed-errors.md). */
static void zap_sys_fail_typed(int64_t type_id, const char *op, const char *detail) {
    char buf[512];
    int n = snprintf(buf, sizeof buf, "%s: %s", op, detail);
    if (n < 0) {
        n = 0;
    }
    if (n >= (int)sizeof buf) {
        n = (int)sizeof buf - 1;
    }
    zap_panic_typed(type_id, zap_str_new(buf, (int64_t)n));
}

static int zap_sys_has_nul(const ZapStr *s) {
    return s->len > 0 && memchr(s->data, '\0', (size_t)s->len) != NULL;
}

static void zap_sys_check_nul(const ZapStr *s, const char *op) {
    if (zap_sys_has_nul(s)) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "embedded NUL character");
    }
}

static char *zap_sys_cstr(const ZapStr *s, const char *op) {
    zap_sys_check_nul(s, op);
    return zap_sys_cstr_copy(s);
}

/* Environment values may contain '=', but names must be nonempty and cannot
 * contain '='. Both are passed to length-unaware OS APIs. */
static int zap_os_env_name_valid(const ZapStr *name) {
    return name->len > 0 && memchr(name->data, '=', (size_t)name->len) == NULL;
}

static void zap_os_check_env_name(const ZapStr *name, const char *op) {
    zap_sys_check_nul(name, op);
    if (!zap_os_env_name_valid(name)) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "invalid environment variable name");
    }
}

/* Snapshot errno and its paths at the failed syscall. Catching a parent
 * OSError preserves the same metadata and message as a subclass catch. */
static void zap_sys_fail_errno_paths(const char *op, int err, const char *path,
                                     const char *path2) {
    int64_t type_id;
    switch (err) {
    case ENOENT: type_id = ZAP_EXC_FILE_NOT_FOUND_ERROR; break;
    case EEXIST: type_id = ZAP_EXC_FILE_EXISTS_ERROR; break;
    case EACCES: case EPERM: type_id = ZAP_EXC_PERMISSION_ERROR; break;
    case EISDIR: type_id = ZAP_EXC_IS_A_DIRECTORY_ERROR; break;
    case ENOTDIR: type_id = ZAP_EXC_NOT_A_DIRECTORY_ERROR; break;
#ifdef EPIPE
    /* #1801: a write to a pipe or socket whose reader has gone. */
    case EPIPE: type_id = ZAP_EXC_BROKEN_PIPE_ERROR; break;
#endif
    default: type_id = ZAP_EXC_OS_ERROR; break;
    }
    const char *detail = strerror(err);
    void *description = zap_str_new(detail, (int64_t)strlen(detail));
    void *message = zap_str_concat(
        zap_str_concat(zap_str_new(op, (int64_t)strlen(op)), zap_str_new(": ", 2)),
        description);
    void *filename = path ? zap_str_new(path, (int64_t)strlen(path)) : NULL;
    void *filename2 = path2 ? zap_str_new(path2, (int64_t)strlen(path2)) : NULL;
    if (filename) {
        message = zap_str_concat(zap_str_concat(message, zap_str_new(": ", 2)), filename);
    }
    if (filename2) {
        message = zap_str_concat(zap_str_concat(message, zap_str_new(" -> ", 4)), filename2);
    }

    ZapException *exc = (ZapException *)zap_exception_new(type_id, message);
    exc->os_errno = err;
    exc->os_strerror = description;
    exc->filename = filename;
    exc->filename2 = filename2;
    zap_raise(exc);
}

static void zap_sys_fail_errno(const char *op, int err) {
    zap_sys_fail_errno_paths(op, err, NULL, NULL);
}

static void zap_sys_fail_path(const char *op, int err, const char *path) {
    zap_sys_fail_errno_paths(op, err, path, NULL);
}

/* --- #1801 / #1800: process-wide I/O policy ---------------------------------
 *
 * SIGPIPE. Like CPython, the program prologue (zap_io_process_init, called from
 * zap_signal_init) sets SIGPIPE to SIG_IGN when it still has the default
 * disposition. A write to a pipe or socket whose reader has gone then fails
 * with EPIPE, which every write path raises as a catchable BrokenPipeError (an
 * OSError) instead of the process dying from signal 13. A user
 * signal.notify(SIGPIPE) / @on_signal installs its own handler over the
 * ignore, so it keeps working. Children start with the default disposition:
 * posix_spawn gets POSIX_SPAWN_SETSIGDEF for SIGPIPE, the exec* family resets
 * SIG_DFL just before replacing the image (restoring the ignore if exec fails),
 * and os.system spawns its shell the same way. An ignore that was inherited
 * from the parent is left alone (zap_sigpipe_ignored stays 0).
 *
 * Exit. An atexit hook flushes stdout, stderr and every queued io.writer at a
 * normal return from main, at sys.exit and after an uncaught exception (all
 * reach exit()). A failed flush exits with status 120, CPython's status for a
 * failed flush at interpreter shutdown. os._exit skips it, as in CPython. */
static int zap_sigpipe_ignored;
static int zap_io_writer_flush_for_exit(void);

static void zap_io_exit_flush(void) {
    int failed = zap_output(1, NULL, 1) != 0;
    if (zap_output(2, NULL, 1) != 0) {
        failed = 1;
    }
    if (zap_io_writer_flush_for_exit()) {
        failed = 1;
    }
    if (failed) {
        _exit(120);
    }
}

void zap_io_process_init(void) {
    static int done;
    if (done) {
        return;
    }
    done = 1;
#if defined(ZAP_PLATFORM_POSIX)
    struct sigaction current;
    if (sigaction(SIGPIPE, NULL, &current) == 0 && !(current.sa_flags & SA_SIGINFO) &&
        current.sa_handler == SIG_DFL) {
        struct sigaction ignore;
        memset(&ignore, 0, sizeof ignore);
        ignore.sa_handler = SIG_IGN;
        sigemptyset(&ignore.sa_mask);
        if (sigaction(SIGPIPE, &ignore, NULL) == 0) {
            zap_sigpipe_ignored = 1;
        }
    }
#endif
    (void)atexit(zap_io_exit_flush);
}

/* print() error check (#1801): plain print writes through C stdout, whose
 * buffer reaches the descriptor at unpredictable points. After each print the
 * lowering calls this; a failed write (EPIPE on a closed pipe, ENOSPC, ...)
 * raises at that print, catchable as OSError / BrokenPipeError. */
void zap_print_check(void) {
    if (!ferror(stdout)) {
        return;
    }
    int error = errno ? errno : EIO;
    clearerr(stdout);
    zap_sys_fail_errno("print", error);
}

#if defined(ZAP_PLATFORM_POSIX)
/* Spawn attributes for a child process (#1801, #2047). The child always starts
 * with an EMPTY signal mask: the runtime blocks SIGQUIT/SIGUSR1/SIGUSR2 at
 * start-up and every signal a program subscribes to (signal.notify /
 * @on_signal / cancel_on) on its own threads, and posix_spawn would otherwise
 * hand that mask to the child, so it could never receive those signals (a
 * subscribed SIGTERM made Popen.terminate() a no-op). Dispositions: with
 * `all_default` every catchable signal is reset to SIG_DFL (the `process`
 * module, CPython subprocess's restore_signals); otherwise only the SIGPIPE
 * ignore this process installed is undone (the `os` spawn family, CPython's
 * os.posix_spawn). Returns 1 when `attr` was initialised (the caller passes it
 * and destroys it), 0 when initialisation failed (spawn without attributes). */
static int zap_spawn_attr(posix_spawnattr_t *attr, int all_default) {
    if (posix_spawnattr_init(attr) != 0) {
        return 0;
    }
    sigset_t mask;
    sigemptyset(&mask);
    sigset_t defaults;
    sigemptyset(&defaults);
    if (all_default) {
        sigfillset(&defaults);
        sigdelset(&defaults, SIGKILL);
        sigdelset(&defaults, SIGSTOP);
    } else if (zap_sigpipe_ignored) {
        sigaddset(&defaults, SIGPIPE);
    }
    short flags = POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETSIGDEF;
    if (posix_spawnattr_setsigmask(attr, &mask) != 0 ||
        posix_spawnattr_setsigdefault(attr, &defaults) != 0 ||
        posix_spawnattr_setflags(attr, flags) != 0) {
        posix_spawnattr_destroy(attr);
        return 0;
    }
    return 1;
}

/* The `os` spawn family's attributes: empty mask, SIGPIPE default (#1801). */
static int zap_spawn_sigattr(posix_spawnattr_t *attr) { return zap_spawn_attr(attr, 0); }

/* exec*: reset an ignore this process installed to SIG_DFL just before the
 * image is replaced. Returns 1 when it changed the disposition; the caller
 * then calls zap_exec_sigpipe_restore if exec returns (it failed). */
static int zap_exec_sigpipe_default(void) {
    struct sigaction current;
    if (!zap_sigpipe_ignored || sigaction(SIGPIPE, NULL, &current) != 0 ||
        (current.sa_flags & SA_SIGINFO) || current.sa_handler != SIG_IGN) {
        return 0;
    }
    struct sigaction dfl;
    memset(&dfl, 0, sizeof dfl);
    dfl.sa_handler = SIG_DFL;
    sigemptyset(&dfl.sa_mask);
    return sigaction(SIGPIPE, &dfl, NULL) == 0;
}

static void zap_exec_sigpipe_restore(int changed) {
    if (changed) {
        struct sigaction ignore;
        memset(&ignore, 0, sizeof ignore);
        ignore.sa_handler = SIG_IGN;
        sigemptyset(&ignore.sa_mask);
        (void)sigaction(SIGPIPE, &ignore, NULL);
    }
}
#endif

/* Raise a typed error that carries one or two paths but no failing-syscall errno
 * (#2016): the `shutil` copy error leaves `fs.SameFileError` /
 * `fs.SpecialFileError` describe a refusal, not an OS failure, so the `errno`
 * slot is 0 while `filename` / `filename2` still carry the offending paths — the
 * same metadata shape an `except OSError as e:` handler reads. Never returns. */
static void zap_fs_typed_paths_fail(int64_t type_id, const char *op,
                                    const char *detail, const char *path,
                                    const char *path2) {
    void *description = zap_str_new(detail, (int64_t)strlen(detail));
    void *message = zap_str_concat(
        zap_str_concat(zap_str_new(op, (int64_t)strlen(op)), zap_str_new(": ", 2)),
        description);
    void *filename = path ? zap_str_new(path, (int64_t)strlen(path)) : NULL;
    void *filename2 = path2 ? zap_str_new(path2, (int64_t)strlen(path2)) : NULL;
    if (filename) {
        message = zap_str_concat(zap_str_concat(message, zap_str_new(": ", 2)), filename);
    }
    if (filename2) {
        message = zap_str_concat(zap_str_concat(message, zap_str_new(" -> ", 4)), filename2);
    }
    ZapException *exc = (ZapException *)zap_exception_new(type_id, message);
    exc->os_errno = 0;
    exc->os_strerror = description;
    exc->filename = filename;
    exc->filename2 = filename2;
    zap_raise(exc);
}

/* fs.SameFileError: `src` and `dst` resolve to the same file (#2016). */
static void zap_fs_same_file_fail(const char *op, const char *src, const char *dst) {
    zap_fs_typed_paths_fail(ZAP_EXC_SAME_FILE_ERROR, op,
                            "source and destination are the same file", src, dst);
}

/* fs.SpecialFileError: `path` is a fifo/socket/device `what` would stream (#2016). */
static void zap_fs_special_file_fail(const char *op, const char *path, const char *what) {
    char detail[160];
    int n = snprintf(detail, sizeof detail, "`%s` is %s", path, what);
    if (n < 0 || n >= (int)sizeof detail) {
        snprintf(detail, sizeof detail, "a special file cannot be copied");
    }
    zap_fs_typed_paths_fail(ZAP_EXC_SPECIAL_FILE_ERROR, op, detail, path, NULL);
}

/* Raise a typed error from an already-built ZapStr message (no paths, no errno).
 * Used for the aggregated `fs.copytree` failure (#2021), whose message lists
 * every entry that could not be copied. Never returns. */
static void zap_fs_typed_msg_fail(int64_t type_id, void *message) {
    ZapException *exc = (ZapException *)zap_exception_new(type_id, message);
    exc->os_errno = 0;
    exc->os_strerror = NULL;
    exc->filename = NULL;
    exc->filename2 = NULL;
    zap_raise(exc);
}

void *zap_os_strerror(int64_t code) {
    if (code < INT_MIN || code > INT_MAX) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "os.strerror", "error code is outside the native int range");
    }
    const char *detail = strerror((int)code);
    return zap_str_new(detail, (int64_t)strlen(detail));
}

/* An allocation failure -> `MemoryError` (#882 / #1320), never a bare
 * `Exception`; still catchable by `except Exception`. Never returns. */
static void zap_sys_oom(const char *op) {
    zap_sys_fail_typed(ZAP_EXC_MEMORY_ERROR, op, "out of memory");
}

/* --- os: environment -------------------------------------------------------- */

/* Keep snapshots and POSIX spawn's use of environ synchronized with setters.
 * Critical sections use native memory and must not allocate Zap objects or
 * raise exceptions while holding this lock. */
static pthread_mutex_t zap_os_env_lock = PTHREAD_MUTEX_INITIALIZER;

#if defined(ZAP_PLATFORM_WINDOWS)
static int zap_win_path_errno(DWORD err);

static wchar_t *zap_win_env_utf16(const ZapStr *str, const char *op) {
    if (str->len == 0) {
        wchar_t *empty = (wchar_t *)zap_buf(sizeof(wchar_t));
        empty[0] = L'\0';
        return empty;
    }
    int n = str->len <= INT_MAX
        ? MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, str->data, (int)str->len, NULL, 0)
        : 0;
    if (!n) {
        if (op) {
            zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "invalid UTF-8 environment text");
        }
        return NULL;
    }
    wchar_t *wide = (wchar_t *)zap_buf(((int64_t)n + 1) * sizeof(wchar_t));
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, str->data, (int)str->len, wide, n);
    wide[n] = L'\0';
    return wide;
}

static void *zap_win_env_utf8(const wchar_t *wide, int len) {
    if (!len) {
        return zap_str_new("", 0);
    }
    int n = WideCharToMultiByte(CP_UTF8, 0, wide, len, NULL, 0, NULL, NULL);
    char *bytes = (char *)zap_buf(n);
    WideCharToMultiByte(CP_UTF8, 0, wide, len, bytes, n, NULL, NULL);
    return zap_str_adopt(bytes, n);
}

static void *zap_win_getenv(const wchar_t *name, void *fallback) {
    DWORD capacity = 0;
    wchar_t *value = NULL;
    for (;;) {
        pthread_mutex_lock(&zap_os_env_lock);
        SetLastError(ERROR_SUCCESS);
        DWORD count = GetEnvironmentVariableW(name, value, capacity);
        DWORD err = GetLastError();
        pthread_mutex_unlock(&zap_os_env_lock);
        if (count == 0) {
            if (err == ERROR_SUCCESS) {
                return zap_str_new("", 0);
            }
            if (err == ERROR_ENVVAR_NOT_FOUND) {
                return fallback;
            }
            zap_sys_fail_errno("os.getenv", zap_win_path_errno(err));
        }
        if (count < capacity) {
            return zap_win_env_utf8(value, (int)count);
        }
        capacity = count;
        value = (wchar_t *)zap_buf((int64_t)count * sizeof(wchar_t));
    }
}
#endif

/* A NULL fallback and result represent None. A present empty value is a
 * non-null, zero-length Zap string. */
void *zap_os_getenv(void *name_, void *fallback) {
    const ZapStr *name = (const ZapStr *)name_;
    zap_os_check_env_name(name, "os.getenv");
#if defined(ZAP_PLATFORM_WINDOWS)
    return zap_win_getenv(zap_win_env_utf16(name, "os.getenv"), fallback);
#else
    const char *key = zap_sys_cstr_copy(name);
    pthread_mutex_lock(&zap_os_env_lock);
    const char *value = getenv(key);
    int found = value != NULL;
    char *copy = found ? strdup(value) : NULL;
    pthread_mutex_unlock(&zap_os_env_lock);
    if (!found) {
        return fallback;
    }
    if (!copy) {
        zap_sys_oom("os.getenv");
    }
    void *result = zap_str_new(copy, (int64_t)strlen(copy));
    free(copy);
    return result;
#endif
}

int64_t zap_os_hasenv(void *name_) {
    const ZapStr *name = (const ZapStr *)name_;
    if (zap_sys_has_nul(name) || !zap_os_env_name_valid(name)) {
        return 0;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    wchar_t *key = zap_win_env_utf16(name, NULL);
    if (!key) {
        return 0;
    }
    pthread_mutex_lock(&zap_os_env_lock);
    SetLastError(ERROR_SUCCESS);
    int found = GetEnvironmentVariableW(key, NULL, 0) != 0 || GetLastError() == ERROR_SUCCESS;
    pthread_mutex_unlock(&zap_os_env_lock);
    return found;
#else
    const char *key = zap_sys_cstr_copy(name);
    pthread_mutex_lock(&zap_os_env_lock);
    int64_t found = getenv(key) != NULL;
    pthread_mutex_unlock(&zap_os_env_lock);
    return found;
#endif
}

static void zap_os_assign_env(void *name_, const ZapStr *value, const char *op) {
    const ZapStr *name = (const ZapStr *)name_;
    zap_os_check_env_name(name, op);
    if (value) {
        zap_sys_check_nul(value, op);
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    wchar_t *key = zap_win_env_utf16(name, op);
    wchar_t *wide = value ? zap_win_env_utf16(value, op) : NULL;
    pthread_mutex_lock(&zap_os_env_lock);
    /* The CRT caches environment values used by runtime configuration.
     * Its empty-value operation deletes the entry, so set the native
     * value afterwards to preserve a deliberately empty variable. */
    (void)_wputenv_s(key, wide ? wide : L"");
    BOOL ok = SetEnvironmentVariableW(key, wide);
    DWORD err = ok ? ERROR_SUCCESS : GetLastError();
    pthread_mutex_unlock(&zap_os_env_lock);
    if (!ok && (value || err != ERROR_ENVVAR_NOT_FOUND)) {
        zap_sys_fail_errno(op, zap_win_path_errno(err));
    }
#else
    const char *key = zap_sys_cstr_copy(name);
    const char *text = value ? zap_sys_cstr_copy(value) : NULL;
    pthread_mutex_lock(&zap_os_env_lock);
    int rc = text ? setenv(key, text, 1) : unsetenv(key);
    int err = errno;
    pthread_mutex_unlock(&zap_os_env_lock);
    if (rc != 0) {
        zap_sys_fail_errno(op, err);
    }
#endif
}

void zap_os_setenv(void *name, void *value) {
    zap_os_assign_env(name, (const ZapStr *)value, "os.setenv");
}

void zap_os_putenv(void *key, void *value) {
    zap_os_assign_env(key, (const ZapStr *)value, "os.putenv");
}

void zap_os_unsetenv(void *key) {
    zap_os_assign_env(key, NULL, "os.unsetenv");
}

/* os.getpid() -> int64. */
int64_t zap_os_getpid(void) { return (int64_t)getpid(); }

/* --- os: working directory & entries ---------------------------------------- */

/* os.getcwd() -> str. */
void *zap_os_getcwd(void) {
    char buf[4096];
    if (getcwd(buf, sizeof buf) == NULL) {
        zap_sys_fail_errno("os.getcwd", errno);
    }
    return zap_str_new(buf, (int64_t)strlen(buf));
}

/* os.chdir(path). */
void zap_os_chdir(void *path_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.chdir");
    if (chdir(path) != 0) {
        zap_sys_fail_path("os.chdir", errno, path);
    }
}

static int zap_fs_dir_mode(int64_t mode, const char *op);
static int zap_fs_mkdir_one(const char *path, int mode);

void zap_os_mkdir(void *path_, int64_t mode) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.mkdir");
    if (zap_fs_mkdir_one(path, zap_fs_dir_mode(mode, "os.mkdir")) != 0) {
        zap_sys_fail_path("os.mkdir", errno, path);
    }
}

/* os.remove(path): unlink a file. */
void zap_os_remove(void *path_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.remove");
    if (unlink(path) != 0) {
        zap_sys_fail_path("os.remove", errno, path);
    }
}

/* os.rmdir(path): remove an empty directory. */
void zap_os_rmdir(void *path_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.rmdir");
    if (rmdir(path) != 0) {
        zap_sys_fail_path("os.rmdir", errno, path);
    }
}

/* os.listdir(path) / fs.listdir(path) -> list[str]: entry names (excluding
 * "." and ".."), in unspecified order. */
void *zap_os_listdir(void *path_) {
    char *path = zap_sys_cstr((const ZapStr *)path_, "os.listdir");
    DIR *d = opendir(path);
    if (d == NULL) {
        zap_sys_fail_path("os.listdir", errno, path);
    }
    void *out = zap_list_new();
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) {
            continue;
        }
        zap_list_push_ptr(out, zap_str_new(e->d_name, (int64_t)strlen(e->d_name)));
    }
    closedir(d);
    return out;
}

/* --- os.path helpers (flat names: Zap dispatch is `module.method`) ---------- */

/* Is `c` a path separator? Zap uses '/' as its one portable, Python-readable
 * separator on every platform; on Windows a '\\' that appears in user input (or
 * a native API result) is ALSO a separator, so join recognises it rather than
 * doubling it. POSIX is unchanged ('/' only). */
static int zap_path_is_sep(char c) {
#if defined(ZAP_PLATFORM_WINDOWS)
    return c == '/' || c == '\\';
#else
    return c == '/';
#endif
}

/* Is `b` absolute (so a join should discard the left operand)? POSIX: a leading
 * '/'. Windows (Python-faithful): a leading separator OR a drive-qualified path
 * like "C:\\x" / "C:/x" (os.path.join("a", "C:\\x") -> "C:\\x"). */
static int zap_path_is_abs(const ZapStr *b) {
    if (b->len > 0 && zap_path_is_sep(b->data[0])) {
        return 1;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    if (b->len >= 2 && b->data[1] == ':' &&
        ((b->data[0] >= 'A' && b->data[0] <= 'Z') ||
         (b->data[0] >= 'a' && b->data[0] <= 'z'))) {
        return 1;
    }
#endif
    return 0;
}

/* os.path_join(a, b): join with a single '/'. An absolute `b` replaces `a`.
 * The inserted separator is always '/' (Zap's portable, Python-readable choice,
 * accepted by every Windows API); an existing trailing '/' or '\\' on `a` is not
 * doubled. */
void *zap_os_path_join(void *a_, void *b_) {
    ZapStr *a = (ZapStr *)a_;
    ZapStr *b = (ZapStr *)b_;
    if (b->len > 0 && zap_path_is_abs(b)) {
        return zap_str_new(b->data, b->len);
    }
    if (a->len == 0) {
        return zap_str_new(b->data, b->len);
    }
    int need_sep = !zap_path_is_sep(a->data[a->len - 1]);
    int64_t n = a->len + (need_sep ? 1 : 0) + b->len;
    char *buf = (char *)zap_buf(n);
    memcpy(buf, a->data, (size_t)a->len);
    int64_t off = a->len;
    if (need_sep) {
        buf[off++] = '/';
    }
    memcpy(buf + off, b->data, (size_t)b->len);
    return zap_str_new(buf, n);
}

/* os.path_exists(path) -> bool. */
int64_t zap_os_path_exists(void *path_) {
    const ZapStr *path = (const ZapStr *)path_;
    if (zap_sys_has_nul(path)) {
        return 0;
    }
    return access(zap_sys_cstr_copy(path), F_OK) == 0 ? 1 : 0;
}

/* os.path_basename(path): the final component, == posixpath.basename and the
 * tail of os.path_split (#2028 aligns these: new ADR superseding D-0219's
 * "POSIX-command" split). "" for a trailing-slash path, the whole string when
 * there is no '/'. */
void *zap_os_path_basename(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    int64_t i = p->len;
    while (i > 0 && p->data[i - 1] != '/') {
        i--; /* i = index just past the last '/', or 0 when there is none */
    }
    return zap_str_new(p->data + i, p->len - i);
}

/* os.path_dirname(path): everything up to the last '/', == posixpath.dirname and
 * the head of os.path_split (#2028). The trailing separator is stripped unless
 * the head is all separators; "" (not ".") when there is no '/', "//" preserved
 * for a double-slash root. */
void *zap_os_path_dirname(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    int64_t i = p->len;
    while (i > 0 && p->data[i - 1] != '/') {
        i--;
    }
    int64_t hlen = i;
    int all_slash = 1;
    for (int64_t k = 0; k < hlen; k++) {
        if (p->data[k] != '/') {
            all_slash = 0;
            break;
        }
    }
    if (hlen > 0 && !all_slash) {
        while (hlen > 0 && p->data[hlen - 1] == '/') {
            hlen--;
        }
    }
    return zap_str_new(p->data, hlen);
}

/* --- path split / splitext (#1030, D-0219) ---------------------------------
 *
 * CPython `os.path.split` / `os.path.splitext`, returned as a `(str, str)`
 * tuple built by the lowerer from these getters. These deliberately differ from
 * `path_basename`/`path_dirname` above (POSIX-command semantics): `split`
 * strips trailing separators from the head only when the head is not all
 * separators, keeps the tail empty for a trailing-slash path, and gives an empty
 * head (not ".") when there is no separator — the exact `posixpath.split`
 * contract. */

/* os.path_split head: everything up to and excluding the last '/', with trailing
 * separators stripped unless the head is all separators (posixpath.split[0]). */
void *zap_os_path_split_head(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    int64_t i = p->len;
    while (i > 0 && p->data[i - 1] != '/') {
        i--; /* i = index just past the last '/', or 0 when there is none */
    }
    int64_t hlen = i;
    int all_slash = 1;
    for (int64_t k = 0; k < hlen; k++) {
        if (p->data[k] != '/') {
            all_slash = 0;
            break;
        }
    }
    if (hlen > 0 && !all_slash) {
        while (hlen > 0 && p->data[hlen - 1] == '/') {
            hlen--;
        }
    }
    return zap_str_new(p->data, hlen);
}

/* os.path_split tail: the final component (posixpath.split[1]); "" for a
 * trailing-slash path, the whole string when there is no '/'. */
void *zap_os_path_split_tail(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    int64_t i = p->len;
    while (i > 0 && p->data[i - 1] != '/') {
        i--;
    }
    return zap_str_new(p->data + i, p->len - i);
}

/* Byte offset of the extension-splitting '.' (posixpath.splitext), or -1 when
 * there is no extension: the last '.' that comes after the last '/' and is not
 * part of a run of leading dots in the final component. */
static int64_t zap_os_splitext_dot(const ZapStr *p) {
    int64_t sep = -1, dot = -1;
    for (int64_t i = 0; i < p->len; i++) {
        if (p->data[i] == '/') {
            sep = i;
        } else if (p->data[i] == '.') {
            dot = i;
        }
    }
    if (dot > sep) {
        int64_t fi = sep + 1;
        while (fi < dot) {
            if (p->data[fi] != '.') {
                return dot;
            }
            fi++;
        }
    }
    return -1;
}

/* os.path_splitext root: the path without its extension (posixpath.splitext[0]). */
void *zap_os_path_splitext_root(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    int64_t d = zap_os_splitext_dot(p);
    return d < 0 ? zap_str_new(p->data, p->len) : zap_str_new(p->data, d);
}

/* os.path_splitext ext: the extension incl. the leading '.', or "" when none
 * (posixpath.splitext[1]). */
void *zap_os_path_splitext_ext(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    int64_t d = zap_os_splitext_dot(p);
    return d < 0 ? zap_str_new("", 0) : zap_str_new(p->data + d, p->len - d);
}

/* --- sys -------------------------------------------------------------------- */

#if defined(__APPLE__)
static int zap_prog_argc(void) { return *_NSGetArgc(); }
static char **zap_prog_argv(void) { return *_NSGetArgv(); }
#elif defined(ZAP_PLATFORM_WINDOWS)
/* Captured before user code can change the environment or launch subprocesses. */
static wchar_t *zap_run_argv0;
__attribute__((constructor)) static void zap_capture_run_argv0(void) {
    const wchar_t *key = L"_ZAP_INTERNAL_RUN_ARGV0";
    DWORD n = GetEnvironmentVariableW(key, NULL, 0);
    if (n == 0) {
        return;
    }
    wchar_t *source = malloc((size_t)n * sizeof(*source));
    if (source && GetEnvironmentVariableW(key, source, n) == n - 1) {
        zap_run_argv0 = source;
    } else {
        free(source);
    }
    SetEnvironmentVariableW(key, NULL);
}
#else
/* On ELF platforms the dynamic loader passes (argc, argv, envp) to init-array
 * constructors; capture them for sys.argv (there is no argv parameter on the
 * compiled `main`, which has the C signature `int main(void)`). */
static int zap_saved_argc = 0;
static char **zap_saved_argv = NULL;
__attribute__((constructor)) static void zap_capture_argv(int argc, char **argv,
                                                          char **envp) {
    (void)envp;
    zap_saved_argc = argc;
    zap_saved_argv = argv;
}
static int zap_prog_argc(void) { return zap_saved_argc; }
static char **zap_prog_argv(void) { return zap_saved_argv; }
#endif

/* The replacement decoder is defined in bytes.inc.c. */
static void *zap_utf8_decode_replace(const unsigned char *d, int64_t n);

/* sys.argv() -> list[str]: the process arguments (argv[0] is the program). */
void *zap_sys_argv(void) {
    void *out = zap_list_new();
#if defined(ZAP_PLATFORM_WINDOWS)
    int argc;
    wchar_t **argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    if (!argv) {
        return out;
    }
    for (int i = 0; i < argc; i++) {
        const wchar_t *arg = i == 0 && zap_run_argv0 ? zap_run_argv0 : argv[i];
        zap_list_push_ptr(out, zap_win_env_utf8(arg, (int)wcslen(arg)));
    }
    LocalFree(argv);
#else
    int argc = zap_prog_argc();
    char **argv = zap_prog_argv();
    for (int i = 0; i < argc && argv != NULL && argv[i] != NULL; i++) {
        zap_list_push_ptr(out, zap_utf8_decode_replace(
            (const unsigned char *)argv[i], (int64_t)strlen(argv[i])));
    }
#endif
    return out;
}

/* sys.platform() -> str. Mirrors CPython's sys.platform values ("win32" on all
 * Windows, 64-bit included, per Python convention). */
void *zap_sys_platform(void) {
#if defined(__APPLE__)
    return zap_str_new("darwin", 6);
#elif defined(__linux__)
    return zap_str_new("linux", 5);
#elif defined(ZAP_PLATFORM_WINDOWS)
    return zap_str_new("win32", 5);
#else
    return zap_str_new("unknown", 7);
#endif
}

/* The OS image path is independent of argv[0] and the current directory. */
void *zap_sys_executable(void) {
    const char *op = "sys.executable";
#if defined(ZAP_PLATFORM_WINDOWS)
    for (DWORD cap = 256; cap <= 32768; cap *= 2) {
        wchar_t *path = (wchar_t *)zap_buf((int64_t)cap * sizeof(*path));
        DWORD n = GetModuleFileNameW(NULL, path, cap);
        if (n == 0) {
            zap_sys_fail_errno(op, zap_win_path_errno(GetLastError()));
        }
        if (n < cap) {
            return zap_win_env_utf8(path, (int)n);
        }
    }
    zap_sys_fail_errno(op, ENAMETOOLONG);
#elif defined(__APPLE__)
    uint32_t cap = 0;
    (void)_NSGetExecutablePath(NULL, &cap);
    char *path = (char *)zap_buf(cap);
    if (_NSGetExecutablePath(path, &cap) != 0) {
        zap_sys_fail_errno(op, ENAMETOOLONG);
    }
    char *resolved = realpath(path, NULL);
    if (!resolved) {
        zap_sys_fail_errno(op, errno);
    }
    void *text = zap_utf8_decode_replace((const unsigned char *)resolved,
                                         (int64_t)strlen(resolved));
    free(resolved);
    return text;
#elif defined(__linux__)
    for (size_t cap = 256; cap <= 1024 * 1024; cap *= 2) {
        char *path = (char *)zap_buf((int64_t)cap);
        ssize_t n = readlink("/proc/self/exe", path, cap);
        if (n < 0) {
            zap_sys_fail_errno(op, errno);
        }
        if ((size_t)n < cap) {
            return zap_utf8_decode_replace((const unsigned char *)path, (int64_t)n);
        }
    }
    zap_sys_fail_errno(op, ENAMETOOLONG);
#else
    zap_sys_fail_errno(op, ENOSYS);
#endif
    return NULL;
}

/* O_CLOEXEC equivalent (#2035: mkstemp returns a close-on-exec fd; #1793: so
 * does io.open) — a child from exec* must not inherit it, matching CPython's
 * non-inheritable descriptors (PEP 446). POSIX O_CLOEXEC where available;
 * Windows _O_NOINHERIT; 0 if neither exists. */
#if defined(ZAP_PLATFORM_WINDOWS)
#define ZAP_O_CLOEXEC _O_NOINHERIT
#elif defined(O_CLOEXEC)
#define ZAP_O_CLOEXEC O_CLOEXEC
#else
#define ZAP_O_CLOEXEC 0
#endif

/* --- io: fd-based file I/O -------------------------------------------------- */

/* A parsed open() mode (#1793), CPython's rules: exactly one of r / w / a / x,
 * optionally '+' (update), and at most one of 'b' / 't'; no character twice and
 * nothing else. */
typedef struct {
    char base;  /* 'r', 'w', 'a' or 'x' */
    int plus;   /* '+' present           */
    int binary; /* 'b' present           */
} ZapOpenMode;

static void zap_io_bad_mode(const char *op, const char *why, const char *mode) {
    char m[160];
    if (why) {
        snprintf(m, sizeof m, "%s", why);
    } else {
        snprintf(m, sizeof m, "invalid mode: '%.64s'", mode);
    }
    zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, m);
}

static ZapOpenMode zap_io_parse_mode(const char *mode, const char *op) {
    ZapOpenMode m = {0, 0, 0};
    int seen_t = 0;
    unsigned seen = 0; /* bit per accepted character */
    const char *chars = "rwaxbt+";
    if (!*mode) {
        zap_io_bad_mode(op, NULL, mode);
    }
    for (const char *p = mode; *p; p++) {
        const char *at = strchr(chars, *p);
        if (!at) {
            zap_io_bad_mode(op, NULL, mode);
        }
        unsigned bit = 1u << (unsigned)(at - chars);
        if (seen & bit) {
            zap_io_bad_mode(op, NULL, mode);
        }
        seen |= bit;
        switch (*p) {
        case 'r':
        case 'w':
        case 'a':
        case 'x':
            if (m.base) {
                zap_io_bad_mode(op, "must have exactly one of create/read/write/append mode", mode);
            }
            m.base = *p;
            break;
        case '+':
            m.plus = 1;
            break;
        case 'b':
            m.binary = 1;
            break;
        default: /* 't' */
            seen_t = 1;
            break;
        }
    }
    if (m.binary && seen_t) {
        zap_io_bad_mode(op, "can't have text and binary mode at once", mode);
    }
    if (!m.base) {
        zap_io_bad_mode(op, "must have exactly one of create/read/write/append mode", mode);
    }
    return m;
}

/* The open(2) flags for a parsed mode. */
static int zap_io_mode_oflags(ZapOpenMode m) {
    int rw = m.plus ? O_RDWR : (m.base == 'r' ? O_RDONLY : O_WRONLY);
    switch (m.base) {
    case 'w':
        return rw | O_CREAT | O_TRUNC;
    case 'a':
        return rw | O_CREAT | O_APPEND;
    case 'x':
        return rw | O_CREAT | O_EXCL;
    default:
        return rw;
    }
}

/* io.open(path, mode="r") -> fd (#1793). Modes follow open(): r / w / a / x,
 * optional '+', optional 'b' or 't' (no effect on a raw descriptor beyond
 * O_BINARY on Windows). 'x' creates exclusively and raises FileExistsError when
 * the path exists. A new file is 0666 reduced by the umask and every fd is
 * close-on-exec, like the File object's open. */
int64_t zap_io_open(void *path_, void *mode_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "io.open");
    const char *mode = zap_sys_cstr((const ZapStr *)mode_, "io.open");
    ZapOpenMode m = zap_io_parse_mode(mode, "io.open");
    int fd = open(path, zap_io_mode_oflags(m) | ZAP_O_BINARY | ZAP_O_CLOEXEC, 0666);
    if (fd < 0) {
        zap_sys_fail_path("io.open", errno, path);
    }
    return (int64_t)fd;
}

static void *zap_stdin_read_once(int64_t n);

/* io.read(fd, n) -> str: up to `n` bytes ("" at EOF). */
void *zap_io_read(int64_t fd, int64_t n) {
    if (fd == 0) {
        return zap_stdin_read_once(n);
    }
    if (n < 0) {
        n = 0;
    }
    char *buf = (char *)zap_buf(n > 0 ? n : 1);
    ssize_t got;
    do {
        got = read((int)fd, buf, (size_t)n);
    } while (got < 0 && errno == EINTR);
    if (got < 0) {
        zap_sys_fail_errno("io.read", errno);
    }
    return zap_str_new(buf, (int64_t)got);
}

void zap_print_options(int64_t fd, void *data, int64_t flush) {
    int error = fd < 0 || fd > INT_MAX ? EBADF : zap_output((int)fd, data, flush != 0);
    if (error) {
        zap_sys_fail_errno("print", error);
    }
}

/* io.write(fd, data) -> int64: bytes written (the full string). */
int64_t zap_io_write(int64_t fd, void *data_) {
    ZapStr *s = (ZapStr *)data_;
    if (fd < 0 || fd > INT_MAX) {
        zap_sys_fail_errno("io.write", EBADF);
    }
    zap_order_after_stdout(fd);
    ZapPipeGuard guard;
    int error = zap_pipe_guard_begin(&guard, fd);
    if (!error) {
        error = zap_write_all((int)fd, s->data, (size_t)s->len);
        zap_pipe_guard_end(&guard, error);
    }
    if (error) {
        zap_sys_fail_errno("io.write", error);
    }
    return s->len;
}

static int zap_io_writers_flush_fd(int64_t fd);

/* io.close(fd). Queued io.writer bytes for `fd` are written first (#1800). */
void zap_io_close(int64_t fd) {
    int pending = zap_io_writers_flush_fd(fd);
    if (close((int)fd) != 0) {
        zap_sys_fail_errno("io.close", errno);
    }
    if (pending) {
        zap_sys_fail_errno("io.close", pending);
    }
}

/* io.isatty(fd) -> int64 0/1 (#1685): is `fd` connected to a terminal? A pure,
 * infallible query — it never raises and never touches the descriptor's offset
 * or the terminal state. A bad / closed / non-terminal descriptor reads as 0
 * (false), matching CPython `os.isatty`, which also folds EBADF into `False`
 * rather than raising. Two descriptors in one process answer independently, so
 * a program can tell a redirected stream from a console. */
int64_t zap_io_isatty(int64_t fd) {
#if defined(ZAP_PLATFORM_WINDOWS)
    return _isatty((int)fd) ? 1 : 0;
#else
    return isatty((int)fd) ? 1 : 0;
#endif
}

/* --- fs: path-oriented convenience + metadata ------------------------------- */

/* Read an entire open fd to a fresh ZapStr (for regular files; uses the file
 * size when seekable, otherwise grows). Caller handles open/close.
 *
 * The `lseek(SEEK_END)` size is trusted ONLY for a regular file (#1320): for a
 * directory, a pipe, or a character device, `lseek` either fails or returns a
 * meaningless (possibly huge) value, and trusting it as the initial allocation
 * drove an out-of-memory abort before the subsequent `read` could surface the
 * real error (a directory `read` returns `EISDIR`). An `fstat` gate falls back
 * to the 4096-byte growth path for every non-regular fd, so such a read now
 * reaches the `EISDIR`/other errno -> `OSError` path cleanly instead of OOMing. */
static void *zap_read_all_fd(int fd) {
    struct stat rst;
    int is_regular = (fstat(fd, &rst) == 0) && S_ISREG(rst.st_mode);
    off_t end = is_regular ? lseek(fd, 0, SEEK_END) : (off_t)-1;
    int64_t cap = (end > 0) ? (int64_t)end : 4096;
    if (end >= 0) {
        lseek(fd, 0, SEEK_SET);
    }
    char *buf = (char *)zap_buf(cap);
    int64_t got = 0;
    for (;;) {
        if (got == cap) {
            int64_t ncap = cap * 2;
            char *nb = (char *)zap_buf(ncap);
            memcpy(nb, buf, (size_t)got);
            buf = nb;
            cap = ncap;
        }
        ssize_t r = read(fd, buf + got, (size_t)(cap - got));
        if (r < 0) {
            if (errno == EINTR) {
                continue;
            }
            return NULL;  /* Preserve errno for the caller's cleanup. */
        }
        if (r == 0) {
            break;
        }
        got += (int64_t)r;
    }
    return zap_str_new(buf, got);
}

/* Strict UTF-8 well-formedness (#2033): the RFC 3629 subset — rejects overlong
 * encodings, UTF-16 surrogates (U+D800..U+DFFF) and code points above U+10FFFF.
 * Self-contained here because os_fs.inc.c is #included into the translation unit
 * AHEAD of bytes.inc.c, so bytes.inc.c's `zap_utf8_valid` (same RFC 3629 rules)
 * is not yet in scope; the two are kept in step deliberately. #1796 will fold the
 * fs text-read validation into the shared io decode path. */
static int zap_fs_utf8_ok(const unsigned char *d, int64_t n) {
    int64_t i = 0;
    while (i < n) {
        unsigned char c = d[i];
        if (c < 0x80) {
            i++;
            continue;
        }
        int w;
        uint32_t cp;
        uint32_t min;
        if ((c & 0xE0) == 0xC0) {
            w = 2;
            cp = c & 0x1F;
            min = 0x80;
        } else if ((c & 0xF0) == 0xE0) {
            w = 3;
            cp = c & 0x0F;
            min = 0x800;
        } else if ((c & 0xF8) == 0xF0) {
            w = 4;
            cp = c & 0x07;
            min = 0x10000;
        } else {
            return 0;
        }
        if (i + w > n) {
            return 0;
        }
        for (int k = 1; k < w; k++) {
            unsigned char cc = d[i + k];
            if ((cc & 0xC0) != 0x80) {
                return 0;
            }
            cp = (cp << 6) | (uint32_t)(cc & 0x3F);
        }
        if (cp < min || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) {
            return 0;
        }
        i += w;
    }
    return 1;
}

/* Validate a freshly-read whole-file buffer as text (#2033): a text read must
 * never hand back an invalid `str`, so invalid UTF-8 raises a catchable
 * ValueError (the same fault `str(bytes)` raises for ill-formed input), rather
 * than returning a corrupt string. `s` is the ZapStr from `zap_read_all_fd`. */
static void zap_fs_validate_text(void *s, const char *op) {
    const ZapStr *str = (const ZapStr *)s;
    if (!zap_fs_utf8_ok((const unsigned char *)str->data, str->len)) {
        char msg[64];
        int m = snprintf(msg, sizeof msg, "%s: invalid UTF-8", op);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new(msg, (m > 0 && m < (int)sizeof msg) ? m : 0));
    }
}

/* Write all of `data` to `fd`, then close `fd`, returning the number of bytes
 * written (#2033). On ANY write or close error the fd is closed first (no
 * descriptor leak on the error path — the bug where a raising write skipped the
 * caller's `close`), then a catchable OSError is raised with `path` attached. A
 * short write loops; EINTR retries. `close` failures (NFS / quota reported only
 * at close) are surfaced, not swallowed. */
static int64_t zap_fs_write_close(int fd, void *data_, const char *op, const char *path) {
    const ZapStr *s = (const ZapStr *)data_;
    const char *p = (const char *)s->data;
    int64_t left = s->len;
    while (left > 0) {
        ssize_t w = write(fd, p, (size_t)left);
        if (w < 0) {
            if (errno == EINTR) {
                continue;
            }
            int e = errno;
            close(fd);
            errno = e;
            zap_sys_fail_path(op, errno, path);
        }
        p += w;
        left -= w;
    }
    if (close(fd) != 0) {
        zap_sys_fail_path(op, errno, path);
    }
    return s->len;
}

/* fs.read_file(path) -> str: the whole file, validated as UTF-8 (#2033). */
void *zap_fs_read_file(void *path_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.read_file");
    int fd = open(path, O_RDONLY | ZAP_O_BINARY);
    if (fd < 0) {
        /* ENOENT -> FileNotFoundError, every other errno -> OSError (#1311). */
        zap_sys_fail_path("fs.read_file", errno, path);
    }
    void *s = zap_read_all_fd(fd);
    int err = errno;
    close(fd);
    if (s == NULL) {
        zap_sys_fail_path("fs.read_file", err, path);
    }
    zap_fs_validate_text(s, "fs.read_file");
    return s;
}

/* fs.write_file(path, data) -> int64: create/truncate and write the whole
 * string; returns the number of bytes written (#2033). A close error is
 * surfaced and the fd is never leaked on a write error (`zap_fs_write_close`). */
int64_t zap_fs_write_file(void *path_, void *data_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.write_file");
    /* #2018: a new file is created 0666 reduced by the umask (CPython / open(2)
     * default), not a hard-coded 0644. The umask is applied by the OS. */
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | ZAP_O_BINARY,
                  0666);
    if (fd < 0) {
        zap_sys_fail_path("fs.write_file", errno, path);
    }
    return zap_fs_write_close(fd, data_, "fs.write_file", path);
}

/* fs.exists(path) -> bool. */
int64_t zap_fs_exists(void *path_) {
    const ZapStr *path = (const ZapStr *)path_;
    if (zap_sys_has_nul(path)) {
        return 0;
    }
    struct stat st;
    return stat(zap_sys_cstr_copy(path), &st) == 0 ? 1 : 0;
}

/* fs.is_dir(path) -> bool. */
int64_t zap_fs_is_dir(void *path_) {
    const ZapStr *path = (const ZapStr *)path_;
    if (zap_sys_has_nul(path)) {
        return 0;
    }
    struct stat st;
    if (stat(zap_sys_cstr_copy(path), &st) != 0) {
        return 0;
    }
    return S_ISDIR(st.st_mode) ? 1 : 0;
}

/* fs.is_file(path) -> bool. */
int64_t zap_fs_is_file(void *path_) {
    const ZapStr *path = (const ZapStr *)path_;
    if (zap_sys_has_nul(path)) {
        return 0;
    }
    struct stat st;
    if (stat(zap_sys_cstr_copy(path), &st) != 0) {
        return 0;
    }
    return S_ISREG(st.st_mode) ? 1 : 0;
}

/* fs.size(path) -> int64: file size in bytes (raises if it does not exist). */
int64_t zap_fs_size(void *path_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.size");
    struct stat st;
    if (stat(path, &st) != 0) {
        zap_sys_fail_path("fs.size", errno, path);
    }
    return (int64_t)st.st_size;
}

/* Is `dir` an existing, writable directory? (#2035 gettempdir usability check.)
 * CPython's `tempfile.gettempdir` SKIPS a candidate that is not a usable temp
 * dir — e.g. a `$TMPDIR` naming a missing path. We approximate CPython's
 * create-write-unlink probe with a stat + `access(W_OK|X_OK)` (read/write on
 * Windows): enough to skip a missing or unwritable candidate. The difference
 * (no actual probe write) is recorded in docs/PYTHON_DIFFERENCES.md. */
static int zap_tempdir_usable(const char *dir) {
    if (dir == NULL || *dir == '\0') {
        return 0;
    }
    struct stat st;
    if (stat(dir, &st) != 0 || !S_ISDIR(st.st_mode)) {
        return 0;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    return _access(dir, 06) == 0 ? 1 : 0; /* 06 = read+write */
#else
    return access(dir, W_OK | X_OK) == 0 ? 1 : 0;
#endif
}

/* The platform temp directory, in CPython `tempfile.gettempdir()` candidate
 * order (#2035): the environment variables first (POSIX: TMPDIR, TEMP, TMP;
 * Windows: TMP, TEMP, USERPROFILE), then the well-known system directories, then
 * the current directory — the FIRST that is an existing writable directory wins
 * (`zap_tempdir_usable`). A missing `$TMPDIR` is therefore skipped, and `$TEMP`
 * is honoured on POSIX (the two pre-#2035 divergences). A last-resort fallback
 * (`/tmp`, or the Windows default) is returned even when nothing probed usable,
 * so temp creation still attempts a sensible path and then surfaces the real
 * errno. Recomputed per call (cheap stat/access) rather than memoised, so a
 * program that changes the environment sees the new value. '/' works as a
 * separator on Windows too, so the "%s/zap..." templates below are unchanged
 * across platforms. */
static const char *zap_tempdir(void) {
#if defined(ZAP_PLATFORM_WINDOWS)
    const char *cands[] = {getenv("TMP"), getenv("TEMP"), getenv("USERPROFILE"),
                           "C:/Windows/Temp", "."};
    const char *fallback = "C:/Windows/Temp";
#else
    const char *cands[] = {getenv("TMPDIR"), getenv("TEMP"), getenv("TMP"),
                           "/tmp",           "/var/tmp",     "/usr/tmp",
                           "."};
    const char *fallback = "/tmp";
#endif
    for (size_t i = 0; i < sizeof cands / sizeof cands[0]; i++) {
        if (zap_tempdir_usable(cands[i])) {
            return cands[i];
        }
    }
    return fallback;
}

/* A 64-bit seed from the OS CSPRNG, read once per process (#2035: temp names
 * must not be guessable from the pid and a counter alone, which let another user
 * pre-create the 256 candidate names). POSIX reads /dev/urandom; Windows mixes
 * QueryPerformanceCounter with the pid. A failed read falls back to a
 * pid/time/address mix — still unique enough for the O_EXCL retry, which is what
 * actually prevents clobbering. */
static unsigned long long zap_temp_os_seed(void) {
    unsigned long long r = 0;
#if defined(ZAP_PLATFORM_WINDOWS)
    LARGE_INTEGER pc;
    if (QueryPerformanceCounter(&pc)) {
        r = (unsigned long long)pc.QuadPart;
    }
    r ^= (unsigned long long)GetCurrentProcessId() * 2654435761ULL;
#else
    int fd = open("/dev/urandom", O_RDONLY | ZAP_O_BINARY);
    if (fd >= 0) {
        if (read(fd, &r, sizeof r) != (ssize_t)sizeof r) {
            r = 0;
        }
        close(fd);
    }
    if (r == 0) {
        r = (unsigned long long)getpid();
        r ^= (unsigned long long)time(NULL) << 20;
    }
#endif
    r ^= (unsigned long long)(uintptr_t)&r;
    if (r == 0) {
        r = 0x9e3779b97f4a7c15ULL;
    }
    return r;
}

/* Make `in` absolute in `out` (#2035: mkstemp/mkdtemp return an absolute path
 * even when `dir` was relative — a safe superset of CPython, which returns the
 * join as-is). An already-absolute path is copied; a relative one is joined onto
 * getcwd. No normalization beyond the join: the trailing component is our own
 * X-template name, so there are no '..'/'.' segments to collapse. */
static void zap_temp_abspath(const char *in, char *out, size_t cap) {
    int absolute;
#if defined(ZAP_PLATFORM_WINDOWS)
    absolute = (in[0] == '/' || in[0] == '\\' || (in[0] != '\0' && in[1] == ':'));
#else
    absolute = (in[0] == '/');
#endif
    if (absolute) {
        snprintf(out, cap, "%s", in);
        return;
    }
    char cwd[4096];
    if (getcwd(cwd, sizeof cwd) == NULL) {
        snprintf(out, cap, "%s", in);
        return;
    }
    snprintf(out, cap, "%s/%s", cwd, in);
}

#if defined(ZAP_PLATFORM_WINDOWS)
/* Fill the trailing "XXXXXX" of `tmpl` in place with a pseudo-unique suffix. The
 * replacements for POSIX mkstemp/mkdtemp, which MinGW-w64 does not provide; the
 * O_EXCL / EEXIST retry below is what makes them atomic-enough for temp use. */
static void zap_win_fill_template(char *tmpl) {
    static const char cs[] = "abcdefghijklmnopqrstuvwxyz0123456789";
    size_t len = strlen(tmpl);
    static volatile LONG seq = 0;
    /* #2035: fold in a one-time OS-random seed so the names are not a pure
     * pid/tick sequence a watcher could predict. */
    static unsigned long long base_seed = 0;
    if (base_seed == 0) {
        base_seed = zap_temp_os_seed();
    }
    unsigned long long r = base_seed;
    r ^= (unsigned long long)GetTickCount64();
    r ^= (unsigned long long)InterlockedIncrement(&seq) * 2654435761ULL;
    for (int i = 0; i < 6 && len >= 6; i++) {
        tmpl[len - 6 + i] = cs[r % 36];
        r = r / 36 + 0x9e3779b97f4a7c15ULL;
    }
}

/* mkstemp replacement: create+open a unique file (O_EXCL), returning an fd. */
static int zap_win_mkstemp(char *tmpl) {
    for (int attempt = 0; attempt < 256; attempt++) {
        zap_win_fill_template(tmpl);
        int fd = _open(tmpl, _O_RDWR | _O_CREAT | _O_EXCL | _O_BINARY,
                       _S_IREAD | _S_IWRITE);
        if (fd >= 0) {
            return fd;
        }
        if (errno != EEXIST) {
            return -1;
        }
    }
    return -1;
}

#endif /* ZAP_PLATFORM_WINDOWS */

/* ===========================================================================
 * stdlib: fs tempfile (ticket #979, D-0239)
 * ---------------------------------------------------------------------------
 * `fs.mkstemp` (a uniquely-named temp FILE: raw fd + path, O_EXCL no-clobber),
 * `fs.gettempdir` (the platform temp dir), and `fs.write_atomic` (the
 * write-temp-then-rename safe-write idiom). The higher-level `fs.temp_file`
 * (Python `NamedTemporaryFile`) is deferred to a follow-up: it wants the io
 * writer / file-object handle shape (the writer twin of #969's reader), which
 * is tracked separately. Mirrors Python `tempfile` / Go `os.CreateTemp` +
 * `os.TempDir`. All name generation is portable (its own O_EXCL retry loop),
 * so prefix/suffix behave identically on POSIX and Windows.
 * =========================================================================== */

/* Fill the 6 bytes at `slot` with pseudo-random [a-z0-9]. The O_EXCL/EEXIST
 * retry in every caller is what makes a name collision harmless, so this need
 * only spread well, not be cryptographic. #2035: a one-time OS-random base seed
 * (zap_temp_os_seed) makes the run unpredictable, not a pure pid+counter
 * sequence a watcher could pre-create. The per-call atomic counter keeps names
 * monotonic and distinct within a process (no coarse-time dependence, unlike the
 * #917 nanosecond-name flake). */
static void zap_temp_fill6(char *slot) {
    static const char cs[] = "abcdefghijklmnopqrstuvwxyz0123456789";
    static unsigned long long base_seed = 0;
    if (base_seed == 0) {
        base_seed = zap_temp_os_seed();
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    static volatile LONG zap_temp_seq = 0;
    unsigned long long r = base_seed;
    r ^= (unsigned long long)InterlockedIncrement(&zap_temp_seq) * 2654435761ULL;
#else
    static unsigned long long zap_temp_seq = 0;
    unsigned long long n = __atomic_add_fetch(&zap_temp_seq, 1ULL, __ATOMIC_RELAXED);
    unsigned long long r = base_seed ^ (n * 2654435761ULL);
#endif
    for (int i = 0; i < 6; i++) {
        slot[i] = cs[r % 36];
        r = r / 36 + 0x9e3779b97f4a7c15ULL;
    }
}


/* Create a unique file `<dir>/<prefix>XXXXXX<suffix>` with O_EXCL (never
 * clobbers an existing name), returning its fd (open read+write, close-on-exec)
 * or -1 with errno set. `tmpl` must already hold the full template; `xoff` is the
 * offset of the 6-char random run. 0600 perms (owner-only), binary mode on
 * Windows. */
static int zap_temp_create(char *tmpl, size_t xoff, const char *op) {
    for (int attempt = 0; attempt < 256; attempt++) {
        zap_temp_fill6(tmpl + xoff);
        int fd = open(tmpl, O_RDWR | O_CREAT | O_EXCL | ZAP_O_BINARY | ZAP_O_CLOEXEC, 0600);
        if (fd >= 0) {
            return fd;
        }
        if (errno != EEXIST) {
            zap_sys_fail_path(op, errno, tmpl);
        }
    }
    errno = EEXIST;
    return -1;
}

/* Create a unique directory `<dir>/<prefix>XXXXXX<suffix>` (#2035: mkdtemp with
 * prefix/suffix/dir). POSIX `mkdtemp(3)` requires the template to END in
 * "XXXXXX", so it cannot place a `suffix` after the random run; this own mkdir +
 * EEXIST retry loop (the directory twin of `zap_temp_create`) supports a suffix
 * on every platform and keeps the create atomic — mkdir fails if the name
 * already exists. 0700 perms (owner-only), matching `mkdtemp`. Returns 0, raises
 * on a non-EEXIST error, or returns -1 (errno EEXIST) after 256 collisions. */
static int zap_temp_mkdir(char *tmpl, size_t xoff, const char *op) {
    for (int attempt = 0; attempt < 256; attempt++) {
        zap_temp_fill6(tmpl + xoff);
#if defined(ZAP_PLATFORM_WINDOWS)
        int rc = _mkdir(tmpl);
#else
        int rc = mkdir(tmpl, 0700);
#endif
        if (rc == 0) {
            return 0;
        }
        if (errno != EEXIST) {
            zap_sys_fail_path(op, errno, tmpl);
        }
    }
    errno = EEXIST;
    return -1;
}

/* fs.mkdtemp(prefix, suffix, dir) -> str: create a uniquely-named temp DIRECTORY
 * `<dir>/<prefix>XXXXXX<suffix>` and return its ABSOLUTE path (#2035, Python
 * `tempfile.mkdtemp`). `dir` empty => the platform temp dir. All three are
 * optional trailing str kwargs (prefix defaults "tmp", suffix "", dir => the temp
 * dir). The result is made absolute even when `dir` was relative
 * (`zap_temp_abspath`) — a safe superset of CPython. */
void *zap_fs_mkdtemp(void *prefix_, void *suffix_, void *dir_) {
    char *prefix = zap_sys_cstr((const ZapStr *)prefix_, "fs.mkdtemp");
    char *suffix = zap_sys_cstr((const ZapStr *)suffix_, "fs.mkdtemp");
    char *dir = zap_sys_cstr((const ZapStr *)dir_, "fs.mkdtemp");
    const char *d = (dir[0] != '\0') ? dir : zap_tempdir();
    char tmpl[4096];
    int base = snprintf(tmpl, sizeof tmpl, "%s/%sXXXXXX%s", d, prefix, suffix);
    if (base < 0 || base >= (int)sizeof tmpl) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "fs.mkdtemp", "temp path too long");
    }
    size_t xoff = strlen(d) + 1 + strlen(prefix);
    if (zap_temp_mkdir(tmpl, xoff, "fs.mkdtemp") != 0) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "fs.mkdtemp",
                           "could not create a unique temp directory");
    }
    char abs[4096];
    zap_temp_abspath(tmpl, abs, sizeof abs);
    return zap_str_new(abs, (int64_t)strlen(abs));
}

/* fs.mkstemp(prefix, suffix, dir) -> handle {fd, path}: create a uniquely-named
 * temp file and return a raw fd (open for read+write) plus its path. With
 * O_EXCL the create never races another name into existence. `dir` empty =>
 * the platform temp dir (`fs.gettempdir`). The caller owns both the fd (close
 * it) and the file (unlink it). Mirrors Python `tempfile.mkstemp` / Go
 * `os.CreateTemp`. The lowering reads the two fields back into an
 * `(int64, str)` tuple (the scandir/walk handle pattern, #1032). */
typedef struct {
    void *path; /* ZapStr (the sole GC pointer field) */
    int64_t fd;
} ZapMkstemp;
static const int32_t zap_off_mkstemp[] = {(int32_t)offsetof(ZapMkstemp, path)};
static const ZapTypeDesc zap_desc_mkstemp = {(int64_t)sizeof(ZapMkstemp), ZAP_TD_PRECISE, 1,
                                             zap_off_mkstemp};

void *zap_fs_mkstemp(void *prefix_, void *suffix_, void *dir_) {
    char *prefix = zap_sys_cstr((const ZapStr *)prefix_, "fs.mkstemp");
    char *suffix = zap_sys_cstr((const ZapStr *)suffix_, "fs.mkstemp");
    char *dir = zap_sys_cstr((const ZapStr *)dir_, "fs.mkstemp");
    const char *d = (dir[0] != '\0') ? dir : zap_tempdir();
    char tmpl[4096];
    int base = snprintf(tmpl, sizeof tmpl, "%s/%sXXXXXX%s", d, prefix, suffix);
    if (base < 0 || base >= (int)sizeof tmpl) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "fs.mkstemp", "temp path too long");
    }
    /* The 6 X's sit right after "<d>/<prefix>". */
    size_t xoff = strlen(d) + 1 + strlen(prefix);
    int fd = zap_temp_create(tmpl, xoff, "fs.mkstemp");
    if (fd < 0) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "fs.mkstemp", "could not create a unique temp file");
    }
    /* #2035: return an absolute path even when `dir` was relative. Build the path
     * string before the handle so the handle's pointer field is never momentarily
     * uninitialised (a runtime call takes no safepoint, so this is belt-and-braces
     * over the scandir/walk ordering). */
    char abs[4096];
    zap_temp_abspath(tmpl, abs, sizeof abs);
    void *pathstr = zap_str_new(abs, (int64_t)strlen(abs));
    ZapMkstemp *h = (ZapMkstemp *)zap_obj(&zap_desc_mkstemp);
    h->fd = (int64_t)fd;
    h->path = pathstr;
    return h;
}
int64_t zap_fs_mkstemp_fd(void *h) { return ((ZapMkstemp *)h)->fd; }
void *zap_fs_mkstemp_path(void *h) { return ((ZapMkstemp *)h)->path; }

/* fs.gettempdir() -> str: the platform temp directory (Python
 * `tempfile.gettempdir` / Go `os.TempDir`), in CPython candidate order with a
 * usability check — the first existing writable directory among the environment
 * variables and the well-known dirs (see `zap_tempdir`), so a missing `$TMPDIR`
 * is skipped and `$TEMP` is honoured on POSIX (#2035). */
void *zap_fs_gettempdir(void) {
    const char *t = zap_tempdir();
    return zap_str_new(t, (int64_t)strlen(t));
}

/* fs.write_atomic(path, data): write `data` to a freshly-created temp file in
 * the SAME directory as `path`, then rename it onto `path`. A reader therefore
 * never observes a half-written file, and a crash leaves either the complete
 * old file or the complete new one — never a truncated one. Siting the temp
 * beside the target keeps the rename same-filesystem (atomic), not a
 * cross-device copy. On POSIX the data is fsync'd before the rename for
 * crash-durability; the rename atomically replaces an existing target. On
 * Windows `rename()` cannot replace, so `MoveFileEx(..., REPLACE_EXISTING)`
 * does the atomic swap. The write-temp-then-rename idiom (Go, Python). */
void zap_fs_write_atomic(void *path_, void *data_) {
    char *path = zap_sys_cstr((const ZapStr *)path_, "fs.write_atomic");
    ZapStr *data = (ZapStr *)data_;

    /* #2018: when `path` is a symlink to an existing file, update the file the
     * link points at (resolving it) so the LINK is preserved, not replaced by a
     * regular file. A non-symlink (or an unresolvable link) writes `path`. */
    char resolved[4096];
    const char *target = path;
#if !defined(ZAP_PLATFORM_WINDOWS)
    struct stat lst;
    if (lstat(path, &lst) == 0 && S_ISLNK(lst.st_mode)) {
        if (realpath(path, resolved) != NULL) {
            target = resolved;
        }
    }
#endif

    /* #2018: preserve the existing target's permission bits; a NEW target gets
     * the normal creation mode (0666 reduced by the umask), never the temp's
     * owner-only 0600. */
    int have_mode = 0;
    int final_mode = 0666;
    struct stat tst;
    if (stat(target, &tst) == 0) {
        final_mode = (int)(tst.st_mode & 07777);
        have_mode = 1;
    }
#if !defined(ZAP_PLATFORM_WINDOWS)
    if (!have_mode) {
        mode_t um = umask(0);
        umask(um);
        final_mode = 0666 & ~(int)um;
    }
#endif

    char tmpl[4096];
    int base = snprintf(tmpl, sizeof tmpl, "%s.zaptmpXXXXXX", target);
    if (base < 0 || base >= (int)sizeof tmpl) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "fs.write_atomic", "path too long");
    }
    size_t xoff = strlen(target) + strlen(".zaptmp");
    int fd = zap_temp_create(tmpl, xoff, "fs.write_atomic");
    if (fd < 0) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "fs.write_atomic", "could not create a temp file");
    }
    const char *p = (const char *)data->data;
    int64_t left = data->len;
    while (left > 0) {
        ssize_t w = write(fd, p, (size_t)left);
        if (w < 0) {
            if (errno == EINTR) {
                continue;
            }
            int e = errno;
            close(fd);
            unlink(tmpl);
            errno = e;
            zap_sys_fail_path("fs.write_atomic", errno, target);
        }
        p += w;
        left -= w;
    }
    /* Set the final mode on the temp BEFORE the rename, so the swapped-in file
     * has the intended permissions atomically. */
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)have_mode;
    _chmod(tmpl, final_mode);
#else
    if (fchmod(fd, (mode_t)final_mode) != 0) {
        int e = errno;
        close(fd);
        unlink(tmpl);
        errno = e;
        zap_sys_fail_path("fs.write_atomic", errno, target);
    }
    /* #2018/#2033: a failed fsync means the data did not reach disk; do NOT
     * rename a possibly-incomplete file over the target — leave the old file and
     * remove the temp. */
    if (fsync(fd) != 0) {
        int e = errno;
        close(fd);
        unlink(tmpl);
        errno = e;
        zap_sys_fail_path("fs.write_atomic", errno, target);
    }
#endif
    if (close(fd) != 0) {
        int e = errno;
        unlink(tmpl);
        errno = e;
        zap_sys_fail_path("fs.write_atomic", errno, target);
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    if (!MoveFileExA(tmpl, target, MOVEFILE_REPLACE_EXISTING)) {
        unlink(tmpl);
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "fs.write_atomic", "rename onto target failed");
    }
#else
    if (rename(tmpl, target) != 0) {
        int e = errno;
        unlink(tmpl);
        errno = e;
        zap_sys_fail_path("fs.write_atomic", errno, target);
    }
#endif
}

/* fs.temp_file delete-on-close helper (#1077): unlink `path`, treating an
 * already-gone file (ENOENT) as success so a second close_/`with`-exit after an
 * explicit close is a harmless no-op (Python's NamedTemporaryFile swallows the
 * missing-file case). Any other failure (e.g. a permission error) raises a
 * catchable RuntimeError. The fd is already closed by the writer before this
 * runs, so the Windows "cannot unlink an open file" case does not arise. */
void zap_fs_unlink_quiet(void *path_) {
    const char *p = zap_sys_cstr((const ZapStr *)path_, "fs.temp_file");
    if (unlink(p) != 0 && errno != ENOENT) {
        zap_sys_fail_path("fs.temp_file", errno, p);
    }
}

/* ===========================================================================
 * stdlib: os/fs filesystem gaps (ticket #968, D-0211)
 * ---------------------------------------------------------------------------
 * Metadata (the prelude `Stat` value struct + `mtime`), mutation (rename/move/
 * makedirs/copy/rmtree and binary read/write/append), environment enumeration,
 * and the path helpers (abspath/realpath/relpath/normpath/isabs/expanduser/sep).
 * Traversal (`walk`/`scandir`), matching (`glob`/`fnmatch`), `copytree`, and the
 * tuple-returning `path_split`/`path_splitext` are documented follow-ups. All
 * `cstr`/`sys_fail` conventions and the `/`-separator policy match the existing
 * os/fs surface (#97).
 * =========================================================================== */

/* fs.stat getters (#968): each runs stat()/lstat() and returns one field, the
 * `KeyInfo` pattern — re-stat per field is a cheap syscall and keeps the struct
 * build uniform. Every getter raises (catchable) if the path cannot be stat'd,
 * so an eager `fs.stat` surfaces ENOENT at the call. `is_symlink` uses lstat
 * (the others follow symlinks, like Python `os.stat`). */
static void zap_fs_do_stat(void *path_, struct stat *st, const char *op) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, op);
    if (stat(path, st) != 0) {
        zap_sys_fail_path(op, errno, path);
    }
}
int64_t zap_fs_stat_size(void *path_) {
    struct stat st;
    zap_fs_do_stat(path_, &st, "fs.stat");
    return (int64_t)st.st_size;
}
int64_t zap_fs_stat_mtime(void *path_) {
    struct stat st;
    zap_fs_do_stat(path_, &st, "fs.stat");
    return (int64_t)st.st_mtime;
}
int64_t zap_fs_stat_ctime(void *path_) {
    struct stat st;
    zap_fs_do_stat(path_, &st, "fs.stat");
    return (int64_t)st.st_ctime;
}
int64_t zap_fs_stat_mode(void *path_) {
    struct stat st;
    zap_fs_do_stat(path_, &st, "fs.stat");
    return (int64_t)st.st_mode;
}
int64_t zap_fs_stat_is_dir(void *path_) {
    struct stat st;
    zap_fs_do_stat(path_, &st, "fs.stat");
    return S_ISDIR(st.st_mode) ? 1 : 0;
}
int64_t zap_fs_stat_is_file(void *path_) {
    struct stat st;
    zap_fs_do_stat(path_, &st, "fs.stat");
    return S_ISREG(st.st_mode) ? 1 : 0;
}
int64_t zap_fs_stat_is_symlink(void *path_) {
#if defined(ZAP_PLATFORM_WINDOWS)
    /* no lstat on the MSVC CRT; a symlink test is a follow-up — report false. */
    (void)path_;
    return 0;
#else
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.stat");
    struct stat st;
    if (lstat(path, &st) != 0) {
        zap_sys_fail_path("fs.stat", errno, path);
    }
    return S_ISLNK(st.st_mode) ? 1 : 0;
#endif
}

/* fs.mtime(path) -> int64 (seconds since the epoch). */
int64_t zap_fs_mtime(void *path_) { return zap_fs_stat_mtime(path_); }

/* fs.stat / os.stat / os.lstat / os.fstat snapshot (#1781). One stat(2)/lstat(2)/
 * fstat(2) is cached in an opaque handle (a ZapStr buffer holding the raw
 * `struct stat`); every field the prelude `Stat` struct carries is then read
 * back from that one snapshot, so a file changing concurrently can no longer
 * yield fields from different states (the pre-#1781 per-field re-stat bug). The
 * `open` call is the throwing/validating gate; the getters never raise and never
 * touch the filesystem. `is_symlink` is S_ISLNK of the cached mode, so it
 * reflects the stat that was performed (follow -> False for a link target;
 * lstat -> True for a symlink), matching Python's `stat.S_ISLNK(st.st_mode)`. */
#if defined(__APPLE__)
#define ZAP_NSEC_MTIM(s) ((long)(s)->st_mtimespec.tv_nsec)
#define ZAP_NSEC_CTIM(s) ((long)(s)->st_ctimespec.tv_nsec)
#define ZAP_NSEC_ATIM(s) ((long)(s)->st_atimespec.tv_nsec)
#elif defined(ZAP_PLATFORM_WINDOWS)
#define ZAP_NSEC_MTIM(s) ((void)(s), 0L)
#define ZAP_NSEC_CTIM(s) ((void)(s), 0L)
#define ZAP_NSEC_ATIM(s) ((void)(s), 0L)
#else
#define ZAP_NSEC_MTIM(s) ((long)(s)->st_mtim.tv_nsec)
#define ZAP_NSEC_CTIM(s) ((long)(s)->st_ctim.tv_nsec)
#define ZAP_NSEC_ATIM(s) ((long)(s)->st_atim.tv_nsec)
#endif

static int64_t zap_stat_ns(int64_t sec, long nsec) {
    return sec * 1000000000LL + (int64_t)nsec;
}

/* Allocate a stat handle from a filled `struct stat`. The ZapStr data buffer is
 * >=8-byte aligned (it already backs int64/reader handles), so the cast is
 * sound. */
static void *zap_fs_stat_alloc(const struct stat *st) {
    ZapStr *h = zap_str_alloc((int64_t)sizeof(struct stat));
    memcpy(h->data, st, sizeof *st);
    return h;
}
static const struct stat *zap_statbuf(void *h) {
    return (const struct stat *)(const void *)((ZapStr *)h)->data;
}

/* os.stat(path, follow_symlinks=True) / fs.stat / os.lstat (follow=0). */
void *zap_fs_stat_open(void *path_, int64_t follow) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.stat");
    struct stat st;
    int rc;
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)follow; /* no lstat on the MSVC CRT; symlink inspection is a follow-up */
    rc = stat(path, &st);
#else
    rc = follow ? stat(path, &st) : lstat(path, &st);
#endif
    if (rc != 0) {
        zap_sys_fail_path("os.stat", errno, path);
    }
    return zap_fs_stat_alloc(&st);
}

/* os.fstat(fd) (#1782): the stat of an open descriptor, same handle shape. */
void *zap_fs_fstat_open(int64_t fd) {
    struct stat st;
    if (fstat((int)fd, &st) != 0) {
        zap_sys_fail_errno("os.fstat", errno);
    }
    return zap_fs_stat_alloc(&st);
}

int64_t zap_fs_stat_f_size(void *h) { return (int64_t)zap_statbuf(h)->st_size; }
int64_t zap_fs_stat_f_mtime(void *h) { return (int64_t)zap_statbuf(h)->st_mtime; }
int64_t zap_fs_stat_f_ctime(void *h) { return (int64_t)zap_statbuf(h)->st_ctime; }
int64_t zap_fs_stat_f_atime(void *h) { return (int64_t)zap_statbuf(h)->st_atime; }
int64_t zap_fs_stat_f_mode(void *h) { return (int64_t)zap_statbuf(h)->st_mode; }
int64_t zap_fs_stat_f_nlink(void *h) { return (int64_t)zap_statbuf(h)->st_nlink; }
int64_t zap_fs_stat_f_uid(void *h) { return (int64_t)zap_statbuf(h)->st_uid; }
int64_t zap_fs_stat_f_gid(void *h) { return (int64_t)zap_statbuf(h)->st_gid; }
int64_t zap_fs_stat_f_ino(void *h) { return (int64_t)zap_statbuf(h)->st_ino; }
int64_t zap_fs_stat_f_dev(void *h) { return (int64_t)zap_statbuf(h)->st_dev; }
int64_t zap_fs_stat_f_mtime_ns(void *h) {
    const struct stat *s = zap_statbuf(h);
    return zap_stat_ns((int64_t)s->st_mtime, ZAP_NSEC_MTIM(s));
}
int64_t zap_fs_stat_f_ctime_ns(void *h) {
    const struct stat *s = zap_statbuf(h);
    return zap_stat_ns((int64_t)s->st_ctime, ZAP_NSEC_CTIM(s));
}
int64_t zap_fs_stat_f_atime_ns(void *h) {
    const struct stat *s = zap_statbuf(h);
    return zap_stat_ns((int64_t)s->st_atime, ZAP_NSEC_ATIM(s));
}
int64_t zap_fs_stat_f_is_dir(void *h) { return S_ISDIR(zap_statbuf(h)->st_mode) ? 1 : 0; }
int64_t zap_fs_stat_f_is_file(void *h) { return S_ISREG(zap_statbuf(h)->st_mode) ? 1 : 0; }
int64_t zap_fs_stat_f_is_symlink(void *h) {
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)h;
    return 0;
#else
    return S_ISLNK(zap_statbuf(h)->st_mode) ? 1 : 0;
#endif
}

/* fs.rename(src, dst): atomic within a filesystem (POSIX rename). */
void zap_fs_rename(void *src_, void *dst_) {
    char *src = zap_sys_cstr((const ZapStr *)src_, "fs.rename");
    char *dst = zap_sys_cstr((const ZapStr *)dst_, "fs.rename");
    if (rename(src, dst) != 0) {
        zap_sys_fail_errno_paths("fs.rename", errno, src, dst);
    }
}

/* --- copy / copyfile / copy2 / copymode / copystat / move (#2016/#2018/#2021) -
 * `zap_fs_copy_file2` is the shared, non-raising core: it validates the source,
 * refuses a same-file or special-file copy, copies the contents, and preserves
 * permission bits / timestamps per `flags`. It REPORTS the outcome as a
 * `ZapCpStatus` rather than raising, so `fs.copytree` can collect per-entry
 * failures and raise once at the end (shutil.Error semantics), while `fs.copy`
 * maps the status straight to the right exception. */
typedef enum {
    ZAP_CP_OK = 0,
    ZAP_CP_ERRNO,   /* an ordinary I/O failure; errno is set                     */
    ZAP_CP_SAME,    /* src and dst resolve to the same file -> SameFileError      */
    ZAP_CP_SPECIAL, /* src/dst is a fifo/socket/device -> SpecialFileError (*what)*/
    ZAP_CP_ISDIR    /* src is a directory (errno set to EISDIR)                   */
} ZapCpStatus;

#define ZAP_CP_PRESERVE_MODE  1 /* copy the source's permission bits (shutil.copy)  */
#define ZAP_CP_PRESERVE_TIMES 2 /* also copy atime/mtime (shutil.copy2)             */

/* A short noun for a non-regular, non-directory file, or NULL for a regular file
 * (or a directory, handled separately). A fifo/socket/device must not be
 * streamed by `copy` (it would block or copy a device's whole backing). */
static const char *zap_fs_special_kind(mode_t m) {
#if !defined(ZAP_PLATFORM_WINDOWS)
    if (S_ISFIFO(m)) return "a named pipe";
    if (S_ISSOCK(m)) return "a socket";
    if (S_ISBLK(m)) return "a block device";
    if (S_ISCHR(m)) return "a character device";
#else
    (void)m;
#endif
    return NULL;
}

/* The stable (device, inode) identity of an existing path, following symlinks.
 * `stat(2)` gives no usable inode on Windows, so the file handle's volume serial
 * + file index stands in. Returns 0 and fills in the device and node on
 * success, -1 if the path cannot be opened/stat'd. */
static int zap_fs_file_identity(const char *path, uint64_t *dev, uint64_t *node) {
#if defined(ZAP_PLATFORM_WINDOWS)
    HANDLE h = CreateFileA(path, FILE_READ_ATTRIBUTES,
                           FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                           NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        return -1;
    }
    BY_HANDLE_FILE_INFORMATION info;
    BOOL ok = GetFileInformationByHandle(h, &info);
    CloseHandle(h);
    if (!ok) {
        return -1;
    }
    *dev = info.dwVolumeSerialNumber;
    *node = ((uint64_t)info.nFileIndexHigh << 32) | info.nFileIndexLow;
    return 0;
#else
    struct stat st;
    if (stat(path, &st) != 0) {
        return -1;
    }
    *dev = (uint64_t)st.st_dev;
    *node = (uint64_t)st.st_ino;
    return 0;
#endif
}

/* 1 iff `a` and `b` name the same existing file through any spelling — relative
 * vs absolute, a hard link, or a symlink to the other — by comparing their
 * (device, inode) identity. A path that does not exist is not the same file. */
static int zap_fs_same_file(const char *a, const char *b) {
    uint64_t da, na, db, nb;
    if (zap_fs_file_identity(a, &da, &na) != 0) {
        return 0;
    }
    if (zap_fs_file_identity(b, &db, &nb) != 0) {
        return 0;
    }
    return da == db && na == nb;
}

/* Copy the source's access/modification times onto `dst` with sub-second
 * precision where the platform allows (shutil.copystat's time half). Returns 0,
 * or -1 with errno set. */
static int zap_fs_copy_times(const char *dst, const struct stat *src) {
#if defined(ZAP_PLATFORM_WINDOWS)
    struct _utimbuf tb;
    tb.actime = src->st_atime;
    tb.modtime = src->st_mtime;
    return _utime(dst, &tb);
#else
    struct timespec ts[2];
    ts[0].tv_sec = src->st_atime;
    ts[0].tv_nsec = ZAP_NSEC_ATIM(src);
    ts[1].tv_sec = src->st_mtime;
    ts[1].tv_nsec = ZAP_NSEC_MTIM(src);
    return utimensat(AT_FDCWD, dst, ts, 0);
#endif
}

/* The shared, non-raising copy core (see the header above). `*what` is set only
 * when ZAP_CP_SPECIAL is returned. */
static ZapCpStatus zap_fs_copy_file2(const char *src, const char *dst, int flags,
                                     const char **what) {
    struct stat ss;
    if (stat(src, &ss) != 0) { /* follows a symlink src to its target */
        return ZAP_CP_ERRNO;
    }
    if (S_ISDIR(ss.st_mode)) {
        errno = EISDIR;
        return ZAP_CP_ISDIR;
    }
    const char *kind = zap_fs_special_kind(ss.st_mode);
    if (kind) {
        if (what) *what = kind;
        return ZAP_CP_SPECIAL;
    }
    /* Refuse a same-file copy BEFORE the destination is opened/truncated. */
    if (zap_fs_same_file(src, dst)) {
        return ZAP_CP_SAME;
    }
    /* A destination that is itself a fifo/socket/device must not be streamed to. */
    struct stat ds;
    if (stat(dst, &ds) == 0) {
        const char *dk = zap_fs_special_kind(ds.st_mode);
        if (dk) {
            if (what) *what = dk;
            return ZAP_CP_SPECIAL;
        }
    }
    int in = open(src, O_RDONLY | ZAP_O_BINARY);
    if (in < 0) {
        return ZAP_CP_ERRNO;
    }
    int create_mode = (flags & ZAP_CP_PRESERVE_MODE) ? (int)(ss.st_mode & 07777) : 0666;
    int out = open(dst, O_WRONLY | O_CREAT | O_TRUNC | ZAP_O_BINARY, create_mode);
    if (out < 0) {
        int e = errno;
        close(in);
        errno = e;
        return ZAP_CP_ERRNO;
    }
    char buf[65536];
    ssize_t r;
    ZapCpStatus rc = ZAP_CP_OK;
    int saved = 0;
    while ((r = read(in, buf, sizeof buf)) > 0) {
        ssize_t w = 0;
        while (w < r) {
            ssize_t k = write(out, buf + w, (size_t)(r - w));
            if (k < 0) {
                if (errno == EINTR) {
                    continue;
                }
                saved = errno;
                rc = ZAP_CP_ERRNO;
                break;
            }
            w += k;
        }
        if (rc != ZAP_CP_OK) {
            break;
        }
    }
    if (rc == ZAP_CP_OK && r < 0) {
        saved = errno;
        rc = ZAP_CP_ERRNO;
    }
#if !defined(ZAP_PLATFORM_WINDOWS)
    /* Honour the EXACT source permission bits (O_CREAT's mode is masked by the
     * umask, and the destination may have pre-existed with other bits). */
    if (rc == ZAP_CP_OK && (flags & ZAP_CP_PRESERVE_MODE)) {
        if (fchmod(out, (mode_t)(ss.st_mode & 07777)) != 0) {
            saved = errno;
            rc = ZAP_CP_ERRNO;
        }
    }
#endif
    /* A close() failure can be the first report of a write error (NFS, quota). */
    if (close(out) != 0 && rc == ZAP_CP_OK) {
        saved = errno;
        rc = ZAP_CP_ERRNO;
    }
    close(in);
    if (rc == ZAP_CP_OK && (flags & ZAP_CP_PRESERVE_TIMES)) {
        if (zap_fs_copy_times(dst, &ss) != 0) {
            saved = errno;
            rc = ZAP_CP_ERRNO;
        }
    }
    if (rc != ZAP_CP_OK) {
        errno = saved;
    }
    return rc;
}

/* The last path component of `p` (its basename), as a fresh NUL-terminated
 * buffer: a single trailing separator is ignored (`a/b/` -> `b`). Used to turn
 * `copy(f, existing_dir)` into `copy(f, existing_dir/basename(f))`. */
static char *zap_fs_basename_dup(const char *p) {
    size_t len = strlen(p);
    while (len > 1 && zap_path_is_sep(p[len - 1])) {
        len--;
    }
    size_t start = len;
    while (start > 0 && !zap_path_is_sep(p[start - 1])) {
        start--;
    }
    size_t n = len - start;
    char *out = (char *)zap_buf((int64_t)(n + 1));
    memcpy(out, p + start, n);
    out[n] = '\0';
    return out;
}

/* 1 iff `path` is an existing directory (following symlinks). */
static int zap_fs_isdir_cstr(const char *path) {
    struct stat st;
    return stat(path, &st) == 0 && S_ISDIR(st.st_mode);
}

/* Map a non-OK copy status to the matching raise. `op` names the caller. */
static void zap_fs_copy_status_fail(ZapCpStatus st, const char *op, const char *src,
                                    const char *dst, const char *what) {
    switch (st) {
    case ZAP_CP_SAME:
        zap_fs_same_file_fail(op, src, dst);
        return;
    case ZAP_CP_SPECIAL:
        zap_fs_special_file_fail(op, src, what ? what : "a special file");
        return;
    case ZAP_CP_ISDIR:
        zap_sys_fail_errno_paths(op, EISDIR, src, dst);
        return;
    default:
        zap_sys_fail_errno_paths(op, errno, src, dst);
        return;
    }
}

/* Forward declarations: cross-device directory moves reuse the tree copy/remove
 * helpers defined later in this file. `zap_fs_copytree_run` copies the whole
 * tree, accumulating per-entry failures into `*accum` (a ZapStr message, left
 * NULL when everything succeeds) and returning -1 if anything failed. */
typedef struct ZapDirIdentity ZapDirIdentity;
static int zap_fs_copytree_run(const char *src, const char *dst, int flags,
                               int symlinks, int dirs_exist_ok, int ignore_dangling,
                               void **accum);
static void zap_fs_rmtree_cstr(const char *path, int ignore_errors, const char *op);
/* Join `parent` and `name` with a single `/`; defined with the traversal
 * helpers below but used here by copy-into-directory and the cross-device move. */
static char *zap_fs_child_path(const char *parent, const char *name);
/* makedirs core (path + missing parents); defined below, used by copytree. */
static void zap_fs_makedirs_impl(void *path_, int64_t mode_, int64_t exist_ok,
                                 const char *op);

/* `fs.copy(src, dst)` -> the destination path (shutil.copy): copy a regular
 * file's contents AND its permission bits. When `dst` is an existing directory,
 * the file is copied into it as `dst/basename(src)` (shutil parity). Copying a
 * file onto itself, or a special file, raises before anything is truncated. */
void *zap_fs_copy(void *src_, void *dst_) {
    char *src = zap_sys_cstr((const ZapStr *)src_, "fs.copy");
    char *dst = zap_sys_cstr((const ZapStr *)dst_, "fs.copy");
    if (zap_fs_isdir_cstr(dst)) {
        dst = zap_fs_child_path(dst, zap_fs_basename_dup(src));
    }
    const char *what = NULL;
    ZapCpStatus st = zap_fs_copy_file2(src, dst, ZAP_CP_PRESERVE_MODE, &what);
    if (st != ZAP_CP_OK) {
        zap_fs_copy_status_fail(st, "fs.copy", src, dst, what);
    }
    return zap_str_new(dst, (int64_t)strlen(dst));
}

/* `fs.copyfile(src, dst)` -> dst (shutil.copyfile): copy contents only, NOT the
 * permission bits, and never treat `dst` as a directory (a directory dst is an
 * error, as in CPython). Same-file / special-file are still refused. */
void *zap_fs_copyfile(void *src_, void *dst_) {
    char *src = zap_sys_cstr((const ZapStr *)src_, "fs.copyfile");
    char *dst = zap_sys_cstr((const ZapStr *)dst_, "fs.copyfile");
    const char *what = NULL;
    ZapCpStatus st = zap_fs_copy_file2(src, dst, 0, &what);
    if (st != ZAP_CP_OK) {
        zap_fs_copy_status_fail(st, "fs.copyfile", src, dst, what);
    }
    return zap_str_new(dst, (int64_t)strlen(dst));
}

/* `fs.copy2(src, dst)` -> dst (shutil.copy2): like `copy`, and also preserves
 * the access/modification timestamps. Copy-into-directory applies. */
void *zap_fs_copy2(void *src_, void *dst_) {
    char *src = zap_sys_cstr((const ZapStr *)src_, "fs.copy2");
    char *dst = zap_sys_cstr((const ZapStr *)dst_, "fs.copy2");
    if (zap_fs_isdir_cstr(dst)) {
        dst = zap_fs_child_path(dst, zap_fs_basename_dup(src));
    }
    const char *what = NULL;
    ZapCpStatus st =
        zap_fs_copy_file2(src, dst, ZAP_CP_PRESERVE_MODE | ZAP_CP_PRESERVE_TIMES, &what);
    if (st != ZAP_CP_OK) {
        zap_fs_copy_status_fail(st, "fs.copy2", src, dst, what);
    }
    return zap_str_new(dst, (int64_t)strlen(dst));
}

/* `fs.copymode(src, dst)` (shutil.copymode): copy the permission bits of `src`
 * onto `dst`, following symlinks on both. */
void zap_fs_copymode(void *src_, void *dst_) {
    const char *src = zap_sys_cstr((const ZapStr *)src_, "fs.copymode");
    const char *dst = zap_sys_cstr((const ZapStr *)dst_, "fs.copymode");
    struct stat ss;
    if (stat(src, &ss) != 0) {
        zap_sys_fail_path("fs.copymode", errno, src);
    }
#if !defined(ZAP_PLATFORM_WINDOWS)
    if (chmod(dst, (mode_t)(ss.st_mode & 07777)) != 0) {
        zap_sys_fail_path("fs.copymode", errno, dst);
    }
#else
    if (_chmod(dst, (int)(ss.st_mode & 07777)) != 0) {
        zap_sys_fail_path("fs.copymode", errno, dst);
    }
#endif
}

/* `fs.copystat(src, dst)` (shutil.copystat): copy the permission bits AND the
 * access/modification timestamps of `src` onto `dst`. */
void zap_fs_copystat(void *src_, void *dst_) {
    const char *src = zap_sys_cstr((const ZapStr *)src_, "fs.copystat");
    const char *dst = zap_sys_cstr((const ZapStr *)dst_, "fs.copystat");
    struct stat ss;
    if (stat(src, &ss) != 0) {
        zap_sys_fail_path("fs.copystat", errno, src);
    }
#if !defined(ZAP_PLATFORM_WINDOWS)
    if (chmod(dst, (mode_t)(ss.st_mode & 07777)) != 0) {
        zap_sys_fail_path("fs.copystat", errno, dst);
    }
#else
    if (_chmod(dst, (int)(ss.st_mode & 07777)) != 0) {
        zap_sys_fail_path("fs.copystat", errno, dst);
    }
#endif
    if (zap_fs_copy_times(dst, &ss) != 0) {
        zap_sys_fail_path("fs.copystat", errno, dst);
    }
}

/* `fs.move(src, dst)` -> the final destination path (shutil.move). When `dst` is
 * an existing directory the real destination is `dst/basename(src)`, and it must
 * not already exist. A plain rename handles the common same-filesystem case
 * (including a file onto itself, which `rename` makes a safe no-op). Across
 * filesystems (EXDEV): a symlink is recreated as a symlink, a directory is
 * tree-copied (preserving symlinks) then removed, and a regular file is copied
 * (mode + times) then unlinked. */
void *zap_fs_move(void *src_, void *dst_) {
    char *src = zap_sys_cstr((const ZapStr *)src_, "fs.move");
    char *dst = zap_sys_cstr((const ZapStr *)dst_, "fs.move");
    char *real_dst = dst;
    if (zap_fs_isdir_cstr(dst) && !zap_fs_same_file(src, dst)) {
        real_dst = zap_fs_child_path(dst, zap_fs_basename_dup(src));
        struct stat rst;
        if (stat(real_dst, &rst) == 0) {
            zap_sys_fail_errno_paths("fs.move", EEXIST, src, real_dst);
        }
    }
    if (rename(src, real_dst) == 0) {
        return zap_str_new(real_dst, (int64_t)strlen(real_dst));
    }
#if !defined(ZAP_PLATFORM_WINDOWS)
    if (errno == EXDEV) {
        struct stat ss;
        if (lstat(src, &ss) != 0) {
            zap_sys_fail_errno_paths("fs.move", errno, src, real_dst);
        }
        if (S_ISLNK(ss.st_mode)) {
            char target[4096];
            ssize_t tn = readlink(src, target, sizeof target - 1);
            if (tn < 0) {
                zap_sys_fail_errno_paths("fs.move", errno, src, real_dst);
            }
            target[tn] = '\0';
            if (symlink(target, real_dst) != 0 || unlink(src) != 0) {
                zap_sys_fail_errno_paths("fs.move", errno, src, real_dst);
            }
            return zap_str_new(real_dst, (int64_t)strlen(real_dst));
        }
        if (S_ISDIR(ss.st_mode)) {
            void *accum = NULL;
            if (zap_fs_copytree_run(src, real_dst,
                                    ZAP_CP_PRESERVE_MODE | ZAP_CP_PRESERVE_TIMES,
                                    /*symlinks=*/1, /*dirs_exist_ok=*/0,
                                    /*ignore_dangling=*/0, &accum) != 0) {
                void *message = zap_str_concat(
                    zap_str_new("fs.move: could not copy the tree across devices:",
                                (int64_t)strlen("fs.move: could not copy the tree across devices:")),
                    accum ? accum : zap_str_new("", 0));
                zap_fs_typed_msg_fail(ZAP_EXC_OS_ERROR, message);
            }
            zap_fs_rmtree_cstr(src, 0, "fs.move");
            return zap_str_new(real_dst, (int64_t)strlen(real_dst));
        }
        const char *what = NULL;
        ZapCpStatus st =
            zap_fs_copy_file2(src, real_dst, ZAP_CP_PRESERVE_MODE | ZAP_CP_PRESERVE_TIMES, &what);
        if (st != ZAP_CP_OK) {
            zap_fs_copy_status_fail(st, "fs.move", src, real_dst, what);
        }
        if (unlink(src) != 0) {
            zap_sys_fail_errno_paths("fs.move", errno, src, real_dst);
        }
        return zap_str_new(real_dst, (int64_t)strlen(real_dst));
    }
#endif
    zap_sys_fail_errno_paths("fs.move", errno, src, real_dst);
    return NULL; /* unreachable */
}

/* Directory mode is an octal POSIX mode, cast only after validation. */
static int zap_fs_dir_mode(int64_t mode, const char *op) {
    if (mode < 0 || mode > 07777) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "mode must be between 0 and 07777");
    }
    return (int)mode;
}

static int zap_fs_mkdir_one(const char *path, int mode) {
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)mode;
    return _mkdir(path);
#else
    return mkdir(path, (mode_t)mode);
#endif
}

/* Offset beyond a root prefix. Never try to create drive or UNC roots as if
 * they were directories beneath the current directory. */
static size_t zap_fs_makedirs_root(const char *path, size_t len) {
    size_t offset = 0;
#if defined(ZAP_PLATFORM_WINDOWS)
    int extended = len >= 4 && zap_path_is_sep(path[0]) && zap_path_is_sep(path[1])
                              && path[2] == '?' && zap_path_is_sep(path[3]);
    if (extended) {
        offset = 4;
    }
    int unc = (!extended && len >= 2 && zap_path_is_sep(path[0]) && zap_path_is_sep(path[1]))
           || (extended && len >= 8 && _strnicmp(path + 4, "UNC", 3) == 0 && zap_path_is_sep(path[7]));
    if (unc) {
        offset = extended ? 8 : 2;
        /* Skip the server and share name. */
        for (int part = 0; part < 2; part++) {
            while (offset < len && zap_path_is_sep(path[offset])) offset++;
            while (offset < len && !zap_path_is_sep(path[offset])) offset++;
        }
    } else if (len >= offset + 2 && path[offset + 1] == ':') {
        offset += 2;
    }
#endif
    while (offset < len && zap_path_is_sep(path[offset])) {
        offset++;
    }
    return offset;
}

static void zap_fs_makedirs_impl(void *path_, int64_t mode_, int64_t exist_ok, const char *op) {
    const ZapStr *path = (const ZapStr *)path_;
    char *buf = zap_sys_cstr(path, op);
    size_t len = (size_t)path->len;
    if (len == 0) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "empty path");
    }
    int mode = zap_fs_dir_mode(mode_, op);
    size_t root = zap_fs_makedirs_root(buf, len);
    while (len > root && zap_path_is_sep(buf[len - 1])) {
        buf[--len] = '\0';
    }
    if (root == len) {
        struct stat st;
        if (stat(buf, &st) != 0) {
            zap_sys_fail_path(op, errno, buf);
        }
        if (!exist_ok || !S_ISDIR(st.st_mode)) {
            zap_sys_fail_path(op, EEXIST, buf);
        }
        return;
    }
    for (size_t i = root + 1; i <= len; i++) {
        if (i < len && (!zap_path_is_sep(buf[i]) || zap_path_is_sep(buf[i - 1]))) {
            continue;
        }
        char saved = buf[i];
        buf[i] = '\0';
        int leaf = i == len;
        if (zap_fs_mkdir_one(buf, leaf ? mode : 0777) != 0) {
            int err = errno;
            if (err == EEXIST && (!leaf || exist_ok)) {
                struct stat st;
                if (stat(buf, &st) == 0) {
                    err = S_ISDIR(st.st_mode) ? 0 : (leaf ? EEXIST : ENOTDIR);
                }
            }
            if (err) {
                zap_sys_fail_path(op, err, buf);
            }
        }
        buf[i] = saved;
    }
}

void zap_fs_makedirs(void *path, int64_t mode, int64_t exist_ok) {
    zap_fs_makedirs_impl(path, mode, exist_ok, "fs.makedirs");
}

#if defined(ZAP_PLATFORM_WINDOWS)
/* Convert Win32 path failures into the errno namespace used by OSError. */
static int zap_win_path_errno(DWORD err) {
    switch (err) {
    case ERROR_FILE_NOT_FOUND: case ERROR_PATH_NOT_FOUND: case ERROR_INVALID_DRIVE:
        return ENOENT;
    case ERROR_ALREADY_EXISTS: case ERROR_FILE_EXISTS:
        return EEXIST;
    case ERROR_ACCESS_DENIED: case ERROR_SHARING_VIOLATION: case ERROR_PRIVILEGE_NOT_HELD:
        return EACCES;
    case ERROR_DIRECTORY:
        return ENOTDIR;
    case ERROR_NOT_SAME_DEVICE:
        return EXDEV;
    case ERROR_DIR_NOT_EMPTY:
        return ENOTEMPTY;
    case ERROR_FILENAME_EXCED_RANGE:
        return ENAMETOOLONG;
    case ERROR_DISK_FULL:
        return ENOSPC;
    default:
        return EIO;
    }
}
#endif

void zap_os_makedirs(void *name, int64_t mode, int64_t exist_ok) {
    zap_fs_makedirs_impl(name, mode, exist_ok, "os.makedirs");
}

static void zap_os_rename_impl(const char *src, const char *dst, int replace, const char *op) {
#if defined(ZAP_PLATFORM_WINDOWS)
    if (!MoveFileExA(src, dst, replace ? MOVEFILE_REPLACE_EXISTING : 0)) {
        zap_sys_fail_errno_paths(op, zap_win_path_errno(GetLastError()), src, dst);
    }
#else
    (void)replace; /* POSIX rename already replaces an existing destination. */
    if (rename(src, dst) != 0) {
        zap_sys_fail_errno_paths(op, errno, src, dst);
    }
#endif
}

static void zap_os_rename_paths(void *src_, void *dst_, int replace, const char *op) {
    const char *src = zap_sys_cstr((const ZapStr *)src_, op);
    const char *dst = zap_sys_cstr((const ZapStr *)dst_, op);
    zap_os_rename_impl(src, dst, replace, op);
}

void zap_os_rename(void *src, void *dst) {
    zap_os_rename_paths(src, dst, 0, "os.rename");
}

void zap_os_replace(void *src, void *dst) {
    zap_os_rename_paths(src, dst, 1, "os.replace");
}

static size_t zap_fs_parent_len(const char *path, size_t len, size_t root) {
    while (len > root && zap_path_is_sep(path[len - 1])) len--;
    while (len > root && !zap_path_is_sep(path[len - 1])) len--;
    while (len > root && zap_path_is_sep(path[len - 1])) len--;
    return len;
}

/* After a successful leaf operation, stop pruning at the first parent that
 * cannot be removed. It is normal for another entry to keep a parent alive. */
static void zap_os_prune_dirs(char *path) {
    size_t len = strlen(path);
    size_t root = zap_fs_makedirs_root(path, len);
    while ((len = zap_fs_parent_len(path, len, root)) > root) {
        path[len] = '\0';
        if (rmdir(path) != 0) {
            return;
        }
    }
}

void zap_os_removedirs(void *name) {
    char *path = zap_sys_cstr((const ZapStr *)name, "os.removedirs");
    if (rmdir(path) != 0) {
        zap_sys_fail_path("os.removedirs", errno, path);
    }
    zap_os_prune_dirs(path);
}

void zap_os_renames(void *old_, void *new_) {
    const char *op = "os.renames";
    char *old_path = zap_sys_cstr((const ZapStr *)old_, op);
    const char *new_path = zap_sys_cstr((const ZapStr *)new_, op);
    size_t new_len = strlen(new_path);
    size_t root = zap_fs_makedirs_root(new_path, new_len);
    size_t parent = zap_fs_parent_len(new_path, new_len, root);
    if (parent > root) {
        zap_fs_makedirs_impl(zap_str_new(new_path, (int64_t)parent), 0777, 1, op);
    }
    zap_os_rename_impl(old_path, new_path, 0, op);
    zap_os_prune_dirs(old_path);
}

/* POSIX symlinks and Windows directory reparse points (including junctions)
 * can point to an ancestor or to a tree outside the caller's root. */
static int zap_fs_is_link(const char *path) {
#if defined(ZAP_PLATFORM_WINDOWS)
    DWORD attrs = GetFileAttributesA(path);
    return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
#else
    struct stat st;
    return lstat(path, &st) == 0 && S_ISLNK(st.st_mode);
#endif
}

static char *zap_fs_child_path(const char *parent, const char *name) {
    size_t len = strlen(parent);
    size_t namelen = strlen(name);
    int sep = len > 0 && !zap_path_is_sep(parent[len - 1]);
    char *child = (char *)zap_buf((int64_t)(len + sep + namelen + 1));
    memcpy(child, parent, len);
    if (sep) child[len++] = '/';
    memcpy(child + len, name, namelen + 1);
    return child;
}

/* Track the target identities on the current recursion chain. An alias into
 * another branch is allowed; an alias back into an ancestor is a cycle. The
 * `ZapDirIdentity` typedef is forward-declared above the copy helpers (#2016),
 * so this only fills in the struct body. */
struct ZapDirIdentity {
    uint64_t device;
    uint64_t node;
    const struct ZapDirIdentity *parent;
};

static int zap_fs_dir_identity(const char *path, ZapDirIdentity *id) {
#if defined(ZAP_PLATFORM_WINDOWS)
    HANDLE h = CreateFileA(path, FILE_READ_ATTRIBUTES,
                           FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                           NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    if (h == INVALID_HANDLE_VALUE) {
        errno = zap_win_path_errno(GetLastError());
        return -1;
    }
    BY_HANDLE_FILE_INFORMATION info;
    BOOL ok = GetFileInformationByHandle(h, &info);
    DWORD err = ok ? ERROR_SUCCESS : GetLastError();
    CloseHandle(h);
    if (!ok) {
        errno = zap_win_path_errno(err);
        return -1;
    }
    id->device = info.dwVolumeSerialNumber;
    id->node = ((uint64_t)info.nFileIndexHigh << 32) | info.nFileIndexLow;
#else
    struct stat st;
    if (stat(path, &st) != 0) {
        return -1;
    }
    id->device = (uint64_t)st.st_dev;
    id->node = (uint64_t)st.st_ino;
#endif
    return 0;
}

static int zap_fs_dir_is_ancestor(const ZapDirIdentity *id) {
    for (const ZapDirIdentity *p = id->parent; p; p = p->parent) {
        if (id->device == p->device && id->node == p->node) {
            return 1;
        }
    }
    return 0;
}

/* fs.rmtree(path, ignore_errors=False): recursively remove a directory tree
 * (Python `shutil.rmtree`, #2023). A non-directory or a symbolic-link argument
 * raises and removes nothing (shutil: `NotADirectoryError` for a file, `OSError`
 * for a symlink). The traversal never follows a symlink or junction out of the
 * tree; on POSIX it is anchored to open directory descriptors (openat/unlinkat/
 * fstatat), so swapping a directory for a symlink mid-walk cannot redirect a
 * delete. `ignore_errors` swallows every per-entry failure.
 *
 * `first` records the first non-ignored errno so the top-level call can raise a
 * single representative OSError after attempting the whole tree. */
#if !defined(ZAP_PLATFORM_WINDOWS)
/* Remove the CONTENTS of the directory open on `dirfd` (ownership transferred —
 * this closes it). Relative to `dirfd`, so no component is re-resolved by path. */
static int zap_fs_rmtree_at(int dirfd, int ignore_errors, int *first) {
    DIR *d = fdopendir(dirfd);
    if (d == NULL) {
        if (!ignore_errors && *first == 0) *first = errno;
        close(dirfd);
        return -1;
    }
    int rc = 0;
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) {
            continue;
        }
        struct stat st;
        if (fstatat(dirfd, e->d_name, &st, AT_SYMLINK_NOFOLLOW) != 0) {
            if (!ignore_errors && *first == 0) *first = errno;
            rc = -1;
            continue;
        }
        if (S_ISDIR(st.st_mode)) {
            int cfd = openat(dirfd, e->d_name,
                             O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
            if (cfd < 0) {
                if (!ignore_errors && *first == 0) *first = errno;
                rc = -1;
                continue;
            }
            if (zap_fs_rmtree_at(cfd, ignore_errors, first) != 0) {
                rc = -1;
            }
            if (unlinkat(dirfd, e->d_name, AT_REMOVEDIR) != 0) {
                if (!ignore_errors && *first == 0) *first = errno;
                rc = -1;
            }
        } else {
            /* A file, symlink, fifo, socket or device: unlink the entry itself,
             * never following it (AT_SYMLINK_NOFOLLOW governed the stat above). */
            if (unlinkat(dirfd, e->d_name, 0) != 0) {
                if (!ignore_errors && *first == 0) *first = errno;
                rc = -1;
            }
        }
    }
    closedir(d); /* closes dirfd */
    return rc;
}
#else
/* Windows: path-based recursion that never descends through a reparse point
 * (symlink / junction). A reparse-point entry is removed as a link. */
static int zap_fs_rmtree_win(const char *path, int ignore_errors, int *first) {
    int rc = 0;
    DIR *d = opendir(path);
    if (d == NULL) {
        if (!ignore_errors && *first == 0) *first = errno;
        return -1;
    }
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) {
            continue;
        }
        size_t need = strlen(path) + 1 + strlen(e->d_name) + 1;
        char *child = (char *)malloc(need);
        if (child == NULL) {
            closedir(d);
            zap_sys_oom("fs.rmtree");
        }
        snprintf(child, need, "%s/%s", path, e->d_name);
        DWORD attrs = GetFileAttributesA(child);
        int is_reparse = attrs != INVALID_FILE_ATTRIBUTES &&
                         (attrs & FILE_ATTRIBUTE_REPARSE_POINT);
        int is_dir = attrs != INVALID_FILE_ATTRIBUTES &&
                     (attrs & FILE_ATTRIBUTE_DIRECTORY);
        if (is_dir && !is_reparse) {
            if (zap_fs_rmtree_win(child, ignore_errors, first) != 0) rc = -1;
            if (_rmdir(child) != 0) {
                if (!ignore_errors && *first == 0) *first = errno;
                rc = -1;
            }
        } else {
            int r = (is_dir && is_reparse) ? _rmdir(child) : unlink(child);
            if (r != 0) {
                if (!ignore_errors && *first == 0) *first = errno;
                rc = -1;
            }
        }
        free(child);
    }
    closedir(d);
    return rc;
}
#endif

static void zap_fs_rmtree_cstr(const char *path, int ignore_errors, const char *op) {
    struct stat st;
#if defined(ZAP_PLATFORM_WINDOWS)
    DWORD attrs = GetFileAttributesA(path);
    if (attrs == INVALID_FILE_ATTRIBUTES) {
        if (ignore_errors) return;
        zap_sys_fail_path(op, zap_win_path_errno(GetLastError()), path);
    }
    /* A symlink / junction / non-directory argument raises and removes nothing. */
    if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) {
        if (ignore_errors) return;
        zap_fs_typed_paths_fail(ZAP_EXC_OS_ERROR, op,
                                "cannot remove a symbolic link (not a directory)", path, NULL);
    }
    if (!(attrs & FILE_ATTRIBUTE_DIRECTORY)) {
        if (ignore_errors) return;
        zap_sys_fail_path(op, ENOTDIR, path);
    }
    int first = 0;
    int rc = zap_fs_rmtree_win(path, ignore_errors, &first);
    if (_rmdir(path) != 0 && rc == 0) {
        first = errno;
        rc = -1;
    }
    if (rc != 0 && !ignore_errors) {
        zap_sys_fail_path(op, first ? first : EIO, path);
    }
#else
    if (lstat(path, &st) != 0) {
        if (ignore_errors) return;
        zap_sys_fail_path(op, errno, path);
    }
    if (S_ISLNK(st.st_mode)) {
        if (ignore_errors) return;
        zap_fs_typed_paths_fail(ZAP_EXC_OS_ERROR, op,
                                "cannot remove a symbolic link (not a directory)", path, NULL);
    }
    if (!S_ISDIR(st.st_mode)) {
        if (ignore_errors) return;
        zap_sys_fail_path(op, ENOTDIR, path);
    }
    int fd = open(path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0) {
        if (ignore_errors) return;
        zap_sys_fail_path(op, errno, path);
    }
    int first = 0;
    int rc = zap_fs_rmtree_at(fd, ignore_errors, &first);
    if (rmdir(path) != 0 && rc == 0) {
        first = errno;
        rc = -1;
    }
    if (rc != 0 && !ignore_errors) {
        zap_sys_fail_path(op, first ? first : EIO, path);
    }
#endif
}
void zap_fs_rmtree(void *path_, int64_t ignore_errors) {
    zap_fs_rmtree_cstr(zap_sys_cstr((const ZapStr *)path_, "fs.rmtree"),
                       ignore_errors != 0, "fs.rmtree");
}

/* fs._rmtree_quiet(path): the TemporaryDirectory cleanup helper (#2035). Removes
 * the whole tree at `path`, but tolerates an already-gone root (ENOENT) so
 * `TemporaryDirectory.cleanup()` and the `with`-exit after an explicit cleanup
 * are idempotent no-ops. Any other failure raises (catchable). Uses the same
 * no-symlink-follow rmtree as `fs.rmtree`, so a symlink inside the tree is
 * removed as a link, never traversed out of the directory. Internal (leading
 * underscore) — not a public surface. */
void zap_fs_rmtree_quiet(void *path_) {
    const char *p = zap_sys_cstr((const ZapStr *)path_, "fs.temp_dir");
    struct stat st;
#if defined(ZAP_PLATFORM_WINDOWS)
    if (stat(p, &st) != 0) {
#else
    if (lstat(p, &st) != 0) {
#endif
        if (errno == ENOENT) {
            return; /* already removed: idempotent cleanup */
        }
        zap_sys_fail_path("fs.temp_dir", errno, p);
    }
    zap_fs_rmtree_cstr(p, 0, "fs.temp_dir");
}

/* --- directory traversal: scandir / walk / copytree (#1032, D-0224) --------- *
 * All three classify each entry as dir(1) / file(2) / other(0). The classifier
 * prefers readdir's `d_type` (no per-entry stat) and falls back to stat() only
 * when the filesystem reports DT_UNKNOWN or a symlink (so `is_dir` follows a
 * symlink, like CPython's DirEntry default). Entries are returned SORTED by name
 * (Go `filepath.WalkDir` order) so results are deterministic across platforms —
 * a deliberate difference from CPython's unordered `os.scandir`/`os.walk`. */

/* 1 = directory, 2 = regular file, 0 = anything else. `dirpath` is the parent,
 * needed to build the full path for the stat fallback. */
static int zap_fs_entry_kind(const char *dirpath, struct dirent *e, int *linked) {
    *linked = 0;
#if defined(DT_DIR) && !defined(ZAP_PLATFORM_WINDOWS)
    if (e->d_type == DT_DIR) {
        return 1;
    }
    if (e->d_type == DT_REG) {
        return 2;
    }
    if (e->d_type != DT_UNKNOWN && e->d_type != DT_LNK) {
        return 0;
    }
#endif
    const char *full = zap_fs_child_path(dirpath, e->d_name);
    *linked = zap_fs_is_link(full);
    struct stat st;
    if (stat(full, &st) != 0) {
        return 0;
    }
    if (S_ISDIR(st.st_mode)) {
        return 1;
    }
    return S_ISREG(st.st_mode) ? 2 : 0;
}

typedef struct {
    char *name;
    int kind;
    int linked;
} ZapDirRec;

static int zap_dirrec_cmp(const void *a, const void *b) {
    return strcmp(((const ZapDirRec *)a)->name, ((const ZapDirRec *)b)->name);
}

/* Read `dirpath` into a malloc'd array of (name, kind), sorted by name, skipping
 * "."/"..". Returns 0 and sets *out/*n_out on success (caller frees each `name`
 * and the array); -1 if the directory cannot be opened. Raises (never returns)
 * only on out-of-memory, after closing the handle. */
static int zap_fs_read_dir_sorted(const char *dirpath, const char *op, ZapDirRec **out,
                                  int64_t *n_out) {
    DIR *d = opendir(dirpath);
    if (d == NULL) {
        return -1;
    }
    ZapDirRec *arr = NULL;
    int64_t n = 0, cap = 0;
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) {
            continue;
        }
        if (n == cap) {
            cap = cap ? cap * 2 : 16;
            ZapDirRec *grown = (ZapDirRec *)realloc(arr, (size_t)cap * sizeof(ZapDirRec));
            if (grown == NULL) {
                for (int64_t k = 0; k < n; k++) {
                    free(arr[k].name);
                }
                free(arr);
                closedir(d);
                zap_sys_oom(op);
            }
            arr = grown;
        }
        size_t nl = strlen(e->d_name);
        char *nm = (char *)malloc(nl + 1);
        if (nm == NULL) {
            for (int64_t k = 0; k < n; k++) {
                free(arr[k].name);
            }
            free(arr);
            closedir(d);
            zap_sys_oom(op);
        }
        memcpy(nm, e->d_name, nl + 1);
        arr[n].name = nm;
        arr[n].kind = zap_fs_entry_kind(dirpath, e, &arr[n].linked);
        n++;
    }
    closedir(d);
    qsort(arr, (size_t)n, sizeof(ZapDirRec), zap_dirrec_cmp);
    *out = arr;
    *n_out = n;
    return 0;
}

static void zap_fs_dirrecs_free(ZapDirRec *arr, int64_t n) {
    for (int64_t i = 0; i < n; i++) {
        free(arr[i].name);
    }
    free(arr);
}

/* fs.copytree(src, dst, ...) — recursively copy the tree rooted at `src` into
 * `dst` (Python `shutil.copytree`, #2021). The tree walk NEVER stops at the
 * first failure: every entry is attempted and per-entry failures are collected
 * into `ctx->accum` (a ZapStr message), so the caller can raise one aggregated
 * error at the end (shutil.Error). A symlink is recreated as a symlink when
 * `symlinks` is set, otherwise its target's content is copied (a dangling target
 * errors unless `ignore_dangling`). The output directory, if it lives inside
 * `src`, is excluded from the walk so a copy into a sub-path of the source does
 * not recurse into its own output. Each file copy carries `flags` (mode + times
 * for the copy2 default). */
typedef struct {
    int flags;           /* ZAP_CP_* bits applied to each file copy              */
    int symlinks;        /* recreate symlinks as symlinks (else copy targets)    */
    int ignore_dangling; /* skip a dangling symlink instead of recording an error*/
    int dirs_exist_ok;   /* merge into existing directories                      */
    int have_dst_id;     /* dst_dev/dst_node valid: skip the output dir in src    */
    uint64_t dst_dev, dst_node;
    void **accum;        /* ZapStr* message accumulator (NULL ZapStr until used) */
} ZapCopyTreeCtx;

static void zap_fs_copytree_record(ZapCopyTreeCtx *ctx, const char *cs, const char *cd,
                                   const char *reason) {
    void *line = zap_str_concat(
        zap_str_concat(
            zap_str_concat(zap_str_new("\n  ", 3), zap_str_new(cs, (int64_t)strlen(cs))),
            zap_str_new(" -> ", 4)),
        zap_str_concat(zap_str_new(cd, (int64_t)strlen(cd)),
                       zap_str_concat(zap_str_new(": ", 2),
                                      zap_str_new(reason, (int64_t)strlen(reason)))));
    *ctx->accum = *ctx->accum ? zap_str_concat(*ctx->accum, line) : line;
}

static void zap_fs_copytree_record_status(ZapCopyTreeCtx *ctx, ZapCpStatus st,
                                          const char *cs, const char *cd, const char *what) {
    const char *reason;
    switch (st) {
    case ZAP_CP_SAME: reason = "source and destination are the same file"; break;
    case ZAP_CP_SPECIAL: reason = what ? what : "a special file"; break;
    case ZAP_CP_ISDIR: reason = "is a directory"; break;
    default: reason = strerror(errno); break;
    }
    zap_fs_copytree_record(ctx, cs, cd, reason);
}

static int zap_fs_copytree_dir(const char *src, const char *dst,
                               const ZapDirIdentity *parents, ZapCopyTreeCtx *ctx) {
    ZapDirIdentity id = {.parent = parents};
    if (zap_fs_dir_identity(src, &id) != 0) {
        zap_fs_copytree_record(ctx, src, dst, strerror(errno));
        return -1;
    }
    if (zap_fs_dir_is_ancestor(&id)) {
        zap_fs_copytree_record(ctx, src, dst, "directory copied into itself");
        return -1;
    }
    if (zap_fs_mkdir_one(dst, 0777) != 0) {
        struct stat dstat;
        int merge = errno == EEXIST && (ctx->dirs_exist_ok || parents == NULL) &&
                    stat(dst, &dstat) == 0 && S_ISDIR(dstat.st_mode);
        if (!merge) {
            zap_fs_copytree_record(ctx, src, dst, strerror(errno));
            return -1;
        }
    }
    /* At the top directory, remember the output's identity so the walk below can
     * skip it when `dst` lives inside `src` (#2016 copytree("d","d/copy")). */
    if (parents == NULL && !ctx->have_dst_id) {
        uint64_t dev, node;
        if (zap_fs_file_identity(dst, &dev, &node) == 0) {
            ctx->have_dst_id = 1;
            ctx->dst_dev = dev;
            ctx->dst_node = node;
        }
    }
    ZapDirRec *recs = NULL;
    int64_t n = 0;
    if (zap_fs_read_dir_sorted(src, "fs.copytree", &recs, &n) != 0) {
        zap_fs_copytree_record(ctx, src, dst, strerror(errno));
        return -1;
    }
    int rc = 0;
    for (int64_t i = 0; i < n; i++) {
        char *cs = zap_fs_child_path(src, recs[i].name);
        char *cd = zap_fs_child_path(dst, recs[i].name);
        if (ctx->have_dst_id) {
            uint64_t cdev, cnode;
            if (zap_fs_file_identity(cs, &cdev, &cnode) == 0 && cdev == ctx->dst_dev &&
                cnode == ctx->dst_node) {
                continue; /* this entry IS the output directory */
            }
        }
        struct stat lst;
#if defined(ZAP_PLATFORM_WINDOWS)
        int lrc = stat(cs, &lst); /* no lstat on the MSVC CRT (symlink copy is a gap) */
#else
        int lrc = lstat(cs, &lst);
#endif
        if (lrc != 0) {
            zap_fs_copytree_record(ctx, cs, cd, strerror(errno));
            rc = -1;
            continue;
        }
#if !defined(ZAP_PLATFORM_WINDOWS)
        if (S_ISLNK(lst.st_mode)) {
            if (ctx->symlinks) {
                char target[4096];
                ssize_t tn = readlink(cs, target, sizeof target - 1);
                if (tn < 0) {
                    zap_fs_copytree_record(ctx, cs, cd, strerror(errno));
                    rc = -1;
                    continue;
                }
                target[tn] = '\0';
                if (symlink(target, cd) != 0) {
                    zap_fs_copytree_record(ctx, cs, cd, strerror(errno));
                    rc = -1;
                }
                continue;
            }
            struct stat tst;
            if (stat(cs, &tst) != 0) { /* dangling symlink */
                if (!ctx->ignore_dangling) {
                    zap_fs_copytree_record(ctx, cs, cd, "dangling symbolic link");
                    rc = -1;
                }
                continue;
            }
            if (S_ISDIR(tst.st_mode)) {
                if (zap_fs_copytree_dir(cs, cd, &id, ctx) != 0) rc = -1;
            } else {
                const char *what = NULL;
                ZapCpStatus st = zap_fs_copy_file2(cs, cd, ctx->flags, &what);
                if (st != ZAP_CP_OK) {
                    zap_fs_copytree_record_status(ctx, st, cs, cd, what);
                    rc = -1;
                }
            }
            continue;
        }
#endif
        if (S_ISDIR(lst.st_mode)) {
            if (zap_fs_copytree_dir(cs, cd, &id, ctx) != 0) rc = -1;
        } else {
            const char *what = NULL;
            ZapCpStatus st = zap_fs_copy_file2(cs, cd, ctx->flags, &what);
            if (st != ZAP_CP_OK) {
                zap_fs_copytree_record_status(ctx, st, cs, cd, what);
                rc = -1;
            }
        }
    }
    zap_fs_dirrecs_free(recs, n);
    return rc;
}

static int zap_fs_copytree_run(const char *src, const char *dst, int flags, int symlinks,
                               int dirs_exist_ok, int ignore_dangling, void **accum) {
    ZapCopyTreeCtx ctx = {
        .flags = flags,
        .symlinks = symlinks,
        .ignore_dangling = ignore_dangling,
        .dirs_exist_ok = dirs_exist_ok,
        .have_dst_id = 0,
        .dst_dev = 0,
        .dst_node = 0,
        .accum = accum,
    };
    return zap_fs_copytree_dir(src, dst, NULL, &ctx);
}

/* fs.copytree(src, dst, symlinks=False, ignore_dangling_symlinks=False,
 * dirs_exist_ok=False) -> the destination path. A file source raises
 * `NotADirectoryError`; missing parents of `dst` are created; an already-existing
 * `dst` raises `FileExistsError` unless `dirs_exist_ok` (#2021). The callable
 * `ignore` / `copy_function` keywords of CPython are not provided (recorded in
 * docs/PYTHON_DIFFERENCES.md). */
void *zap_fs_copytree(void *src_, void *dst_, int64_t symlinks,
                      int64_t ignore_dangling_symlinks, int64_t dirs_exist_ok) {
    const char *src = zap_sys_cstr((const ZapStr *)src_, "fs.copytree");
    const char *dst = zap_sys_cstr((const ZapStr *)dst_, "fs.copytree");
    struct stat ss;
    if (stat(src, &ss) != 0) {
        zap_sys_fail_path("fs.copytree", errno, src);
    }
    if (!S_ISDIR(ss.st_mode)) {
        /* A regular-file source is a NotADirectoryError (shutil parity). */
        zap_sys_fail_errno_paths("fs.copytree", ENOTDIR, src, dst);
    }
    struct stat ds;
    if (stat(dst, &ds) == 0) {
        if (!dirs_exist_ok) {
            zap_sys_fail_errno_paths("fs.copytree", EEXIST, src, dst);
        }
    }
    /* Create `dst` and any missing parents (shutil: os.makedirs(dst,
     * exist_ok=dirs_exist_ok)). We already raised above if it pre-existed and
     * dirs_exist_ok is false, so exist_ok=1 here is safe. */
    zap_fs_makedirs_impl(dst_, 0777, 1, "fs.copytree");
    void *accum = NULL;
    (void)zap_fs_copytree_run(src, dst, ZAP_CP_PRESERVE_MODE | ZAP_CP_PRESERVE_TIMES,
                              symlinks != 0, dirs_exist_ok != 0,
                              ignore_dangling_symlinks != 0, &accum);
    if (accum) {
        const char *head = "fs.copytree: could not copy the following entries:";
        void *message = zap_str_concat(zap_str_new(head, (int64_t)strlen(head)), accum);
        zap_fs_typed_msg_fail(ZAP_EXC_OS_ERROR, message);
    }
    return zap_str_new(dst, (int64_t)strlen(dst));
}

/* fs.scandir(path) -> handle (Python `os.scandir`): read one directory level
 * into a handle carrying a parallel list of names (str) and kinds (i64), which
 * the lowering enumerates into a `list[DirEntry]`. `is_dir`/`is_file` come from
 * `d_type` where the filesystem provides it — no per-entry stat in the common
 * case. */
typedef struct {
    void *names; /* ZapList[str]                                                */
    void *kinds; /* ZapList[i64]: 1 dir / 2 file / 0 other                       */
    void *links; /* ZapList[i64]: 1 if the entry itself is a symlink (#1781)     */
    void *paths; /* ZapList[str]: scandir arg joined with the name (#1781)       */
} ZapScan;
static const int32_t zap_off_scan[] = {
    (int32_t)offsetof(ZapScan, names),
    (int32_t)offsetof(ZapScan, kinds),
    (int32_t)offsetof(ZapScan, links),
    (int32_t)offsetof(ZapScan, paths),
};
static const ZapTypeDesc zap_desc_scan = {(int64_t)sizeof(ZapScan), ZAP_TD_PRECISE, 4,
                                          zap_off_scan};

void *zap_fs_scandir(void *path_) {
    char *path = zap_sys_cstr((const ZapStr *)path_, "fs.scandir");
    ZapDirRec *recs = NULL;
    int64_t n = 0;
    if (zap_fs_read_dir_sorted(path, "fs.scandir", &recs, &n) != 0) {
        zap_sys_fail_path("fs.scandir", errno, path);
    }
    void *names = zap_list_new();
    void *kinds = zap_list_new();
    void *links = zap_list_new();
    void *paths = zap_list_new();
    for (int64_t i = 0; i < n; i++) {
        zap_list_push_ptr(names, zap_str_new(recs[i].name, (int64_t)strlen(recs[i].name)));
        zap_list_push_i64(kinds, (int64_t)recs[i].kind);
        zap_list_push_i64(links, (int64_t)(recs[i].linked ? 1 : 0));
        const char *full = zap_fs_child_path(path, recs[i].name);
        zap_list_push_ptr(paths, zap_str_new(full, (int64_t)strlen(full)));
    }
    zap_fs_dirrecs_free(recs, n);
    ZapScan *s = (ZapScan *)zap_obj(&zap_desc_scan);
    s->names = names;
    s->kinds = kinds;
    s->links = links;
    s->paths = paths;
    return s;
}
int64_t zap_fs_scandir_count(void *h) { return zap_list_len(((ZapScan *)h)->names); }
void *zap_fs_scandir_name(void *h, int64_t i) { return zap_list_get_ptr(((ZapScan *)h)->names, i); }
void *zap_fs_scandir_path(void *h, int64_t i) { return zap_list_get_ptr(((ZapScan *)h)->paths, i); }
int64_t zap_fs_scandir_is_dir(void *h, int64_t i) {
    return zap_list_get_i64(((ZapScan *)h)->kinds, i) == 1;
}
int64_t zap_fs_scandir_is_file(void *h, int64_t i) {
    return zap_list_get_i64(((ZapScan *)h)->kinds, i) == 2;
}
int64_t zap_fs_scandir_is_symlink(void *h, int64_t i) {
    return zap_list_get_i64(((ZapScan *)h)->links, i);
}

/* Eager traversal handle with one parallel list per tuple field. */
typedef struct {
    void *dirpaths; /* ZapList[str] */
    void *dirs;     /* ZapList[list[str]] */
    void *files;    /* ZapList[list[str]] */
} ZapWalk;
static const int32_t zap_off_walk[] = {
    (int32_t)offsetof(ZapWalk, dirpaths),
    (int32_t)offsetof(ZapWalk, dirs),
    (int32_t)offsetof(ZapWalk, files),
};
static const ZapTypeDesc zap_desc_walk = {(int64_t)sizeof(ZapWalk), ZAP_TD_PRECISE, 3,
                                          zap_off_walk};

typedef struct {
    const char *op;
    int topdown;
    int followlinks;
} ZapWalkOptions;

static void zap_fs_walk_add(ZapWalk *walk, const char *path, void *dirs, void *files) {
    zap_list_push_ptr(walk->dirpaths, zap_str_new(path, (int64_t)strlen(path)));
    zap_list_push_ptr(walk->dirs, dirs);
    zap_list_push_ptr(walk->files, files);
}

static int zap_fs_walk_rec(const char *dirpath, ZapWalk *walk, const ZapWalkOptions *options,
                           const ZapDirIdentity *parents) {
    ZapDirIdentity id = {.parent = parents};
    if (options->followlinks) {
        if (zap_fs_dir_identity(dirpath, &id) != 0) {
            return -1;
        }
        if (zap_fs_dir_is_ancestor(&id)) {
            return 0;
        }
    }
    ZapDirRec *recs = NULL;
    int64_t n = 0;
    if (zap_fs_read_dir_sorted(dirpath, options->op, &recs, &n) != 0) {
        return -1;
    }
    void *dirs = zap_list_new();
    void *files = zap_list_new();
    for (int64_t i = 0; i < n; i++) {
        void *name = zap_str_new(recs[i].name, (int64_t)strlen(recs[i].name));
        zap_list_push_ptr(recs[i].kind == 1 ? dirs : files, name);
    }
    if (options->topdown) {
        zap_fs_walk_add(walk, dirpath, dirs, files);
    }
    for (int64_t i = 0; i < n; i++) {
        if (recs[i].kind == 1 && (options->followlinks || !recs[i].linked)) {
            char *child = zap_fs_child_path(dirpath, recs[i].name);
            zap_fs_walk_rec(child, walk, options, &id);
        }
    }
    if (!options->topdown) {
        zap_fs_walk_add(walk, dirpath, dirs, files);
    }
    zap_fs_dirrecs_free(recs, n);
    return 0;
}

static void *zap_fs_walk_impl(void *root_, int64_t topdown, int64_t followlinks,
                              int raise_root_error, const char *op) {
    const char *root = zap_sys_cstr((const ZapStr *)root_, op);
    const ZapWalkOptions options = {op, topdown != 0, followlinks != 0};
    ZapWalk *w = (ZapWalk *)zap_obj(&zap_desc_walk);
    w->dirpaths = zap_list_new();
    w->dirs = zap_list_new();
    w->files = zap_list_new();
    if (zap_fs_walk_rec(root, w, &options, NULL) != 0 && raise_root_error) {
        zap_sys_fail_path(op, errno, root);
    }
    return w;
}

void *zap_fs_walk(void *root, int64_t topdown, int64_t followlinks) {
    return zap_fs_walk_impl(root, topdown, followlinks, 1, "fs.walk");
}

void *zap_os_walk(void *top, int64_t topdown, int64_t followlinks) {
    return zap_fs_walk_impl(top, topdown, followlinks, 0, "os.walk");
}

int64_t zap_fs_walk_count(void *h) { return zap_list_len(((ZapWalk *)h)->dirpaths); }
void *zap_fs_walk_dirpath(void *h, int64_t i) {
    return zap_list_get_ptr(((ZapWalk *)h)->dirpaths, i);
}
void *zap_fs_walk_dirs(void *h, int64_t i) { return zap_list_get_ptr(((ZapWalk *)h)->dirs, i); }
void *zap_fs_walk_files(void *h, int64_t i) { return zap_list_get_ptr(((ZapWalk *)h)->files, i); }

/* fs.read_bytes(path) -> bytes: the whole file as raw bytes (physically a
 * `ZapStr` buffer, typed `bytes` by the lowerer). */
void *zap_fs_read_bytes(void *path_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.read_bytes");
    int fd = open(path, O_RDONLY | ZAP_O_BINARY);
    if (fd < 0) {
        /* ENOENT -> FileNotFoundError, every other errno -> OSError (#1311). */
        zap_sys_fail_path("fs.read_bytes", errno, path);
    }
    void *s = zap_read_all_fd(fd);
    int err = errno;
    close(fd);
    if (s == NULL) {
        zap_sys_fail_path("fs.read_bytes", err, path);
    }
    return s;
}

/* fs.write_bytes(path, data): create/truncate and write all of `data` (bytes). */
int64_t zap_fs_write_bytes(void *path_, void *data_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.write_bytes");
    /* #2018: 0666 & ~umask for a new file, as for fs.write_file. */
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC | ZAP_O_BINARY,
                  0666);
    if (fd < 0) {
        zap_sys_fail_path("fs.write_bytes", errno, path);
    }
    /* #2033: return the byte count; close error surfaced; no fd leak on error. */
    return zap_fs_write_close(fd, data_, "fs.write_bytes", path);
}

/* fs.append(path, data) -> int64: create if absent, append `data` at the end;
 * returns the number of bytes written (#2033). */
int64_t zap_fs_append(void *path_, void *data_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.append");
    /* #2018: 0666 & ~umask for a new file, as for fs.write_file. */
    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND | ZAP_O_BINARY,
                  0666);
    if (fd < 0) {
        zap_sys_fail_path("fs.append", errno, path);
    }
    return zap_fs_write_close(fd, data_, "fs.append", path);
}

/* ===========================================================================
 * stdlib: shutil extras (ticket #2034)
 * ---------------------------------------------------------------------------
 * `fs.which` (locate an executable on PATH) and `fs.disk_usage` (filesystem
 * space, total/used/free). The shutil ARCHIVE functions (make_archive /
 * unpack_archive / get_archive_formats / get_unpack_formats) are deliberately
 * NOT provided — there is no tar or zip support in the stdlib yet — and are
 * tracked as a linked follow-up of the fs epic #2011, recorded in
 * docs/PYTHON_DIFFERENCES.md.
 * =========================================================================== */

/* Does `path` name a non-directory that satisfies `mode` (#2034)? `mode` is the
 * Python `shutil.which` mode bitmask built from os.F_OK (0) / X_OK (1) / W_OK (2)
 * / R_OK (4). CPython's `_access_check` is `exists and os.access(fn, mode) and
 * not isdir(fn)`; we mirror it. On Windows there is no execute bit, so a regular
 * (non-directory) file that exists passes — the PATHEXT extension already
 * selected an executable. */
static int zap_which_ok(const char *path, int64_t mode) {
    struct stat st;
    if (stat(path, &st) != 0 || S_ISDIR(st.st_mode)) {
        return 0;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)mode;
    return _access(path, 0) == 0 ? 1 : 0; /* existence; extension chose it */
#else
    int amode = F_OK;
    if (mode & 1) {
        amode |= X_OK;
    }
    if (mode & 2) {
        amode |= W_OK;
    }
    if (mode & 4) {
        amode |= R_OK;
    }
    return access(path, amode) == 0 ? 1 : 0;
#endif
}

#if defined(ZAP_PLATFORM_WINDOWS)
/* Try `base` with each PATHEXT extension in turn (plus `base` as-is), writing the
 * first that passes into `out`. `apply_ext` is false when `cmd` already carries
 * an extension (then only `base` itself is tried), matching cmd.exe. */
static int zap_which_try(const char *base, int64_t mode, int apply_ext, char *out, size_t cap) {
    if (zap_which_ok(base, mode)) {
        snprintf(out, cap, "%s", base);
        return 1;
    }
    if (!apply_ext) {
        return 0;
    }
    const char *pe = getenv("PATHEXT");
    if (pe == NULL || *pe == '\0') {
        pe = ".COM;.EXE;.BAT;.CMD";
    }
    char cand[4096];
    const char *s = pe;
    while (*s) {
        const char *semi = strchr(s, ';');
        int n = semi ? (int)(semi - s) : (int)strlen(s);
        snprintf(cand, sizeof cand, "%s%.*s", base, n, s);
        if (zap_which_ok(cand, mode)) {
            snprintf(out, cap, "%s", cand);
            return 1;
        }
        if (!semi) {
            break;
        }
        s = semi + 1;
    }
    return 0;
}
#else
/* POSIX: no PATHEXT, so a single direct test. */
static int zap_which_try(const char *base, int64_t mode, int apply_ext, char *out, size_t cap) {
    (void)apply_ext;
    if (zap_which_ok(base, mode)) {
        snprintf(out, cap, "%s", base);
        return 1;
    }
    return 0;
}
#endif

/* Does `cmd` contain a path separator (so it names a path, not a bare command)? */
static int zap_which_has_sep(const char *cmd) {
#if defined(ZAP_PLATFORM_WINDOWS)
    return strchr(cmd, '/') != NULL || strchr(cmd, '\\') != NULL;
#else
    return strchr(cmd, '/') != NULL;
#endif
}

/* Does the basename of `cmd` already carry a file extension (a '.' after the last
 * separator)? Windows only — governs whether PATHEXT is appended. */
#if defined(ZAP_PLATFORM_WINDOWS)
static int zap_which_has_ext(const char *cmd) {
    const char *slash = strrchr(cmd, '/');
    const char *bslash = strrchr(cmd, '\\');
    const char *base = cmd;
    if (slash && slash + 1 > base) {
        base = slash + 1;
    }
    if (bslash && bslash + 1 > base) {
        base = bslash + 1;
    }
    return strchr(base, '.') != NULL;
}
#endif

/* fs.which(cmd, mode, path) -> str | NULL: the full path of the first executable
 * named `cmd`, or NULL (None) when none is found. Python `shutil.which`.
 *  - `cmd` containing a path separator is tested directly, with NO PATH search.
 *  - otherwise each directory of `path` (empty => $PATH, and $PATH unset =>
 *    os.defpath) is tried in order; the first entry that exists, is not a
 *    directory, and satisfies `mode` (os.F_OK | os.X_OK by default) wins.
 *  - on Windows the current directory is searched first (cmd.exe semantics) and
 *    the PATHEXT extensions are appended when `cmd` has no extension.
 * An empty PATH entry means the current directory (CPython behaviour). The
 * returned path is the matched candidate (dir joined with cmd), not forced
 * absolute — matching CPython. */
void *zap_fs_which(void *cmd_, int64_t mode, void *path_) {
    const ZapStr *cmds = (const ZapStr *)cmd_;
    if (cmds->len == 0 || zap_sys_has_nul(cmds)) {
        return NULL;
    }
    char cmd[4096];
    if ((size_t)cmds->len >= sizeof cmd) {
        return NULL;
    }
    memcpy(cmd, cmds->data, (size_t)cmds->len);
    cmd[cmds->len] = '\0';

    char out[4096];
#if defined(ZAP_PLATFORM_WINDOWS)
    int apply_ext = !zap_which_has_ext(cmd);
#else
    int apply_ext = 0;
#endif

    /* A command with a separator is a path: test it directly, no PATH search. */
    if (zap_which_has_sep(cmd)) {
        if (zap_which_try(cmd, mode, apply_ext, out, sizeof out)) {
            return zap_str_new(out, (int64_t)strlen(out));
        }
        return NULL;
    }

    /* The search path: the `path` argument, else $PATH, else os.defpath. */
    char *pathbuf = zap_sys_cstr((const ZapStr *)path_, "fs.which");
    const char *path = (pathbuf[0] != '\0') ? pathbuf : getenv("PATH");
    if (path == NULL) {
#if defined(ZAP_PLATFORM_WINDOWS)
        path = ".";
#else
        path = ":/bin:/usr/bin"; /* os.defpath */
#endif
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    const char sep = ';';
    /* cmd.exe searches the current directory first. */
    {
        char cand[4096];
        snprintf(cand, sizeof cand, "%s", cmd);
        if (zap_which_try(cand, mode, apply_ext, out, sizeof out)) {
            return zap_str_new(out, (int64_t)strlen(out));
        }
    }
#else
    const char sep = ':';
#endif

    const char *s = path;
    for (;;) {
        const char *e = strchr(s, sep);
        size_t n = e ? (size_t)(e - s) : strlen(s);
        char cand[4096];
        if (n == 0) {
            /* An empty entry means the current directory. */
            snprintf(cand, sizeof cand, "%s", cmd);
        } else if (n + 1 + strlen(cmd) + 1 < sizeof cand) {
            snprintf(cand, sizeof cand, "%.*s/%s", (int)n, s, cmd);
        } else {
            cand[0] = '\0';
        }
        if (cand[0] != '\0' && zap_which_try(cand, mode, apply_ext, out, sizeof out)) {
            return zap_str_new(out, (int64_t)strlen(out));
        }
        if (!e) {
            break;
        }
        s = e + 1;
    }
    return NULL;
}

/* fs.disk_usage(path) -> handle {total, used, free}: total, used and free bytes
 * of the filesystem containing `path` (#2034, Python `shutil.disk_usage`). A
 * throwing/validating gate (a bad path raises a catchable error), then the three
 * infallible getters read the cached fields back into the `DiskUsage` value
 * struct (the Stat `*_open` + getter pattern). POSIX `statvfs`; Windows
 * `GetDiskFreeSpaceExW`. `used` is `total - free_total` (counting space reserved
 * for the superuser as used), matching CPython. */
typedef struct {
    int64_t total;
    int64_t used;
    int64_t free_;
} ZapDiskUsage;
static const ZapTypeDesc zap_desc_disk_usage = {(int64_t)sizeof(ZapDiskUsage), ZAP_TD_ATOMIC, 0,
                                                NULL};

void *zap_fs_disk_usage_open(void *path_) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.disk_usage");
    int64_t total, used, free_;
#if defined(ZAP_PLATFORM_WINDOWS)
    int wlen = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, NULL, 0);
    if (wlen <= 0) {
        zap_sys_fail_path("fs.disk_usage", EINVAL, path);
    }
    wchar_t *wpath = (wchar_t *)zap_buf((int64_t)wlen * (int64_t)sizeof(wchar_t));
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, wpath, wlen);
    ULARGE_INTEGER avail, total_u, free_u;
    if (!GetDiskFreeSpaceExW(wpath, &avail, &total_u, &free_u)) {
        zap_sys_fail_path("fs.disk_usage", EIO, path);
    }
    total = (int64_t)total_u.QuadPart;
    free_ = (int64_t)free_u.QuadPart;
    used = total - free_;
#else
    struct statvfs sv;
    if (statvfs(path, &sv) != 0) {
        zap_sys_fail_path("fs.disk_usage", errno, path);
    }
    /* f_frsize is the fundamental block size; f_bsize may be a preferred I/O size.
     * CPython uses f_frsize for all three. */
    uint64_t frsize = sv.f_frsize ? sv.f_frsize : sv.f_bsize;
    total = (int64_t)((uint64_t)sv.f_blocks * frsize);
    free_ = (int64_t)((uint64_t)sv.f_bfree * frsize);
    /* used counts the superuser-reserved blocks (total - free), matching shutil. */
    used = (int64_t)(((uint64_t)sv.f_blocks - (uint64_t)sv.f_bfree) * frsize);
#endif
    ZapDiskUsage *h = (ZapDiskUsage *)zap_obj(&zap_desc_disk_usage);
    h->total = total;
    h->used = used;
    h->free_ = free_;
    return h;
}
int64_t zap_fs_disk_usage_total(void *h) { return ((ZapDiskUsage *)h)->total; }
int64_t zap_fs_disk_usage_used(void *h) { return ((ZapDiskUsage *)h)->used; }
int64_t zap_fs_disk_usage_free(void *h) { return ((ZapDiskUsage *)h)->free_; }

#if defined(ZAP_PLATFORM_POSIX)
/* Copy environ to a malloc-owned block of NUL-terminated entries, ending with
 * an empty entry. The caller holds zap_os_env_lock. */
static char *zap_posix_env_snapshot_locked(void) {
    size_t size = 1;
    for (char **ep = environ; ep && *ep; ep++) {
        size_t len = strlen(*ep);
        if (len >= SIZE_MAX - size) {
            return NULL;
        }
        size += len + 1;
    }
    char *block = (char *)malloc(size);
    if (!block) {
        return NULL;
    }
    char *dest = block;
    for (char **ep = environ; ep && *ep; ep++) {
        if (**ep != '\0') {
            size_t len = strlen(*ep) + 1;
            memcpy(dest, *ep, len);
            dest += len;
        }
    }
    *dest = '\0';
    return block;
}
#endif

/* Return a process-environment snapshot. Mutations to the dictionary are
 * local. Split entries at the first '=' so a value can itself contain '='. */
void *zap_os_environ(void) {
    void *d = zap_dict_new();
#if defined(ZAP_PLATFORM_WINDOWS)
    pthread_mutex_lock(&zap_os_env_lock);
    LPWCH block = GetEnvironmentStringsW();
    DWORD err = block ? ERROR_SUCCESS : GetLastError();
    pthread_mutex_unlock(&zap_os_env_lock);
    if (!block) {
        zap_sys_fail_errno("os.environ", zap_win_path_errno(err));
    }
    for (const wchar_t *entry = block; *entry; entry += wcslen(entry) + 1) {
        const wchar_t *eq = wcschr(entry, L'=');
        if (eq && eq != entry) {
            void *key = zap_win_env_utf8(entry, (int)(eq - entry));
            void *value = zap_win_env_utf8(eq + 1, (int)wcslen(eq + 1));
            zap_dict_set_str_ptr(d, key, value);
        }
    }
    FreeEnvironmentStringsW(block);
#else
    pthread_mutex_lock(&zap_os_env_lock);
    char *block = zap_posix_env_snapshot_locked();
    pthread_mutex_unlock(&zap_os_env_lock);
    if (!block) {
        zap_sys_oom("os.environ");
    }
    for (const char *entry = block; *entry; entry += strlen(entry) + 1) {
        const char *eq = strchr(entry, '=');
        if (eq && eq != entry) {
            void *key = zap_str_new(entry, (int64_t)(eq - entry));
            void *value = zap_str_new(eq + 1, (int64_t)strlen(eq + 1));
            zap_dict_set_str_ptr(d, key, value);
        }
    }
    free(block);
#endif
    return d;
}

/* os.sep() -> str: Zap's one portable, Python-readable separator ('/'), on every
 * platform (every Windows API accepts it). */
void *zap_os_sep(void) { return zap_str_new("/", 1); }

/* os.path_isabs(path) -> bool. */
int64_t zap_os_path_isabs(void *path_) {
    return zap_path_is_abs((const ZapStr *)path_) ? 1 : 0;
}

/* os.path_expanduser(path) (#2028, posixpath.expanduser): a leading "~" (alone
 * or before a '/') expands to $HOME, falling back to the password database when
 * HOME is unset; "~user" expands to that user's home from the password database.
 * An unknown user, or a lookup with neither HOME nor a passwd entry, is left
 * unchanged. The home directory's trailing slashes are stripped before the
 * remainder is appended (so "~/x" with HOME="/h/" is "/h/x", not "/h//x"). */
void *zap_os_path_expanduser(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    if (p->len == 0 || p->data[0] != '~') {
        return zap_str_new(p->data, p->len);
    }
    /* i = index of the first '/' after the '~', or len when there is none. */
    int64_t i = 1;
    while (i < p->len && p->data[i] != '/') {
        i++;
    }
    const char *home = NULL;
    if (i == 1) {
        home = getenv("HOME");
#if defined(ZAP_PLATFORM_POSIX)
        if (home == NULL) {
            struct passwd *pw = getpwuid(getuid());
            if (pw != NULL) {
                home = pw->pw_dir;
            }
        }
#endif
        if (home == NULL) {
            return zap_str_new(p->data, p->len);
        }
    } else {
#if defined(ZAP_PLATFORM_POSIX)
        int64_t nlen = i - 1;
        char *name = (char *)malloc((size_t)nlen + 1);
        if (!name) {
            const char *m = "out of memory";
            zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        }
        memcpy(name, p->data + 1, (size_t)nlen);
        name[nlen] = '\0';
        struct passwd *pw = getpwnam(name);
        free(name);
        if (pw == NULL) {
            return zap_str_new(p->data, p->len); /* unknown user: unchanged */
        }
        home = pw->pw_dir;
#else
        return zap_str_new(p->data, p->len); /* "~user" unsupported off POSIX */
#endif
    }
    int64_t hlen = (int64_t)strlen(home);
    while (hlen > 0 && home[hlen - 1] == '/') {
        hlen--; /* userhome.rstrip('/') */
    }
    int64_t rest = p->len - i; /* path[i:] — begins with '/' or is empty */
    int64_t total = hlen + rest;
    if (total == 0) {
        return zap_str_new("/", 1); /* (userhome + path[i:]) or root */
    }
    char *buf = (char *)zap_buf(total);
    memcpy(buf, home, (size_t)hlen);
    if (rest > 0) {
        memcpy(buf + hlen, p->data + i, (size_t)rest);
    }
    return zap_str_adopt(buf, total);
}

/* Normalize a path in place over `in`/`n` into `out` (collapse '.', resolve
 * '..' lexically, squeeze '//'), returning the output length. Leading '/' is
 * preserved; an empty non-absolute result becomes ".". Pure lexical (Python
 * `os.path.normpath`); it does NOT touch the filesystem. */
static int64_t zap_path_norm_bytes(const char *in, int64_t n, char *out) {
    int abs = (n > 0 && in[0] == '/');
    /* POSIX: a path beginning with exactly two slashes keeps both (an
     * implementation-defined root); three or more collapse to one (#2028). */
    int dslash = (n >= 2 && in[0] == '/' && in[1] == '/' && (n == 2 || in[2] != '/'));
    int64_t root_len = dslash ? 2 : (abs ? 1 : 0);
    /* component offsets into `out`, tracked as a stack over the output buffer. */
    int64_t o = 0;
    if (abs) {
        out[o++] = '/';
    }
    if (dslash) {
        out[o++] = '/';
    }
    int64_t seg_count = 0;
    int64_t i = 0;
    while (i < n) {
        while (i < n && in[i] == '/') {
            i++;
        }
        int64_t s = i;
        while (i < n && in[i] != '/') {
            i++;
        }
        int64_t len = i - s;
        if (len == 0) {
            continue;
        }
        if (len == 1 && in[s] == '.') {
            continue;
        }
        if (len == 2 && in[s] == '.' && in[s + 1] == '.') {
            /* pop one segment unless at root / a leading ".." run on a relative
             * path (which must be preserved). */
            if (seg_count > 0) {
                /* `o` points just past the last output segment's content (we
                 * only ever write a separator BEFORE content). Find that
                 * segment's start `j`, and if it is not itself a preserved
                 * "..", pop it AND the separator that preceded it. */
                int64_t j = o;
                while (j > root_len && out[j - 1] != '/') {
                    j--;
                }
                int is_dotdot = (o - j == 2 && out[j] == '.' && out[j + 1] == '.');
                if (!is_dotdot) {
                    o = j;
                    if (o > root_len && out[o - 1] == '/') {
                        o--; /* drop the separator before the popped segment */
                    }
                    seg_count--;
                    continue;
                }
            }
            if (abs) {
                continue; /* ".." at root is a no-op */
            }
            /* relative: keep the ".." */
        }
        if (o > root_len) {
            out[o++] = '/';
        }
        memcpy(out + o, in + s, (size_t)len);
        o += len;
        seg_count++;
    }
    if (o == 0) {
        out[o++] = '.';
    }
    return o;
}

/* os.path_normpath(path). */
void *zap_os_path_normpath(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    char *out = (char *)zap_buf(p->len + 2);
    int64_t len = zap_path_norm_bytes(p->data, p->len, out);
    return zap_str_adopt(out, len);
}

/* os.path_abspath(path): normalize against the current directory when relative
 * (Python `os.path.abspath`). */
void *zap_os_path_abspath(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    if (zap_path_is_abs(p)) {
        return zap_os_path_normpath(path_);
    }
    char cwd[4096];
    if (getcwd(cwd, sizeof cwd) == NULL) {
        zap_sys_fail_errno("os.path_abspath", errno);
    }
    int64_t clen = (int64_t)strlen(cwd);
    int64_t joined = clen + 1 + p->len;
    char *buf = (char *)zap_buf(joined > 0 ? joined : 1);
    memcpy(buf, cwd, (size_t)clen);
    buf[clen] = '/';
    memcpy(buf + clen + 1, p->data, (size_t)p->len);
    char *out = (char *)zap_buf(joined + 2);
    int64_t len = zap_path_norm_bytes(buf, joined, out);
    return zap_str_adopt(out, len);
}

/* os.path_realpath(path, strict=False): canonical absolute path with symlinks
 * resolved (#2028, posixpath.realpath). strict=True raises if the path cannot be
 * fully resolved (a missing component). strict=False (the default) never raises:
 * it resolves the longest existing prefix and appends the remaining — possibly
 * non-existent — components lexically, like CPython. */
void *zap_os_path_realpath(void *path_, int64_t strict) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.path_realpath");
#if defined(ZAP_PLATFORM_WINDOWS)
    char buf[4096];
    if (_fullpath(buf, path, sizeof buf) == NULL) {
        if (strict) {
            zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "os.path_realpath", "cannot resolve path");
        }
        return zap_os_path_abspath(path_); /* best-effort lexical form */
    }
    return zap_str_new(buf, (int64_t)strlen(buf));
#else
    char buf[4096];
    if (realpath(path, buf) != NULL) {
        return zap_str_new(buf, (int64_t)strlen(buf));
    }
    if (strict) {
        zap_sys_fail_path("os.path_realpath", errno, path);
    }
    /* Non-strict: work on the absolute, lexically-normalized form, then resolve
     * the longest existing prefix and re-append the missing remainder. */
    void *abs = zap_os_path_abspath(path_);
    const ZapStr *A = (const ZapStr *)abs;
    int64_t n = A->len;
    if (n >= 4096) {
        return abs; /* pathological length: give back the lexical absolute form */
    }
    char work[4096];
    memcpy(work, A->data, (size_t)n);
    work[n] = '\0';
    int64_t split = 1; /* "/" always resolves */
    char resolved[4096];
    resolved[0] = '/';
    resolved[1] = '\0';
    for (int64_t k = n; k > 1; k--) {
        if (k == n || work[k] == '/') {
            char c = work[k];
            work[k] = '\0';
            char tmp[4096];
            int ok = realpath(work, tmp) != NULL;
            work[k] = c;
            if (ok) {
                split = k;
                size_t tl = strlen(tmp);
                if (tl >= sizeof resolved) {
                    tl = sizeof resolved - 1;
                }
                memcpy(resolved, tmp, tl);
                resolved[tl] = '\0';
                break;
            }
        }
    }
    int64_t rstart = split;
    while (rstart < n && work[rstart] == '/') {
        rstart++;
    }
    int64_t rlen = n - rstart;
    int64_t reslen = (int64_t)strlen(resolved);
    int need_sep = rlen > 0 && !(reslen > 0 && resolved[reslen - 1] == '/');
    int64_t total = reslen + (need_sep ? 1 : 0) + rlen;
    char *out = (char *)zap_buf(total > 0 ? total : 1);
    memcpy(out, resolved, (size_t)reslen);
    int64_t o = reslen;
    if (need_sep) {
        out[o++] = '/';
    }
    if (rlen > 0) {
        memcpy(out + o, work + rstart, (size_t)rlen);
        o += rlen;
    }
    return zap_str_adopt(out, o);
#endif
}

/* os.path_relpath(path, start): the relative path from `start` to `path`
 * (Python `os.path.relpath`), computed lexically on the normalized absolute
 * forms. Returns "." when they are equal. */
void *zap_os_path_relpath(void *path_, void *start_) {
    /* posixpath.relpath raises ValueError on an empty path (#2028). */
    if (((const ZapStr *)path_)->len == 0) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "os.path_relpath", "no path specified");
    }
    void *pa = zap_os_path_abspath(path_);
    void *sa = zap_os_path_abspath(start_);
    const ZapStr *P = (const ZapStr *)pa;
    const ZapStr *S = (const ZapStr *)sa;
    /* find the common directory prefix at a '/' boundary. */
    int64_t common = 0, i = 0;
    int64_t m = P->len < S->len ? P->len : S->len;
    int64_t last_sep = 0;
    while (i < m && P->data[i] == S->data[i]) {
        if (P->data[i] == '/') {
            last_sep = i;
        }
        i++;
    }
    if (i == P->len && i == S->len) {
        return zap_str_new(".", 1); /* identical */
    }
    /* a full-component match where one ends exactly at the other's '/'. */
    if ((i == P->len && S->data[i] == '/') || (i == S->len && P->data[i] == '/')) {
        last_sep = i;
    }
    common = last_sep;
    /* count the components remaining in `start` after the common prefix -> "..". */
    int64_t ups = 0;
    for (int64_t k = common; k < S->len; k++) {
        if (S->data[k] == '/' && k + 1 < S->len) {
            ups++;
        }
    }
    /* tail of `path` after the common prefix (skip a leading '/'). */
    int64_t tstart = common;
    while (tstart < P->len && P->data[tstart] == '/') {
        tstart++;
    }
    int64_t tlen = P->len - tstart;
    int64_t cap = ups * 3 + (tlen > 0 ? tlen : 1) + 2;
    char *buf = (char *)zap_buf(cap);
    int64_t o = 0;
    for (int64_t u = 0; u < ups; u++) {
        buf[o++] = '.';
        buf[o++] = '.';
        if (u + 1 < ups || tlen > 0) {
            buf[o++] = '/';
        }
    }
    if (tlen > 0) {
        memcpy(buf + o, P->data + tstart, (size_t)tlen);
        o += tlen;
    }
    if (o == 0) {
        buf[o++] = '.';
    }
    return zap_str_adopt(buf, o);
}

/* --- process: subprocess spawn + capture ------------------------------------ */

/* The result of the internal run primitive (#2045 #2053): exit code, the
 * captured stdout/stderr bytes and whether the timeout expired (the prelude then
 * raises TimeoutExpired carrying the partial output). A precise GC object (two
 * trailing pointer fields) so the two captures stay live. */
typedef struct {
    int64_t code;
    int64_t timed_out;
    ZapStr *out;
    ZapStr *err;
} ZapProc;

static const int32_t zap_off_proc[] = {
    (int32_t)offsetof(ZapProc, out),
    (int32_t)offsetof(ZapProc, err),
};
static const ZapTypeDesc zap_desc_proc = {(int64_t)sizeof(ZapProc), ZAP_TD_PRECISE,
                                          2, zap_off_proc};

/* A growable malloc capture buffer. It lives across netpoller parks, where a
 * moving collector would relocate a GC buffer, so the bytes are copied into a
 * GC `str` only after the last park. */
typedef struct {
    char *buf;
    size_t len;
    size_t cap;
} ZapProcSink;

/* Stream specs shared with the prelude (#2056): a descriptor >= 0, or one of
 * CPython's PIPE (-1), STDOUT (-2, stderr only) and DEVNULL (-3) constants, or
 * -4 for "inherit" (CPython's None). */
#define ZAP_PROC_PIPE (-1)
#define ZAP_PROC_TO_STDOUT (-2)
#define ZAP_PROC_DEVNULL (-3)
#define ZAP_PROC_INHERIT (-4)

/* Spawn-option flag bits passed by the prelude (#2056). */
#define ZAP_PROC_NEW_SESSION 1

/* Check one std-stream spec from the prelude: a descriptor or a known constant;
 * STDOUT is meaningful for stderr only. */
static void zap_proc_check_spec(int64_t spec, int which, const char *op) {
    if (spec >= 0) {
        if (spec > INT_MAX) {
            zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "file descriptor out of range");
        }
        return;
    }
    if (spec == ZAP_PROC_PIPE || spec == ZAP_PROC_DEVNULL || spec == ZAP_PROC_INHERIT) {
        return;
    }
    if (spec == ZAP_PROC_TO_STDOUT && which == 2) {
        return;
    }
    zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op,
                       which == 2 ? "stderr must be PIPE, STDOUT, DEVNULL, None or a file descriptor"
                                  : "stream must be PIPE, DEVNULL, None or a file descriptor");
}

#if defined(ZAP_PLATFORM_WINDOWS)
/* Build a single Windows command line from an argv vector, applying the MSVCRT
 * `CommandLineToArgvW`/`parse_cmdline` quoting rules so each argument round-trips
 * through the child's argv exactly (quote args with spaces/tabs/quotes; escape
 * embedded quotes with backslashes; double the backslashes that precede a quote).
 * Returns a malloc'd NUL-terminated string the caller frees, or NULL on OOM. */
static char *zap_win_build_cmdline(char **argv, int64_t n) {
    size_t cap = 16;
    for (int64_t i = 0; i < n; i++) {
        cap += strlen(argv[i]) * 2 + 4; /* worst case: every char escaped + quotes */
    }
    char *out = (char *)malloc(cap);
    if (!out) {
        return NULL;
    }
    size_t o = 0;
    for (int64_t i = 0; i < n; i++) {
        if (i > 0) {
            out[o++] = ' ';
        }
        const char *a = argv[i];
        int needq = (*a == '\0');
        for (const char *p = a; *p; p++) {
            if (*p == ' ' || *p == '\t' || *p == '"') {
                needq = 1;
                break;
            }
        }
        if (!needq) {
            for (const char *p = a; *p; p++) {
                out[o++] = *p;
            }
            continue;
        }
        out[o++] = '"';
        for (const char *p = a;; p++) {
            size_t nbs = 0;
            while (*p == '\\') {
                nbs++;
                p++;
            }
            if (*p == '\0') {
                for (size_t k = 0; k < nbs * 2; k++) {
                    out[o++] = '\\'; /* all backslashes before the closing quote */
                }
                break;
            } else if (*p == '"') {
                for (size_t k = 0; k < nbs * 2 + 1; k++) {
                    out[o++] = '\\'; /* escape the embedded quote */
                }
                out[o++] = '"';
            } else {
                for (size_t k = 0; k < nbs; k++) {
                    out[o++] = '\\';
                }
                out[o++] = *p;
            }
        }
        out[o++] = '"';
    }
    out[o] = '\0';
    return out;
}
#endif /* ZAP_PLATFORM_WINDOWS */

/* `cwd=` support (#976): posix_spawn gains a working directory via the
 * `posix_spawn_file_actions_addchdir_np` extension (glibc >= 2.29, macOS >=
 * 10.15 — both CI targets). Where it is unavailable a non-empty `cwd` is a
 * clean runtime error rather than a silent miss. Windows takes the directory
 * through `CreateProcess`'s `lpCurrentDirectory` and needs no feature gate. */
#if defined(__GLIBC__) && (__GLIBC__ > 2 || (__GLIBC__ == 2 && __GLIBC_MINOR__ >= 29))
#define ZAP_HAVE_SPAWN_CHDIR 1
#elif defined(__APPLE__)
#define ZAP_HAVE_SPAWN_CHDIR 1
#endif

#if defined(ZAP_PLATFORM_POSIX)
/* malloc'd "KEY=VALUE\0" from two ZapStr (the caller frees), or NULL on OOM. */
static char *zap_proc_env_kv(const ZapStr *k, const ZapStr *v) {
    size_t n = (size_t)k->len + 1 + (size_t)v->len + 1;
    char *s = (char *)malloc(n);
    if (!s) {
        return NULL;
    }
    if (k->len > 0) {
        memcpy(s, k->data, (size_t)k->len);
    }
    s[k->len] = '=';
    if (v->len > 0) {
        memcpy(s + k->len + 1, v->data, (size_t)v->len);
    }
    s[k->len + 1 + v->len] = '\0';
    return s;
}

/* The child environment (#2055): a given `env` REPLACES the environment, as
 * in CPython, so `{}` starts the child with no variables at all and a variable
 * is unset by leaving it out. Returns a malloc'd NULL-terminated `char**` (each
 * string malloc'd) that the caller frees with `zap_proc_free_envp`, or NULL when
 * out of memory. Names and values were validated before any resource was
 * acquired (`zap_proc_check_env`). */
static char **zap_proc_build_envp(const ZapDict *env) {
    int64_t count = zap_dict_len((void *)env);
    char **envp = (char **)malloc(sizeof(char *) * (size_t)(count + 1));
    if (!envp) {
        return NULL;
    }
    int64_t o = 0;
    for (int64_t e = 0; e < env->cap; e++) {
        if (zap_d_tags(env)[e] < 2) {
            continue; /* empty / tombstone slot (#840) */
        }
        const ZapStr *k = (const ZapStr *)(intptr_t)zap_d_keys(env)[e];
        const ZapStr *v = (const ZapStr *)(intptr_t)zap_d_vals(env)[e];
        char *kv = zap_proc_env_kv(k, v);
        if (!kv) {
            for (int64_t i = 0; i < o; i++) {
                free(envp[i]);
            }
            free(envp);
            return NULL;
        }
        envp[o++] = kv;
    }
    envp[o] = NULL;
    return envp;
}

static void zap_proc_free_envp(char **envp) {
    if (!envp) {
        return;
    }
    for (int64_t i = 0; envp[i]; i++) {
        free(envp[i]);
    }
    free(envp);
}

/* The program to exec for `file` (#2055): a name containing '/' is used as
 * given; otherwise the first executable regular file called `file` in a PATH
 * directory. The PATH searched is the child's when `env` replaces the
 * environment (CPython's `os.get_exec_path(env)`), else this program's; when it
 * is unset, CPython's `os.defpath` ("/bin:/usr/bin"). An empty PATH entry is the
 * current directory. Returns a malloc'd path, or NULL with errno set: ENOENT,
 * EACCES when only non-executable matches were found, ENOMEM. */
static char *zap_proc_resolve(const char *file, const ZapDict *env) {
    if (strchr(file, '/')) {
        char *r = strdup(file);
        if (!r) {
            errno = ENOMEM;
        }
        return r;
    }
    if (*file == '\0') {
        errno = ENOENT;
        return NULL;
    }
    char *path = NULL;
    if (env) {
        for (int64_t e = 0; e < env->cap; e++) {
            if (zap_d_tags(env)[e] < 2) {
                continue;
            }
            const ZapStr *k = (const ZapStr *)(intptr_t)zap_d_keys(env)[e];
            if (k->len == 4 && memcmp(k->data, "PATH", 4) == 0) {
                const ZapStr *v = (const ZapStr *)(intptr_t)zap_d_vals(env)[e];
                path = (char *)malloc((size_t)v->len + 1);
                if (!path) {
                    errno = ENOMEM;
                    return NULL;
                }
                if (v->len > 0) {
                    memcpy(path, v->data, (size_t)v->len);
                }
                path[v->len] = '\0';
                break;
            }
        }
    } else {
        pthread_mutex_lock(&zap_os_env_lock);
        const char *p = getenv("PATH");
        if (p) {
            path = strdup(p);
        }
        pthread_mutex_unlock(&zap_os_env_lock);
        if (p && !path) {
            errno = ENOMEM;
            return NULL;
        }
    }
    const char *search = path ? path : "/bin:/usr/bin";
    size_t flen = strlen(file);
    int saw_noexec = 0;
    const char *s = search;
    for (;;) {
        const char *colon = strchr(s, ':');
        size_t dlen = colon ? (size_t)(colon - s) : strlen(s);
        char *cand = (char *)malloc((dlen ? dlen : 1) + 1 + flen + 1);
        if (!cand) {
            free(path);
            errno = ENOMEM;
            return NULL;
        }
        size_t o = 0;
        if (dlen) {
            memcpy(cand, s, dlen);
            o = dlen;
        } else {
            cand[o++] = '.';
        }
        cand[o++] = '/';
        memcpy(cand + o, file, flen + 1);
        struct stat st;
        if (stat(cand, &st) == 0 && S_ISREG(st.st_mode)) {
            if (access(cand, X_OK) == 0) {
                free(path);
                return cand;
            }
            saw_noexec = 1;
        }
        free(cand);
        if (!colon) {
            break;
        }
        s = colon + 1;
    }
    free(path);
    errno = saw_noexec ? EACCES : ENOENT;
    return NULL;
}

#endif /* ZAP_PLATFORM_POSIX */

/* Spawn options beyond the three std streams (#2055 #2056). */
typedef struct {
    const ZapDict *env;  /* the replacement environment, or NULL to inherit */
    const char *cwdz;    /* working directory, or NULL */
    const char *exe;     /* program to run in place of argv[0] (`executable=`), or NULL */
    const int *keep;     /* `pass_fds`: descriptors the child keeps (malloc) */
    int64_t nkeep;
    int new_session;     /* start_new_session: setsid() in the child */
    int64_t pgid;        /* process_group: setpgid(0, pgid) in the child, or -1 */
} ZapSpawnOpts;

/* ---- POSIX child spawn and wait shared by run and Popen (#2046 #2047 #2051
 * #2055 #2056) ---------------------------------------------------------------
 *
 * Descriptors (#2046). Every pipe the module creates is close-on-exec from
 * birth, and the spawn closes every other descriptor the program holds, so a
 * child sees only fds 0, 1 and 2 (CPython's close_fds=True default, PEP 446)
 * plus the `pass_fds` it was given. glibc >= 2.34 does that with a
 * `closefrom()` file action (and explicit closes below the highest kept
 * descriptor); macOS with POSIX_SPAWN_CLOEXEC_DEFAULT (the std streams and kept
 * descriptors are listed with `addinherit_np`). On an older glibc only the
 * runtime's own pipes are close-on-exec; a descriptor the program opened
 * without O_CLOEXEC still reaches the child there.
 *
 * Signals (#2047): see zap_spawn_attr — empty mask, default dispositions.
 *
 * Program lookup (#2055): zap_proc_resolve searches the child's PATH when the
 * environment is replaced, then posix_spawn runs the resolved file.
 *
 * Waiting (#2051). A child wait PARKS the coroutine instead of holding its
 * worker in waitpid: on Linux the child's pidfd is registered with the
 * netpoller and becomes readable at exit; without a pidfd (kernel < 5.3) the
 * wait re-checks waitpid(WNOHANG) on a 10 ms scheduler-timer tick. Both park
 * points observe scope cancellation. Where there is neither a netpoller nor a
 * scheduler timer (macOS today, and the native main thread) the wait degrades
 * to short blocking naps that still check for cancellation.
 *
 * Exit status (#2052): a normal exit is its status; a death by signal N is -N,
 * as in CPython (`returncode == -N`), so it cannot be confused with `exit 128+N`. */
#if defined(ZAP_PLATFORM_POSIX)

#if defined(__GLIBC__) && (__GLIBC__ > 2 || (__GLIBC__ == 2 && __GLIBC_MINOR__ >= 34))
#define ZAP_HAVE_SPAWN_CLOSEFROM 1
#endif

/* start_new_session (#2056): glibc (>= 2.26) and musl implement
 * POSIX_SPAWN_SETSID but declare it only under _GNU_SOURCE, which this runtime
 * does not define; both use 0x80. */
#if defined(__linux__) && !defined(POSIX_SPAWN_SETSID)
#define POSIX_SPAWN_SETSID 0x80
#endif

/* zap_proc_spawn's result when the replacement environment could not be built
 * (out of memory): the caller raises MemoryError (#2055). */
#define ZAP_PROC_SPAWN_ENV_OOM (-1)

/* A pipe whose two ends are close-on-exec from creation (#2046). Linux makes
 * that atomic with pipe2 (declared locally: this runtime does not define
 * _GNU_SOURCE, see pthread_getattr_np in zaprt.c). Elsewhere the flags are set
 * right after pipe(); a spawn racing in between on another thread still cannot
 * leak the ends, because every spawn closes non-standard descriptors itself. */
static int zap_proc_pipe(int fds[2]) {
#if defined(__linux__)
    extern int pipe2(int pipefd[2], int flags);
    return pipe2(fds, O_CLOEXEC);
#else
    if (pipe(fds) != 0) {
        return -1;
    }
    (void)fcntl(fds[0], F_SETFD, FD_CLOEXEC);
    (void)fcntl(fds[1], F_SETFD, FD_CLOEXEC);
    return 0;
#endif
}

static void zap_proc_close_pair(int fds[2]) {
    for (int k = 0; k < 2; k++) {
        if (fds[k] >= 0) {
            close(fds[k]);
            fds[k] = -1;
        }
    }
}

static void zap_proc_set_nonblock(int fd) {
    int fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0) {
        (void)fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    }
}

/* A descriptor the program passes as a child's stream (`stdin=p.stdout.fileno()`,
 * a file's fileno()) shares its open file description with the child, so a
 * non-blocking flag set for this runtime's own parked reads would reach the
 * child too. Clear it: the child expects an ordinary blocking stream. */
static void zap_proc_set_blocking(int fd) {
    int fl = fcntl(fd, F_GETFL, 0);
    if (fl >= 0 && (fl & O_NONBLOCK)) {
        (void)fcntl(fd, F_SETFL, fl & ~O_NONBLOCK);
    }
}

#if defined(ZAP_HAVE_SPAWN_CLOSEFROM)
static int zap_proc_keeps(const ZapSpawnOpts *o, int fd) {
    for (int64_t i = 0; i < o->nkeep; i++) {
        if (o->keep[i] == fd) {
            return 1;
        }
    }
    return 0;
}
#endif

/* posix_spawn `argv` with the given std-stream sources: a descriptor >= 0 is
 * dup2'd onto 0/1/2, ZAP_PROC_INHERIT keeps the parent's stream, and
 * ZAP_PROC_TO_STDOUT (stderr only) duplicates the child's stdout. A source that
 * already is a *different* standard descriptor (stdout=2) is first lifted above
 * 2 so an earlier dup2 cannot clobber it; a source that is its own target
 * (stdout=1) is inherited. `o` carries the environment, directory, program,
 * kept descriptors and session / group options. Returns 0 (the child's pid in
 * `*pid`), a positive errno (lookup or spawn failure), or
 * ZAP_PROC_SPAWN_ENV_OOM. */
static int zap_proc_spawn(pid_t *pid, char **argv, const ZapSpawnOpts *o, int in_src,
                          int out_src, int err_src) {
    char *prog = zap_proc_resolve(o->exe ? o->exe : argv[0], o->env);
    if (!prog) {
        return errno ? errno : ENOENT;
    }
    char **built = NULL;
    if (o->env) {
        built = zap_proc_build_envp(o->env);
        if (!built) {
            free(prog);
            return ZAP_PROC_SPAWN_ENV_OOM;
        }
    }
    int src[3] = {in_src, out_src, err_src};
    int lifted[3] = {-1, -1, -1};
    for (int k = 0; k < 3; k++) {
        if (src[k] == k) {
            src[k] = ZAP_PROC_INHERIT;
        } else if (src[k] >= 0 && src[k] <= 2) {
            int d = fcntl(src[k], F_DUPFD_CLOEXEC, 3);
            if (d < 0) {
                int e = errno;
                for (int j = 0; j < k; j++) {
                    if (lifted[j] >= 0) {
                        close(lifted[j]);
                    }
                }
                zap_proc_free_envp(built);
                free(prog);
                return e;
            }
            lifted[k] = d;
            src[k] = d;
        }
    }
    int rc = 0;
    posix_spawn_file_actions_t fa;
    if (posix_spawn_file_actions_init(&fa) != 0) {
        rc = ENOMEM;
        goto out_lifted;
    }
#if defined(__APPLE__)
    /* POSIX_SPAWN_CLOEXEC_DEFAULT closes every descriptor not named by a file
     * action, the std streams included, so the inherited ones are listed. */
    for (int k = 0; k < 3; k++) {
        if (src[k] == ZAP_PROC_INHERIT) {
            posix_spawn_file_actions_addinherit_np(&fa, k);
        }
    }
    for (int64_t i = 0; i < o->nkeep; i++) {
        posix_spawn_file_actions_addinherit_np(&fa, o->keep[i]);
    }
#endif
    if (src[0] >= 0) {
        posix_spawn_file_actions_adddup2(&fa, src[0], 0);
    }
    if (src[1] >= 0) {
        posix_spawn_file_actions_adddup2(&fa, src[1], 1);
    }
    if (src[2] == ZAP_PROC_TO_STDOUT) {
        posix_spawn_file_actions_adddup2(&fa, 1, 2); /* after stdout is in place */
    } else if (src[2] >= 0) {
        posix_spawn_file_actions_adddup2(&fa, src[2], 2);
    }
#if defined(ZAP_HAVE_SPAWN_CHDIR)
    if (o->cwdz) {
        posix_spawn_file_actions_addchdir_np(&fa, o->cwdz);
    }
#endif
#if !defined(__APPLE__)
    /* A dup2 onto itself clears close-on-exec (glibc >= 2.29), so a kept
     * descriptor survives the exec. */
    for (int64_t i = 0; i < o->nkeep; i++) {
        if (o->keep[i] > 2) {
            posix_spawn_file_actions_adddup2(&fa, o->keep[i], o->keep[i]);
        }
    }
#endif
#if defined(ZAP_HAVE_SPAWN_CLOSEFROM)
    {
        int maxkeep = 2;
        for (int64_t i = 0; i < o->nkeep; i++) {
            if (o->keep[i] > maxkeep) {
                maxkeep = o->keep[i];
            }
        }
        for (int fd = 3; fd <= maxkeep; fd++) {
            if (!zap_proc_keeps(o, fd) && fcntl(fd, F_GETFD) != -1) {
                posix_spawn_file_actions_addclose(&fa, fd);
            }
        }
        posix_spawn_file_actions_addclosefrom_np(&fa, maxkeep + 1);
    }
#endif
    posix_spawnattr_t attr;
    int has_attr = zap_spawn_attr(&attr, 1);
    if (!has_attr && (o->new_session || o->pgid >= 0)) {
        posix_spawn_file_actions_destroy(&fa);
        rc = ENOMEM;
        goto out_lifted;
    }
    if (has_attr) {
        short fl = 0;
        if (posix_spawnattr_getflags(&attr, &fl) == 0) {
#if defined(__APPLE__)
            fl |= POSIX_SPAWN_CLOEXEC_DEFAULT;
#endif
            if (o->new_session) {
#if defined(POSIX_SPAWN_SETSID)
                fl |= POSIX_SPAWN_SETSID;
#else
                posix_spawnattr_destroy(&attr);
                posix_spawn_file_actions_destroy(&fa);
                rc = ENOSYS;
                goto out_lifted;
#endif
            }
            if (o->pgid >= 0) {
                fl |= POSIX_SPAWN_SETPGROUP;
                (void)posix_spawnattr_setpgroup(&attr, (pid_t)o->pgid);
            }
            (void)posix_spawnattr_setflags(&attr, fl);
        }
    }
    if (!built) {
        pthread_mutex_lock(&zap_os_env_lock); /* `environ` is read by the spawn */
    }
    rc = posix_spawn(pid, prog, &fa, has_attr ? &attr : NULL, argv, built ? built : environ);
    if (!built) {
        pthread_mutex_unlock(&zap_os_env_lock);
    }
    if (has_attr) {
        posix_spawnattr_destroy(&attr);
    }
    posix_spawn_file_actions_destroy(&fa);
out_lifted:
    for (int k = 0; k < 3; k++) {
        if (lifted[k] >= 0) {
            close(lifted[k]);
        }
    }
    zap_proc_free_envp(built);
    free(prog);
    return rc;
}

/* Decode a wait status: the exit status, or -N for a death by signal N. */
static int64_t zap_proc_decode_status(int status) {
    if (WIFEXITED(status)) {
        return (int64_t)WEXITSTATUS(status);
    }
    if (WIFSIGNALED(status)) {
        return -(int64_t)WTERMSIG(status);
    }
    return -1;
}

/* A pidfd for `pid` (readable once the child exits), or -1 where the kernel or
 * platform has none. pidfd_open always sets O_CLOEXEC. */
static int zap_proc_pidfd(pid_t pid) {
#if defined(__linux__) && defined(SYS_pidfd_open)
    long fd = syscall(SYS_pidfd_open, (long)pid, 0L);
    return fd < 0 ? -1 : (int)fd;
#else
    (void)pid;
    return -1;
#endif
}

/* Sleep up to `ns` without holding the worker where possible: park on the
 * scheduler timer (cancellable), else a short blocking nap. Returns 1 when the
 * caller was cancelled, 0 otherwise. */
static int zap_proc_nap(int64_t ns) {
    if (ns < 1000000LL) {
        ns = 1000000LL;
    }
    int64_t st = zap_time_timer_wait(np_now_ns() + ns);
    if (st == ZAP_POLL_CANCELLED) {
        return 1;
    }
    if (st == ZAP_POLL_CLOSED) {
        /* No cooperative timer: native thread or a platform without the poller. */
        if (g_is_cancelled()) {
            return 1;
        }
        if (ns > 5000000LL) {
            ns = 5000000LL;
        }
        struct timespec ts;
        ts.tv_sec = 0;
        ts.tv_nsec = (long)ns;
        zap_enter_blocking();
        nanosleep(&ts, NULL);
        zap_leave_blocking();
        return g_is_cancelled() ? 1 : 0;
    }
    return 0;
}

/* Outcomes of zap_proc_wait_child. */
#define ZAP_PROC_WAIT_REAPED 0
#define ZAP_PROC_WAIT_DEADLINE 1
#define ZAP_PROC_WAIT_CANCELLED 2
#define ZAP_PROC_WAIT_ERROR 3

/* Park until child `pid` exits (its wait status in `*status`), the absolute
 * CLOCK_MONOTONIC `deadline_ns` passes (0 = none), or the caller is cancelled.
 * `pid_pd` is the netpoller descriptor of the child's pidfd, or NULL. The child
 * is never signalled here; ERROR leaves errno set. */
static int zap_proc_wait_child(pid_t pid, void *pid_pd, int64_t deadline_ns, int *status) {
    for (;;) {
        pid_t w = waitpid(pid, status, WNOHANG);
        if (w == pid) {
            return ZAP_PROC_WAIT_REAPED;
        }
        if (w < 0) {
            if (errno == EINTR) {
                continue;
            }
            return ZAP_PROC_WAIT_ERROR;
        }
        int64_t now = np_now_ns();
        if (deadline_ns && now >= deadline_ns) {
            return ZAP_PROC_WAIT_DEADLINE;
        }
        if (g_is_cancelled()) {
            return ZAP_PROC_WAIT_CANCELLED;
        }
        if (pid_pd) {
            int64_t r = zap_netpoll_wait(pid_pd, ZAP_POLL_READ, deadline_ns);
            if (r == ZAP_POLL_CANCELLED) {
                return ZAP_PROC_WAIT_CANCELLED;
            }
            if (r == ZAP_POLL_CLOSED) {
                pid_pd = NULL; /* fall back to the timer tick */
            }
            continue;
        }
        int64_t tick = 10000000LL; /* 10 ms re-check without a pidfd */
        if (deadline_ns && deadline_ns - now < tick) {
            tick = deadline_ns - now;
        }
        if (zap_proc_nap(tick)) {
            return ZAP_PROC_WAIT_CANCELLED;
        }
    }
}

/* SIGKILL and reap a child the caller is abandoning (timeout, cancellation, an
 * I/O error). With `group` (the child leads its own process group:
 * start_new_session, process_group=0) the whole group is killed, so the
 * grandchildren of a shell die with it (#2056). SIGKILL cannot be caught, so
 * the blocking wait is short. */
static void zap_proc_kill_reap(pid_t pid, int group, int *status) {
    if (group) {
        kill(-pid, SIGKILL);
    }
    kill(pid, SIGKILL);
    pid_t w;
    zap_enter_blocking();
    do {
        w = waitpid(pid, status, 0);
    } while (w < 0 && errno == EINTR);
    zap_leave_blocking();
}

/* An absolute CLOCK_MONOTONIC deadline `timeout_s` seconds from now. A zero or
 * negative timeout is already expired (CPython raises TimeoutExpired at once,
 * #2048); a huge one saturates instead of overflowing. */
static int64_t zap_proc_deadline(double timeout_s) {
    int64_t now = np_now_ns();
    if (!(timeout_s > 0.0)) {
        return now > 0 ? now : 1;
    }
    double ns = timeout_s * 1e9;
    if (ns >= (double)(INT64_MAX - now)) {
        return INT64_MAX;
    }
    return now + (int64_t)ns;
}
#endif /* ZAP_PLATFORM_POSIX */

#if defined(ZAP_PLATFORM_WINDOWS)
typedef struct {
    const wchar_t *text;
    size_t key_len;
} ZapWinEnvEntry;

static int zap_win_env_entry_cmp(const void *a, const void *b) {
    const ZapWinEnvEntry *left = (const ZapWinEnvEntry *)a;
    const ZapWinEnvEntry *right = (const ZapWinEnvEntry *)b;
    return CompareStringOrdinal(left->text, (int)left->key_len,
                                right->text, (int)right->key_len, TRUE) - CSTR_EQUAL;
}

/* The UTF-16 environment block for a replaced environment (#2055): exactly
 * `env`'s entries, sorted as CreateProcess requires. CreateProcess accepts a
 * UTF-16 block even with the ANSI command-line API. Returns a malloc'd block or
 * NULL when out of memory. */
static wchar_t *zap_win_build_env_block(const ZapDict *env) {
    size_t max_entries = (size_t)zap_dict_len((void *)env);
    ZapWinEnvEntry *entries =
        (ZapWinEnvEntry *)zap_buf((int64_t)((max_entries ? max_entries : 1) * sizeof(*entries)));
    size_t n = 0;
    for (int64_t i = 0; i < env->cap; i++) {
        if (zap_d_tags(env)[i] < 2) {
            continue;
        }
        const ZapStr *key = (const ZapStr *)(intptr_t)zap_d_keys(env)[i];
        const ZapStr *value = (const ZapStr *)(intptr_t)zap_d_vals(env)[i];
        const wchar_t *k = zap_win_env_utf16(key, NULL);
        const wchar_t *v = zap_win_env_utf16(value, NULL);
        /* Key/value UTF-8 was validated before acquiring subprocess resources. */
        size_t kn = wcslen(k), vn = wcslen(v);
        wchar_t *row = (wchar_t *)zap_buf((int64_t)((kn + vn + 2) * sizeof(wchar_t)));
        memcpy(row, k, kn * sizeof(wchar_t));
        row[kn] = L'=';
        memcpy(row + kn + 1, v, (vn + 1) * sizeof(wchar_t));
        entries[n++] = (ZapWinEnvEntry){row, kn};
    }
    qsort(entries, n, sizeof(*entries), zap_win_env_entry_cmp);
    size_t cap = 2;
    for (size_t i = 0; i < n; i++) {
        cap += wcslen(entries[i].text) + 1;
    }
    wchar_t *block = (wchar_t *)malloc(cap * sizeof(wchar_t));
    if (block) {
        size_t offset = 0;
        for (size_t i = 0; i < n; i++) {
            size_t len = wcslen(entries[i].text) + 1;
            memcpy(block + offset, entries[i].text, len * sizeof(wchar_t));
            offset += len;
        }
        block[offset++] = L'\0';
        if (n == 0) {
            block[offset] = L'\0'; /* an empty block is two NULs */
        }
    }
    return block;
}
#endif /* ZAP_PLATFORM_WINDOWS */

#if defined(ZAP_PLATFORM_WINDOWS)
/* Write `data` entirely to fd `fd` (Windows' stdin temp file; no short-write
 * parking needed beyond the EINTR retry). Returns 0, or -1 with errno set. */
static int zap_proc_write_all_fd(int fd, const ZapStr *data) {
    const char *p = data->data;
    int64_t left = data->len;
    while (left > 0) {
        ssize_t w = write(fd, p, (size_t)left);
        if (w < 0) {
            if (errno == EINTR) {
                continue;
            }
            return -1;
        }
        p += w;
        left -= (int64_t)w;
    }
    return 0;
}
#endif /* ZAP_PLATFORM_WINDOWS */

/* Validate C-string inputs before opening pipes or temporary files. */
static void zap_proc_check_argv(void *argv, int64_t n, const char *op) {
    for (int64_t i = 0; i < n; i++) {
        zap_sys_check_nul((const ZapStr *)zap_list_get_ptr(argv, i), op);
    }
}

/* Environment names must be non-empty and free of '=' and NUL, values free of
 * NUL (#2055: ValueError, as in CPython). */
static void zap_proc_check_env(const ZapDict *env, const char *op) {
    if (!env) {
        return;
    }
    for (int64_t i = 0; i < env->cap; i++) {
        if (zap_d_tags(env)[i] >= 2) {
            const ZapStr *key = (const ZapStr *)(intptr_t)zap_d_keys(env)[i];
            const ZapStr *value = (const ZapStr *)(intptr_t)zap_d_vals(env)[i];
            zap_os_check_env_name(key, op);
            zap_sys_check_nul(value, op);
#if defined(ZAP_PLATFORM_WINDOWS)
            (void)zap_win_env_utf16(key, op);
            (void)zap_win_env_utf16(value, op);
#endif
        }
    }
}

/* A spawn whose working directory is missing or not a directory names the
 * directory (#2053), so it cannot be mistaken for a missing program. */
static void zap_proc_check_cwd(const char *cwdz, const char *op) {
    if (!cwdz) {
        return;
    }
    struct stat st;
    if (stat(cwdz, &st) != 0) {
        zap_sys_fail_path(op, errno, cwdz);
    }
    if (!S_ISDIR(st.st_mode)) {
        zap_sys_fail_path(op, ENOTDIR, cwdz);
    }
}

#if defined(ZAP_PLATFORM_POSIX)
/* `pass_fds` as a malloc array of descriptors, each >= 0 (#2056). */
static int *zap_proc_keep_fds(void *list, int64_t *n_out, const char *op) {
    int64_t n = list ? zap_list_len(list) : 0;
    *n_out = n;
    if (n == 0) {
        return NULL;
    }
    int *keep = (int *)malloc(sizeof(int) * (size_t)n);
    if (!keep) {
        zap_sys_oom(op);
    }
    for (int64_t i = 0; i < n; i++) {
        int64_t fd = zap_list_get_i64(list, i);
        if (fd < 0 || fd > INT_MAX) {
            free(keep);
            zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "bad value(s) in pass_fds");
        }
        keep[i] = (int)fd;
    }
    return keep;
}
#endif /* ZAP_PLATFORM_POSIX */

#if defined(ZAP_PLATFORM_POSIX)

/* Read `fd` (non-blocking) into `s` until it would block. Returns 1 at EOF, 0
 * when it would block, -1 on a read error (errno set), -2 out of memory. */
static int zap_proc_sink_read(int fd, ZapProcSink *s) {
    for (;;) {
        if (s->cap - s->len < 4096) {
            size_t ncap = s->cap ? s->cap * 2 : 8192;
            char *nb = (char *)realloc(s->buf, ncap);
            if (!nb) {
                return -2;
            }
            s->buf = nb;
            s->cap = ncap;
        }
        ssize_t r = read(fd, s->buf + s->len, s->cap - s->len);
        if (r > 0) {
            s->len += (size_t)r;
            continue;
        }
        if (r == 0) {
            return 1;
        }
        if (errno == EINTR) {
            continue;
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            return 0;
        }
        return -1;
    }
}

/* Write the rest of `data` to the child's non-blocking stdin pipe. Returns 1
 * when the input is finished — all written, or the child stopped reading
 * (EPIPE: CPython's communicate ignores a broken stdin pipe too) — 0 when the
 * pipe is full, -1 on another write error (errno set). The pipe guard turns the
 * SIGPIPE into EPIPE (#1801, #2047). */
static int zap_proc_feed(int fd, const char *data, size_t len, size_t *off) {
    ZapPipeGuard guard;
    int err = zap_pipe_guard_begin(&guard, fd);
    if (err != 0) {
        errno = err;
        return -1;
    }
    while (*off < len) {
        size_t chunk = len - *off;
        if (chunk > 65536) {
            chunk = 65536;
        }
        ssize_t w = write(fd, data + *off, chunk);
        if (w > 0) {
            *off += (size_t)w;
            continue;
        }
        if (w < 0 && errno == EINTR) {
            continue;
        }
        err = (w < 0) ? errno : EIO;
        break;
    }
    zap_pipe_guard_end(&guard, err);
    if (err == 0 || err == EPIPE) {
        return 1;
    }
    if (err == EAGAIN || err == EWOULDBLOCK) {
        return 0;
    }
    errno = err;
    return -1;
}
#endif /* ZAP_PLATFORM_POSIX */

#if defined(ZAP_PLATFORM_POSIX)
/* The multiplexer behind run's capture and Popen.communicate (#2048 #2050):
 * feed `in_buf` into the child's stdin, drain stdout and stderr into malloc
 * sinks and reap the child, all at once, so neither side can fill a pipe and
 * deadlock the other. Each descriptor pointer names the caller's slot; a
 * stream that finishes (EOF, input fully written or refused) is closed and its
 * slot set to -1, and so is the pidfd once the child is reaped. */
typedef struct {
    int *in_fd;
    int *out_fd;
    int *err_fd;
    int *pidfd;
    const char *in_buf;
    size_t in_len;
    size_t *in_off;
    ZapProcSink *out;
    ZapProcSink *err;
    pid_t pid;
    int *reaped;
    int *status;
} ZapProcPump;

#define ZAP_PUMP_DONE 0
#define ZAP_PUMP_DEADLINE 1
#define ZAP_PUMP_CANCELLED 2
#define ZAP_PUMP_ERROR 3

/* Run the pump until every stream is finished and the child is reaped, the
 * absolute CLOCK_MONOTONIC `deadline` (0 = none) passes, the caller is
 * cancelled, or an I/O error occurs (errno in `*io_err`). The streams, the
 * pidfd and a private epoll set parked on the netpoller (Linux) are polled
 * together; elsewhere a poll() loop. The child is never signalled here. */
static int zap_proc_pump(ZapProcPump *p, int64_t deadline, int *io_err) {
    int ep = -1;
    void *ep_pd = NULL;
#if defined(ZAP_NETPOLL_EPOLL)
    ep = epoll_create1(EPOLL_CLOEXEC);
    if (ep >= 0) {
        int fds[4] = {*p->in_fd, *p->out_fd, *p->err_fd, *p->pidfd};
        int ok_add = 1;
        for (int k = 0; k < 4; k++) {
            if (fds[k] < 0) {
                continue;
            }
            struct epoll_event ev;
            memset(&ev, 0, sizeof ev);
            ev.events = (k == 0) ? EPOLLOUT : EPOLLIN;
            ev.data.fd = fds[k];
            if (epoll_ctl(ep, EPOLL_CTL_ADD, fds[k], &ev) != 0) {
                ok_add = 0;
            }
        }
        if (ok_add) {
            ep_pd = zap_netpoll_open((int64_t)ep);
        }
        if (!ep_pd) {
            close(ep);
            ep = -1;
        }
    }
#endif
    int result = ZAP_PUMP_DONE;
    *io_err = 0;
    for (;;) {
        if (*p->in_fd >= 0) {
            int fr = zap_proc_feed(*p->in_fd, p->in_buf ? p->in_buf : "", p->in_len, p->in_off);
            if (fr != 0) {
                if (fr < 0) {
                    *io_err = errno;
                }
                close(*p->in_fd); /* EOF for the child (closing also leaves the epoll set) */
                *p->in_fd = -1;
                if (*io_err) {
                    result = ZAP_PUMP_ERROR;
                    break;
                }
            }
        }
        int *sfd[2] = {p->out_fd, p->err_fd};
        ZapProcSink *sink[2] = {p->out, p->err};
        for (int k = 0; k < 2; k++) {
            if (*sfd[k] < 0) {
                continue;
            }
            int sr = zap_proc_sink_read(*sfd[k], sink[k]);
            if (sr != 0) {
                if (sr == -1) {
                    *io_err = errno;
                } else if (sr == -2) {
                    *io_err = ENOMEM;
                }
                close(*sfd[k]);
                *sfd[k] = -1;
            }
        }
        if (*io_err) {
            result = ZAP_PUMP_ERROR;
            break;
        }
        if (!*p->reaped) {
            pid_t w = waitpid(p->pid, p->status, WNOHANG);
            if (w == p->pid) {
                *p->reaped = 1;
                if (*p->pidfd >= 0) {
                    close(*p->pidfd); /* also leaves the epoll set: no busy re-wake */
                    *p->pidfd = -1;
                }
            } else if (w < 0 && errno != EINTR) {
                *io_err = errno;
                result = ZAP_PUMP_ERROR;
                break;
            }
        }
        if (*p->reaped && *p->in_fd < 0 && *p->out_fd < 0 && *p->err_fd < 0) {
            break;
        }
        int64_t now = np_now_ns();
        if (deadline && now >= deadline) {
            result = ZAP_PUMP_DEADLINE;
            break;
        }
        if (g_is_cancelled()) {
            result = ZAP_PUMP_CANCELLED;
            break;
        }
        /* Park. Without a pidfd the child's exit is not an event, so wake on a
         * 10 ms tick; a 250 ms safety tick bounds any other missed wake. */
        int64_t wake = now + ((!*p->reaped && *p->pidfd < 0) ? 10000000LL : 250000000LL);
        if (deadline && deadline < wake) {
            wake = deadline;
        }
        if (ep_pd) {
            int64_t pr = zap_netpoll_wait(ep_pd, ZAP_POLL_READ, wake);
            if (pr == ZAP_POLL_CANCELLED) {
                result = ZAP_PUMP_CANCELLED;
                break;
            }
#if defined(ZAP_NETPOLL_EPOLL)
            /* Clear the inner set's ready list; the I/O above acts on readiness. */
            struct epoll_event evs[4];
            (void)epoll_wait(ep, evs, 4, 0);
#endif
            if (pr == ZAP_POLL_CLOSED) {
                zap_netpoll_close(ep_pd);
                ep_pd = NULL;
            }
        } else {
            struct pollfd pf[3];
            int np = 0;
            if (*p->in_fd >= 0) {
                pf[np].fd = *p->in_fd;
                pf[np].events = POLLOUT;
                pf[np++].revents = 0;
            }
            if (*p->out_fd >= 0) {
                pf[np].fd = *p->out_fd;
                pf[np].events = POLLIN;
                pf[np++].revents = 0;
            }
            if (*p->err_fd >= 0) {
                pf[np].fd = *p->err_fd;
                pf[np].events = POLLIN;
                pf[np++].revents = 0;
            }
            int64_t ms = (wake - now + 999999LL) / 1000000LL;
            if (ms < 1) {
                ms = 1;
            }
            if (np == 0) {
                if (zap_proc_nap((int64_t)ms * 1000000LL)) {
                    result = ZAP_PUMP_CANCELLED;
                    break;
                }
            } else {
                zap_enter_blocking();
                (void)poll(pf, (nfds_t)np, (int)ms);
                zap_leave_blocking();
            }
        }
    }
    if (ep_pd) {
        zap_netpoll_close(ep_pd);
    }
    if (ep >= 0) {
        close(ep);
    }
    return result;
}

/* A malloc'd NUL-terminated copy of `display` for spawn-failure messages: the
 * GC buffers behind argv may move once the call parks. */
static char *zap_proc_strdup(const char *s, const char *op) {
    char *d = strdup(s);
    if (!d) {
        zap_sys_oom(op);
    }
    return d;
}

/* Raise the failure of a spawn: MemoryError for an environment that could not
 * be built, else the OS error naming the program (#2053). */
static void zap_proc_fail_spawn(const char *op, int rc, const char *program) {
    if (rc == ZAP_PROC_SPAWN_ENV_OOM) {
        zap_sys_oom(op);
    }
    zap_sys_fail_path(op, rc, program);
}

#endif /* ZAP_PLATFORM_POSIX */

#if defined(ZAP_PLATFORM_WINDOWS)
/* CreateProcess for run / check_run / run_shell (#2046): the child inherits
 * ONLY its three std handles. Each is duplicated as an inheritable handle and
 * named in a PROC_THREAD_ATTRIBUTE_HANDLE_LIST, so concurrent spawns (and any
 * other inheritable handle this process holds) never leak into the child.
 * `exe` (or NULL) is `executable=`, CreateProcess's application name. The
 * caller holds zap_os_env_lock. */
static BOOL zap_win_spawn(const char *exe, char *cmdline, wchar_t *envblock, const char *cwdz,
                          HANDLE ih, HANDLE oh, HANDLE eh, PROCESS_INFORMATION *pi) {
    HANDLE self = GetCurrentProcess();
    HANDLE std[3] = {ih, oh, eh};
    HANDLE dup[3] = {NULL, NULL, NULL};
    HANDLE list[3];
    int owned[3] = {0, 0, 0};
    DWORD n = 0;
    for (int i = 0; i < 3; i++) {
        if (!std[i] || std[i] == INVALID_HANDLE_VALUE) {
            continue;
        }
        int same = -1;
        for (int j = 0; j < i; j++) {
            if (std[j] == std[i] && dup[j]) {
                same = j;
            }
        }
        if (same >= 0) {
            dup[i] = dup[same];
            continue;
        }
        if (DuplicateHandle(self, std[i], self, &dup[i], 0, TRUE, DUPLICATE_SAME_ACCESS)) {
            owned[i] = 1;
            list[n++] = dup[i];
        } else {
            dup[i] = NULL;
        }
    }
    SIZE_T size = 0;
    InitializeProcThreadAttributeList(NULL, 1, 0, &size);
    LPPROC_THREAD_ATTRIBUTE_LIST attrs = (LPPROC_THREAD_ATTRIBUTE_LIST)malloc(size);
    int have_attrs = attrs && InitializeProcThreadAttributeList(attrs, 1, 0, &size);
    int have_list = have_attrs && n > 0 &&
                    UpdateProcThreadAttribute(attrs, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, list,
                                              n * sizeof(HANDLE), NULL, NULL);
    STARTUPINFOEXA si;
    memset(&si, 0, sizeof si);
    si.StartupInfo.cb = sizeof si;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = dup[0];
    si.StartupInfo.hStdOutput = dup[1];
    si.StartupInfo.hStdError = dup[2];
    DWORD flags = envblock ? CREATE_UNICODE_ENVIRONMENT : 0;
    if (have_list) {
        si.lpAttributeList = attrs;
        flags |= EXTENDED_STARTUPINFO_PRESENT;
    }
    /* Without a handle list (no std handles, or the attribute API failed) the
     * child inherits nothing rather than every inheritable handle. */
    BOOL ok = CreateProcessA(exe, cmdline, NULL, NULL, have_list ? TRUE : FALSE, flags,
                             envblock, cwdz, (STARTUPINFOA *)&si, pi);
    DWORD saved = GetLastError();
    if (have_attrs) {
        DeleteProcThreadAttributeList(attrs);
    }
    free(attrs);
    for (int i = 0; i < 3; i++) {
        if (owned[i]) {
            CloseHandle(dup[i]);
        }
    }
    SetLastError(saved);
    return ok;
}
#endif /* ZAP_PLATFORM_WINDOWS */

/* Shared blocking spawn + capture for the run family (#976, D-0237; #2046
 * #2047 #2048 #2051 #2052; options #2053 #2055 #2056). `cmd_arg` is a
 * `list[str]` argv (is_shell == 0) or a `str` shell command (is_shell == 1, run
 * through `/bin/sh -c` / `cmd.exe /C`). `env` (NULL = inherit) replaces the
 * environment; `cwd` (non-empty) is the working directory. With `has_input` the
 * child's stdin is a pipe carrying exactly `input` (empty input = immediate
 * EOF); otherwise `in_spec` places stdin. `out_spec` / `err_spec` are PIPE
 * (captured), DEVNULL, a descriptor, inherit, or (stderr) STDOUT. `exe` (empty =
 * argv[0]) is the program to run, `keep` the `pass_fds`, `sflags` /
 * `pgid` the session and group options. With `has_timeout` the child is
 * SIGKILLed and reaped once `timeout_s` passes (zero or negative has already
 * passed) — its whole process group when it leads one — and the result is
 * marked timed out, keeping the output read so far; the prelude raises
 * TimeoutExpired. Returns a GC `ZapProc`; raises on spawn failure and on
 * cancellation (after killing the child).
 *
 * POSIX captures through PIPES read to end-of-file (CPython's communicate), so
 * output a background grandchild writes after the direct child exits is kept,
 * and a child that reopens /dev/stdout cannot truncate earlier output. Windows
 * keeps temp-file capture (its netpoller covers sockets only). */
static void *zap_proc_run_impl(const char *op, void *cmd_arg, int is_shell, const ZapDict *env,
                               const ZapStr *cwd, double timeout_s, int64_t has_timeout,
                               const ZapStr *input, int64_t has_input, int64_t in_spec,
                               int64_t out_spec, int64_t err_spec, const ZapStr *exe, void *keep_list,
                               int64_t sflags, int64_t pgid) {
    int want_in = has_input != 0;
    int want_cwd = (cwd && cwd->len > 0);
    char *cwdz = want_cwd ? zap_sys_cstr(cwd, op) : NULL;
    char *exez = (exe && exe->len > 0) ? zap_sys_cstr(exe, op) : NULL;
    zap_proc_check_env(env, op);
    if (has_timeout && isnan(timeout_s)) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "timeout must not be NaN");
    }
    zap_proc_check_spec(in_spec, 0, op);
    zap_proc_check_spec(out_spec, 1, op);
    zap_proc_check_spec(err_spec, 2, op);
    if (in_spec == ZAP_PROC_PIPE && !want_in) {
        in_spec = ZAP_PROC_DEVNULL; /* a pipe nobody writes: the child reads EOF */
    }
    int capture_out = out_spec == ZAP_PROC_PIPE;
    int capture_err = err_spec == ZAP_PROC_PIPE;
#if !defined(ZAP_PLATFORM_WINDOWS) && !defined(ZAP_HAVE_SPAWN_CHDIR)
    if (want_cwd) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, op, "cwd= is not supported on this platform");
    }
#endif
#if defined(ZAP_PLATFORM_WINDOWS)
    if ((keep_list && zap_list_len(keep_list) > 0) || (sflags & ZAP_PROC_NEW_SESSION) || pgid >= 0) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op,
                           "pass_fds, start_new_session and process_group are POSIX only");
    }
#endif
    zap_proc_check_cwd(cwdz, op);

    /* --- build argv --- */
    char **cargv;
    int64_t n;
    if (is_shell) {
        char *cmdz = zap_sys_cstr((const ZapStr *)cmd_arg, op);
        cargv = (char **)malloc(sizeof(char *) * 4);
        if (!cargv) {
            zap_sys_oom(op);
        }
#if defined(ZAP_PLATFORM_WINDOWS)
        cargv[0] = "cmd.exe";
        cargv[1] = "/C";
#else
        cargv[0] = "/bin/sh";
        cargv[1] = "-c";
#endif
        cargv[2] = cmdz;
        cargv[3] = NULL;
        n = 3;
    } else {
        n = zap_list_len(cmd_arg);
        if (n < 1) {
            zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "empty argument list");
        }
        zap_proc_check_argv(cmd_arg, n, op);
        cargv = (char **)malloc(sizeof(char *) * (size_t)(n + 1));
        if (!cargv) {
            zap_sys_oom(op);
        }
        for (int64_t i = 0; i < n; i++) {
            cargv[i] = zap_sys_cstr_copy((const ZapStr *)zap_list_get_ptr(cmd_arg, i));
        }
        cargv[n] = NULL;
    }

    int64_t code;
    int timed_out = 0;
    ZapProc *r = NULL;
#if defined(ZAP_PLATFORM_WINDOWS)
    const char *tmp = zap_tempdir();
    char itmpl[4096], otmpl[4096], etmpl[4096];
    int ifd = -1, ofd = -1, efd = -1, nullfd = -1;
    if (in_spec == ZAP_PROC_DEVNULL || out_spec == ZAP_PROC_DEVNULL || err_spec == ZAP_PROC_DEVNULL) {
        nullfd = open("NUL", O_RDWR | ZAP_O_BINARY);
        if (nullfd < 0) {
            int e = errno;
            free(cargv);
            zap_sys_fail_path(op, e, "NUL");
        }
    }

    /* --- stdin temp file (only when input is supplied; empty input = EOF) --- */
    if (want_in) {
        snprintf(itmpl, sizeof itmpl, "%s/zapin_XXXXXX", tmp);
        ifd = zap_win_mkstemp(itmpl);
        if (ifd < 0 || zap_proc_write_all_fd(ifd, input) != 0) {
            int e = errno;
            if (ifd >= 0) {
                close(ifd);
                unlink(itmpl);
            }
            if (nullfd >= 0) {
                close(nullfd);
            }
            free(cargv);
            zap_sys_fail_errno(op, e);
        }
        lseek(ifd, 0, SEEK_SET);
    }

    /* --- capture temp files --- */
    if (capture_out) {
        snprintf(otmpl, sizeof otmpl, "%s/zapout_XXXXXX", tmp);
        ofd = zap_win_mkstemp(otmpl);
    }
    if (capture_err && (!capture_out || ofd >= 0)) {
        snprintf(etmpl, sizeof etmpl, "%s/zaperr_XXXXXX", tmp);
        efd = zap_win_mkstemp(etmpl);
    }
    if ((capture_out && ofd < 0) || (capture_err && efd < 0)) {
        int e = errno;
        if (ofd >= 0) {
            close(ofd);
            unlink(otmpl);
        }
        if (ifd >= 0) {
            close(ifd);
            unlink(itmpl);
        }
        if (nullfd >= 0) {
            close(nullfd);
        }
        free(cargv);
        zap_sys_fail_errno(op, e);
    }

    char *cmdline = zap_win_build_cmdline(cargv, n);
    char *display = strdup(cargv[0]);
    free(cargv);
    wchar_t *envblock = env ? zap_win_build_env_block(env) : NULL;
    if (!cmdline || !display || (env && !envblock)) {
        free(envblock);
        free(cmdline);
        free(display);
        if (ifd >= 0) {
            close(ifd);
            unlink(itmpl);
        }
        if (ofd >= 0) {
            close(ofd);
            unlink(otmpl);
        }
        if (efd >= 0) {
            close(efd);
            unlink(etmpl);
        }
        if (nullfd >= 0) {
            close(nullfd);
        }
        zap_sys_oom(op);
    }
    HANDLE nullh = nullfd >= 0 ? (HANDLE)_get_osfhandle(nullfd) : NULL;
    HANDLE ih = want_in ? (HANDLE)_get_osfhandle(ifd)
              : in_spec == ZAP_PROC_DEVNULL ? nullh
              : in_spec >= 0 ? (HANDLE)_get_osfhandle((int)in_spec)
              : GetStdHandle(STD_INPUT_HANDLE);
    HANDLE oh = capture_out ? (HANDLE)_get_osfhandle(ofd)
              : out_spec == ZAP_PROC_DEVNULL ? nullh
              : out_spec >= 0 ? (HANDLE)_get_osfhandle((int)out_spec)
              : GetStdHandle(STD_OUTPUT_HANDLE);
    /* stderr=STDOUT follows stdout whether or not it is captured (#2048). */
    HANDLE eh = err_spec == ZAP_PROC_TO_STDOUT ? oh
              : capture_err ? (HANDLE)_get_osfhandle(efd)
              : err_spec == ZAP_PROC_DEVNULL ? nullh
              : err_spec >= 0 ? (HANDLE)_get_osfhandle((int)err_spec)
              : GetStdHandle(STD_ERROR_HANDLE);
    PROCESS_INFORMATION pi;
    memset(&pi, 0, sizeof pi);
    pthread_mutex_lock(&zap_os_env_lock);
    BOOL ok = zap_win_spawn(exez, cmdline, envblock, cwdz, ih, oh, eh, &pi);
    DWORD spawn_err = GetLastError();
    pthread_mutex_unlock(&zap_os_env_lock);
    free(cmdline);
    free(envblock);
    if (ifd >= 0) {
        close(ifd); /* the child holds its own duplicate */
        unlink(itmpl);
        ifd = -1;
    }
    if (nullfd >= 0) {
        close(nullfd);
    }
    if (!ok) {
        if (ofd >= 0) {
            close(ofd);
            unlink(otmpl);
        }
        if (efd >= 0) {
            close(efd);
            unlink(etmpl);
        }
        int e = (spawn_err == ERROR_FILE_NOT_FOUND || spawn_err == ERROR_PATH_NOT_FOUND) ? ENOENT
              : spawn_err == ERROR_ACCESS_DENIED ? EACCES : EINVAL;
        char prog[4096];
        snprintf(prog, sizeof prog, "%s", exez ? exez : display);
        free(display);
        zap_sys_fail_path(op, e, prog);
    }
    free(display);
    DWORD wait_ms = INFINITE;
    if (has_timeout) {
        double ms = timeout_s * 1000.0;
        wait_ms = !(ms > 0.0) ? 0 : (ms >= (double)(INFINITE - 1) ? INFINITE - 1 : (DWORD)ms);
    }
    zap_enter_blocking();
    DWORD wr = WaitForSingleObject(pi.hProcess, wait_ms);
    if (wr == WAIT_TIMEOUT) {
        TerminateProcess(pi.hProcess, 1);
        WaitForSingleObject(pi.hProcess, INFINITE);
        timed_out = 1;
    }
    zap_leave_blocking();
    DWORD exit_code = 1;
    GetExitCodeProcess(pi.hProcess, &exit_code);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    code = (int64_t)exit_code;
    r = (ZapProc *)zap_obj(&zap_desc_proc);
    r->code = code;
    r->timed_out = timed_out;
    r->out = NULL;
    r->err = NULL;
    int read_err = 0;
    if (ofd >= 0) {
        lseek(ofd, 0, SEEK_SET);
        r->out = (ZapStr *)zap_read_all_fd(ofd);
        read_err = r->out ? 0 : errno;
        close(ofd);
        unlink(otmpl);
    }
    if (efd >= 0) {
        if (!read_err) {
            lseek(efd, 0, SEEK_SET);
            r->err = (ZapStr *)zap_read_all_fd(efd);
            if (!r->err) {
                read_err = errno;
            }
        }
        close(efd);
        unlink(etmpl);
    }
    if (read_err) {
        zap_sys_fail_errno(op, read_err);
    }
#else
    /* The program named in a spawn failure: a malloc copy, because the GC
     * buffers behind cargv may move while this call is parked. */
    char *display = zap_proc_strdup(exez ? exez : cargv[0], op);
    int64_t nkeep = 0;
    int *keep = zap_proc_keep_fds(keep_list, &nkeep, op);
    /* --- pipes (close-on-exec from creation, #2046) and the null device --- */
    int ipipe[2] = {-1, -1}, opipe[2] = {-1, -1}, epipe[2] = {-1, -1};
    int nullfd = -1;
    if ((want_in && zap_proc_pipe(ipipe) != 0) || (capture_out && zap_proc_pipe(opipe) != 0) ||
        (capture_err && zap_proc_pipe(epipe) != 0) ||
        ((in_spec == ZAP_PROC_DEVNULL || out_spec == ZAP_PROC_DEVNULL ||
          err_spec == ZAP_PROC_DEVNULL) &&
         (nullfd = open("/dev/null", O_RDWR | O_CLOEXEC)) < 0)) {
        int e = errno;
        zap_proc_close_pair(ipipe);
        zap_proc_close_pair(opipe);
        zap_proc_close_pair(epipe);
        free(cargv);
        free(display);
        free(keep);
        zap_sys_fail_errno(op, e);
    }
    /* stdin bytes: a malloc copy (the GC `input` may move during a park). */
    size_t in_len = want_in ? (size_t)input->len : 0;
    char *in_buf = NULL;
    if (in_len > 0) {
        in_buf = (char *)malloc(in_len);
        if (!in_buf) {
            zap_proc_close_pair(ipipe);
            zap_proc_close_pair(opipe);
            zap_proc_close_pair(epipe);
            if (nullfd >= 0) {
                close(nullfd);
            }
            free(cargv);
            free(display);
            free(keep);
            zap_sys_oom(op);
        }
        memcpy(in_buf, input->data, in_len);
    }
    int srcs[3];
    int64_t specs[3] = {in_spec, out_spec, err_spec};
    int pipes[3] = {ipipe[0], opipe[1], epipe[1]};
    for (int k = 0; k < 3; k++) {
        if (k == 0 && want_in) {
            srcs[k] = ipipe[0];
        } else if (specs[k] == ZAP_PROC_PIPE) {
            srcs[k] = pipes[k];
        } else if (specs[k] == ZAP_PROC_DEVNULL) {
            srcs[k] = nullfd;
        } else if (specs[k] >= 0) {
            srcs[k] = (int)specs[k];
            zap_proc_set_blocking(srcs[k]);
        } else {
            srcs[k] = (int)specs[k]; /* INHERIT / TO_STDOUT */
        }
    }
    ZapSpawnOpts so = {env, cwdz, exez, keep, nkeep, (sflags & ZAP_PROC_NEW_SESSION) != 0, pgid};
    pid_t pid = 0;
    int rc = zap_proc_spawn(&pid, cargv, &so, srcs[0], srcs[1], srcs[2]);
    free(cargv);
    free(keep);
    /* The child's ends belong to the child now. */
    if (ipipe[0] >= 0) {
        close(ipipe[0]);
    }
    if (opipe[1] >= 0) {
        close(opipe[1]);
    }
    if (epipe[1] >= 0) {
        close(epipe[1]);
    }
    if (nullfd >= 0) {
        close(nullfd);
    }
    int in_fd = ipipe[1], out_fd = opipe[0], err_fd = epipe[0];
    if (rc != 0) {
        if (in_fd >= 0) {
            close(in_fd);
        }
        if (out_fd >= 0) {
            close(out_fd);
        }
        if (err_fd >= 0) {
            close(err_fd);
        }
        free(in_buf);
        char prog[4096];
        snprintf(prog, sizeof prog, "%s", display);
        free(display);
        zap_proc_fail_spawn(op, rc, prog);
    }
    free(display);
    int group = (sflags & ZAP_PROC_NEW_SESSION) != 0 || pgid == 0;
    if (in_fd >= 0) {
        zap_proc_set_nonblock(in_fd);
    }
    if (out_fd >= 0) {
        zap_proc_set_nonblock(out_fd);
    }
    if (err_fd >= 0) {
        zap_proc_set_nonblock(err_fd);
    }
    if (in_fd >= 0 && in_len == 0) {
        close(in_fd); /* explicit empty input: the child reads EOF at once */
        in_fd = -1;
    }

    int pidfd = zap_proc_pidfd(pid);
    ZapProcSink out = {NULL, 0, 0}, err = {NULL, 0, 0};
    size_t in_off = 0;
    int reaped = 0, status = 0, io_err = 0;
    ZapProcPump pump = {&in_fd, &out_fd, &err_fd, &pidfd, in_buf, in_len, &in_off,
                        &out, &err, pid, &reaped, &status};
    int64_t deadline = has_timeout ? zap_proc_deadline(timeout_s) : 0;
    int pr = zap_proc_pump(&pump, deadline, &io_err);
    timed_out = pr == ZAP_PUMP_DEADLINE;
    if (!reaped && pr != ZAP_PUMP_DONE) {
        zap_proc_kill_reap(pid, group, &status);
        reaped = 1;
    } else if (timed_out && group) {
        kill(-pid, SIGKILL); /* the leader exited; its group may linger */
    }
    if (pidfd >= 0) {
        close(pidfd);
    }
    if (in_fd >= 0) {
        close(in_fd);
    }
    if (out_fd >= 0) {
        close(out_fd);
    }
    if (err_fd >= 0) {
        close(err_fd);
    }
    free(in_buf);
    if (pr == ZAP_PUMP_CANCELLED || pr == ZAP_PUMP_ERROR) {
        free(out.buf);
        free(err.buf);
        if (pr == ZAP_PUMP_CANCELLED) {
            zap_raise(cancelled_exc());
        }
        zap_sys_fail_errno(op, io_err);
    }
    code = zap_proc_decode_status(status);
    r = (ZapProc *)zap_obj(&zap_desc_proc);
    r->code = code;
    r->timed_out = timed_out;
    r->out = capture_out ? (ZapStr *)zap_str_new(out.buf ? out.buf : "", (int64_t)out.len) : NULL;
    r->err = capture_err ? (ZapStr *)zap_str_new(err.buf ? err.buf : "", (int64_t)err.len) : NULL;
    free(out.buf);
    free(err.buf);
#endif
    if (!r->out) {
        r->out = (ZapStr *)zap_str_new("", 0);
    }
    if (!r->err) {
        r->err = (ZapStr *)zap_str_new("", 0);
    }
    return r;
}

/* process._run / process._run_shell (the prelude run family): (cmd, is_shell,
 * env, has_env, cwd, timeout_s, has_timeout, input, has_input, stdin_spec,
 * stdout_spec, stderr_spec, executable, pass_fds, sflags, pgid) -> ZapProc*.
 * The exit status is the child's, or -N when signal N killed it (POSIX,
 * #2052). Raises on spawn failure and cancellation; a timeout is reported in
 * the result (the prelude raises TimeoutExpired with the partial output). */
void *zap_process_exec(void *cmd, int64_t is_shell, void *env, int64_t has_env, void *cwd,
                       double timeout_s, int64_t has_timeout, void *input, int64_t has_input,
                       int64_t in_spec, int64_t out_spec, int64_t err_spec, void *exe,
                       void *keep, int64_t sflags, int64_t pgid) {
    const char *op = is_shell ? "process.run_shell" : "process.run";
    return zap_proc_run_impl(op, cmd, is_shell != 0, has_env ? (const ZapDict *)env : NULL,
                             (const ZapStr *)cwd, timeout_s, has_timeout, (const ZapStr *)input,
                             has_input, in_spec, out_spec, err_spec, (const ZapStr *)exe, keep,
                             sflags, pgid);
}

/* Field getters the lowerer calls to unpack the result into a tuple. */
int64_t zap_process_result_code(void *r) { return ((ZapProc *)r)->code; }
int64_t zap_process_result_timed_out(void *r) { return ((ZapProc *)r)->timed_out; }
void *zap_process_result_stdout(void *r) { return ((ZapProc *)r)->out; }
void *zap_process_result_stderr(void *r) { return ((ZapProc *)r)->err; }

/* --- process: SubprocessError / CalledProcessError / TimeoutExpired (#2053) --
 *
 * The two structured failures carry CPython's attributes on a payload: the
 * command (`cmd`, a list[str]), `returncode` (CalledProcessError), `timeout`
 * (TimeoutExpired), and the captured `output` (alias `stdout`) and `stderr`
 * bytes ("" when nothing was captured; CPython: None). The message is
 * CPython's, and a CalledProcessError message ends with the last 2 KiB of the
 * captured stderr (else stdout), so the failing command's final error line is
 * in the report. */
typedef struct {
    void *cmd;
    void *output;
    void *err;
    int64_t returncode;
    double timeout;
} ZapSubprocessErrorPayload;

static const int32_t zap_off_subprocess_error[] = {
    (int32_t)offsetof(ZapSubprocessErrorPayload, cmd),
    (int32_t)offsetof(ZapSubprocessErrorPayload, output),
    (int32_t)offsetof(ZapSubprocessErrorPayload, err),
};
static const ZapTypeDesc zap_desc_subprocess_error = {
    (int64_t)sizeof(ZapSubprocessErrorPayload), ZAP_TD_PRECISE, 3,
    zap_off_subprocess_error, 0, "SubprocessError"};

/* CPython's repr of a list[str] command: "['ls', '-l']". */
static void *zap_proc_cmd_repr(void *cmd) {
    int64_t n = zap_list_len(cmd);
    void *s = zap_str_new("[", 1);
    for (int64_t i = 0; i < n; i++) {
        if (i > 0) {
            s = zap_str_concat(s, zap_str_new(", ", 2));
        }
        s = zap_str_concat(s, zap_str_repr(zap_list_get_ptr(cmd, i)));
    }
    return zap_str_concat(s, zap_str_new("]", 1));
}

/* The name CPython prints for signal `sig` ("SIGKILL"), or NULL. */
static const char *zap_proc_signal_name(int64_t sig) {
    switch (sig) {
#ifdef SIGHUP
    case SIGHUP: return "SIGHUP";
#endif
    case SIGINT: return "SIGINT";
#ifdef SIGQUIT
    case SIGQUIT: return "SIGQUIT";
#endif
    case SIGILL: return "SIGILL";
#ifdef SIGTRAP
    case SIGTRAP: return "SIGTRAP";
#endif
    case SIGABRT: return "SIGABRT";
#ifdef SIGBUS
    case SIGBUS: return "SIGBUS";
#endif
    case SIGFPE: return "SIGFPE";
#ifdef SIGKILL
    case SIGKILL: return "SIGKILL";
#endif
#ifdef SIGUSR1
    case SIGUSR1: return "SIGUSR1";
#endif
    case SIGSEGV: return "SIGSEGV";
#ifdef SIGUSR2
    case SIGUSR2: return "SIGUSR2";
#endif
#ifdef SIGPIPE
    case SIGPIPE: return "SIGPIPE";
#endif
#ifdef SIGALRM
    case SIGALRM: return "SIGALRM";
#endif
    case SIGTERM: return "SIGTERM";
    default: return NULL;
    }
}

/* CPython's repr of a float timeout: the shortest round-tripping digits, with
 * ".0" when they read as an integer ("0.5", "2.0"). */
static void *zap_proc_float_repr(double v) {
    char buf[64];
    int len = 0;
    for (int prec = 1; prec <= 17; prec++) {
        len = snprintf(buf, sizeof buf, "%.*g", prec, v);
        if (strtod(buf, NULL) == v) {
            break;
        }
    }
    if (len < 0) {
        len = 0;
    }
    if (len >= (int)sizeof buf - 3) {
        len = (int)sizeof buf - 3;
    }
    if (!strpbrk(buf, ".eEni")) {
        buf[len++] = '.';
        buf[len++] = '0';
    }
    return zap_str_new(buf, (int64_t)len);
}

/* At most the last 2 KiB of `b`, starting on a UTF-8 character boundary,
 * decoded with replacement (a message is text), trailing newlines dropped. */
static void *zap_proc_tail(const ZapStr *b) {
    int64_t end = b->len;
    while (end > 0 && (b->data[end - 1] == '\n' || b->data[end - 1] == '\r')) {
        end--;
    }
    int64_t start = end > 2048 ? end - 2048 : 0;
    while (start > 0 && start < end && ((unsigned char)b->data[start] & 0xC0) == 0x80) {
        start++;
    }
    return zap_utf8_decode_replace((const unsigned char *)b->data + start, end - start);
}

static void *zap_subprocess_error_obj(int64_t type_id, void *message, void *cmd, void *output,
                                      void *err, int64_t returncode, double timeout) {
    void *exc = zap_exception_new(type_id, message);
    ZapSubprocessErrorPayload *p =
        (ZapSubprocessErrorPayload *)zap_obj(&zap_desc_subprocess_error);
    p->cmd = cmd;
    p->output = output ? output : zap_str_new("", 0);
    p->err = err ? err : zap_str_new("", 0);
    p->returncode = returncode;
    p->timeout = timeout;
    zap_exception_set_payload(exc, p);
    return exc;
}

/* process.CalledProcessError(returncode, cmd, output, stderr). */
void *zap_called_process_error_new(int64_t returncode, void *cmd, void *output, void *err) {
    char head[96];
    void *msg = zap_str_concat(zap_str_new("Command ", 8), zap_proc_cmd_repr(cmd));
    int hn;
    const char *sname = returncode < 0 ? zap_proc_signal_name(-returncode) : NULL;
    if (returncode < 0 && sname) {
        hn = snprintf(head, sizeof head, " died with <Signals.%s: %lld>.", sname,
                      (long long)-returncode);
    } else if (returncode < 0) {
        hn = snprintf(head, sizeof head, " died with unknown signal %lld.",
                      (long long)-returncode);
    } else {
        hn = snprintf(head, sizeof head, " returned non-zero exit status %lld.",
                      (long long)returncode);
    }
    if (hn < 0) {
        hn = 0;
    }
    if (hn >= (int)sizeof head) {
        hn = (int)sizeof head - 1;
    }
    msg = zap_str_concat(msg, zap_str_new(head, (int64_t)hn));
    const ZapStr *e = (const ZapStr *)err;
    const ZapStr *o = (const ZapStr *)output;
    const ZapStr *tail = (e && e->len > 0) ? e : ((o && o->len > 0) ? o : NULL);
    if (tail) {
        void *t = zap_proc_tail(tail);
        if (((ZapStr *)t)->len > 0) {
            msg = zap_str_concat(zap_str_concat(msg, zap_str_new("\n", 1)), t);
        }
    }
    return zap_subprocess_error_obj(ZAP_EXC_CALLED_PROCESS_ERROR, msg, cmd, output, err,
                                    returncode, 0.0);
}

/* process.TimeoutExpired(cmd, timeout, output, stderr). */
void *zap_timeout_expired_new(void *cmd, double timeout, void *output, void *err) {
    void *msg = zap_str_concat(zap_str_new("Command ", 8), zap_proc_cmd_repr(cmd));
    msg = zap_str_concat(msg, zap_str_new(" timed out after ", 17));
    msg = zap_str_concat(msg, zap_proc_float_repr(timeout));
    msg = zap_str_concat(msg, zap_str_new(" seconds", 8));
    return zap_subprocess_error_obj(ZAP_EXC_TIMEOUT_EXPIRED, msg, cmd, output, err, 0, timeout);
}

void *zap_subprocess_error_cmd(void *exc) {
    return ((ZapSubprocessErrorPayload *)zap_exception_payload(exc))->cmd;
}
void *zap_subprocess_error_output(void *exc) {
    return ((ZapSubprocessErrorPayload *)zap_exception_payload(exc))->output;
}
void *zap_subprocess_error_stderr(void *exc) {
    return ((ZapSubprocessErrorPayload *)zap_exception_payload(exc))->err;
}
int64_t zap_subprocess_error_returncode(void *exc) {
    return ((ZapSubprocessErrorPayload *)zap_exception_payload(exc))->returncode;
}
double zap_subprocess_error_timeout(void *exc) {
    return ((ZapSubprocessErrorPayload *)zap_exception_payload(exc))->timeout;
}

/* --- process: streaming Popen-style handle (#976, D-0237; #2046 #2047 #2049
 * #2050 #2051 #2052 #2054 #2056) ---------------------------------------------
 *
 * `process.Popen(...)` (the prelude struct) spawns a child and hands back an
 * opaque `ZapPopen` handle. Each std stream is inherited by default (CPython's
 * None), piped with PIPE, or redirected to DEVNULL / a descriptor (#2056).
 * Non-blocking pipe reads/writes PARK the calling coroutine on the netpoller
 * (epoll), freeing the worker thread rather than blocking it, and so does
 * `wait()` (#2051). A cancelled `wait()` raises Cancelled and leaves the child
 * running (CPython's wait never kills).
 *
 * Each output stream has a malloc read-ahead buffer, so `readline()` and
 * line iteration (#2054) can stop at a newline without losing what follows. A
 * text-mode handle (`text=True`) translates "\r\n" and "\r" to "\n" as bytes
 * arrive (CPython's universal newlines: a '\r' becomes '\n' at once and a '\n'
 * right after it is dropped), and counts sizes in UTF-8 characters; the prelude
 * decodes the returned bytes.
 *
 * `communicate()` (#2050) runs the same pump as `run`: stdin is fed while
 * stdout and stderr drain, so it cannot deadlock. Its output accumulates on
 * the handle, so a call that times out keeps what it read and a later call
 * returns everything.
 *
 * The handle is a NON-GC malloc block addressed by an `int64` handle (the
 * `http.Client` pool pattern, #990): a stable address the precise-Immix
 * collector never moves, so the C code may hold it — and mutate its state —
 * ACROSS a park safely. Every buffer that lives across a park is malloc, copied
 * into a GC `bytes` only after the last park. The small control block itself
 * is intentionally leaked on drop (like the keep-alive pool without
 * `shutdown`).
 *
 * Windows: streaming over anonymous pipes needs named-pipe + overlapped IOCP
 * integration (I#196 basis) — tracked in #2535. `zap_popen_spawn` therefore
 * raises a clear "not yet supported on Windows" error there; the blocking run
 * family remains fully cross-platform. */

typedef struct {
    int64_t pid;
    int fd[3];        /* 0 stdin write end, 1 stdout / 2 stderr read ends, or -1 */
    void *pd[3];      /* netpoller descriptors of fd[], or NULL */
    int pidfd;        /* the child's pidfd (Linux), or -1 */
    void *pid_pd;     /* netpoller descriptor of `pidfd`, or NULL */
    int64_t returncode;
    int reaped;       /* 0 = running, 1 = exited (returncode valid) */
    int text;         /* universal-newline text streams (#2054) */
    int piped[3];     /* the stream was piped at spawn */
    int closed[3];    /* closed by the program (close_ / with / communicate) */
    int eof[3];       /* the output stream reached end-of-file */
    int exported[3];  /* fileno() was handed out: keep the fd open past EOF */
    int skip_lf[3];   /* text mode: drop a '\n' right after a translated '\r' */
    ZapProcSink rb[3]; /* read-ahead of stdout / stderr */
    size_t rpos[3];
    int comm_started; /* communicate() has begun */
    char *cin_buf;    /* communicate()'s input (malloc) */
    size_t cin_len;
    size_t cin_off;
    ZapProcSink cout; /* communicate()'s accumulated stdout / stderr */
    ZapProcSink cerr;
} ZapPopen;

/* The int64 handle is the malloc'd block's address; cast back here. */
static ZapPopen *zap_popen_of(int64_t h) { return (ZapPopen *)(intptr_t)h; }

static const char *const zap_popen_stream_name[3] = {"stdin", "stdout", "stderr"};

/* The stream index of a prelude `which` (0 stdin, 1 stdout, 2 stderr). */
static int zap_popen_idx(int64_t which) {
    return (which >= 0 && which <= 2) ? (int)which : 1;
}

/* ValueError for a stream that was never piped (CPython: the attribute is
 * None) or was already closed (CPython: "I/O operation on closed file"). */
static void zap_popen_check_stream(ZapPopen *h, int i, const char *op) {
    if (!h->piped[i]) {
        char msg[64];
        snprintf(msg, sizeof msg, "%s was not piped", zap_popen_stream_name[i]);
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, msg);
    }
    if (h->closed[i]) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "I/O operation on closed file");
    }
}

#if defined(ZAP_PLATFORM_POSIX)
/* Make `fd` non-blocking and register it with the netpoller. `*pd_out` is the
 * descriptor (NULL when the netpoller is unavailable -> blocking-poll fallback). */
static void zap_popen_arm_fd(int fd, void **pd_out) {
    zap_proc_set_nonblock(fd);
    *pd_out = zap_netpoll_open((int64_t)fd);
}

/* Park until `fd` is ready for `mode` (ZAP_POLL_READ / _WRITE). Returns 0 ready,
 * -1 closed, -3 cancelled. With the netpoller this frees the worker thread; the
 * pd==NULL fallback blocks on poll() bracketed by enter/leave_blocking. */
static int zap_popen_park(int fd, void *pd, int mode) {
    if (pd) {
        int64_t r = zap_netpoll_wait(pd, mode, 0);
        if (r == ZAP_POLL_CANCELLED) {
            return -3;
        }
        if (r == ZAP_POLL_CLOSED) {
            return -1;
        }
        return 0;
    }
    for (;;) {
        if (g_is_cancelled()) {
            return -3;
        }
        struct pollfd pfd;
        pfd.fd = fd;
        pfd.events = (short)((mode == ZAP_POLL_READ) ? POLLIN : POLLOUT);
        pfd.revents = 0;
        zap_enter_blocking();
        int n = poll(&pfd, 1, 100); /* bounded so a cancellation is observed */
        int saved = errno;
        zap_leave_blocking();
        if (n == 0 || (n < 0 && saved == EINTR)) {
            continue;
        }
        return (n < 0) ? -1 : 0;
    }
}

/* Close a stream fd and deregister its netpoller descriptor (idempotent). */
static void zap_popen_close_stream(int *fd, void **pd) {
    if (*pd) {
        zap_netpoll_close(*pd);
        *pd = NULL;
    }
    if (*fd >= 0) {
        close(*fd);
        *fd = -1;
    }
}

/* Record a reaped child's status and release its pidfd. */
static void zap_popen_set_reaped(ZapPopen *h, int status) {
    h->returncode = zap_proc_decode_status(status);
    h->reaped = 1;
    zap_popen_close_stream(&h->pidfd, &h->pid_pd);
}

/* Reap the child without blocking; on exit record the decoded returncode.
 * Returns 1 if (now) reaped, 0 if still running. */
static int zap_popen_try_reap(ZapPopen *h) {
    if (h->reaped) {
        return 1;
    }
    int status = 0;
    pid_t w;
    do {
        w = waitpid((pid_t)h->pid, &status, WNOHANG);
    } while (w < 0 && errno == EINTR);
    if (w == (pid_t)h->pid) {
        zap_popen_set_reaped(h, status);
        return 1;
    }
    return 0;
}

/* Text mode: translate `n` freshly read bytes at `p` in place ("\r\n" and "\r"
 * become "\n"), returning the translated length. */
static size_t zap_popen_translate(ZapPopen *h, int i, char *p, size_t n) {
    size_t o = 0;
    for (size_t k = 0; k < n; k++) {
        char c = p[k];
        if (h->skip_lf[i]) {
            h->skip_lf[i] = 0;
            if (c == '\n') {
                continue;
            }
        }
        if (c == '\r') {
            p[o++] = '\n';
            h->skip_lf[i] = 1;
        } else {
            p[o++] = c;
        }
    }
    return o;
}

/* communicate collects raw bytes for the prelude's universal-newline decoder.
 * Only a LF still owed to a CR translated by the stream reader needs special
 * handling here. Keep that state until the pump actually collects a byte. */
static void zap_popen_comm_boundary(ZapPopen *h, const size_t before[3]) {
    ZapProcSink *sinks[3] = {NULL, &h->cout, &h->cerr};
    for (int i = 1; i < 3; i++) {
        ZapProcSink *s = sinks[i];
        if (h->skip_lf[i] && s->len > before[i]) {
            char *first = s->buf + before[i];
            if (*first == '\n') {
                s->len--;
                memmove(first, first + 1, s->len - before[i]);
            }
            h->skip_lf[i] = 0;
        }
    }
}

/* Read once from output stream `i` into its read-ahead buffer, parking until
 * data arrives. Returns the bytes appended (after text translation, which may
 * be 0 for a lone dropped '\n'), or -1 at end-of-file. Raises on a read error
 * and on cancellation. */
static int64_t zap_popen_fill(ZapPopen *h, int i, const char *op) {
    ZapProcSink *b = &h->rb[i];
    if (h->eof[i] || h->fd[i] < 0) {
        h->eof[i] = 1;
        return -1;
    }
    if (h->rpos[i] > 0 && h->rpos[i] == b->len) {
        b->len = 0;
        h->rpos[i] = 0;
    } else if (h->rpos[i] > 65536 && h->rpos[i] * 2 > b->len) {
        memmove(b->buf, b->buf + h->rpos[i], b->len - h->rpos[i]);
        b->len -= h->rpos[i];
        h->rpos[i] = 0;
    }
    if (b->cap - b->len < 4096) {
        size_t ncap = b->cap ? b->cap * 2 : 8192;
        char *nb = (char *)realloc(b->buf, ncap);
        if (!nb) {
            zap_sys_oom(op);
        }
        b->buf = nb;
        b->cap = ncap;
    }
    for (;;) {
        ssize_t r = read(h->fd[i], b->buf + b->len, b->cap - b->len);
        if (r > 0) {
            size_t got = (size_t)r;
            if (h->text) {
                got = zap_popen_translate(h, i, b->buf + b->len, got);
            }
            b->len += got;
            return (int64_t)got;
        }
        if (r == 0) {
            h->eof[i] = 1;
            if (!h->exported[i]) {
                zap_popen_close_stream(&h->fd[i], &h->pd[i]);
            }
            return -1;
        }
        if (errno == EINTR) {
            continue;
        }
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            int pr = zap_popen_park(h->fd[i], h->pd[i], ZAP_POLL_READ);
            if (pr == -3) {
                zap_raise(cancelled_exc());
            }
            if (pr < 0) {
                h->eof[i] = 1;
                return -1;
            }
            continue;
        }
        zap_sys_fail_errno(op, errno);
    }
}
#endif /* ZAP_PLATFORM_POSIX */

/* The byte length of the first `n` complete UTF-8 characters of `p[0, len)`,
 * or -1 when fewer are buffered (a final sequence cut short counts as missing
 * unless `eof`, where the rest is returned whole). */
static int64_t zap_popen_utf8_prefix(const char *p, size_t len, int64_t n, int eof) {
    size_t i = 0;
    int64_t chars = 0;
    while (chars < n) {
        if (i >= len) {
            return eof ? (int64_t)len : -1;
        }
        unsigned char c = (unsigned char)p[i];
        size_t w = c < 0x80 ? 1 : (c >> 5) == 0x6 ? 2 : (c >> 4) == 0xE ? 3 : (c >> 3) == 0x1E ? 4 : 1;
        if (i + w > len) {
            return eof ? (int64_t)len : -1;
        }
        i += w;
        chars++;
    }
    return (int64_t)i;
}

/* Hand `n` buffered bytes of stream `i` to the program as a GC bytes value. */
static void *zap_popen_take_buf(ZapPopen *h, int i, size_t n) {
    void *out = zap_str_new(h->rb[i].buf ? h->rb[i].buf + h->rpos[i] : "", (int64_t)n);
    h->rpos[i] += n;
    return out;
}

static ZapPopen *zap_popen_new(void) {
    ZapPopen *h = (ZapPopen *)calloc(1, sizeof(ZapPopen));
    if (!h) {
        return NULL;
    }
    for (int i = 0; i < 3; i++) {
        h->fd[i] = -1;
    }
    h->pidfd = -1;
    return h;
}

/* process._popen_spawn(argv, env, has_env, cwd, stdin, stdout, stderr,
 * executable, pass_fds, sflags, pgid, text) -> int64 handle. Each stream spec
 * is PIPE, DEVNULL, a descriptor, inherit or (stderr) STDOUT (#2056). */
int64_t zap_popen_spawn(void *argv_list, void *env_, int64_t has_env, void *cwd, int64_t in_spec,
                        int64_t out_spec, int64_t err_spec, void *exe, void *keep_list,
                        int64_t sflags, int64_t pgid, int64_t text) {
    const char *op = "process.Popen";
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)argv_list;
    (void)env_;
    (void)has_env;
    (void)cwd;
    (void)in_spec;
    (void)out_spec;
    (void)err_spec;
    (void)exe;
    (void)keep_list;
    (void)sflags;
    (void)pgid;
    (void)text;
    zap_sys_fail_typed(ZAP_EXC_OS_ERROR, op, "streaming subprocess is not yet supported on Windows (#976)");
    return 0;
#else
    const ZapDict *env = has_env ? (const ZapDict *)env_ : NULL;
    const ZapStr *cwds = (const ZapStr *)cwd;
    int want_cwd = (cwds && cwds->len > 0);
    char *cwdz = want_cwd ? zap_sys_cstr(cwds, op) : NULL;
    const ZapStr *exes = (const ZapStr *)exe;
    char *exez = (exes && exes->len > 0) ? zap_sys_cstr(exes, op) : NULL;
    zap_proc_check_env(env, op);
    zap_proc_check_spec(in_spec, 0, op);
    zap_proc_check_spec(out_spec, 1, op);
    zap_proc_check_spec(err_spec, 2, op);
#if !defined(ZAP_HAVE_SPAWN_CHDIR)
    if (want_cwd) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, op, "cwd= is not supported on this platform");
    }
#endif
    zap_proc_check_cwd(cwdz, op);

    int64_t n = zap_list_len(argv_list);
    if (n < 1) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "empty argument list");
    }
    zap_proc_check_argv(argv_list, n, op);
    char **cargv = (char **)malloc(sizeof(char *) * (size_t)(n + 1));
    if (!cargv) {
        zap_sys_oom(op);
    }
    for (int64_t i = 0; i < n; i++) {
        cargv[i] = zap_sys_cstr_copy((const ZapStr *)zap_list_get_ptr(argv_list, i));
    }
    cargv[n] = NULL;
    char *display = strdup(exez ? exez : cargv[0]);
    int64_t nkeep = 0;
    int *keep = zap_proc_keep_fds(keep_list, &nkeep, op);
    ZapPopen *h = zap_popen_new();
    if (!display || !h) {
        free(cargv);
        free(display);
        free(keep);
        free(h);
        zap_sys_oom(op);
    }

    /* Pipes: [0] read end, [1] write end; close-on-exec from creation (#2046). */
    int64_t specs[3] = {in_spec, out_spec, err_spec};
    int pipes[3][2] = {{-1, -1}, {-1, -1}, {-1, -1}};
    int nullfd = -1;
    int failed = 0;
    for (int k = 0; k < 3 && !failed; k++) {
        if (specs[k] == ZAP_PROC_PIPE && zap_proc_pipe(pipes[k]) != 0) {
            failed = errno;
        }
        if (specs[k] == ZAP_PROC_DEVNULL && nullfd < 0) {
            nullfd = open("/dev/null", O_RDWR | O_CLOEXEC);
            if (nullfd < 0) {
                failed = errno;
            }
        }
    }
    if (failed) {
        for (int k = 0; k < 3; k++) {
            zap_proc_close_pair(pipes[k]);
        }
        if (nullfd >= 0) {
            close(nullfd);
        }
        free(cargv);
        free(display);
        free(keep);
        free(h);
        zap_sys_fail_errno(op, failed);
    }
    int srcs[3];
    for (int k = 0; k < 3; k++) {
        if (specs[k] == ZAP_PROC_PIPE) {
            srcs[k] = k == 0 ? pipes[k][0] : pipes[k][1]; /* the child's end */
        } else if (specs[k] == ZAP_PROC_DEVNULL) {
            srcs[k] = nullfd;
        } else if (specs[k] >= 0) {
            srcs[k] = (int)specs[k];
            zap_proc_set_blocking(srcs[k]);
        } else {
            srcs[k] = (int)specs[k];
        }
    }
    ZapSpawnOpts so = {env, cwdz, exez, keep, nkeep, (sflags & ZAP_PROC_NEW_SESSION) != 0, pgid};
    pid_t pid = 0;
    int rc = zap_proc_spawn(&pid, cargv, &so, srcs[0], srcs[1], srcs[2]);
    free(cargv);
    free(keep);
    /* Close the child's ends kept open in the parent; keep ours. */
    int mine[3] = {pipes[0][1], pipes[1][0], pipes[2][0]};
    for (int k = 0; k < 3; k++) {
        int theirs = k == 0 ? pipes[k][0] : pipes[k][1];
        if (theirs >= 0) {
            close(theirs);
        }
    }
    if (nullfd >= 0) {
        close(nullfd);
    }
    if (rc != 0) {
        for (int k = 0; k < 3; k++) {
            if (mine[k] >= 0) {
                close(mine[k]);
            }
        }
        free(h);
        char prog[4096];
        snprintf(prog, sizeof prog, "%s", display);
        free(display);
        zap_proc_fail_spawn(op, rc, prog);
    }
    free(display);
    h->pid = (int64_t)pid;
    h->pidfd = zap_proc_pidfd(pid);
    h->text = text != 0;
    for (int k = 0; k < 3; k++) {
        h->fd[k] = mine[k];
        h->piped[k] = mine[k] >= 0;
        if (mine[k] >= 0) {
            zap_popen_arm_fd(mine[k], &h->pd[k]);
        }
    }
    if (h->pidfd >= 0) {
        h->pid_pd = zap_netpoll_open((int64_t)h->pidfd);
    }
    return (int64_t)(intptr_t)h;
#endif
}

/* process._popen_write(h, data) -> bytes written (== len(data)). Parks while the
 * pipe is full. A child that stopped reading raises BrokenPipeError (an
 * OSError) instead of killing this process with SIGPIPE (#2047, #1801); a
 * stdin that was never piped or was closed raises ValueError (#2050). */
int64_t zap_popen_write(int64_t h_, void *data_) {
    const char *op = "process.Popen.stdin.write";
    ZapPopen *h = zap_popen_of(h_);
    zap_popen_check_stream(h, 0, op);
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)data_;
    return 0;
#else
    const ZapStr *data = (const ZapStr *)data_;
    if (h->fd[0] < 0) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "I/O operation on closed file");
    }
    int64_t total = data->len;
    if (total <= 0) {
        return 0;
    }
    /* Copy into malloc scratch: the loop parks, and a moving GC could relocate
     * the source ZapStr out from under a pointer held across the park. */
    char *scratch = (char *)malloc((size_t)total);
    if (!scratch) {
        zap_sys_oom(op);
    }
    memcpy(scratch, data->data, (size_t)total);
    size_t off = 0;
    while (off < (size_t)total) {
        if (h->fd[0] < 0) {
            free(scratch);
            zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "I/O operation on closed file");
        }
        ZapPipeGuard guard;
        int err = zap_pipe_guard_begin(&guard, h->fd[0]);
        if (err == 0) {
            err = zap_write_remaining(h->fd[0], scratch, (size_t)total, &off);
            zap_pipe_guard_end(&guard, err);
        }
        if (err == 0) {
            break;
        }
        if (err == EAGAIN || err == EWOULDBLOCK) {
            int pr = zap_popen_park(h->fd[0], h->pd[0], ZAP_POLL_WRITE);
            if (pr == -3) {
                free(scratch);
                zap_raise(cancelled_exc());
            }
            if (pr < 0) {
                free(scratch);
                zap_sys_fail_errno(op, EPIPE);
            }
            continue;
        }
        free(scratch);
        zap_sys_fail_errno(op, err);
    }
    free(scratch);
    return total;
#endif
}

/* process._popen_close_stream(h, which): close one stream (stdin signals EOF to
 * the child). Idempotent; an unpiped stream is a no-op. */
void zap_popen_close_stream_at(int64_t h_, int64_t which) {
    ZapPopen *h = zap_popen_of(h_);
    int i = zap_popen_idx(which);
    if (!h->piped[i]) {
        return;
    }
    h->closed[i] = 1;
#if defined(ZAP_PLATFORM_POSIX)
    zap_popen_close_stream(&h->fd[i], &h->pd[i]);
#endif
    free(h->rb[i].buf);
    h->rb[i].buf = NULL;
    h->rb[i].len = h->rb[i].cap = 0;
    h->rpos[i] = 0;
}

/* process._popen_close(h): release every pipe this handle still holds (#2049).
 * Unread output is discarded; the child is not waited for or signalled. */
void zap_popen_close(int64_t h_) {
    for (int64_t i = 0; i < 3; i++) {
        zap_popen_close_stream_at(h_, i);
    }
}

/* process._popen_read(h, which, n) -> bytes (CPython's stream read(n)): n < 0
 * reads to end-of-file, n == 0 returns b"" at once, and n > 0 parks until n
 * bytes (text mode: n characters) or end-of-file. b"" means end-of-file. */
void *zap_popen_read(int64_t h_, int64_t which, int64_t n) {
    const char *op = "process.Popen.read";
    ZapPopen *h = zap_popen_of(h_);
    int i = zap_popen_idx(which);
    zap_popen_check_stream(h, i, op);
    if (n == 0) {
        return zap_str_new("", 0);
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    return zap_str_new("", 0);
#else
    for (;;) {
        size_t avail = h->rb[i].len - h->rpos[i];
        const char *p = h->rb[i].buf ? h->rb[i].buf + h->rpos[i] : "";
        if (n > 0) {
            if (h->text) {
                int64_t take = zap_popen_utf8_prefix(p, avail, n, h->eof[i]);
                if (take >= 0) {
                    return zap_popen_take_buf(h, i, (size_t)take);
                }
            } else if (avail >= (size_t)n || h->eof[i]) {
                return zap_popen_take_buf(h, i, avail < (size_t)n ? avail : (size_t)n);
            }
        } else if (h->eof[i]) {
            return zap_popen_take_buf(h, i, avail);
        }
        (void)zap_popen_fill(h, i, op);
    }
#endif
}

/* process._popen_read1(h, which, n) -> bytes: at most n bytes (n < 0: 65536)
 * with at most one read from the pipe (CPython's BufferedReader.read1). */
void *zap_popen_read1(int64_t h_, int64_t which, int64_t n) {
    const char *op = "process.Popen.read1";
    ZapPopen *h = zap_popen_of(h_);
    int i = zap_popen_idx(which);
    zap_popen_check_stream(h, i, op);
    if (n == 0) {
        return zap_str_new("", 0);
    }
    if (n < 0) {
        n = 65536;
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    return zap_str_new("", 0);
#else
    while (h->rb[i].len - h->rpos[i] == 0 && !h->eof[i]) {
        (void)zap_popen_fill(h, i, op);
    }
    size_t avail = h->rb[i].len - h->rpos[i];
    return zap_popen_take_buf(h, i, avail < (size_t)n ? avail : (size_t)n);
#endif
}

/* process._popen_readline(h, which, limit) -> bytes: one line including its
 * '\n', the rest of the stream at end-of-file, or b"" once exhausted. A limit
 * >= 0 caps the line at that many bytes (text mode: characters). */
void *zap_popen_readline(int64_t h_, int64_t which, int64_t limit) {
    const char *op = "process.Popen.readline";
    ZapPopen *h = zap_popen_of(h_);
    int i = zap_popen_idx(which);
    zap_popen_check_stream(h, i, op);
    if (limit == 0) {
        return zap_str_new("", 0);
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    return zap_str_new("", 0);
#else
    for (;;) {
        size_t avail = h->rb[i].len - h->rpos[i];
        const char *p = h->rb[i].buf ? h->rb[i].buf + h->rpos[i] : "";
        const char *nl = avail ? (const char *)memchr(p, '\n', avail) : NULL;
        size_t line = nl ? (size_t)(nl - p) + 1 : avail;
        if (limit > 0) {
            int64_t cap = h->text ? zap_popen_utf8_prefix(p, avail, limit, h->eof[i])
                                  : (avail >= (size_t)limit || h->eof[i]
                                         ? (int64_t)(avail < (size_t)limit ? avail : (size_t)limit)
                                         : -1);
            if (cap >= 0 && (!nl || (size_t)cap < line)) {
                return zap_popen_take_buf(h, i, (size_t)cap);
            }
        }
        if (nl || h->eof[i]) {
            return zap_popen_take_buf(h, i, line);
        }
        (void)zap_popen_fill(h, i, op);
    }
#endif
}

/* process._popen_fileno(h, which) -> the parent's descriptor of a piped stream
 * (#2056: `stdin=p.stdout.fileno()` builds a pipeline). It stays open until
 * the stream is closed, even past end-of-file. */
int64_t zap_popen_fileno(int64_t h_, int64_t which) {
    const char *op = "process.Popen.fileno";
    ZapPopen *h = zap_popen_of(h_);
    int i = zap_popen_idx(which);
    zap_popen_check_stream(h, i, op);
    if (h->fd[i] < 0) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "I/O operation on closed file");
    }
    h->exported[i] = 1;
    return h->fd[i];
}

/* process._popen_piped(h, which) -> 1 when the stream was piped at spawn. */
int64_t zap_popen_piped(int64_t h_, int64_t which) {
    return zap_popen_of(h_)->piped[zap_popen_idx(which)] ? 1 : 0;
}

/* process._popen_communicate(h, input, has_input, timeout_s, has_timeout) ->
 * 1 once stdout and stderr reached end-of-file and the child exited, 0 when the
 * timeout passed first (#2050). The first call sends `input` (all of it,
 * concurrently with the reads) and closes stdin; output accumulates on the
 * handle, so after a timeout a later call continues and returns everything
 * (`_popen_take`). A cancelled call raises Cancelled and leaves the child
 * running. */
int64_t zap_popen_communicate(int64_t h_, void *input, int64_t has_input, double timeout_s,
                              int64_t has_timeout) {
    const char *op = "process.Popen.communicate";
    ZapPopen *h = zap_popen_of(h_);
    const ZapStr *in = (const ZapStr *)input;
    if (has_timeout && isnan(timeout_s)) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "timeout must not be NaN");
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)h;
    (void)in;
    (void)has_input;
    zap_sys_fail_typed(ZAP_EXC_OS_ERROR, op, "not supported on Windows");
    return 0;
#else
    if (h->comm_started) {
        if (has_input && in->len > 0) {
            zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op,
                               "Cannot send input after starting communication");
        }
    } else {
        h->comm_started = 1;
        if (h->piped[0] && !h->closed[0] && h->fd[0] >= 0 && has_input && in->len > 0) {
            h->cin_buf = (char *)malloc((size_t)in->len);
            if (!h->cin_buf) {
                zap_sys_oom(op);
            }
            memcpy(h->cin_buf, in->data, (size_t)in->len);
            h->cin_len = (size_t)in->len;
        }
        /* Output already buffered by read()/readline() comes first. */
        ZapProcSink *dst[3] = {NULL, &h->cout, &h->cerr};
        for (int i = 1; i < 3; i++) {
            size_t avail = h->rb[i].len - h->rpos[i];
            if (avail > 0) {
                ZapProcSink *d = dst[i];
                char *nb = (char *)realloc(d->buf, d->len + avail);
                if (!nb) {
                    zap_sys_oom(op);
                }
                memcpy(nb + d->len, h->rb[i].buf + h->rpos[i], avail);
                d->buf = nb;
                d->len += avail;
                d->cap = d->len;
            }
            free(h->rb[i].buf);
            h->rb[i].buf = NULL;
            h->rb[i].len = h->rb[i].cap = 0;
            h->rpos[i] = 0;
        }
        /* The pump polls the descriptors itself. */
        for (int i = 0; i < 3; i++) {
            if (h->pd[i]) {
                zap_netpoll_close(h->pd[i]);
                h->pd[i] = NULL;
            }
        }
        if (h->pid_pd) {
            zap_netpoll_close(h->pid_pd);
            h->pid_pd = NULL;
        }
    }
    int none = -1;
    int *in_fd = (h->piped[0] && !h->closed[0]) ? &h->fd[0] : &none;
    int none1 = -1, none2 = -1;
    int *out_fd = (h->piped[1] && !h->closed[1] && !h->eof[1]) ? &h->fd[1] : &none1;
    int *err_fd = (h->piped[2] && !h->closed[2] && !h->eof[2]) ? &h->fd[2] : &none2;
    int reaped = h->reaped, status = 0, io_err = 0;
    ZapProcPump pump = {in_fd, out_fd, err_fd, &h->pidfd, h->cin_buf, h->cin_len, &h->cin_off,
                        &h->cout, &h->cerr, (pid_t)h->pid, &reaped, &status};
    int64_t deadline = has_timeout ? zap_proc_deadline(timeout_s) : 0;
    size_t before[3] = {0, h->cout.len, h->cerr.len};
    int pr = zap_proc_pump(&pump, deadline, &io_err);
    zap_popen_comm_boundary(h, before);
    if (reaped && !h->reaped) {
        zap_popen_set_reaped(h, status);
    }
    for (int i = 0; i < 3; i++) {
        if (h->piped[i] && h->fd[i] < 0) {
            h->closed[i] = 1; /* finished streams are closed, as in CPython */
            h->eof[i] = 1;
        }
    }
    if (pr == ZAP_PUMP_CANCELLED) {
        zap_raise(cancelled_exc());
    }
    if (pr == ZAP_PUMP_ERROR) {
        zap_sys_fail_errno(op, io_err);
    }
    if (pr == ZAP_PUMP_DONE) {
        free(h->cin_buf);
        h->cin_buf = NULL;
        h->cin_len = h->cin_off = 0;
        return 1;
    }
    return 0;
#endif
}

/* process._popen_take(h, which) -> the output communicate() accumulated for
 * stdout (1) or stderr (2), emptying it. */
void *zap_popen_take(int64_t h_, int64_t which) {
    ZapPopen *h = zap_popen_of(h_);
    ZapProcSink *s = zap_popen_idx(which) == 2 ? &h->cerr : &h->cout;
    void *out = zap_str_new(s->buf ? s->buf : "", (int64_t)s->len);
    free(s->buf);
    s->buf = NULL;
    s->len = s->cap = 0;
    return out;
}

/* process._popen_poll(h) -> 1 once the child has exited (reaping it without
 * blocking), else 0. The prelude turns this into `Optional[int64]` (#2052). */
int64_t zap_popen_poll(int64_t h_) {
#if defined(ZAP_PLATFORM_POSIX)
    return zap_popen_try_reap(zap_popen_of(h_));
#else
    (void)h_;
    return 0;
#endif
}

/* process._popen_exited(h) -> 1 if a poll()/wait() has already reaped the child
 * (no reap attempt of its own: CPython's `returncode` attribute), else 0. */
int64_t zap_popen_exited(int64_t h_) { return zap_popen_of(h_)->reaped ? 1 : 0; }

/* process._popen_wait(h, timeout_s, has_timeout) -> 1 once the child exited, 0
 * when the timeout passed first (the prelude raises TimeoutExpired and the
 * child keeps running, as in CPython). PARKS (#2051); a scope cancellation
 * raises Cancelled and leaves the child running. The stream pipes stay open:
 * output still buffered in them remains readable after the wait (#2049). */
int64_t zap_popen_wait(int64_t h_, double timeout_s, int64_t has_timeout) {
#if defined(ZAP_PLATFORM_POSIX)
    ZapPopen *h = zap_popen_of(h_);
    if (has_timeout && isnan(timeout_s)) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "process.Popen.wait", "timeout must not be NaN");
    }
    if (!h->reaped) {
        int status = 0;
        int64_t deadline = has_timeout ? zap_proc_deadline(timeout_s) : 0;
        int wr = zap_proc_wait_child((pid_t)h->pid, h->pid_pd, deadline, &status);
        if (wr == ZAP_PROC_WAIT_CANCELLED) {
            zap_raise(cancelled_exc());
        }
        if (wr == ZAP_PROC_WAIT_ERROR) {
            zap_sys_fail_errno("process.Popen.wait", errno);
        }
        if (wr == ZAP_PROC_WAIT_DEADLINE) {
            return 0;
        }
        zap_popen_set_reaped(h, status);
    }
    return 1;
#else
    (void)h_;
    (void)timeout_s;
    (void)has_timeout;
    zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "process.Popen.wait", "not supported on Windows");
    return 0;
#endif
}

/* process._popen_returncode(h) -> returncode of a reaped child (the prelude
 * checks `_popen_exited` / `_popen_poll` first); raises RuntimeError otherwise. */
int64_t zap_popen_returncode(int64_t h_) {
    ZapPopen *h = zap_popen_of(h_);
    if (!h->reaped) {
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                        zap_str_new("process.Popen.returncode: process still running", 48));
    }
    return h->returncode;
}

/* process._popen_pid(h) -> child process id. */
int64_t zap_popen_pid(int64_t h_) { return zap_popen_of(h_)->pid; }

/* process._popen_signal(h, sig): send_signal / terminate / kill. `sig` is a
 * `Signal` in Zap's portable numbering, mapped to the native number. A child
 * that already exited is reaped and left alone (its pid may already belong to
 * another process), as CPython's send_signal does. */
void zap_popen_signal(int64_t h_, int64_t sig) {
#if defined(ZAP_PLATFORM_POSIX)
    ZapPopen *h = zap_popen_of(h_);
    int native = (sig > 0 && sig < 1024) ? zap_sig_native((int)sig) : 0;
    if (native <= 0) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "process.Popen.send_signal",
                           "signal is not available on this platform");
    }
    if (!zap_popen_try_reap(h)) {
        if (kill((pid_t)h->pid, native) != 0 && errno != ESRCH) {
            zap_sys_fail_errno("process.Popen.send_signal", errno);
        }
    }
#else
    (void)h_;
    (void)sig;
    zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "process.Popen.signal", "not supported on Windows");
#endif
}

/* --- Line-oriented input (#969, D-0212) ------------------------------------
 *
 * `input([prompt])` plus a buffered reader over an fd. The reader is an opaque
 * handle built with the streaming crypto pattern: the handle
 * is a `bytes` value (ZapStr) whose buffer is a POINTER-FREE `zap_io_reader`
 * struct, so the precise/moving collector traces and frees it with no special
 * finalizer. Line/chunk accumulators use plain `malloc`/`realloc` and are copied
 * into a fresh ZapStr before return, so no raw pointer is held across an
 * allocation that the GC could observe. */

/* input([prompt]) is implemented with the process-wide reader below. */

/* --- sys.getpass: hidden line input (#1684) -------------------------------- *
 *
 * Read one line from stdin (fd 0) with terminal echo suppressed, so a password
 * or other secret is never shown on screen, then restore the terminal exactly
 * as it was. The prompt is written to stderr (fd 2), never stdout, so a program
 * capturing stdout (`pw=$(prog)`) still shows the prompt and never captures it.
 *
 * Contract (the acceptance of #1684):
 *   - stdin MUST be a terminal. A pipe or redirected file raises a catchable
 *     OSError *before* the prompt is written or any byte is read — there is no
 *     silent fallback to an echoing read, which would leak the secret.
 *   - the original terminal state is restored on EVERY exit: a normal return,
 *     EOF, or an I/O error after echo was already disabled. A terminal that
 *     already had echo off stays off (save -> modify -> restore).
 *   - end-of-input with no bytes read raises EOFError, exactly like input().
 *   - the typed bytes are never echoed and never appear in any diagnostic text.
 *
 * Limitation: a hard terminating signal (an uncaught SIGINT) delivered mid-read
 * is a core signals concern and can still leave echo disabled; EINTR on the
 * read itself is retried. See decisions/stdlib/1684-getpass-hidden-input.md. */

/* Outcome of the non-raising getpass line read. The read NEVER raises: it hands
 * the caller a status so the caller can restore the terminal FIRST and only then
 * turn a non-OK outcome into a Zap exception — echo is therefore never left
 * disabled across the longjmp that raising performs. */
typedef enum { ZAP_GP_OK, ZAP_GP_EOF, ZAP_GP_ERR } zap_gp_status;

/* Read one line from fd 0 without echoing and without raising. On ZAP_GP_OK the
 * line (trailing '\n' and a preceding '\r' stripped) is left in *buf_out /
 * *len_out as a malloc'd buffer the caller frees; on ZAP_GP_ERR *saved_errno
 * holds the failing errno; ZAP_GP_EOF means the stream ended before any byte.
 * EINTR is retried so a benign signal does not abort the read. */
static zap_gp_status zap_getpass_read_raw(char **buf_out, size_t *len_out, int *saved_errno) {
    size_t cap = 128, len = 0;
    char *buf = (char *)malloc(cap);
    if (!buf) {
        *saved_errno = ENOMEM;
        return ZAP_GP_ERR;
    }
    int saw_any = 0;
    for (;;) {
        char c;
        ssize_t got;
        do {
            got = read(0, &c, 1);
        } while (got < 0 && errno == EINTR);
        if (got < 0) {
            *saved_errno = errno;
            free(buf);
            return ZAP_GP_ERR;
        }
        if (got == 0) {
            break; /* EOF */
        }
        saw_any = 1;
        if (c == '\n') {
            break;
        }
        if (len + 1 > cap) {
            cap *= 2;
            char *nb = (char *)realloc(buf, cap);
            if (!nb) {
                free(buf);
                *saved_errno = ENOMEM;
                return ZAP_GP_ERR;
            }
            buf = nb;
        }
        buf[len++] = c;
    }
    if (!saw_any) {
        free(buf);
        return ZAP_GP_EOF;
    }
    if (len > 0 && buf[len - 1] == '\r') {
        len--; /* strip a CRLF carriage return */
    }
    *buf_out = buf;
    *len_out = len;
    return ZAP_GP_OK;
}

/* Write `s` fully to fd `fd`, retrying short writes and EINTR. Used only for the
 * prompt; a write failure raises (named for the op, with no secret in it). */
static void zap_getpass_write(int fd, const char *data, size_t n) {
    size_t off = 0;
    while (off < n) {
        ssize_t w = write(fd, data + off, n - off);
        if (w < 0) {
            if (errno == EINTR) {
                continue;
            }
            zap_sys_fail_errno("sys.getpass", errno);
        }
        off += (size_t)w;
    }
}

/* Turn a non-raising read outcome into the Zap result or the matching raise.
 * The terminal has already been restored by the caller, so a raise here cannot
 * leave echo disabled. On OK, copies the bytes into a GC ZapStr and frees the
 * scratch buffer. */
static void *zap_getpass_finish(zap_gp_status st, char *buf, size_t len, int saved_errno) {
    if (st == ZAP_GP_OK) {
        void *s = zap_str_new(buf, (int64_t)len);
        free(buf);
        return s;
    }
    if (st == ZAP_GP_EOF) {
        const char *msg = "EOF when reading a password";
        zap_panic_typed(ZAP_EXC_EOF_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
        return NULL; /* unreachable */
    }
    zap_sys_fail_errno("sys.getpass", saved_errno);
    return NULL; /* unreachable */
}

/* sys.getpass([prompt]) -> str. prompt defaults to "Password: " in the lowerer. */
void *zap_sys_getpass(void *prompt_) {
    const ZapStr *prompt = (const ZapStr *)prompt_;
    char *buf = NULL;
    size_t len = 0;
    int saved_errno = 0;
    zap_gp_status st;
#if defined(ZAP_PLATFORM_WINDOWS)
    /* Windows: the console echo bit lives on the input handle's mode, not on an
     * fd termios. Fail the same typed way when stdin is not a console — before
     * the prompt is written or a byte is read. */
    HANDLE hin = GetStdHandle(STD_INPUT_HANDLE);
    DWORD mode = 0;
    if (hin == INVALID_HANDLE_VALUE || !GetConsoleMode(hin, &mode)) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "sys.getpass", "stdin is not a terminal");
        return NULL; /* unreachable */
    }
    /* Clear ENABLE_ECHO_INPUT first; keep ENABLE_LINE_INPUT so the console still
     * does line editing (backspace) and returns the line on Enter. The prompt is
     * written only after echo is off, matching the POSIX ordering. */
    SetConsoleMode(hin, mode & ~(DWORD)ENABLE_ECHO_INPUT);
    if (prompt && prompt->len > 0) {
        zap_getpass_write(2, prompt->data, (size_t)prompt->len);
    }
    st = zap_getpass_read_raw(&buf, &len, &saved_errno);
    SetConsoleMode(hin, mode); /* restore BEFORE any raise */
    zap_getpass_write(2, "\n", 1); /* echo was off, so move past the Enter */
    return zap_getpass_finish(st, buf, len, saved_errno);
#else
    /* stdin must be a terminal — fail before writing the prompt or reading a
     * byte, so a pipe never has its first line silently consumed or echoed. */
    if (!isatty(0)) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "sys.getpass", "stdin is not a terminal");
        return NULL; /* unreachable */
    }
    struct termios old_t, new_t;
    if (tcgetattr(0, &old_t) != 0) {
        zap_sys_fail_errno("sys.getpass", errno);
        return NULL; /* unreachable */
    }
    new_t = old_t;
    new_t.c_lflag &= ~(tcflag_t)ECHO;  /* hide typed characters */
    new_t.c_lflag |= (tcflag_t)ECHONL; /* but still echo the Enter newline */
    /* Disable echo FIRST, with TCSAFLUSH so any characters typed ahead (while
     * echo was still on) are discarded rather than read back visibly. Writing
     * the prompt only after the flush matches CPython getpass ordering and means
     * a caller that observes the prompt knows echo is already suppressed. */
    if (tcsetattr(0, TCSAFLUSH, &new_t) != 0) {
        zap_sys_fail_errno("sys.getpass", errno); /* termios unchanged on failure */
        return NULL;                              /* unreachable */
    }
    if (prompt && prompt->len > 0) {
        zap_getpass_write(2, prompt->data, (size_t)prompt->len);
    }
    /* The read never raises; it returns a status. Restore the terminal, THEN
     * convert a non-OK status into a raise — echo is never left off across the
     * longjmp a raise performs. */
    st = zap_getpass_read_raw(&buf, &len, &saved_errno);
    tcsetattr(0, TCSAFLUSH, &old_t);
    return zap_getpass_finish(st, buf, len, saved_errno);
#endif
}

#define ZAP_IO_RBUF 8192

/* --- non-fd (callback) reader backend (zaplang-io/zap#2366) ----------------
 *
 * The fd reader below buffers INSIDE its GC handle and holds that raw pointer
 * across read(); that is safe ONLY because a blocking file read() never reaches
 * a moving-GC safepoint. A reader that parks on the netpoller (HTTP body framing
 * over a socket, or a TLS session whose transport is an SSL*, not an fd) DOES
 * cross safepoints, where the precise/moving collector may relocate the ZapStr
 * handle and leave every raw C pointer derived from it stale. So the callback
 * backend keeps ALL of its state in a malloc'd, stable, non-GC `zap_io_cbreader`
 * (its own buffer + framing-transport ctx). The io read entry points read the
 * cbreader's address out of the handle ONCE, before any park, and then touch
 * only malloc memory until the single result allocation — exactly the discipline
 * the one-shot HTTP client uses (fd/pd/ssl copied to a C struct, body read into a
 * malloc'd buffer). The fill callback pulls bytes from the opaque ctx and MUST
 * NOT allocate a GC object; fin frees the ctx. The handle only carries a raw
 * (non-GC) pointer to the cbreader, which the atomically-traced ZapStr data
 * never follows or moves. See decisions/runtime/2366-io-callback-reader.md. */
typedef ssize_t (*zap_io_fill_fn)(void *ctx, char *dst, size_t cap);
typedef void (*zap_io_fin_fn)(void *ctx);

typedef struct {
    zap_io_fill_fn fill_cb;
    zap_io_fin_fn fin_cb; /* nullable; runs once at EOF or explicit close */
    void *ctx;            /* opaque backend transport/framing state (non-GC) */
    char *buf;            /* malloc'd window buffer (stable address) */
    size_t cap;           /* allocated size of buf */
    size_t pos;           /* index of next unread byte in buf */
    size_t len;           /* bytes currently valid in buf */
    int eof;              /* 1 once the callback has reported end-of-input */
    int finalized;        /* 1 once fin_cb has run */
} zap_io_cbreader;

/* Run fin_cb exactly once (at EOF or on an early close of an abandoned stream). */
static void zap_io_cbreader_finish(zap_io_cbreader *cr) {
    if (cr->fin_cb && !cr->finalized) {
        cr->fin_cb(cr->ctx);
        cr->finalized = 1;
    }
}

/* Ensure buffered bytes are available in the cbreader; returns the unread count
 * (0 at EOF). May park. Holds no GC-interior pointer: `cr` is malloc'd. */
static size_t zap_io_cbreader_fill(zap_io_cbreader *cr) {
    if (cr->pos < cr->len) {
        return cr->len - cr->pos;
    }
    if (cr->eof) {
        return 0;
    }
    ssize_t got = cr->fill_cb(cr->ctx, cr->buf, cr->cap);
    if (got < 0) {
        /* The callback raises on its own fault paths; a bare negative with no
         * raise is an unexpected backend error. */
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "io.reader", "read failed");
    }
    cr->pos = 0;
    cr->len = (size_t)got;
    if (got == 0) {
        cr->eof = 1;
        zap_io_cbreader_finish(cr);
        return 0;
    }
    return cr->len;
}

static void *zap_io_cbreader_readline(zap_io_cbreader *cr) {
    size_t cap = 128, len = 0;
    char *out = (char *)malloc(cap);
    if (!out) {
        zap_sys_oom("io.readline");
    }
    for (;;) {
        if (zap_io_cbreader_fill(cr) == 0) {
            break; /* EOF */
        }
        char *start = cr->buf + cr->pos;
        size_t avail = cr->len - cr->pos;
        char *nl = (char *)memchr(start, '\n', avail);
        size_t take = nl ? (size_t)(nl - start) + 1 : avail;
        if (len + take > cap) {
            while (len + take > cap) {
                cap *= 2;
            }
            char *nb = (char *)realloc(out, cap);
            if (!nb) {
                free(out);
                zap_sys_oom("io.readline");
            }
            out = nb;
        }
        memcpy(out + len, start, take);
        len += take;
        cr->pos += take;
        if (nl) {
            break;
        }
    }
    void *s = zap_str_new(out, (int64_t)len);
    free(out);
    return s;
}

static void *zap_io_cbreader_readall(zap_io_cbreader *cr) {
    size_t cap = ZAP_IO_RBUF, len = 0;
    char *out = (char *)malloc(cap);
    if (!out) {
        zap_sys_oom("io.readall");
    }
    for (;;) {
        if (zap_io_cbreader_fill(cr) == 0) {
            break; /* EOF */
        }
        size_t avail = cr->len - cr->pos;
        if (len + avail > cap) {
            while (len + avail > cap) {
                cap *= 2;
            }
            char *nb = (char *)realloc(out, cap);
            if (!nb) {
                free(out);
                zap_sys_oom("io.readall");
            }
            out = nb;
        }
        memcpy(out + len, cr->buf + cr->pos, avail);
        len += avail;
        cr->pos = cr->len;
    }
    void *s = zap_str_new(out, (int64_t)len);
    free(out);
    return s;
}

static void *zap_io_cbreader_readn(zap_io_cbreader *cr, int64_t n) {
    if (n <= 0) {
        return zap_str_new("", 0);
    }
    char *out = (char *)malloc((size_t)n);
    if (!out) {
        zap_sys_oom("io.readn");
    }
    size_t len = 0;
    while (len < (size_t)n) {
        if (zap_io_cbreader_fill(cr) == 0) {
            break; /* EOF */
        }
        size_t avail = cr->len - cr->pos;
        size_t take = avail < (size_t)n - len ? avail : (size_t)n - len;
        memcpy(out + len, cr->buf + cr->pos, take);
        len += take;
        cr->pos += take;
    }
    void *s = zap_str_new(out, (int64_t)len);
    free(out);
    return s;
}

/* Buffered reader over an fd (`mode == ZAP_IO_MODE_FD`) OR a fill callback
 * (`ZAP_IO_MODE_CB`, #2366). For the fd mode every field is pointer-free, so the
 * handle's ZapStr buffer is traced safely by the precise collector; for the cb
 * mode the only non-fd field is `cb`, a raw (non-GC) pointer the atomically
 * traced ZapStr data never follows or moves. */
#define ZAP_IO_MODE_FD 0
#define ZAP_IO_MODE_CB 1
typedef struct {
    int64_t fd;
    int32_t fill; /* bytes currently valid in buf */
    int32_t pos;  /* index of next unread byte in buf */
    int32_t eof;  /* 1 once read() has reported end-of-input */
    int32_t mode; /* ZAP_IO_MODE_FD / ZAP_IO_MODE_CB */
    /* #1807: 1 when the reader opened `fd` itself (fs.open_reader) and so must
     * release it: on close_, when a read reaches end of file, or when the
     * collector finalizes an abandoned handle. A borrowed fd (io.reader(fd))
     * stays open; the caller owns it. */
    int32_t owned;
    int32_t closed; /* #1807: 1 once close_ ran; a later read raises ValueError */
    void *cb;       /* CB mode: the malloc'd zap_io_cbreader; NULL for FD */
    char buf[ZAP_IO_RBUF];
} zap_io_reader;

/* The input token and its buffer have stable C storage for the process.
 * Neither object contains GC roots or can move across a blocking syscall. */
static ZapStr zap_stdin_token = {0};
static zap_io_reader zap_stdin_reader = {.fd = 0, .mode = ZAP_IO_MODE_FD};
static pthread_mutex_t zap_stdin_lock = PTHREAD_MUTEX_INITIALIZER;

static zap_io_reader *zap_io_reader_of(void *handle) {
    if (handle == &zap_stdin_token) {
        return &zap_stdin_reader;
    }
    ZapStr *h = handle;
    if (!h || h->len != (int64_t)sizeof(zap_io_reader)) {
        zap_sys_fail_typed(ZAP_EXC_TYPE_ERROR, "io.reader", "expected a reader");
    }
    return (zap_io_reader *)(void *)h->data;
}

/* io.reader(fd) -> handle: wrap an open fd in an 8 KiB-buffered reader. */
void *zap_io_reader_new(int64_t fd) {
    if (fd == 0) {
        return &zap_stdin_token;
    }
    ZapStr *h = zap_str_alloc((int64_t)sizeof(zap_io_reader));
    zap_io_reader *r = (zap_io_reader *)(void *)h->data;
    r->fd = fd;
    r->fill = 0;
    r->pos = 0;
    r->eof = 0;
    r->mode = ZAP_IO_MODE_FD;
    r->owned = 0;
    r->closed = 0;
    r->cb = NULL;
    return h;
}

/* #1807: release an owned reader's descriptor exactly once. */
static void zap_io_reader_release(zap_io_reader *r) {
    if (r->mode == ZAP_IO_MODE_FD && r->owned && r->fd >= 0) {
        (void)close((int)r->fd);
        r->fd = -1;
        r->owned = 0;
    }
}

/* Allocate an io handle that OWNS a descriptor and is finalized by the
 * collector (#1807). The payload keeps the ZapStr layout ({len, data}) the
 * `bytes`-typed handle surface and the *_of() checks expect, but it is
 * allocated under its own pointer-free descriptor rather than the generic
 * string descriptor: Immix evacuates only generic atomic buffers and strings,
 * so a handle under this descriptor never moves and the finalizer registry's
 * address stays valid. */
static const ZapTypeDesc zap_desc_io_owned_reader = {
    (int64_t)(sizeof(int64_t) + sizeof(zap_io_reader)), ZAP_TD_ATOMIC, 0, NULL, 0, NULL};

/* Collector finalizer for an owned reader that was dropped without close_
 * (an early `break` out of `for line in fs.open_reader(p)`), so an abandoned
 * reader does not keep its descriptor until process exit. */
static void zap_io_reader_finalize(void *obj, void *cd) {
    (void)cd;
    zap_io_reader *r = (zap_io_reader *)(void *)((ZapStr *)obj)->data;
    zap_io_reader_release(r);
}

/* fs.open_reader(path) -> handle (#1807): open `path` read-only and wrap the
 * descriptor in a reader that OWNS it. Unlike io.reader(fd), whose fd belongs to
 * the caller, this reader closes its descriptor on close_ / `with` exit, when a
 * read reaches end of file, or when the collector finalizes it. */
void *zap_io_reader_open(void *path_) {
    int64_t fd = zap_io_open(path_, zap_str_new("r", 1));
    ZapStr *h = (ZapStr *)zap_obj(&zap_desc_io_owned_reader);
    h->len = (int64_t)sizeof(zap_io_reader);
    zap_io_reader *r = (zap_io_reader *)(void *)h->data;
    r->fd = fd;
    r->fill = 0;
    r->pos = 0;
    r->eof = 0;
    r->mode = ZAP_IO_MODE_FD;
    r->owned = 1;
    r->closed = 0;
    r->cb = NULL;
    zap_gc_register_finalizer(h, zap_io_reader_finalize, NULL);
    return h;
}

/* Build a buffered reader over a fill callback (#2366). `ctx` is opaque backend
 * state (non-GC, stable address); `fill_cb` pulls bytes into dst (>0 bytes read,
 * 0 at EOF, <0 a fault after its own raise); `fin_cb` (nullable) frees the
 * backend once at EOF/close. The cbreader is malloc'd so no GC-interior pointer
 * is held across the callback's parks. */
void *zap_io_reader_new_cb(zap_io_fill_fn fill_cb, zap_io_fin_fn fin_cb, void *ctx) {
    zap_io_cbreader *cr = (zap_io_cbreader *)malloc(sizeof *cr);
    if (!cr) {
        zap_sys_oom("io.reader");
    }
    cr->fill_cb = fill_cb;
    cr->fin_cb = fin_cb;
    cr->ctx = ctx;
    cr->cap = ZAP_IO_RBUF;
    cr->pos = 0;
    cr->len = 0;
    cr->eof = 0;
    cr->finalized = 0;
    cr->buf = (char *)malloc(cr->cap);
    if (!cr->buf) {
        free(cr);
        zap_sys_oom("io.reader");
    }
    ZapStr *h = zap_str_alloc((int64_t)sizeof(zap_io_reader));
    zap_io_reader *r = (zap_io_reader *)(void *)h->data;
    r->fd = -1;
    r->fill = 0;
    r->pos = 0;
    r->eof = 0;
    r->mode = ZAP_IO_MODE_CB;
    r->owned = 0;
    r->closed = 0;
    r->cb = cr;
    return h;
}

/* Close a reader's backend early, for an abandoned partial stream. An fd reader
 * does not own its fd (the caller opened it), so this is a no-op there; a cb
 * reader runs its fin_cb once (freeing the transport). Safe to call repeatedly. */
void zap_io_reader_close(void *h_) {
    zap_io_reader *r = zap_io_reader_of(h_);
    if (r->mode == ZAP_IO_MODE_CB && r->cb) {
        zap_io_cbreader_finish((zap_io_cbreader *)r->cb);
    }
}

/* LineReader.close_() (#1807): mark the reader closed (a later read raises
 * ValueError) and release what it owns: the descriptor fs.open_reader opened,
 * or a callback backend. A borrowed fd (io.reader(fd)) is left open for its
 * owner. Idempotent. The process-wide stdin reader is never closed. */
void zap_io_reader_close_(void *h_) {
    zap_io_reader *r = zap_io_reader_of(h_);
    if (r == &zap_stdin_reader || r->closed) {
        return;
    }
    r->closed = 1;
    r->fill = 0;
    r->pos = 0;
    if (r->mode == ZAP_IO_MODE_CB && r->cb) {
        zap_io_cbreader_finish((zap_io_cbreader *)r->cb);
    }
    zap_io_reader_release(r);
}

int64_t zap_io_reader_closed(void *h_) {
    return zap_io_reader_of(h_)->closed ? 1 : 0;
}

/* A read entry point on a closed reader raises ValueError, like CPython's
 * "I/O operation on closed file". */
static zap_io_reader *zap_io_reader_open_of(void *h_) {
    zap_io_reader *r = zap_io_reader_of(h_);
    if (r->closed) {
        const char *m = "I/O operation on closed file";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    return r;
}

/* Return the buffered count, zero for EOF, or a negative errno. The shared
 * stdin reader must leave its lock and rejoin the mutator before raising. */
static int32_t zap_io_reader_fill(zap_io_reader *r) {
    if (r->pos < r->fill) {
        return r->fill - r->pos;
    }
    if (r->eof) {
        return 0;
    }
    ssize_t got;
    do {
        got = read((int)r->fd, r->buf, ZAP_IO_RBUF);
    } while (got < 0 && errno == EINTR);
    if (got < 0) {
        return -errno;
    }
    r->pos = 0;
    r->fill = (int32_t)got;
    /* A terminal EOF (for example Ctrl-D) ends this read. The next call
     * can read another line from the same terminal. */
    r->eof = got == 0 && (r != &zap_stdin_reader || !zap_io_isatty(r->fd));
    /* #1807: an owned reader (fs.open_reader) gives its descriptor back as soon
     * as it reaches end of file, so `for line in fs.open_reader(p):` in a loop
     * never accumulates descriptors. End of file is then sticky for it. */
    if (got == 0 && r->owned) {
        zap_io_reader_release(r);
        r->eof = 1;
    }
    return r->fill;
}

static void zap_io_read_begin(zap_io_reader *r) {
    if (r == &zap_stdin_reader) {
        zap_np_enter();
        zap_enter_blocking();
        pthread_mutex_lock(&zap_stdin_lock);
    }
}

static void zap_io_read_end(zap_io_reader *r) {
    if (r == &zap_stdin_reader) {
        pthread_mutex_unlock(&zap_stdin_lock);
        zap_leave_blocking();
        zap_np_leave();
    }
}

typedef enum { ZAP_READ_LINE, ZAP_READ_EXACT, ZAP_READ_ONCE } ZapFdRead;

/* Collect a line or up to a requested bound. The scratch space is native
 * memory, so waiting for stdin never holds a movable interior pointer. */
static void *zap_io_read_fd(zap_io_reader *r, ZapFdRead mode, int64_t limit,
                            int input, const char *op) {
    char *out = NULL;
    size_t cap = 0, len = 0;
    int error = 0;
    zap_io_read_begin(r);
    while (len < (size_t)limit) {
        int32_t avail = zap_io_reader_fill(r);
        if (avail <= 0) {
            error = -avail;
            break;
        }
        const char *start = r->buf + r->pos;
        size_t take = (size_t)avail;
        if (take > (size_t)limit - len) {
            take = (size_t)limit - len;
        }
        const char *nl = mode == ZAP_READ_LINE ? memchr(start, '\n', take) : NULL;
        if (nl) {
            take = (size_t)(nl - start) + 1;
        }
        if (len + take > cap) {
            size_t next = cap < 128 ? 128 : cap * 2;
            if (next < len + take || next > (size_t)limit) {
                next = len + take;
            }
            char *buf = realloc(out, next);
            if (!buf) {
                error = ENOMEM;
                break;
            }
            out = buf;
            cap = next;
        }
        memcpy(out + len, start, take);
        len += take;
        r->pos += (int32_t)take;
        if (nl || mode == ZAP_READ_ONCE) {
            break;
        }
    }
    zap_io_read_end(r);
    if (error) {
        free(out);
        zap_sys_fail_errno(op, error);
        return NULL;
    }
    if (input) {
        if (len == 0) {
            const char msg[] = "EOF when reading a line";
            zap_panic_typed(ZAP_EXC_EOF_ERROR, zap_str_new(msg, sizeof msg - 1));
            return NULL;
        }
        if (out[len - 1] == '\n') {
            len--;
        }
        if (len > 0 && out[len - 1] == '\r') {
            len--;
        }
    }
    void *text = zap_str_new(out ? out : "", (int64_t)len);
    free(out);
    return text;
}

void *zap_input(void *prompt) {
    if (prompt) {
        int error = zap_output(1, prompt, 1);
        if (error) {
            zap_sys_fail_errno("input", error);
        }
    }
    return zap_io_read_fd(&zap_stdin_reader, ZAP_READ_LINE, INT64_MAX, 1, "input");
}

static void *zap_stdin_read_once(int64_t n) {
    return zap_io_read_fd(&zap_stdin_reader, ZAP_READ_ONCE, n > 0 ? n : 0, 0, "io.read");
}

/* io.readline retains the newline. An empty string identifies EOF. */
void *zap_io_readline(void *h_) {
    zap_io_reader *r = zap_io_reader_open_of(h_);
    if (r->mode == ZAP_IO_MODE_CB) {
        return zap_io_cbreader_readline((zap_io_cbreader *)r->cb);
    }
    return zap_io_read_fd(r, ZAP_READ_LINE, INT64_MAX, 0, "io.readline");
}

void *zap_io_readall(void *h_) {
    zap_io_reader *r = zap_io_reader_open_of(h_);
    if (r->mode == ZAP_IO_MODE_CB) {
        return zap_io_cbreader_readall((zap_io_cbreader *)r->cb);
    }
    return zap_io_read_fd(r, ZAP_READ_EXACT, INT64_MAX, 0, "io.readall");
}

void *zap_io_readn(void *h_, int64_t n) {
    zap_io_reader *r = zap_io_reader_open_of(h_);
    if (n <= 0) {
        return zap_str_new("", 0);
    }
    if (r->mode == ZAP_IO_MODE_CB) {
        return zap_io_cbreader_readn((zap_io_cbreader *)r->cb, n);
    }
    return zap_io_read_fd(r, ZAP_READ_EXACT, n, 0, "io.readn");
}

/* Read up to `cap` bytes from a reader into a raw caller buffer, returning the
 * count (0 at EOF). Allocates NO Zap object, so the caller's GC handle `h_` is
 * never moved across the read — the HTTP chunked uploader (#2366) relies on this
 * to pump an io reader into the socket without the reader handle going stale. */
int64_t zap_io_readn_into(void *h_, char *dst, int64_t cap) {
    zap_io_reader *r = zap_io_reader_open_of(h_);
    if (cap <= 0) {
        return 0;
    }
    size_t len = 0;
    if (r->mode == ZAP_IO_MODE_CB) {
        zap_io_cbreader *cr = (zap_io_cbreader *)r->cb;
        while (len < (size_t)cap) {
            if (zap_io_cbreader_fill(cr) == 0) {
                break;
            }
            size_t avail = cr->len - cr->pos;
            size_t take = avail < (size_t)cap - len ? avail : (size_t)cap - len;
            memcpy(dst + len, cr->buf + cr->pos, take);
            len += take;
            cr->pos += take;
        }
        return (int64_t)len;
    }
    int error = 0;
    zap_io_read_begin(r);
    while (len < (size_t)cap) {
        int32_t available = zap_io_reader_fill(r);
        if (available <= 0) {
            error = -available;
            break;
        }
        size_t avail = (size_t)available;
        size_t take = avail < (size_t)cap - len ? avail : (size_t)cap - len;
        memcpy(dst + len, r->buf + r->pos, take);
        len += take;
        r->pos += (int32_t)take;
    }
    zap_io_read_end(r);
    if (error) {
        zap_sys_fail_errno("io.reader", error);
    }
    return (int64_t)len;
}

/* A writer's pending bytes live in native memory while the record is on the
 * process exit list. The opaque ZapStr holds a registration ID. The list
 * contains no GC objects and no caller-supplied native pointers. */
#define ZAP_IO_WBUF 8192
typedef struct ZapPendingWrite {
    struct ZapPendingWrite *prev, *next;
    uint64_t id;
    int fd;
    size_t len;
    char data[ZAP_IO_WBUF];
} ZapPendingWrite;

typedef struct {
    int64_t fd;
    int closed;
    uint64_t id;
} zap_io_writer;

static pthread_mutex_t zap_pending_writes_mu = PTHREAD_MUTEX_INITIALIZER;
static ZapPendingWrite *zap_pending_writes;
static uint64_t zap_next_writer_id;

#define ZAP_WRITER_LOCK_COUNT 64
static pthread_mutex_t zap_writer_locks[ZAP_WRITER_LOCK_COUNT];
static pthread_once_t zap_writer_locks_once = PTHREAD_ONCE_INIT;

static void zap_writer_locks_init(void) {
    for (size_t i = 0; i < ZAP_WRITER_LOCK_COUNT; i++) {
        pthread_mutex_init(&zap_writer_locks[i], NULL);
    }
}

static pthread_mutex_t *zap_io_writer_lock(zap_io_writer *w) {
    zap_np_enter();
    pthread_once(&zap_writer_locks_once, zap_writer_locks_init);
    pthread_mutex_t *mu = &zap_writer_locks[(uint64_t)w->fd % ZAP_WRITER_LOCK_COUNT];
    pthread_mutex_lock(mu);
    return mu;
}

/* Called with the pending-list lock held. */
static void zap_io_writer_enqueue(ZapPendingWrite *p) {
    p->prev = NULL;
    p->next = zap_pending_writes;
    if (p->next) {
        p->next->prev = p;
    }
    zap_pending_writes = p;
}

/* #1800: a writer over a descriptor that cannot be written reports it at
 * construction, not at the first flush: a closed or invalid fd raises OSError
 * (EBADF) and a read-only one raises io.UnsupportedOperation. POSIX reads the
 * access mode with F_GETFL; Windows has no portable access-mode query, so there
 * the failure still surfaces at the first flush. */
void *zap_io_writer_new(int64_t fd) {
    if (fd < 0 || fd > INT_MAX) {
        zap_sys_fail_errno("io.writer", EBADF);
    }
#if defined(ZAP_PLATFORM_POSIX)
    int fl = fcntl((int)fd, F_GETFL);
    if (fl < 0) {
        zap_sys_fail_errno("io.writer", errno);
    }
    if ((fl & O_ACCMODE) == O_RDONLY) {
        const char *m = "io.writer: File not open for writing";
        zap_panic_typed(ZAP_EXC_UNSUPPORTED_OPERATION, zap_str_new(m, (int64_t)strlen(m)));
    }
#endif
    ZapStr *h = zap_str_alloc((int64_t)sizeof(zap_io_writer));
    zap_io_writer *w = (zap_io_writer *)(void *)h->data;
    w->fd = fd;
    w->closed = 0;
    w->id = __atomic_add_fetch(&zap_next_writer_id, 1, __ATOMIC_RELAXED);
    return h;
}

static zap_io_writer *zap_io_writer_of(void *handle) {
    ZapStr *h = handle;
    if (!h || h->len != (int64_t)sizeof(zap_io_writer)) {
        zap_sys_fail_typed(ZAP_EXC_TYPE_ERROR, "io.writer", "expected a writer");
    }
    return (zap_io_writer *)(void *)h->data;
}

static int zap_io_write_fd(int64_t fd, const char *s, size_t len, size_t *offset) {
    if (fd < 0 || fd > INT_MAX) {
        return EBADF;
    }
    zap_order_after_stdout(fd);
    ZapPipeGuard guard;
    int error = zap_pipe_guard_begin(&guard, fd);
    if (!error) {
        error = zap_write_remaining((int)fd, s, len, offset);
        zap_pipe_guard_end(&guard, error);
    }
    return error;
}

/* The list mutex covers lookup and mutation. The descriptor lock protects
 * the record while it is detached for a write. */
static ZapPendingWrite *zap_io_writer_pending(const zap_io_writer *w) {
    for (ZapPendingWrite *p = zap_pending_writes; p; p = p->next) {
        if (p->id == w->id && p->fd == w->fd) {
            return p;
        }
    }
    return NULL;
}

/* Detach before blocking so independent writers can use the list. Restore
 * only the unsent bytes on error, including a partial nonblocking write. */
static int zap_io_writer_drain(zap_io_writer *w) {
    zap_np_lock(&zap_pending_writes_mu);
    ZapPendingWrite *p = zap_io_writer_pending(w);
    if (!p) {
        zap_np_unlock(&zap_pending_writes_mu);
        return 0;
    }
    if (p->prev) {
        p->prev->next = p->next;
    } else {
        zap_pending_writes = p->next;
    }
    if (p->next) {
        p->next->prev = p->prev;
    }
    zap_np_unlock(&zap_pending_writes_mu);

    size_t offset = 0;
    int error = zap_io_write_fd(p->fd, p->data, p->len, &offset);
    if (!error) {
        free(p);
    } else {
        p->len -= offset;
        memmove(p->data, p->data + offset, p->len);
        zap_np_lock(&zap_pending_writes_mu);
        zap_io_writer_enqueue(p);
        zap_np_unlock(&zap_pending_writes_mu);
    }
    return error;
}

/* Best effort for every buffered writer; one failing descriptor must not
 * discard data queued on other descriptors. Regular writer operations raise
 * outside these locks. */
static int zap_io_writer_flush_for_exit(void) {
    int failed = 0;
    zap_np_lock(&zap_pending_writes_mu);
    for (ZapPendingWrite *p = zap_pending_writes; p; p = p->next) {
        size_t offset = 0;
        if (zap_io_write_fd(p->fd, p->data, p->len, &offset)) {
            failed = 1;
        }
        p->len -= offset;
        memmove(p->data, p->data + offset, p->len);
    }
    zap_np_unlock(&zap_pending_writes_mu);
    return failed;
}

static void zap_io_writer_closed_fail(void) {
    const char *m = "I/O operation on closed writer";
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
}

int64_t zap_io_writer_write(void *h_, void *data_) {
    zap_io_writer *w = zap_io_writer_of(h_);
    ZapStr *s = data_;
    size_t n = (size_t)s->len;
    pthread_mutex_t *mu = zap_io_writer_lock(w);
    if (w->closed) {
        zap_np_unlock(mu);
        zap_io_writer_closed_fail();
        return 0;
    }
    if (n == 0) {
        zap_np_unlock(mu);
        return 0;
    }
    int error = 0;
    zap_np_lock(&zap_pending_writes_mu);
    ZapPendingWrite *pending = zap_io_writer_pending(w);
    size_t buffered = pending ? pending->len : 0;
    zap_np_unlock(&zap_pending_writes_mu);
    if (n >= ZAP_IO_WBUF || n + buffered > ZAP_IO_WBUF) {
        error = zap_io_writer_drain(w);
    }
    if (!error && n >= ZAP_IO_WBUF) {
        size_t offset = 0;
        error = zap_io_write_fd(w->fd, s->data, n, &offset);
    } else if (!error) {
        if (w->fd < 0 || w->fd > INT_MAX) {
            error = EBADF;
        } else {
            zap_np_lock(&zap_pending_writes_mu);
            pending = zap_io_writer_pending(w);
            if (!pending) {
                pending = malloc(sizeof(*pending));
                if (pending) {
                    pending->id = w->id;
                    pending->len = 0;
                    pending->fd = (int)w->fd;
                    zap_io_writer_enqueue(pending);
                }
            }
            if (pending) {
                memcpy(pending->data + pending->len, s->data, n);
                pending->len += n;
            }
            zap_np_unlock(&zap_pending_writes_mu);
            if (!pending) {
                zap_np_unlock(mu);
                zap_sys_oom("io.writer");
                return 0;
            }
        }
    }
    zap_np_unlock(mu);
    if (error) {
        zap_sys_fail_errno("io.writer", error);
    }
    return (int64_t)n;
}

void zap_io_writer_flush(void *h_) {
    zap_io_writer *w = zap_io_writer_of(h_);
    pthread_mutex_t *mu = zap_io_writer_lock(w);
    if (w->closed) {
        zap_np_unlock(mu);
        zap_io_writer_closed_fail();
        return;
    }
    int error = zap_io_writer_drain(w);
    zap_np_unlock(mu);
    if (error) {
        zap_sys_fail_errno("io.writer", error);
    }
}

/* Drop a writer's queued bytes without writing them. Called once its fd is
 * closed: the descriptor number may be reused by an unrelated open, so the
 * exit-time flush must never write stale bytes to it. */
static void zap_io_writer_discard(zap_io_writer *w) {
    zap_np_lock(&zap_pending_writes_mu);
    ZapPendingWrite *p = zap_io_writer_pending(w);
    if (p) {
        if (p->prev) {
            p->prev->next = p->next;
        } else {
            zap_pending_writes = p->next;
        }
        if (p->next) {
            p->next->prev = p->prev;
        }
    }
    zap_np_unlock(&zap_pending_writes_mu);
    free(p);
}

/* #1800: close_ ALWAYS releases the descriptor, like CPython's
 * BufferedWriter.close: when the final flush fails the fd is still closed, the
 * unsent bytes are dropped (never retried against a reused fd number), and the
 * flush error is raised afterwards. A later close_ is a no-op. */
void zap_io_writer_close(void *h_) {
    zap_io_writer *w = zap_io_writer_of(h_);
    pthread_mutex_t *mu = zap_io_writer_lock(w);
    if (w->closed) {
        zap_np_unlock(mu);
        return;
    }
    int error = zap_io_writer_drain(w);
    w->closed = 1;
    zap_io_writer_discard(w);
    int close_error = 0;
    if (w->fd < 0 || w->fd > INT_MAX) {
        close_error = EBADF;
    } else if (close((int)w->fd) != 0) {
        close_error = errno;
    }
    zap_np_unlock(mu);
    if (!error) {
        error = close_error;
    }
    if (error) {
        zap_sys_fail_errno("io.writer", error);
    }
}

/* Writer.closed() / the `with` entry check (#1800). A pure query. */
int64_t zap_io_writer_closed(void *h_) {
    zap_io_writer *w = zap_io_writer_of(h_);
    pthread_mutex_t *mu = zap_io_writer_lock(w);
    int closed = w->closed;
    zap_np_unlock(mu);
    return closed ? 1 : 0;
}

/* Before io.close_fd / os.close releases `fd`, write out every writer's queued
 * bytes for it (#1800): once the number is reused by another open, the
 * exit-time flush would otherwise deliver them to the wrong file. A record that
 * cannot be written is dropped with the descriptor. Returns the first error. */
static int zap_io_writers_flush_fd(int64_t fd) {
    if (fd < 0 || fd > INT_MAX) {
        return 0;
    }
    zap_io_writer key = {.fd = fd, .closed = 0, .id = 0};
    pthread_mutex_t *mu = zap_io_writer_lock(&key);
    int first = 0;
    for (;;) {
        zap_np_lock(&zap_pending_writes_mu);
        ZapPendingWrite *p = zap_pending_writes;
        while (p && p->fd != (int)fd) {
            p = p->next;
        }
        if (p) {
            if (p->prev) {
                p->prev->next = p->next;
            } else {
                zap_pending_writes = p->next;
            }
            if (p->next) {
                p->next->prev = p->prev;
            }
        }
        zap_np_unlock(&zap_pending_writes_mu);
        if (!p) {
            break;
        }
        size_t offset = 0;
        int error = zap_io_write_fd(p->fd, p->data, p->len, &offset);
        if (error && !first) {
            first = error;
        }
        free(p);
    }
    zap_np_unlock(mu);
    return first;
}

/* --- io: unified file object (#1791 #1796 #1798 #1794) ---------------------
 *
 * One handle backing both reads and writes over a single fd, giving the prelude
 * `File` / `BinaryFile` structs the full read/write/seek/tell/close surface a
 * raw fd lacks. Design (decisions/stdlib/1791-io-file-object.md):
 *
 *  - Reads are buffered through an 8 KiB buffer held INSIDE the handle object
 *    (pointer-free, so the atomic string descriptor traces it safely, exactly
 *    like `zap_io_reader`). Writes are write-through (a full `write(2)` per call)
 *    so no separate write buffer can desynchronise from the read position on an
 *    update-mode (`r+` / `w+` / `a+`) file; `flush` is therefore a no-op beyond
 *    the closed-file check.
 *  - Text reads validate per `encoding` (utf-8 default, ascii, latin-1) and
 *    apply the `errors` policy (strict -> UnicodeDecodeError, replace -> U+FFFD,
 *    ignore -> drop); a code point is never split across the buffer boundary.
 *    Universal-newline translation (newline=None) folds CRLF and lone CR to LF,
 *    carrying a pending CR across read calls via `swallow_lf`.
 *  - EOF is NOT sticky: an empty `read(2)` ends the current read but a later
 *    read retries the descriptor, so a follow (tail -f) loop works (#1798).
 *  - Binary reads/writes carry raw bytes with no validation or translation.
 *  - A wrong-direction op (write on a read-only file, text read on a binary
 *    file, ...) raises io.UnsupportedOperation; any op on a closed file raises
 *    ValueError, matching CPython's "I/O operation on closed file".
 */
#define ZAP_FILE_READ 1
#define ZAP_FILE_WRITE 2
#define ZAP_FILE_APPEND 4
#define ZAP_FILE_BINARY 8
#define ZAP_FILE_NOCLOSE 16 /* #1793: open(fd, closefd=False) leaves the fd open */

#define ZAP_ENC_UTF8 0
#define ZAP_ENC_ASCII 1
#define ZAP_ENC_LATIN1 2

#define ZAP_ERRS_STRICT 0
#define ZAP_ERRS_REPLACE 1
#define ZAP_ERRS_IGNORE 2

#define ZAP_NL_UNIVERSAL 0 /* newline=None: translate CRLF / CR -> LF on read   */
#define ZAP_NL_NONE 1      /* newline="": no translation                        */
#define ZAP_NL_LF 2        /* newline="\n"                                       */
#define ZAP_NL_CRLF 3      /* newline="\r\n"                                     */
#define ZAP_NL_CR 4        /* newline="\r"                                       */

typedef struct {
    int64_t fd;
    int32_t flags;      /* ZAP_FILE_* bits                                       */
    int32_t closed;     /* 1 once close ran                                      */
    int32_t enc;        /* ZAP_ENC_*                                             */
    int32_t errs;       /* ZAP_ERRS_*                                            */
    int32_t nlmode;     /* ZAP_NL_*                                              */
    int32_t fill;       /* bytes valid in buf                                    */
    int32_t pos;        /* index of next unread byte in buf                      */
    int32_t swallow_lf; /* universal NL: a '\r' emitted a '\n'; swallow next '\n' */
    char buf[ZAP_IO_RBUF];
} zap_io_file;

/* A File owns its descriptor (#1807 / #1800): a File dropped without close_
 * releases it when the collector finalizes the handle, as CPython closes an
 * unreferenced file object. The handle keeps the ZapStr layout but lives under
 * its own pointer-free descriptor so Immix never evacuates it (the finalizer
 * registry is keyed on its address). Writes are write-through, so nothing is
 * lost by closing here. */
static const ZapTypeDesc zap_desc_io_file = {
    (int64_t)(sizeof(int64_t) + sizeof(zap_io_file)), ZAP_TD_ATOMIC, 0, NULL, 0, NULL};

static void zap_io_file_finalize(void *obj, void *cd) {
    (void)cd;
    zap_io_file *f = (zap_io_file *)(void *)((ZapStr *)obj)->data;
    if (!f->closed && !(f->flags & ZAP_FILE_NOCLOSE) && f->fd >= 0 && f->fd <= INT_MAX) {
        f->closed = 1;
        (void)close((int)f->fd);
    }
}

static ZapStr *zap_io_file_alloc(void) {
    ZapStr *h = (ZapStr *)zap_obj(&zap_desc_io_file);
    h->len = (int64_t)sizeof(zap_io_file);
    zap_gc_register_finalizer(h, zap_io_file_finalize, NULL);
    return h;
}

static zap_io_file *zap_io_file_of(void *handle) {
    ZapStr *h = handle;
    if (!h || h->len != (int64_t)sizeof(zap_io_file)) {
        zap_sys_fail_typed(ZAP_EXC_TYPE_ERROR, "io.file", "expected a file object");
    }
    return (zap_io_file *)(void *)h->data;
}

/* Raise ValueError on a closed file (CPython: "I/O operation on closed file"). */
static void zap_io_file_closed_fail(void) {
    const char *m = "I/O operation on closed file";
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
}

static void zap_io_file_unsupported(const char *what) {
    zap_sys_fail_typed(ZAP_EXC_UNSUPPORTED_OPERATION, "io.file", what);
}

static void zap_io_file_check_open(const zap_io_file *f) {
    if (f->closed) {
        zap_io_file_closed_fail();
    }
}

/* Refill the read buffer when drained. Returns the byte count now available
 * (0 at EOF) or a negative errno. EOF is not latched, so a later call retries. */
static int32_t zap_io_file_fill(zap_io_file *f) {
    if (f->pos < f->fill) {
        return f->fill - f->pos;
    }
    ssize_t got;
    do {
        got = read((int)f->fd, f->buf, ZAP_IO_RBUF);
    } while (got < 0 && errno == EINTR);
    if (got < 0) {
        return (int32_t)-errno;
    }
    f->pos = 0;
    f->fill = (int32_t)got;
    return f->fill;
}

/* Next raw byte: 0..255, -1 at EOF, or -2 with *err set to the errno. */
static int zap_io_file_getc(zap_io_file *f, int *err) {
    int32_t avail = zap_io_file_fill(f);
    if (avail < 0) {
        *err = -avail;
        return -2;
    }
    if (avail == 0) {
        return -1;
    }
    return (unsigned char)f->buf[f->pos++];
}

/* Discard any buffered read-ahead, rewinding the descriptor so the kernel
 * offset matches the logical read position (needed before a write on an
 * update-mode file, and after a seek). */
static void zap_io_file_drop_buffer(zap_io_file *f) {
    int32_t unread = f->fill - f->pos;
    if (unread > 0 && !(f->flags & ZAP_FILE_APPEND)) {
        lseek((int)f->fd, -(off_t)unread, SEEK_CUR);
    }
    f->fill = 0;
    f->pos = 0;
}

/* Decode one code point from the stream per `enc`/`errs`. Returns 1 with *cp
 * set, 0 at EOF, or -1 with *error set (>0 errno, or -1 for a decode fault that
 * must surface as UnicodeDecodeError under the strict policy). */
static int zap_io_file_decode(zap_io_file *f, int32_t *cp, int *error) {
    for (;;) {
        int err = 0;
        int b = zap_io_file_getc(f, &err);
        if (b == -2) {
            *error = err;
            return -1;
        }
        if (b == -1) {
            return 0;
        }
        if (f->enc == ZAP_ENC_LATIN1) {
            *cp = (int32_t)b;
            return 1;
        }
        if (b < 0x80) {
            *cp = (int32_t)b;
            return 1;
        }
        if (f->enc == ZAP_ENC_ASCII) {
            if (f->errs == ZAP_ERRS_STRICT) {
                *error = -1;
                return -1;
            }
            if (f->errs == ZAP_ERRS_REPLACE) {
                *cp = 0xFFFD;
                return 1;
            }
            continue; /* ignore: drop and decode the next byte */
        }
        /* utf-8 multibyte */
        int len;
        int32_t acc, lo;
        if ((b & 0xE0) == 0xC0) {
            len = 1;
            acc = b & 0x1F;
            lo = 0x80;
        } else if ((b & 0xF0) == 0xE0) {
            len = 2;
            acc = b & 0x0F;
            lo = 0x800;
        } else if ((b & 0xF8) == 0xF0) {
            len = 3;
            acc = b & 0x07;
            lo = 0x10000;
        } else {
            len = -1;
            acc = 0;
            lo = 0;
        }
        int bad = (len < 0);
        for (int i = 0; !bad && i < len; i++) {
            int cb = zap_io_file_getc(f, &err);
            if (cb == -2) {
                *error = err;
                return -1;
            }
            if (cb == -1 || (cb & 0xC0) != 0x80) {
                bad = 1;
                break;
            }
            acc = (acc << 6) | (int32_t)(cb & 0x3F);
        }
        if (!bad && (acc < lo || acc > 0x10FFFF || (acc >= 0xD800 && acc <= 0xDFFF))) {
            bad = 1;
        }
        if (bad) {
            if (f->errs == ZAP_ERRS_STRICT) {
                *error = -1;
                return -1;
            }
            if (f->errs == ZAP_ERRS_REPLACE) {
                *cp = 0xFFFD;
                return 1;
            }
            continue; /* ignore */
        }
        *cp = acc;
        return 1;
    }
}

/* Append one code point to a growable native buffer as UTF-8. */
static int zap_io_file_put_cp(char **out, size_t *cap, size_t *len, int32_t cp) {
    char enc[4];
    int n;
    if (cp < 0x80) {
        enc[0] = (char)cp;
        n = 1;
    } else if (cp < 0x800) {
        enc[0] = (char)(0xC0 | (cp >> 6));
        enc[1] = (char)(0x80 | (cp & 0x3F));
        n = 2;
    } else if (cp < 0x10000) {
        enc[0] = (char)(0xE0 | (cp >> 12));
        enc[1] = (char)(0x80 | ((cp >> 6) & 0x3F));
        enc[2] = (char)(0x80 | (cp & 0x3F));
        n = 3;
    } else {
        enc[0] = (char)(0xF0 | (cp >> 18));
        enc[1] = (char)(0x80 | ((cp >> 12) & 0x3F));
        enc[2] = (char)(0x80 | ((cp >> 6) & 0x3F));
        enc[3] = (char)(0x80 | (cp & 0x3F));
        n = 4;
    }
    if (*len + (size_t)n > *cap) {
        size_t next = *cap < 128 ? 128 : *cap * 2;
        if (next < *len + (size_t)n) {
            next = *len + (size_t)n;
        }
        char *g = (char *)realloc(*out, next);
        if (!g) {
            return ENOMEM;
        }
        *out = g;
        *cap = next;
    }
    memcpy(*out + *len, enc, (size_t)n);
    *len += (size_t)n;
    return 0;
}

/* Shared text read: up to `limit` code points (<0 = to EOF); `line` stops after
 * the first LF (post-translation). Returns a validated `str`. */
static void *zap_io_file_text_read(zap_io_file *f, int64_t limit, int line) {
    char *out = NULL;
    size_t cap = 0, len = 0;
    int64_t chars = 0;
    int error = 0;
    for (;;) {
        if (limit >= 0 && chars >= limit) {
            break;
        }
        int32_t cp;
        int st = zap_io_file_decode(f, &cp, &error);
        if (st <= 0) {
            break;
        }
        if (f->nlmode == ZAP_NL_UNIVERSAL) {
            if (f->swallow_lf) {
                f->swallow_lf = 0;
                if (cp == '\n') {
                    continue;
                }
            }
            if (cp == '\r') {
                cp = '\n';
                f->swallow_lf = 1;
            }
        }
        error = zap_io_file_put_cp(&out, &cap, &len, cp);
        if (error) {
            break;
        }
        chars++;
        if (line && cp == '\n') {
            break;
        }
    }
    if (error) {
        free(out);
        if (error == -1) {
            const char *m = "invalid bytes for the file encoding";
            zap_panic_typed(ZAP_EXC_UNICODE_DECODE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        }
        zap_sys_fail_errno("io.read", error);
        return NULL;
    }
    void *s = zap_str_new(out ? out : "", (int64_t)len);
    free(out);
    return s;
}

/* Shared binary read: up to `limit` bytes (<0 = to EOF). Returns raw bytes. */
static void *zap_io_file_bin_read(zap_io_file *f, int64_t limit) {
    char *out = NULL;
    size_t cap = 0, len = 0;
    int error = 0;
    while (limit < 0 || (int64_t)len < limit) {
        int32_t avail = zap_io_file_fill(f);
        if (avail < 0) {
            error = -avail;
            break;
        }
        if (avail == 0) {
            break;
        }
        size_t take = (size_t)avail;
        if (limit >= 0 && take > (size_t)limit - len) {
            take = (size_t)limit - len;
        }
        if (len + take > cap) {
            size_t next = cap < 128 ? 128 : cap * 2;
            if (next < len + take) {
                next = len + take;
            }
            char *g = (char *)realloc(out, next);
            if (!g) {
                error = ENOMEM;
                break;
            }
            out = g;
            cap = next;
        }
        memcpy(out + len, f->buf + f->pos, take);
        len += take;
        f->pos += (int32_t)take;
    }
    if (error) {
        free(out);
        zap_sys_fail_errno("io.read", error);
        return NULL;
    }
    void *b = zap_str_new(out ? out : "", (int64_t)len);
    free(out);
    return b;
}

/* Map the encoding / errors / newline option strings to their internal codes,
 * shared by the file-object open path and fs.read_text (#2433). A NULL argument,
 * the empty string, or the newline sentinel selects the default. */
static int zap_io_parse_enc(void *encoding_, const char *op) {
    if (!encoding_) {
        return ZAP_ENC_UTF8;
    }
    const char *e = zap_sys_cstr((const ZapStr *)encoding_, op);
    if (*e == '\0' || strcmp(e, "utf-8") == 0 || strcmp(e, "utf8") == 0 ||
        strcmp(e, "UTF-8") == 0) {
        return ZAP_ENC_UTF8;
    }
    if (strcmp(e, "ascii") == 0 || strcmp(e, "us-ascii") == 0) {
        return ZAP_ENC_ASCII;
    }
    if (strcmp(e, "latin-1") == 0 || strcmp(e, "latin1") == 0 ||
        strcmp(e, "iso-8859-1") == 0 || strcmp(e, "L1") == 0) {
        return ZAP_ENC_LATIN1;
    }
    zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op,
                       "unsupported encoding (want utf-8, ascii or latin-1)");
    return ZAP_ENC_UTF8; /* unreachable */
}

static int zap_io_parse_errs(void *errors_, const char *op) {
    if (!errors_) {
        return ZAP_ERRS_STRICT;
    }
    const char *er = zap_sys_cstr((const ZapStr *)errors_, op);
    if (*er == '\0' || strcmp(er, "strict") == 0) {
        return ZAP_ERRS_STRICT;
    }
    if (strcmp(er, "replace") == 0) {
        return ZAP_ERRS_REPLACE;
    }
    if (strcmp(er, "ignore") == 0) {
        return ZAP_ERRS_IGNORE;
    }
    zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op,
                       "unsupported errors policy (want strict, replace or ignore)");
    return ZAP_ERRS_STRICT; /* unreachable */
}

static int zap_io_parse_nlmode(void *newline_, const char *op) {
    if (!newline_) {
        return ZAP_NL_UNIVERSAL;
    }
    const char *nl = zap_sys_cstr((const ZapStr *)newline_, op);
    if (strcmp(nl, "__zap_newline_default__") == 0) {
        return ZAP_NL_UNIVERSAL; /* newline=None (the prelude default) */
    }
    if (strcmp(nl, "") == 0) {
        return ZAP_NL_NONE;
    }
    if (strcmp(nl, "\n") == 0) {
        return ZAP_NL_LF;
    }
    if (strcmp(nl, "\r\n") == 0) {
        return ZAP_NL_CRLF;
    }
    if (strcmp(nl, "\r") == 0) {
        return ZAP_NL_CR;
    }
    zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op,
                       "illegal newline value (want None, empty, LF, CRLF or CR)");
    return ZAP_NL_UNIVERSAL; /* unreachable */
}

/* io._file_open(path, fd, mode, buffering, encoding, errors, newline, closefd)
 * -> handle (#1791, #1793). `fd < 0` opens `path`; `fd >= 0` wraps that open
 * descriptor instead (open(fd, ...), CPython's integer `file` form), in which
 * case `closefd` false leaves the descriptor open on close_. `mode` follows
 * CPython: exactly one of r / w / a / x, optional '+', optional 'b' or 't'; 'x'
 * creates exclusively (FileExistsError when the path exists). `buffering` is
 * validated like CPython (0 is binary-only) — every value is honoured because
 * writes are write-through. encoding / errors / newline are str ("" / the
 * newline sentinel select the defaults). */
void *zap_io_file_open(void *path_, int64_t fd_in, void *mode_, int64_t buffering,
                       void *encoding_, void *errors_, void *newline_, int64_t closefd) {
    const char *mode = zap_sys_cstr((const ZapStr *)mode_, "open");
    ZapOpenMode m = zap_io_parse_mode(mode, "open");
    int fflags = 0;
    if (m.binary) {
        fflags |= ZAP_FILE_BINARY;
    }
    if (m.plus) {
        fflags |= ZAP_FILE_READ | ZAP_FILE_WRITE;
    } else {
        fflags |= m.base == 'r' ? ZAP_FILE_READ : ZAP_FILE_WRITE;
    }
    if (m.base == 'a') {
        fflags |= ZAP_FILE_APPEND;
    }
    if (buffering == 0 && !m.binary) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "open", "can't have unbuffered text I/O");
    }
    if (fd_in < 0 && !closefd) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "open", "Cannot use closefd=False with file name");
    }
    if (!closefd) {
        fflags |= ZAP_FILE_NOCLOSE;
    }
    int enc = zap_io_parse_enc(encoding_, "open");
    int errs = zap_io_parse_errs(errors_, "open");
    int nlmode = zap_io_parse_nlmode(newline_, "open");
    const char *path = NULL;
    int fd;
    if (fd_in >= 0) {
        if (fd_in > INT_MAX) {
            zap_sys_fail_errno("open", EBADF);
        }
        fd = (int)fd_in;
        struct stat fst;
        if (fstat(fd, &fst) != 0) {
            zap_sys_fail_errno("open", errno);
        }
    } else {
        path = zap_sys_cstr((const ZapStr *)path_, "open");
        /* #2018: a new file is 0666 reduced by the umask; #1794: close-on-exec so
         * a child process never inherits the descriptor. */
        fd = open(path, zap_io_mode_oflags(m) | ZAP_O_BINARY | ZAP_O_CLOEXEC, 0666);
        if (fd < 0) {
            zap_sys_fail_path("open", errno, path);
        }
    }
    /* #1794: opening a directory raises IsADirectoryError from open, not at the
     * first read. */
    struct stat st;
    if (fstat(fd, &st) == 0 && S_ISDIR(st.st_mode)) {
        if (fd_in < 0) {
            close(fd);
        }
        zap_sys_fail_errno_paths("open", EISDIR, path, NULL);
    }
    /* #1794: a / a+ start positioned at end of file for reads. O_APPEND already
     * forces writes to the end on every platform; a wrapped descriptor is moved
     * to its end too (it may lack O_APPEND), as CPython's FileIO does. */
    if ((fflags & ZAP_FILE_APPEND) && ((fflags & ZAP_FILE_READ) || fd_in >= 0)) {
        lseek(fd, 0, SEEK_END);
    }
    ZapStr *h = zap_io_file_alloc();
    zap_io_file *f = (zap_io_file *)(void *)h->data;
    f->fd = fd;
    f->flags = fflags;
    f->closed = 0;
    f->enc = (int32_t)enc;
    f->errs = (int32_t)errs;
    f->nlmode = (int32_t)nlmode;
    f->fill = 0;
    f->pos = 0;
    f->swallow_lf = 0;
    return h;
}

/* Wrap an already-open read+write fd in a file handle (#2434). Used by the temp
 * file constructors, whose fd comes from mkstemp (O_RDWR). `binary` selects the
 * raw-bytes surface; text wrapping uses the utf-8 / strict / universal defaults. */
void *zap_io_file_wrap_fd(int64_t fd, int64_t binary) {
    ZapStr *h = zap_io_file_alloc();
    zap_io_file *f = (zap_io_file *)(void *)h->data;
    f->fd = fd;
    f->flags = ZAP_FILE_READ | ZAP_FILE_WRITE | (binary ? ZAP_FILE_BINARY : 0);
    f->closed = 0;
    f->enc = ZAP_ENC_UTF8;
    f->errs = ZAP_ERRS_STRICT;
    f->nlmode = ZAP_NL_UNIVERSAL;
    f->fill = 0;
    f->pos = 0;
    f->swallow_lf = 0;
    return h;
}

void *zap_io_file_read(void *h_, int64_t size) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    if (!(f->flags & ZAP_FILE_READ)) {
        zap_io_file_unsupported("not open for reading");
    }
    if (f->flags & ZAP_FILE_BINARY) {
        zap_io_file_unsupported("binary file: use read_bytes");
    }
    return zap_io_file_text_read(f, size < 0 ? -1 : size, 0);
}

void *zap_io_file_readline(void *h_, int64_t size) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    if (!(f->flags & ZAP_FILE_READ)) {
        zap_io_file_unsupported("not open for reading");
    }
    if (f->flags & ZAP_FILE_BINARY) {
        zap_io_file_unsupported("binary file: use read_bytes");
    }
    return zap_io_file_text_read(f, size < 0 ? -1 : size, 1);
}

void *zap_io_file_read_bytes(void *h_, int64_t size) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    if (!(f->flags & ZAP_FILE_READ)) {
        zap_io_file_unsupported("not open for reading");
    }
    if (!(f->flags & ZAP_FILE_BINARY)) {
        zap_io_file_unsupported("text file: use read");
    }
    return zap_io_file_bin_read(f, size < 0 ? -1 : size);
}

/* Reposition for a write on an update-mode file, then write every byte. */
static void zap_io_file_write_raw(zap_io_file *f, const char *data, size_t n) {
    zap_io_file_drop_buffer(f);
    if (n == 0) {
        return;
    }
    if (f->fd < 0 || f->fd > INT_MAX) {
        zap_sys_fail_errno("io.write", EBADF);
    }
    int error = zap_write_all((int)f->fd, data, n);
    if (error) {
        zap_sys_fail_errno("io.write", error);
    }
}

/* Count the code points in a validated utf-8 str (its byte lead count). */
static int64_t zap_io_file_count_cp(const char *s, int64_t n) {
    int64_t c = 0;
    for (int64_t i = 0; i < n; i++) {
        if (((unsigned char)s[i] & 0xC0) != 0x80) {
            c++;
        }
    }
    return c;
}

int64_t zap_io_file_write(void *h_, void *data_) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    if (!(f->flags & ZAP_FILE_WRITE)) {
        zap_io_file_unsupported("not open for writing");
    }
    if (f->flags & ZAP_FILE_BINARY) {
        zap_io_file_unsupported("binary file: use write_bytes");
    }
    ZapStr *s = (ZapStr *)data_;
    int64_t chars = zap_io_file_count_cp(s->data, s->len);
    /* Translate '\n' per the newline policy. UNIVERSAL / NONE / LF write '\n'
     * verbatim (deterministic across platforms, a documented divergence from
     * CPython's os.linesep on Windows); CRLF / CR expand it. */
    if ((f->nlmode == ZAP_NL_CRLF || f->nlmode == ZAP_NL_CR) && s->len > 0) {
        const char *rep = f->nlmode == ZAP_NL_CRLF ? "\r\n" : "\r";
        size_t replen = strlen(rep);
        char *out = NULL;
        size_t cap = 0, len = 0;
        int error = 0;
        for (int64_t i = 0; i < s->len; i++) {
            const char *seg = &s->data[i];
            size_t seglen = 1;
            if (s->data[i] == '\n') {
                seg = rep;
                seglen = replen;
            }
            if (len + seglen > cap) {
                size_t next = cap < 128 ? 128 : cap * 2;
                if (next < len + seglen) {
                    next = len + seglen;
                }
                char *g = (char *)realloc(out, next);
                if (!g) {
                    error = ENOMEM;
                    break;
                }
                out = g;
                cap = next;
            }
            memcpy(out + len, seg, seglen);
            len += seglen;
        }
        if (error) {
            free(out);
            zap_sys_oom("io.write");
        }
        zap_io_file_write_raw(f, out ? out : "", len);
        free(out);
    } else {
        zap_io_file_write_raw(f, s->data, (size_t)s->len);
    }
    return chars;
}

int64_t zap_io_file_write_bytes(void *h_, void *data_) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    if (!(f->flags & ZAP_FILE_WRITE)) {
        zap_io_file_unsupported("not open for writing");
    }
    if (!(f->flags & ZAP_FILE_BINARY)) {
        zap_io_file_unsupported("text file: use write");
    }
    ZapStr *s = (ZapStr *)data_;
    zap_io_file_write_raw(f, s->data, (size_t)s->len);
    return s->len;
}

/* #1792: whence is io.SEEK_SET (0) / SEEK_CUR (1) / SEEK_END (2); anything
 * else is a ValueError, and an absolute (SEEK_SET) seek to a negative position
 * is a ValueError ("negative seek position"), both as in CPython. A relative
 * seek before the start of the file fails in lseek with EINVAL -> OSError, and
 * seeking a pipe / terminal fails with ESPIPE -> OSError. Seeking past the end
 * is allowed; a later write there leaves a zero-filled gap. */
int64_t zap_io_file_seek(void *h_, int64_t offset, int64_t whence) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    if (whence < 0 || whence > 2) {
        char m[96];
        snprintf(m, sizeof m, "invalid whence (%lld, should be 0, 1 or 2)", (long long)whence);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (whence == 0 && offset < 0) {
        char m[64];
        snprintf(m, sizeof m, "negative seek position %lld", (long long)offset);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int w = whence == 1 ? SEEK_CUR : (whence == 2 ? SEEK_END : SEEK_SET);
    /* A pending SEEK_CUR must account for the buffered read-ahead that has not
     * been handed to the caller yet. */
    if (w == SEEK_CUR) {
        int32_t unread = f->fill - f->pos;
        offset -= unread;
    }
    off_t p = lseek((int)f->fd, (off_t)offset, w);
    if (p < 0) {
        zap_sys_fail_errno("io.seek", errno);
    }
    f->fill = 0;
    f->pos = 0;
    f->swallow_lf = 0;
    return (int64_t)p;
}

int64_t zap_io_file_tell(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    off_t p = lseek((int)f->fd, 0, SEEK_CUR);
    if (p < 0) {
        zap_sys_fail_errno("io.tell", errno);
    }
    int32_t unread = f->fill - f->pos;
    return (int64_t)p - unread;
}

/* File.truncate(size=None) (#1792). Resize the file to `size` bytes, or to
 * the current position when `at_pos` is set (size=None). A negative size fails
 * in ftruncate with EINVAL -> OSError, as in CPython. The stream position is
 * unchanged,
 * as in CPython; buffered read-ahead is discarded (it may describe bytes that no
 * longer exist) and the descriptor is repositioned to the logical offset.
 * Writes are write-through, so nothing is pending. Needs a writable file. */
int64_t zap_io_file_truncate(void *h_, int64_t size, int64_t at_pos) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    if (!(f->flags & ZAP_FILE_WRITE)) {
        zap_io_file_unsupported("File not open for writing");
    }
    off_t raw = lseek((int)f->fd, 0, SEEK_CUR);
    if (raw < 0) {
        zap_sys_fail_errno("io.truncate", errno);
    }
    off_t logical = raw - (off_t)(f->fill - f->pos);
    if (at_pos) {
        size = (int64_t)logical;
    } else if (size < 0) {
        zap_sys_fail_errno("io.truncate", EINVAL);
    }
#if defined(ZAP_PLATFORM_WINDOWS)
    int rc = _chsize_s((int)f->fd, size);
    if (rc != 0) {
        zap_sys_fail_errno("io.truncate", rc);
    }
#else
    if (ftruncate((int)f->fd, (off_t)size) != 0) {
        zap_sys_fail_errno("io.truncate", errno);
    }
#endif
    f->fill = 0;
    f->pos = 0;
    if (lseek((int)f->fd, logical, SEEK_SET) < 0) {
        zap_sys_fail_errno("io.truncate", errno);
    }
    return size;
}

/* File.seekable() / readable() / writable() (#1792). A closed file raises
 * ValueError (CPython). seekable asks the descriptor: a pipe, FIFO, socket or
 * terminal is not seekable. */
int64_t zap_io_file_seekable(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    return lseek((int)f->fd, 0, SEEK_CUR) < 0 ? 0 : 1;
}

int64_t zap_io_file_readable(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    return (f->flags & ZAP_FILE_READ) ? 1 : 0;
}

int64_t zap_io_file_writable(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    return (f->flags & ZAP_FILE_WRITE) ? 1 : 0;
}

void zap_io_file_flush(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    /* Writes are write-through, so there is nothing buffered to drain. */
}

void zap_io_file_close(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    if (f->closed) {
        return;
    }
    f->closed = 1;
    if (f->flags & ZAP_FILE_NOCLOSE) {
        return; /* open(fd, closefd=False): the descriptor stays with its owner */
    }
    if (close((int)f->fd) != 0) {
        zap_sys_fail_errno("io.close", errno);
    }
}

/* File.__enter__ check (#1800): entering `with` on a closed file raises
 * ValueError, as CPython's IOBase.__enter__ does. */
void zap_io_file_check_enter(void *h_) {
    zap_io_file_check_open(zap_io_file_of(h_));
}

int64_t zap_io_file_closed(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    return f->closed ? 1 : 0;
}

int64_t zap_io_file_fileno(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    zap_io_file_check_open(f);
    return f->fd;
}

int64_t zap_io_file_isatty(void *h_) {
    zap_io_file *f = zap_io_file_of(h_);
    /* Infallible, like CPython's os.isatty: a closed / non-terminal descriptor
     * reads as false rather than raising. */
    return zap_io_isatty(f->fd);
}

/* --- io.StringIO / io.BytesIO (#1809) ---------------------------------------
 *
 * In-memory streams behind the prelude `StringIO` / `BytesIO` objects. The data
 * lives in a malloc'd buffer (never a GC object, so the collector neither
 * traces nor moves it); the handle is a small pointer-free object under its own
 * type descriptor (never evacuated) whose finalizer frees the buffer when the
 * stream is collected without close_. CPython semantics throughout:
 *
 *  - StringIO positions count CODE POINTS (the buffer holds UCS-4), so
 *    seek / tell / read(n) / truncate(n) are character based. `newline`
 *    selects the write translation and the readline terminator exactly as
 *    CPython's StringIO does: None translates "\r\n" / "\r" to "\n" on write;
 *    "" and "\n" do not translate ("" ends a line at "\n", "\r" or "\r\n");
 *    "\r" / "\r\n" translate "\n" on write and end lines at that terminator.
 *    Seeking past the end and writing pads with U+0000. Nonzero cur / end
 *    relative seeks are OSError; a negative absolute seek is ValueError.
 *  - BytesIO positions count bytes; relative seeks may go anywhere >= 0
 *    (clamped at 0); a negative absolute seek is ValueError; writing past the
 *    end pads with zero bytes.
 *  - truncate never extends either stream and leaves the position alone.
 *  - Every operation on a closed stream raises ValueError, except flush on a
 *    closed StringIO (CPython allows it) and the closed() query.
 */
#define ZAP_SIO_NL_NONE 0  /* newline=None                 */
#define ZAP_SIO_NL_EMPTY 1 /* newline=""                   */
#define ZAP_SIO_NL_LF 2    /* newline="\n" (the default)   */
#define ZAP_SIO_NL_CR 3    /* newline="\r"                 */
#define ZAP_SIO_NL_CRLF 4  /* newline="\r\n"               */

typedef struct {
    uint32_t *buf; /* malloc'd code points */
    int64_t len, cap, pos;
    int32_t closed;
    int32_t nl;
} zap_sio;

typedef struct {
    unsigned char *buf; /* malloc'd bytes */
    int64_t len, cap, pos;
    int32_t closed;
    int32_t pad;
} zap_bio;

static const ZapTypeDesc zap_desc_io_sio = {
    (int64_t)(sizeof(int64_t) + sizeof(zap_sio)), ZAP_TD_ATOMIC, 0, NULL, 0, NULL};
static const ZapTypeDesc zap_desc_io_bio = {
    (int64_t)(sizeof(int64_t) + sizeof(zap_bio)), ZAP_TD_ATOMIC, 0, NULL, 0, NULL};

static void zap_sio_finalize(void *obj, void *cd) {
    (void)cd;
    zap_sio *t = (zap_sio *)(void *)((ZapStr *)obj)->data;
    free(t->buf);
    t->buf = NULL;
}

static void zap_bio_finalize(void *obj, void *cd) {
    (void)cd;
    zap_bio *b = (zap_bio *)(void *)((ZapStr *)obj)->data;
    free(b->buf);
    b->buf = NULL;
}

static void zap_mem_closed_fail(void) {
    const char *m = "I/O operation on closed file.";
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
}

static zap_sio *zap_sio_of(void *h_, int check) {
    ZapStr *h = h_;
    if (!h || h->len != (int64_t)sizeof(zap_sio)) {
        zap_sys_fail_typed(ZAP_EXC_TYPE_ERROR, "io.StringIO", "expected a StringIO buffer");
    }
    zap_sio *t = (zap_sio *)(void *)h->data;
    if (check && t->closed) {
        /* CPython's StringIO message has no trailing period (BytesIO's does). */
        const char *m = "I/O operation on closed file";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    return t;
}

static zap_bio *zap_bio_of(void *h_, int check) {
    ZapStr *h = h_;
    if (!h || h->len != (int64_t)sizeof(zap_bio)) {
        zap_sys_fail_typed(ZAP_EXC_TYPE_ERROR, "io.BytesIO", "expected a BytesIO buffer");
    }
    zap_bio *b = (zap_bio *)(void *)h->data;
    if (check && b->closed) {
        zap_mem_closed_fail();
    }
    return b;
}

static void zap_sio_reserve(zap_sio *t, int64_t need) {
    if (need <= t->cap) {
        return;
    }
    int64_t cap = t->cap ? t->cap : 16;
    while (cap < need) {
        if (cap > INT64_MAX / 2) {
            zap_sys_oom("io.StringIO");
        }
        cap *= 2;
    }
    uint32_t *nb = (uint32_t *)realloc(t->buf, (size_t)cap * sizeof(uint32_t));
    if (!nb) {
        zap_sys_oom("io.StringIO");
    }
    t->buf = nb;
    t->cap = cap;
}

static void zap_bio_reserve(zap_bio *b, int64_t need) {
    if (need <= b->cap) {
        return;
    }
    int64_t cap = b->cap ? b->cap : 64;
    while (cap < need) {
        if (cap > INT64_MAX / 2) {
            zap_sys_oom("io.BytesIO");
        }
        cap *= 2;
    }
    unsigned char *nb = (unsigned char *)realloc(b->buf, (size_t)cap);
    if (!nb) {
        zap_sys_oom("io.BytesIO");
    }
    b->buf = nb;
    b->cap = cap;
}

/* Decode the next code point of a validated UTF-8 str. */
static uint32_t zap_sio_next_cp(const unsigned char *s, int64_t n, int64_t *i) {
    unsigned char c = s[*i];
    if (c < 0x80) {
        *i += 1;
        return c;
    }
    int extra = c >= 0xF0 ? 3 : (c >= 0xE0 ? 2 : 1);
    uint32_t cp = c & (0x3F >> extra);
    int64_t k = *i + 1;
    for (int e = 0; e < extra && k < n; e++, k++) {
        cp = (cp << 6) | (s[k] & 0x3F);
    }
    *i = k;
    return cp;
}

/* Encode code points [from, to) as a UTF-8 str. */
static void *zap_sio_encode(const zap_sio *t, int64_t from, int64_t to) {
    if (to <= from) {
        return zap_str_new("", 0);
    }
    size_t cap = (size_t)(to - from) * 4;
    char *out = (char *)malloc(cap);
    if (!out) {
        zap_sys_oom("io.StringIO");
    }
    size_t n = 0;
    for (int64_t i = from; i < to; i++) {
        uint32_t cp = t->buf[i];
        if (cp < 0x80) {
            out[n++] = (char)cp;
        } else if (cp < 0x800) {
            out[n++] = (char)(0xC0 | (cp >> 6));
            out[n++] = (char)(0x80 | (cp & 0x3F));
        } else if (cp < 0x10000) {
            out[n++] = (char)(0xE0 | (cp >> 12));
            out[n++] = (char)(0x80 | ((cp >> 6) & 0x3F));
            out[n++] = (char)(0x80 | (cp & 0x3F));
        } else {
            out[n++] = (char)(0xF0 | (cp >> 18));
            out[n++] = (char)(0x80 | ((cp >> 12) & 0x3F));
            out[n++] = (char)(0x80 | ((cp >> 6) & 0x3F));
            out[n++] = (char)(0x80 | (cp & 0x3F));
        }
    }
    void *r = zap_str_new(out, (int64_t)n);
    free(out);
    return r;
}

/* Write `cps` (already translated) at the position, padding a gap with U+0000. */
static void zap_sio_put(zap_sio *t, const uint32_t *cps, int64_t n) {
    int64_t end = t->pos + n;
    zap_sio_reserve(t, end > t->len ? end : t->len);
    if (t->pos > t->len) {
        memset(t->buf + t->len, 0, (size_t)(t->pos - t->len) * sizeof(uint32_t));
        t->len = t->pos;
    }
    if (n > 0) {
        memcpy(t->buf + t->pos, cps, (size_t)n * sizeof(uint32_t));
    }
    t->pos = end;
    if (end > t->len) {
        t->len = end;
    }
}

/* Translate per the newline mode and write. Returns the INPUT character count
 * (CPython's StringIO.write return value). */
static int64_t zap_sio_write_text(zap_sio *t, const ZapStr *s) {
    const unsigned char *d = (const unsigned char *)s->data;
    int64_t n = s->len;
    uint32_t *tmp = (uint32_t *)malloc((size_t)(n * 2 + 1) * sizeof(uint32_t));
    if (!tmp) {
        zap_sys_oom("io.StringIO");
    }
    int64_t count = 0, m = 0, i = 0;
    while (i < n) {
        uint32_t cp = zap_sio_next_cp(d, n, &i);
        count++;
        if (t->nl == ZAP_SIO_NL_NONE && cp == '\r') {
            tmp[m++] = '\n';
            if (i < n && d[i] == '\n') {
                i++;
                count++;
            }
        } else if (t->nl == ZAP_SIO_NL_CR && cp == '\n') {
            tmp[m++] = '\r';
        } else if (t->nl == ZAP_SIO_NL_CRLF && cp == '\n') {
            tmp[m++] = '\r';
            tmp[m++] = '\n';
        } else {
            tmp[m++] = cp;
        }
    }
    zap_sio_put(t, tmp, m);
    free(tmp);
    return count;
}

/* io.StringIO(initial_value, newline) -> handle. `newline` is the sentinel
 * "__zap_newline_default__" for None, else "", "\n", "\r" or "\r\n". The
 * initial value is written as if by write() and the position reset to 0. */
void *zap_io_sio_new(void *initial_, void *newline_) {
    const ZapStr *nl = (const ZapStr *)newline_;
    int mode;
    if (nl->len == 23 && memcmp(nl->data, "__zap_newline_default__", 23) == 0) {
        mode = ZAP_SIO_NL_NONE;
    } else if (nl->len == 0) {
        mode = ZAP_SIO_NL_EMPTY;
    } else if (nl->len == 1 && nl->data[0] == '\n') {
        mode = ZAP_SIO_NL_LF;
    } else if (nl->len == 1 && nl->data[0] == '\r') {
        mode = ZAP_SIO_NL_CR;
    } else if (nl->len == 2 && nl->data[0] == '\r' && nl->data[1] == '\n') {
        mode = ZAP_SIO_NL_CRLF;
    } else {
        char m[96];
        snprintf(m, sizeof m, "illegal newline value: '%.32s'", nl->data);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        return NULL;
    }
    ZapStr *h = (ZapStr *)zap_obj(&zap_desc_io_sio);
    h->len = (int64_t)sizeof(zap_sio);
    zap_sio *t = (zap_sio *)(void *)h->data;
    memset(t, 0, sizeof *t);
    t->nl = mode;
    zap_gc_register_finalizer(h, zap_sio_finalize, NULL);
    zap_sio_write_text(t, (const ZapStr *)initial_);
    t->pos = 0;
    return h;
}

void *zap_io_sio_read(void *h_, int64_t size) {
    zap_sio *t = zap_sio_of(h_, 1);
    int64_t from = t->pos < t->len ? t->pos : t->len;
    int64_t to = size < 0 || size > t->len - from ? t->len : from + size;
    if (t->pos < t->len) {
        t->pos = to;
    }
    return zap_sio_encode(t, from, to);
}

void *zap_io_sio_readline(void *h_, int64_t size) {
    zap_sio *t = zap_sio_of(h_, 1);
    if (t->pos >= t->len) {
        return zap_str_new("", 0);
    }
    int64_t from = t->pos, limit = size < 0 ? t->len : from + size;
    if (limit > t->len) {
        limit = t->len;
    }
    int64_t i = from;
    while (i < limit) {
        uint32_t c = t->buf[i++];
        if (t->nl == ZAP_SIO_NL_EMPTY) {
            if (c == '\n') {
                break;
            }
            if (c == '\r') {
                if (i < limit && t->buf[i] == '\n') {
                    i++;
                }
                break;
            }
        } else if (t->nl == ZAP_SIO_NL_CR) {
            if (c == '\r') {
                break;
            }
        } else if (t->nl == ZAP_SIO_NL_CRLF) {
            if (c == '\r' && i < limit && t->buf[i] == '\n') {
                i++;
                break;
            }
        } else if (c == '\n') {
            break;
        }
    }
    t->pos = i;
    return zap_sio_encode(t, from, i);
}

int64_t zap_io_sio_write(void *h_, void *data_) {
    zap_sio *t = zap_sio_of(h_, 1);
    return zap_sio_write_text(t, (const ZapStr *)data_);
}

int64_t zap_io_sio_seek(void *h_, int64_t pos, int64_t whence) {
    zap_sio *t = zap_sio_of(h_, 1);
    char m[96];
    if (whence < 0 || whence > 2) {
        snprintf(m, sizeof m, "Invalid whence (%lld, should be 0, 1 or 2)", (long long)whence);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (whence == 0 && pos < 0) {
        snprintf(m, sizeof m, "Negative seek position %lld", (long long)pos);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (whence != 0 && pos != 0) {
        snprintf(m, sizeof m, "Can't do nonzero %s-relative seeks", whence == 1 ? "cur" : "end");
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "io.StringIO", m);
    }
    if (whence == 0) {
        t->pos = pos;
    } else if (whence == 2) {
        t->pos = t->len;
    }
    return t->pos;
}

int64_t zap_io_sio_tell(void *h_) {
    return zap_sio_of(h_, 1)->pos;
}

int64_t zap_io_sio_truncate(void *h_, int64_t size, int64_t at_pos) {
    zap_sio *t = zap_sio_of(h_, 1);
    if (at_pos) {
        size = t->pos;
    } else if (size < 0) {
        char m[64];
        snprintf(m, sizeof m, "Negative size value %lld", (long long)size);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (size < t->len) {
        t->len = size;
    }
    return size;
}

void *zap_io_sio_getvalue(void *h_) {
    zap_sio *t = zap_sio_of(h_, 1);
    return zap_sio_encode(t, 0, t->len);
}

void zap_io_sio_close(void *h_) {
    zap_sio *t = zap_sio_of(h_, 0);
    t->closed = 1;
    free(t->buf);
    t->buf = NULL;
    t->len = t->cap = 0;
}

void zap_io_sio_check(void *h_) {
    (void)zap_sio_of(h_, 1);
}

int64_t zap_io_sio_closed(void *h_) {
    return zap_sio_of(h_, 0)->closed ? 1 : 0;
}

/* io.BytesIO(initial_bytes) -> handle, positioned at 0. */
void *zap_io_bio_new(void *initial_) {
    const ZapStr *init = (const ZapStr *)initial_;
    ZapStr *h = (ZapStr *)zap_obj(&zap_desc_io_bio);
    h->len = (int64_t)sizeof(zap_bio);
    zap_bio *b = (zap_bio *)(void *)h->data;
    memset(b, 0, sizeof *b);
    zap_gc_register_finalizer(h, zap_bio_finalize, NULL);
    if (init->len > 0) {
        zap_bio_reserve(b, init->len);
        memcpy(b->buf, init->data, (size_t)init->len);
        b->len = init->len;
    }
    return h;
}

void *zap_io_bio_read(void *h_, int64_t size) {
    zap_bio *b = zap_bio_of(h_, 1);
    if (b->pos >= b->len) {
        return zap_str_new("", 0);
    }
    int64_t from = b->pos;
    int64_t to = size < 0 || size > b->len - from ? b->len : from + size;
    b->pos = to;
    return zap_str_new((const char *)b->buf + from, to - from);
}

void *zap_io_bio_readline(void *h_, int64_t size) {
    zap_bio *b = zap_bio_of(h_, 1);
    if (b->pos >= b->len) {
        return zap_str_new("", 0);
    }
    int64_t from = b->pos, limit = size < 0 ? b->len : from + size;
    if (limit > b->len) {
        limit = b->len;
    }
    int64_t i = from;
    while (i < limit) {
        if (b->buf[i++] == '\n') {
            break;
        }
    }
    b->pos = i;
    return zap_str_new((const char *)b->buf + from, i - from);
}

int64_t zap_io_bio_write(void *h_, void *data_) {
    zap_bio *b = zap_bio_of(h_, 1);
    const ZapStr *d = (const ZapStr *)data_;
    if (d->len == 0) {
        return 0;
    }
    int64_t end = b->pos + d->len;
    zap_bio_reserve(b, end > b->len ? end : b->len);
    if (b->pos > b->len) {
        memset(b->buf + b->len, 0, (size_t)(b->pos - b->len));
    }
    memcpy(b->buf + b->pos, d->data, (size_t)d->len);
    b->pos = end;
    if (end > b->len) {
        b->len = end;
    }
    return d->len;
}

int64_t zap_io_bio_seek(void *h_, int64_t pos, int64_t whence) {
    zap_bio *b = zap_bio_of(h_, 1);
    char m[96];
    if (whence < 0 || whence > 2) {
        snprintf(m, sizeof m, "invalid whence (%lld, should be 0, 1 or 2)", (long long)whence);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (whence == 0 && pos < 0) {
        snprintf(m, sizeof m, "negative seek value %lld", (long long)pos);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t base = whence == 0 ? 0 : (whence == 1 ? b->pos : b->len);
    int64_t np = base + pos;
    b->pos = np < 0 ? 0 : np;
    return b->pos;
}

int64_t zap_io_bio_tell(void *h_) {
    return zap_bio_of(h_, 1)->pos;
}

int64_t zap_io_bio_truncate(void *h_, int64_t size, int64_t at_pos) {
    zap_bio *b = zap_bio_of(h_, 1);
    if (at_pos) {
        size = b->pos;
    } else if (size < 0) {
        char m[64];
        snprintf(m, sizeof m, "negative size value %lld", (long long)size);
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (size < b->len) {
        b->len = size;
    }
    return size;
}

void *zap_io_bio_getvalue(void *h_) {
    zap_bio *b = zap_bio_of(h_, 1);
    return zap_str_new((const char *)(b->buf ? b->buf : (unsigned char *)""), b->len);
}

void zap_io_bio_close(void *h_) {
    zap_bio *b = zap_bio_of(h_, 0);
    b->closed = 1;
    free(b->buf);
    b->buf = NULL;
    b->len = b->cap = 0;
}

void zap_io_bio_check(void *h_) {
    (void)zap_bio_of(h_, 1);
}

int64_t zap_io_bio_closed(void *h_) {
    return zap_bio_of(h_, 0)->closed ? 1 : 0;
}

/* LineReader.read(size) / readline(size) (#1811): the TextReader surface over
 * an io.Reader. read: size < 0 reads to the end; readline: size >= 0 caps the
 * bytes returned. A closed reader raises ValueError. */
void *zap_io_reader_read(void *h_, int64_t size) {
    if (size < 0) {
        return zap_io_readall(h_);
    }
    return zap_io_readn(h_, size);
}

void *zap_io_reader_readline_n(void *h_, int64_t size) {
    if (size < 0) {
        return zap_io_readline(h_);
    }
    zap_io_reader *r = zap_io_reader_open_of(h_);
    if (size == 0) {
        return zap_str_new("", 0);
    }
    if (r->mode == ZAP_IO_MODE_CB) {
        return zap_io_cbreader_readline((zap_io_cbreader *)r->cb);
    }
    return zap_io_read_fd(r, ZAP_READ_LINE, size, 0, "io.readline");
}

/* Decode a whole byte buffer to a validated `str` using the shared io text model
 * (#2433): the `enc` codec, the `errs` policy, and universal-newline translation
 * per `nlmode`. Raises UnicodeDecodeError under the strict policy on invalid
 * input. This is the buffer twin of the handle-streaming decoder, so a text read
 * on the fs surface and on an open File agree byte-for-byte. */
static void *zap_io_decode_buf(const unsigned char *data, int64_t n, int enc,
                               int errs, int nlmode) {
    char *out = NULL;
    size_t cap = 0, len = 0;
    int error = 0;
    int swallow_lf = 0;
    int64_t i = 0;
    while (i < n) {
        int32_t cp;
        unsigned char b = data[i++];
        if (enc == ZAP_ENC_LATIN1) {
            cp = (int32_t)b;
        } else if (b < 0x80) {
            cp = (int32_t)b;
        } else if (enc == ZAP_ENC_ASCII) {
            if (errs == ZAP_ERRS_STRICT) {
                error = -1;
                break;
            }
            if (errs == ZAP_ERRS_IGNORE) {
                continue;
            }
            cp = 0xFFFD; /* replace */
        } else {
            int clen;
            int32_t acc, lo;
            if ((b & 0xE0) == 0xC0) {
                clen = 1;
                acc = b & 0x1F;
                lo = 0x80;
            } else if ((b & 0xF0) == 0xE0) {
                clen = 2;
                acc = b & 0x0F;
                lo = 0x800;
            } else if ((b & 0xF8) == 0xF0) {
                clen = 3;
                acc = b & 0x07;
                lo = 0x10000;
            } else {
                clen = -1;
                acc = 0;
                lo = 0;
            }
            int bad = (clen < 0);
            for (int k = 0; !bad && k < clen; k++) {
                if (i >= n || (data[i] & 0xC0) != 0x80) {
                    bad = 1;
                    break;
                }
                acc = (acc << 6) | (int32_t)(data[i++] & 0x3F);
            }
            if (!bad && (acc < lo || acc > 0x10FFFF || (acc >= 0xD800 && acc <= 0xDFFF))) {
                bad = 1;
            }
            if (bad) {
                if (errs == ZAP_ERRS_STRICT) {
                    error = -1;
                    break;
                }
                if (errs == ZAP_ERRS_IGNORE) {
                    continue;
                }
                cp = 0xFFFD; /* replace */
            } else {
                cp = acc;
            }
        }
        if (nlmode == ZAP_NL_UNIVERSAL) {
            if (swallow_lf) {
                swallow_lf = 0;
                if (cp == '\n') {
                    continue;
                }
            }
            if (cp == '\r') {
                cp = '\n';
                swallow_lf = 1;
            }
        }
        error = zap_io_file_put_cp(&out, &cap, &len, cp);
        if (error) {
            break;
        }
    }
    if (error) {
        free(out);
        if (error == -1) {
            const char *m = "invalid bytes for the text encoding";
            zap_panic_typed(ZAP_EXC_UNICODE_DECODE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        }
        zap_sys_oom("fs.read_file");
    }
    void *s = zap_str_new(out ? out : "", (int64_t)len);
    free(out);
    return s;
}

/* fs.read_file(path, encoding, errors, newline) -> str (#2433): the whole file
 * decoded as text through the shared io decode path. Universal-newline
 * translation (newline=None) by default; the encoding / errors / newline options
 * route to the same model `open()` uses. Invalid input under the strict default
 * raises UnicodeDecodeError (a ValueError, so a pre-existing `except ValueError`
 * from #2033 still catches it). The descriptor is closed before any decode fault
 * is raised, so there is no leak on the error path. */
void *zap_fs_read_text(void *path_, void *encoding_, void *errors_, void *newline_) {
    int enc = zap_io_parse_enc(encoding_, "fs.read_file");
    int errs = zap_io_parse_errs(errors_, "fs.read_file");
    int nlmode = zap_io_parse_nlmode(newline_, "fs.read_file");
    const char *path = zap_sys_cstr((const ZapStr *)path_, "fs.read_file");
    int fd = open(path, O_RDONLY | ZAP_O_BINARY | ZAP_O_CLOEXEC);
    if (fd < 0) {
        zap_sys_fail_path("fs.read_file", errno, path);
    }
    struct stat st;
    if (fstat(fd, &st) == 0 && S_ISDIR(st.st_mode)) {
        close(fd);
        zap_sys_fail_errno_paths("fs.read_file", EISDIR, path, NULL);
    }
    void *raw = zap_read_all_fd(fd);
    int err = errno;
    close(fd);
    if (raw == NULL) {
        zap_sys_fail_path("fs.read_file", err, path);
    }
    const ZapStr *rs = (const ZapStr *)raw;
    return zap_io_decode_buf((const unsigned char *)rs->data, rs->len, enc, errs, nlmode);
}

/* This is process termination, with a best-effort flush before libc handlers.
 * The status 120 identifies an exit-time I/O failure. */
static void zap_sys_exit_finish(int64_t code, ZapStr *message) {
    int failed = zap_output(1, NULL, 1) != 0;
    if (zap_output(2, NULL, 1) != 0) {
        failed = 1;
    }
    if (zap_io_writer_flush_for_exit()) {
        failed = 1;
    }
    if (message) {
        ZapStr *line = zap_str_concat(message, zap_str_new("\n", 1));
        if (zap_output(2, line, 1) != 0) {
            failed = 1;
        }
    }
#if defined(ZAP_PLATFORM_POSIX) && !defined(__APPLE__)
    if (failed) {
        /* libc may retain unwritten stdio bytes and retry them during exit.
         * Keep SIGPIPE blocked on this thread through that final flush. */
        ZapPipeGuard exit_guard;
        (void)zap_pipe_guard_begin(&exit_guard, 1);
    }
#endif
    exit(failed ? 120 : (int)code);
}

void zap_sys_exit(int64_t code) {
    zap_sys_exit_finish(code, NULL);
}

void zap_sys_exit_message(void *message) {
    zap_sys_exit_finish(1, message);
}

/* fs.lines(path) -> list[str]: read the whole file and split into lines with the
 * terminators stripped (`str.splitlines` semantics). A convenience for files
 * that fit in memory; stream larger inputs with io.reader + io.readline. */
void *zap_fs_lines(void *path_) {
    void *content = zap_fs_read_file(path_); /* raises on a bad path */
    return zap_str_splitlines(content);
}

/* --- path matching: fnmatch / glob (#1033, D-0216) ------------------------- */

/* Shell-glob matcher over two byte strings. `*` matches any run (including '/',
 * which is why `glob` applies it per path segment), `?` any single byte,
 * `[seq]` / `[!seq]` a byte class with `a-z` ranges. Recursive with `*`
 * backtracking; patterns are short, so the O(n*m) worst case is fine. */
/* --- fnmatch (#2025): code-point shell-glob matching -----------------------
 *
 * CPython `fnmatch` semantics (fnmatch.translate), case-sensitive like
 * `fnmatchcase`. On Zap's single-separator POSIX model `fnmatch` == `fnmatchcase`
 * on every platform (os.path.normcase is identity), so there is one matcher.
 *   `*`        matches any run of zero or more code points (including '/').
 *   `?`        matches exactly one code point.
 *   `[seq]`    matches one code point in the set; a range `a-z` compares by code
 *              point. `[!seq]` is the only negation; a leading `^` is a literal
 *              member (D-0216). A `]` immediately after `[` or `[!` is a member.
 *              A `-` at the start or end of the set is a literal. An unterminated
 *              `[` (no closing `]`) is a literal `[`.
 *   any other code point matches itself.
 * The WHOLE name must match. Matching is bounded O(ns * ntok) by a two-pointer
 * greedy scan with one star-backtracking point, so a pattern of many stars never
 * backtracks exponentially (the #2025 stall). */

enum { ZAP_FNM_LIT = 0, ZAP_FNM_QUESTION = 1, ZAP_FNM_STAR = 2, ZAP_FNM_CLASS = 3 };

typedef struct {
    int kind;       /* ZAP_FNM_* */
    int neg;        /* CLASS: negated ([!...]) */
    int32_t lit;    /* LIT: the literal code point */
    int64_t cs, ce; /* CLASS: [cs, ce) byte range of the set body in the pattern */
} zap_fnm_tok;

/* Does code point `cp` fall in the class body `p[cs .. ce)` (brackets and any
 * leading '!' already stripped)? Members and range bounds are decoded as code
 * points; a '-' between two members is a range, a '-' at the edge is literal. */
static int zap_fnm_class_has(const char *p, int64_t cs, int64_t ce, int32_t cp) {
    const unsigned char *d = (const unsigned char *)p;
    int64_t k = cs;
    while (k < ce) {
        int wlo = zap_utf8_width(d[k]);
        if (k + wlo > ce) {
            wlo = 1;
        }
        int32_t lo = zap_utf8_decode(d, k, wlo);
        int64_t after = k + wlo;
        if (after < ce && p[after] == '-' && after + 1 < ce) {
            int64_t hstart = after + 1;
            int whi = zap_utf8_width(d[hstart]);
            if (hstart + whi > ce) {
                whi = 1;
            }
            int32_t hi = zap_utf8_decode(d, hstart, whi);
            if (cp >= lo && cp <= hi) {
                return 1;
            }
            k = hstart + whi;
        } else {
            if (cp == lo) {
                return 1;
            }
            k = after;
        }
    }
    return 0;
}

/* Tokenise pattern `p[0 .. np)` into `toks` (capacity >= np + 1). Returns the
 * token count. */
static int64_t zap_fnm_tokenize(const char *p, int64_t np, zap_fnm_tok *toks) {
    const unsigned char *d = (const unsigned char *)p;
    int64_t ntok = 0;
    int64_t i = 0;
    while (i < np) {
        char c = p[i];
        if (c == '*') {
            toks[ntok].kind = ZAP_FNM_STAR;
            ntok++;
            i++;
        } else if (c == '?') {
            toks[ntok].kind = ZAP_FNM_QUESTION;
            ntok++;
            i++;
        } else if (c == '[') {
            int64_t j = i + 1;
            int neg = 0;
            if (j < np && p[j] == '!') {
                neg = 1;
                j++;
            }
            int64_t body = j;
            if (j < np && p[j] == ']') {
                j++; /* a leading ']' is a member, not the terminator */
            }
            while (j < np && p[j] != ']') {
                j++;
            }
            if (j >= np) {
                /* no closing ']': the '[' is a literal code point */
                toks[ntok].kind = ZAP_FNM_LIT;
                toks[ntok].lit = (int32_t)(unsigned char)'[';
                ntok++;
                i++;
            } else {
                toks[ntok].kind = ZAP_FNM_CLASS;
                toks[ntok].neg = neg;
                toks[ntok].cs = body;
                toks[ntok].ce = j;
                ntok++;
                i = j + 1;
            }
        } else {
            int w = zap_utf8_width(d[i]);
            if (i + w > np) {
                w = 1;
            }
            toks[ntok].kind = ZAP_FNM_LIT;
            toks[ntok].lit = zap_utf8_decode(d, i, w);
            ntok++;
            i += w;
        }
    }
    return ntok;
}

static int zap_fnm_tok_matches(const char *p, const zap_fnm_tok *t, int32_t cp) {
    switch (t->kind) {
    case ZAP_FNM_QUESTION:
        return 1;
    case ZAP_FNM_LIT:
        return cp == t->lit;
    case ZAP_FNM_CLASS: {
        int in = zap_fnm_class_has(p, t->cs, t->ce, cp);
        return t->neg ? !in : in;
    }
    default:
        return 0;
    }
}

/* Decode `s[0 .. ns)` into a freshly-allocated code-point array `*out`; returns
 * the count. Invalid lead bytes decode as the raw byte (zap_utf8_* convention). */
static int64_t zap_fnm_decode(const char *s, int64_t ns, int32_t **out) {
    const unsigned char *d = (const unsigned char *)s;
    int32_t *cps = (int32_t *)malloc((size_t)(ns + 1) * sizeof(int32_t));
    if (!cps) {
        const char *m = "out of memory";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t count = 0;
    int64_t i = 0;
    while (i < ns) {
        int w = zap_utf8_width(d[i]);
        if (i + w > ns) {
            w = 1;
        }
        cps[count++] = zap_utf8_decode(d, i, w);
        i += w;
    }
    *out = cps;
    return count;
}

/* The bounded two-pointer matcher: whole-name code-point match of `s` against
 * `p`. O(ns * ntok). */
static int zap_fnmatch_core(const char *s, int64_t ns, const char *p, int64_t np) {
    int32_t *cps = NULL;
    int64_t ncp = zap_fnm_decode(s, ns, &cps);
    zap_fnm_tok *toks = (zap_fnm_tok *)malloc((size_t)(np + 1) * sizeof(zap_fnm_tok));
    if (!toks) {
        free(cps);
        const char *m = "out of memory";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t ntok = zap_fnm_tokenize(p, np, toks);
    int64_t si = 0, ti = 0;
    int64_t star = -1, sstar = 0;
    while (si < ncp) {
        if (ti < ntok && toks[ti].kind == ZAP_FNM_STAR) {
            star = ti;
            sstar = si;
            ti++;
        } else if (ti < ntok && zap_fnm_tok_matches(p, &toks[ti], cps[si])) {
            ti++;
            si++;
        } else if (star != -1) {
            ti = star + 1;
            sstar++;
            si = sstar;
        } else {
            free(cps);
            free(toks);
            return 0;
        }
    }
    while (ti < ntok && toks[ti].kind == ZAP_FNM_STAR) {
        ti++;
    }
    int ok = ti == ntok;
    free(cps);
    free(toks);
    return ok;
}

/* fs.fnmatch(name, pattern) -> bool: whole-string shell-glob match (#2025:
 * code-point, bounded time). fs.fnmatchcase is identical on Zap's POSIX model. */
int64_t zap_fs_fnmatch(void *name_, void *pat_) {
    const ZapStr *n = (const ZapStr *)name_;
    const ZapStr *p = (const ZapStr *)pat_;
    return zap_fnmatch_core(n->data, n->len, p->data, p->len) ? 1 : 0;
}

/* fs.fnmatchcase(name, pattern) -> bool: case-sensitive whole-string match.
 * Zap's single-separator POSIX model makes this identical to fs.fnmatch. */
int64_t zap_fs_fnmatchcase(void *name_, void *pat_) {
    return zap_fs_fnmatch(name_, pat_);
}

/* fs.filter(names, pattern) -> list[str]: the sublist of `names` matching
 * `pattern` (CPython fnmatch.filter; order preserved). */
void *zap_fs_filter(void *names_, void *pat_) {
    const ZapStr *p = (const ZapStr *)pat_;
    void *out = zap_list_new();
    int64_t n = zap_list_len(names_);
    for (int64_t i = 0; i < n; i++) {
        void *item = zap_list_get_ptr(names_, i);
        const ZapStr *name = (const ZapStr *)item;
        if (zap_fnmatch_core(name->data, name->len, p->data, p->len)) {
            zap_list_push_ptr(out, item);
        }
    }
    return out;
}

/* Append `n` bytes of `src` to the growable buffer (*buf, *len, *cap). */
static void zap_fnm_buf_append(char **buf, size_t *len, size_t *cap, const char *src, size_t n) {
    if (*len + n + 1 > *cap) {
        size_t want = (*cap ? *cap * 2 : 64);
        while (want < *len + n + 1) {
            want *= 2;
        }
        char *nb = (char *)realloc(*buf, want);
        if (!nb) {
            const char *m = "out of memory";
            zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        }
        *buf = nb;
        *cap = want;
    }
    memcpy(*buf + *len, src, n);
    *len += n;
}

/* fs.translate(pattern) -> str: the equivalent regular expression, PCRE-style
 * and anchored to a full match, in the form `(?s:BODY)\Z` (CPython
 * fnmatch.translate's modern shape). Zap has no string-to-regex compile (the
 * `=~` operator takes a regex literal), so the result is informational /
 * interop — documented in PYTHON_DIFFERENCES. `*` -> `.*`, `?` -> `.`, classes
 * map to `[...]` / `[^...]`, and every other code point is regex-escaped. */
void *zap_fs_translate(void *pat_) {
    const ZapStr *p = (const ZapStr *)pat_;
    const char *d = p->data;
    int64_t np = p->len;
    char *buf = NULL;
    size_t len = 0, cap = 0;
    zap_fnm_buf_append(&buf, &len, &cap, "(?s:", 4);
    zap_fnm_tok *toks = (zap_fnm_tok *)malloc((size_t)(np + 1) * sizeof(zap_fnm_tok));
    if (!toks) {
        free(buf);
        const char *m = "out of memory";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t ntok = zap_fnm_tokenize(d, np, toks);
    for (int64_t i = 0; i < ntok; i++) {
        const zap_fnm_tok *t = &toks[i];
        if (t->kind == ZAP_FNM_STAR) {
            zap_fnm_buf_append(&buf, &len, &cap, ".*", 2);
        } else if (t->kind == ZAP_FNM_QUESTION) {
            zap_fnm_buf_append(&buf, &len, &cap, ".", 1);
        } else if (t->kind == ZAP_FNM_CLASS) {
            zap_fnm_buf_append(&buf, &len, &cap, "[", 1);
            if (t->neg) {
                zap_fnm_buf_append(&buf, &len, &cap, "^", 1);
            }
            for (int64_t k = t->cs; k < t->ce; k++) {
                char c = d[k];
                /* escape the regex-special set delimiters inside a class */
                if (c == '\\' || c == ']' || c == '^') {
                    zap_fnm_buf_append(&buf, &len, &cap, "\\", 1);
                }
                zap_fnm_buf_append(&buf, &len, &cap, &c, 1);
            }
            zap_fnm_buf_append(&buf, &len, &cap, "]", 1);
        } else {
            /* literal code point, regex-escaped if special */
            char enc[4];
            int w = zap_utf8_encode(t->lit, enc);
            if (w == 1) {
                char c = enc[0];
                if (strchr("\\^$.|?*+()[]{}", c) != NULL) {
                    zap_fnm_buf_append(&buf, &len, &cap, "\\", 1);
                }
            }
            zap_fnm_buf_append(&buf, &len, &cap, enc, (size_t)w);
        }
    }
    zap_fnm_buf_append(&buf, &len, &cap, ")\\Z", 3);
    free(toks);
    void *out = zap_str_new(buf, (int64_t)len);
    free(buf);
    return out;
}

/* fs.escape(pathname) -> str (#2027): wrap each glob metacharacter so the
 * result matches `pathname` literally (CPython glob.escape). `*` -> `[*]`,
 * `?` -> `[?]`, `[` -> `[[]`; every other byte is copied through. */
void *zap_fs_escape(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    char *buf = NULL;
    size_t len = 0, cap = 0;
    for (int64_t i = 0; i < p->len; i++) {
        char c = p->data[i];
        if (c == '*' || c == '?' || c == '[') {
            char box[3] = {'[', c, ']'};
            zap_fnm_buf_append(&buf, &len, &cap, box, 3);
        } else {
            zap_fnm_buf_append(&buf, &len, &cap, &c, 1);
        }
    }
    void *out = zap_str_new(buf ? buf : "", (int64_t)len);
    free(buf);
    return out;
}

/* --- os.path additions (#2029) --------------------------------------------- */

/* Predicates follow Python: a missing path is False, never an error. isdir /
 * isfile follow symlinks (stat); islink is an lstat test; lexists is an lstat
 * existence test (a dangling symlink is True). */
int64_t zap_os_path_isdir(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    if (zap_sys_has_nul(p)) {
        return 0;
    }
    struct stat st;
    return (stat(zap_sys_cstr_copy(p), &st) == 0 && S_ISDIR(st.st_mode)) ? 1 : 0;
}
int64_t zap_os_path_isfile(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    if (zap_sys_has_nul(p)) {
        return 0;
    }
    struct stat st;
    return (stat(zap_sys_cstr_copy(p), &st) == 0 && S_ISREG(st.st_mode)) ? 1 : 0;
}
int64_t zap_os_path_islink(void *path_) {
#if defined(ZAP_PLATFORM_WINDOWS)
    (void)path_;
    return 0; /* no lstat on the MSVC CRT (matches fs.stat is_symlink) */
#else
    const ZapStr *p = (const ZapStr *)path_;
    if (zap_sys_has_nul(p)) {
        return 0;
    }
    struct stat st;
    return (lstat(zap_sys_cstr_copy(p), &st) == 0 && S_ISLNK(st.st_mode)) ? 1 : 0;
#endif
}
int64_t zap_os_path_lexists(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    if (zap_sys_has_nul(p)) {
        return 0;
    }
    struct stat st;
#if defined(ZAP_PLATFORM_WINDOWS)
    return stat(zap_sys_cstr_copy(p), &st) == 0 ? 1 : 0;
#else
    return lstat(zap_sys_cstr_copy(p), &st) == 0 ? 1 : 0;
#endif
}

/* os.path_getsize(path) -> int64: raises OSError on a missing path (Python). */
int64_t zap_os_path_getsize(void *path_) {
    struct stat st;
    zap_fs_do_stat(path_, &st, "os.path_getsize");
    return (int64_t)st.st_size;
}

/* Float timestamps with sub-second precision (#2029). Raise on a missing path,
 * like Python's os.path.get{a,m,c}time. `which`: 0 mtime, 1 atime, 2 ctime. */
static double zap_os_path_time(void *path_, const char *op, int which) {
    struct stat st;
    zap_fs_do_stat(path_, &st, op);
    time_t sec;
    long ns;
    if (which == 1) {
        sec = st.st_atime;
        ns = ZAP_NSEC_ATIM(&st);
    } else if (which == 2) {
        sec = st.st_ctime;
        ns = ZAP_NSEC_CTIM(&st);
    } else {
        sec = st.st_mtime;
        ns = ZAP_NSEC_MTIM(&st);
    }
    return (double)sec + (double)ns / 1e9;
}
double zap_os_path_getmtime(void *path_) { return zap_os_path_time(path_, "os.path_getmtime", 0); }
double zap_os_path_getatime(void *path_) { return zap_os_path_time(path_, "os.path_getatime", 1); }
double zap_os_path_getctime(void *path_) { return zap_os_path_time(path_, "os.path_getctime", 2); }

/* os.path_samefile(a, b) -> bool: do both refer to the same file (same device
 * and inode)? Raises OSError if either path cannot be stat'd (Python). */
int64_t zap_os_path_samefile(void *a_, void *b_) {
    struct stat sa, sb;
    zap_fs_do_stat(a_, &sa, "os.path_samefile");
    zap_fs_do_stat(b_, &sb, "os.path_samefile");
    return (sa.st_dev == sb.st_dev && sa.st_ino == sb.st_ino) ? 1 : 0;
}

/* os.path_commonprefix(paths) -> str: the longest common leading substring
 * (CPython's deliberately character-wise, non-path-aware helper). Empty list ->
 * "". Compared byte-wise, then backed off to a UTF-8 lead boundary so the result
 * is never a split multi-byte sequence. */
void *zap_os_path_commonprefix(void *paths_) {
    int64_t n = zap_list_len(paths_);
    if (n == 0) {
        return zap_str_new("", 0);
    }
    const ZapStr *first = (const ZapStr *)zap_list_get_ptr(paths_, 0);
    int64_t common = first->len;
    for (int64_t i = 1; i < n; i++) {
        const ZapStr *s = (const ZapStr *)zap_list_get_ptr(paths_, i);
        int64_t m = common < s->len ? common : s->len;
        int64_t k = 0;
        while (k < m && first->data[k] == s->data[k]) {
            k++;
        }
        common = k;
    }
    /* do not cut inside a UTF-8 sequence */
    while (common > 0 && ((unsigned char)first->data[common] & 0xC0) == 0x80) {
        common--;
    }
    return zap_str_new(first->data, common);
}

/* Advance `*pos` over `d[0 .. len)` to the next real path component (skipping
 * '/' separators and '.' segments, keeping '..'); write its [start, start+clen)
 * and return 1, or return 0 at the end. */
static int zap_path_next_component(const char *d, int64_t len, int64_t *pos, int64_t *start,
                                   int64_t *clen) {
    int64_t i = *pos;
    while (1) {
        while (i < len && d[i] == '/') {
            i++;
        }
        int64_t s = i;
        while (i < len && d[i] != '/') {
            i++;
        }
        int64_t l = i - s;
        if (l == 0) {
            *pos = i;
            return 0; /* end */
        }
        if (l == 1 && d[s] == '.') {
            continue; /* skip "." */
        }
        *start = s;
        *clen = l;
        *pos = i;
        return 1;
    }
}

/* os.path_commonpath(paths) -> str: the longest common sub-path (CPython
 * posixpath.commonpath). Raises ValueError on an empty list or a mix of
 * absolute and relative paths. '.' segments are ignored; '..' is NOT resolved
 * (lexical, like Python). */
void *zap_os_path_commonpath(void *paths_) {
    int64_t n = zap_list_len(paths_);
    if (n == 0) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "os.path_commonpath",
                           "commonpath() arg is an empty sequence");
    }
    const ZapStr *p0 = (const ZapStr *)zap_list_get_ptr(paths_, 0);
    int is_abs = p0->len > 0 && p0->data[0] == '/';
    for (int64_t i = 1; i < n; i++) {
        const ZapStr *s = (const ZapStr *)zap_list_get_ptr(paths_, i);
        int a = s->len > 0 && s->data[0] == '/';
        if (a != is_abs) {
            zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "os.path_commonpath",
                               "can't mix absolute and relative paths");
        }
    }
    int64_t *pos = (int64_t *)calloc((size_t)n, sizeof(int64_t));
    if (!pos) {
        const char *m = "out of memory";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    char *buf = NULL;
    size_t blen = 0, bcap = 0;
    if (is_abs) {
        zap_fnm_buf_append(&buf, &blen, &bcap, "/", 1);
    }
    int first_comp = 1;
    while (1) {
        int64_t s0 = 0, l0 = 0;
        if (!zap_path_next_component(p0->data, p0->len, &pos[0], &s0, &l0)) {
            break;
        }
        int match = 1;
        for (int64_t i = 1; i < n; i++) {
            const ZapStr *s = (const ZapStr *)zap_list_get_ptr(paths_, i);
            int64_t sk = 0, lk = 0;
            if (!zap_path_next_component(s->data, s->len, &pos[i], &sk, &lk)) {
                match = 0;
                break;
            }
            if (lk != l0 || memcmp(p0->data + s0, s->data + sk, (size_t)l0) != 0) {
                match = 0;
                break;
            }
        }
        if (!match) {
            break;
        }
        if (!first_comp) {
            zap_fnm_buf_append(&buf, &blen, &bcap, "/", 1);
        }
        zap_fnm_buf_append(&buf, &blen, &bcap, p0->data + s0, (size_t)l0);
        first_comp = 0;
    }
    free(pos);
    void *out = zap_str_new(buf ? buf : "", (int64_t)blen);
    free(buf);
    return out;
}

/* os.path_expandvars(s) -> str (#2029, posixpath.expandvars): substitute $name
 * and ${name} from the environment; an unset or malformed reference is left
 * verbatim. Variable-name characters are [A-Za-z0-9_]. */
static int zap_path_var_char(char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_';
}
void *zap_os_path_expandvars(void *s_) {
    const ZapStr *s = (const ZapStr *)s_;
    const char *d = s->data;
    int64_t n = s->len;
    char *buf = NULL;
    size_t blen = 0, bcap = 0;
    int64_t i = 0;
    while (i < n) {
        if (d[i] != '$') {
            zap_fnm_buf_append(&buf, &blen, &bcap, &d[i], 1);
            i++;
            continue;
        }
        if (i + 1 < n && d[i + 1] == '{') {
            int64_t j = i + 2;
            while (j < n && d[j] != '}') {
                j++;
            }
            if (j >= n) {
                /* no closing brace: copy "${" and continue after it */
                zap_fnm_buf_append(&buf, &blen, &bcap, "${", 2);
                i += 2;
                continue;
            }
            int64_t name_len = j - (i + 2);
            char *name = (char *)malloc((size_t)name_len + 1);
            if (!name) {
                const char *m = "out of memory";
                zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
            }
            memcpy(name, d + i + 2, (size_t)name_len);
            name[name_len] = '\0';
            const char *val = getenv(name);
            free(name);
            if (val != NULL) {
                zap_fnm_buf_append(&buf, &blen, &bcap, val, strlen(val));
            } else {
                zap_fnm_buf_append(&buf, &blen, &bcap, d + i, (size_t)(j - i + 1));
            }
            i = j + 1;
        } else if (i + 1 < n && zap_path_var_char(d[i + 1])) {
            int64_t j = i + 1;
            while (j < n && zap_path_var_char(d[j])) {
                j++;
            }
            int64_t name_len = j - (i + 1);
            char *name = (char *)malloc((size_t)name_len + 1);
            if (!name) {
                const char *m = "out of memory";
                zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
            }
            memcpy(name, d + i + 1, (size_t)name_len);
            name[name_len] = '\0';
            const char *val = getenv(name);
            free(name);
            if (val != NULL) {
                zap_fnm_buf_append(&buf, &blen, &bcap, val, strlen(val));
            } else {
                zap_fnm_buf_append(&buf, &blen, &bcap, d + i, (size_t)(j - i));
            }
            i = j;
        } else {
            zap_fnm_buf_append(&buf, &blen, &bcap, "$", 1);
            i++;
        }
    }
    void *out = zap_str_new(buf ? buf : "", (int64_t)blen);
    free(buf);
    return out;
}

/* os.path_splitroot(path) root/tail getters (#2029, posixpath.splitroot). On
 * Zap's POSIX model the drive is always "" (built in the lowerer). root is "/",
 * "//" (exactly two leading slashes) or ""; tail is the remainder. */
void *zap_os_path_splitroot_root(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    if (p->len == 0 || p->data[0] != '/') {
        return zap_str_new("", 0);
    }
    if (p->len >= 2 && p->data[1] == '/' && (p->len == 2 || p->data[2] != '/')) {
        return zap_str_new("//", 2);
    }
    return zap_str_new("/", 1);
}
void *zap_os_path_splitroot_tail(void *path_) {
    const ZapStr *p = (const ZapStr *)path_;
    if (p->len == 0 || p->data[0] != '/') {
        return zap_str_new(p->data, p->len); /* relative: whole thing is the tail */
    }
    int64_t cut;
    if (p->len >= 2 && p->data[1] == '/' && (p->len == 2 || p->data[2] != '/')) {
        cut = 2; /* exactly "//" */
    } else {
        cut = 1; /* "/" or "///..." */
    }
    return zap_str_new(p->data + cut, p->len - cut);
}

/* --- pathlib internal helpers (#2030): PurePosixPath lexical normalization ---
 *
 * `fs._purepath_norm(s)` is pathlib's `_parse_path`: collapse redundant
 * separators, drop "." and empty segments, KEEP ".." (unlike os.path_normpath),
 * and preserve the POSIX root ("" / "/" / "//"). An empty result is ".".
 * `fs._path_parts(s)` returns the same split as a list[str], the root (when any)
 * first — pathlib's `.parts`. Both are internal (leading underscore). */

/* Compute the root length of `s` (0, 1 for "/", 2 for exactly "//") and whether
 * the root is the double-slash form. */
static int64_t zap_purepath_root(const char *d, int64_t n, int *dslash) {
    *dslash = 0;
    if (n == 0 || d[0] != '/') {
        return 0;
    }
    if (n >= 2 && d[1] == '/' && (n == 2 || d[2] != '/')) {
        *dslash = 1;
        return 2;
    }
    return 1;
}

void *zap_fs_purepath_norm(void *s_) {
    const ZapStr *p = (const ZapStr *)s_;
    const char *d = p->data;
    int64_t n = p->len;
    int dslash = 0;
    int64_t root = zap_purepath_root(d, n, &dslash);
    char *buf = NULL;
    size_t blen = 0, bcap = 0;
    if (root == 2) {
        zap_fnm_buf_append(&buf, &blen, &bcap, "//", 2);
    } else if (root == 1) {
        zap_fnm_buf_append(&buf, &blen, &bcap, "/", 1);
    }
    int64_t first = root > 0 ? root : 0;
    int wrote = 0;
    int64_t i = first;
    while (i < n) {
        while (i < n && d[i] == '/') {
            i++;
        }
        int64_t s = i;
        while (i < n && d[i] != '/') {
            i++;
        }
        int64_t l = i - s;
        if (l == 0) {
            continue;
        }
        if (l == 1 && d[s] == '.') {
            continue; /* drop "." */
        }
        if (wrote) {
            zap_fnm_buf_append(&buf, &blen, &bcap, "/", 1);
        }
        zap_fnm_buf_append(&buf, &blen, &bcap, d + s, (size_t)l);
        wrote = 1;
    }
    if (blen == 0) {
        void *out = zap_str_new(".", 1);
        free(buf);
        return out;
    }
    void *out = zap_str_new(buf, (int64_t)blen);
    free(buf);
    return out;
}

void *zap_fs_path_parts(void *s_) {
    const ZapStr *p = (const ZapStr *)s_;
    const char *d = p->data;
    int64_t n = p->len;
    int dslash = 0;
    int64_t root = zap_purepath_root(d, n, &dslash);
    void *out = zap_list_new();
    if (root > 0) {
        zap_list_push_ptr(out, zap_str_new(d, root));
    }
    int64_t i = root;
    while (i < n) {
        while (i < n && d[i] == '/') {
            i++;
        }
        int64_t s = i;
        while (i < n && d[i] != '/') {
            i++;
        }
        int64_t l = i - s;
        if (l == 0) {
            continue;
        }
        if (l == 1 && d[s] == '.') {
            continue;
        }
        zap_list_push_ptr(out, zap_str_new(d + s, l));
    }
    return out;
}

/* The pure glob path helpers — `zap_glob_acc`, `zap_glob_dup`, `zap_glob_push`,
 * `zap_glob_join`, `zap_glob_isdir`/`_lexists`/`_has_magic`/`_is_recursive`, and
 * `zap_glob_split` — are defined in `os_glob_path.inc.c`, which zaprt.c
 * `#include`s immediately before this fragment so they can be unit-tested in
 * isolation under ASan (the #2436 regression guard). The glob *engine* below
 * (glob0/1/2, rlistdir, iglob, fs.glob) builds on them. */

/* A cycle-guard stack of the (dev, ino) of directories on the current descent. */
typedef struct {
    dev_t dev;
    ino_t ino;
} zap_glob_id;
typedef struct {
    zap_glob_id *ids;
    size_t len, cap;
} zap_glob_stack;

static int zap_glob_stack_has(const zap_glob_stack *s, dev_t dev, ino_t ino) {
    for (size_t i = 0; i < s->len; i++) {
        if (s->ids[i].dev == dev && s->ids[i].ino == ino) {
            return 1;
        }
    }
    return 0;
}
static void zap_glob_stack_push(zap_glob_stack *s, dev_t dev, ino_t ino) {
    if (s->len == s->cap) {
        s->cap = s->cap ? s->cap * 2 : 8;
        s->ids = (zap_glob_id *)realloc(s->ids, s->cap * sizeof(zap_glob_id));
        if (!s->ids) {
            const char *m = "out of memory";
            zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        }
    }
    s->ids[s->len].dev = dev;
    s->ids[s->len].ino = ino;
    s->len++;
}

/* CPython `_rlistdir`: push every descendant of `dir` as a path relative to
 * `rel`, following symlinked directories but never re-entering a directory on
 * the current descent path (cycle-safe). `dironly` keeps only directory entries;
 * `include_hidden` keeps dot entries. */
static void zap_glob_rlistdir(const char *dir, const char *rel, int include_hidden, int dironly,
                              zap_glob_stack *stack, zap_glob_acc *acc) {
    DIR *d = opendir(dir);
    if (!d) {
        return;
    }
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) {
            continue;
        }
        if (!include_hidden && e->d_name[0] == '.') {
            continue;
        }
        char *full = zap_glob_join(dir, e->d_name);
        int isdir = zap_glob_isdir(full);
        if (!dironly || isdir) {
            char *np = zap_glob_join(rel, e->d_name);
            zap_glob_push(acc, np);
            free(np);
        }
        if (isdir) {
            struct stat st;
            if (stat(full, &st) == 0 && !zap_glob_stack_has(stack, st.st_dev, st.st_ino)) {
                char *np = zap_glob_join(rel, e->d_name);
                zap_glob_stack_push(stack, st.st_dev, st.st_ino);
                zap_glob_rlistdir(full, np, include_hidden, dironly, stack, acc);
                stack->len--; /* pop */
                free(np);
            }
        }
        free(full);
    }
    closedir(d);
}

/* CPython `_glob2`: the `**` segment. Push the dir itself (prefix + '/') unless
 * this is the outermost bare `**` (is_top), then every descendant. */
static void zap_glob_glob2(const char *base_dir, const char *prefix, int include_hidden,
                           int dironly, int is_top, zap_glob_acc *acc) {
    if (!is_top) {
        char *self = zap_glob_join(prefix, "");
        zap_glob_push(acc, self);
        free(self);
    }
    zap_glob_stack stack = {NULL, 0, 0};
    struct stat st;
    if (stat(base_dir, &st) == 0) {
        zap_glob_stack_push(&stack, st.st_dev, st.st_ino);
    }
    zap_glob_rlistdir(base_dir, prefix, include_hidden, dironly, &stack, acc);
    free(stack.ids);
}

/* CPython `_glob1`: entries of `base_dir` matching `pattern`, pushed under
 * `prefix`. Dot entries are skipped unless include_hidden or the pattern itself
 * starts with '.'. `dironly` keeps only directories. */
static void zap_glob_glob1(const char *base_dir, const char *prefix, const char *pattern,
                           int include_hidden, int dironly, zap_glob_acc *acc) {
    DIR *d = opendir(base_dir);
    if (!d) {
        return;
    }
    int keep_hidden = include_hidden || pattern[0] == '.';
    int64_t plen = (int64_t)strlen(pattern);
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) {
            continue;
        }
        if (!keep_hidden && e->d_name[0] == '.') {
            continue;
        }
        if (!zap_fnmatch_core(e->d_name, (int64_t)strlen(e->d_name), pattern, plen)) {
            continue;
        }
        if (dironly) {
            char *full = zap_glob_join(base_dir, e->d_name);
            int isdir = zap_glob_isdir(full);
            free(full);
            if (!isdir) {
                continue;
            }
        }
        char *np = zap_glob_join(prefix, e->d_name);
        zap_glob_push(acc, np);
        free(np);
    }
    closedir(d);
}

/* CPython `_glob0`: a literal basename under `prefix` (filesystem dir base_dir).
 * An empty basename (trailing-slash pattern) matches the directory itself. */
static void zap_glob_glob0(const char *base_dir, const char *prefix, const char *basename,
                           zap_glob_acc *acc) {
    if (basename[0] == '\0') {
        if (zap_glob_isdir(base_dir)) {
            char *np = zap_glob_join(prefix, "");
            zap_glob_push(acc, np);
            free(np);
        }
        return;
    }
    char *full = zap_glob_join(base_dir, basename);
    int ok = zap_glob_lexists(full);
    free(full);
    if (ok) {
        char *np = zap_glob_join(prefix, basename);
        zap_glob_push(acc, np);
        free(np);
    }
}

/* Dispatch the final component `bn` within the result-prefix `d` (filesystem
 * base root/d). */
static void zap_glob_in_dir(const char *root, const char *d, const char *bn, int include_hidden,
                            int dironly, zap_glob_acc *acc) {
    char *base_dir = zap_glob_join(root, d);
    if (bn[0] == '*' && bn[1] == '*' && bn[2] == '\0') {
        zap_glob_glob2(base_dir, d, include_hidden, dironly, 0, acc);
    } else if (zap_glob_has_magic(bn, (int64_t)strlen(bn))) {
        zap_glob_glob1(base_dir, d, bn, include_hidden, dironly, acc);
    } else {
        zap_glob_glob0(base_dir, d, bn, acc);
    }
    free(base_dir);
}

/* CPython `_iglob`: push into `acc` the pattern-relative matches of `pattern`
 * under filesystem base `root`. `is_top` drops the single leading "" when the
 * whole pattern is "**". */
static void zap_glob_iglob(const char *root, const char *pattern, int include_hidden, int dironly,
                           int is_top, zap_glob_acc *acc) {
    int64_t plen = (int64_t)strlen(pattern);
    char *dn = NULL;
    char *bn = NULL;
    zap_glob_split(pattern, &dn, &bn);
    if (!zap_glob_has_magic(pattern, plen)) {
        if (bn[0] != '\0') {
            char *full = zap_glob_join(root, pattern);
            if (zap_glob_lexists(full)) {
                zap_glob_push(acc, pattern);
            }
            free(full);
        } else {
            /* a trailing-slash literal: the directory itself */
            char *full = zap_glob_join(root, dn);
            if (zap_glob_isdir(full)) {
                zap_glob_push(acc, pattern);
            }
            free(full);
        }
        free(dn);
        free(bn);
        return;
    }
    if (dn[0] == '\0') {
        char *base_dir = zap_glob_join(root, "");
        if (zap_glob_is_recursive(bn)) {
            zap_glob_glob2(base_dir, "", include_hidden, dironly, is_top, acc);
        } else {
            zap_glob_glob1(base_dir, "", bn, include_hidden, dironly, acc);
        }
        free(base_dir);
        free(dn);
        free(bn);
        return;
    }
    if (strcmp(dn, pattern) != 0 && zap_glob_has_magic(dn, (int64_t)strlen(dn))) {
        zap_glob_acc dirs = {NULL, 0, 0};
        zap_glob_iglob(root, dn, include_hidden, 1 /* dironly */, 0, &dirs);
        for (size_t k = 0; k < dirs.len; k++) {
            zap_glob_in_dir(root, dirs.items[k], bn, include_hidden, dironly, acc);
            free(dirs.items[k]);
        }
        free(dirs.items);
    } else {
        zap_glob_in_dir(root, dn, bn, include_hidden, dironly, acc);
    }
    free(dn);
    free(bn);
}

static int zap_glob_cmp(const void *a, const void *b) {
    return strcmp(*(const char *const *)a, *(const char *const *)b);
}

/* fs.glob(pattern, root_dir=".", include_hidden=False) -> list[str] (#2027):
 * CPython glob.glob-faithful, root-relative, sorted. An empty root_dir means the
 * current directory. */
void *zap_fs_glob(void *pat_, void *root_, int64_t include_hidden) {
    const ZapStr *pat = (const ZapStr *)pat_;
    zap_sys_check_nul(pat, "fs.glob");
    const char *root = zap_sys_cstr((const ZapStr *)root_, "fs.glob");
    if (root[0] == '\0') {
        root = "."; /* empty root_dir => current directory (CPython) */
    }
    char *pattern = zap_glob_dup(pat->data, pat->len);
    zap_glob_acc acc = {NULL, 0, 0};
    zap_glob_iglob(root, pattern, include_hidden ? 1 : 0, 0, 1 /* is_top */, &acc);
    if (acc.len > 1) {
        qsort(acc.items, acc.len, sizeof(char *), zap_glob_cmp);
    }
    void *out = zap_list_new();
    for (size_t j = 0; j < acc.len; j++) {
        zap_list_push_ptr(out, zap_str_new(acc.items[j], (int64_t)strlen(acc.items[j])));
        free(acc.items[j]);
    }
    free(acc.items);
    free(pattern);
    return out;
}

/* --- sys standard streams (#1035, D-0217) ---------------------------------
 *
 * Stream objects over the standard fds, so a program can pass "the input" or
 * "the output" around as a value instead of a bare fd. `stdin()` reuses the
 * #969 buffered reader over fd 0; `stdout()`/`stderr()` return an opaque writer
 * (an opaque `bytes` token). stdin shares the process-wide input cursor. */

/* Canonical immutable writer tokens with the ZapStr header used by existing
 * bytes-typed callers. Like compiled string literals, these live outside the
 * heap. Immix leaves non-heap references untouched, including container slots,
 * so identity is stable across collections. */
static ZapStr zap_stdout_token = {0};
static ZapStr zap_stderr_token = {0};

void *zap_sys_stdin(void) {
    return zap_io_reader_new(0);
}
void *zap_sys_stdout(void) {
    return &zap_stdout_token;
}
void *zap_sys_stderr(void) {
    return &zap_stderr_token;
}

static int zap_sys_output_fd(void *stream, const char *op) {
    if (stream == &zap_stdout_token) {
        return 1;
    }
    if (stream == &zap_stderr_token) {
        return 2;
    }
    zap_sys_fail_typed(ZAP_EXC_TYPE_ERROR, op, "expected sys.stdout or sys.stderr");
    return -1;
}

/* sys.write(stream, data) -> int64: write `str` or `bytes` to stdout/stderr. */
int64_t zap_sys_write(void *stream, void *data_) {
    int fd = zap_sys_output_fd(stream, "sys.write");
    ZapStr *data = data_;
    int error = zap_output(fd, data, 1);
    if (error) {
        zap_sys_fail_errno("sys.write", error);
    }
    return data->len;
}

/* StdStream.fileno() (#1811): 1 for sys.stdout(), 2 for sys.stderr(). */
int64_t zap_sys_stream_fileno(void *stream) {
    return zap_sys_output_fd(stream, "sys.stdout.fileno");
}

void zap_sys_flush(void *stream) {
    int fd = zap_sys_output_fd(stream, "sys.flush");
    int error = zap_output(fd, NULL, 1);
    if (error) {
        zap_sys_fail_errno("sys.flush", error);
    }
}

/* ===========================================================================
 * os: Python-parity gaps — epic #1776. Everything below mirrors CPython 3.13
 * `os` semantics. POSIX-only syscalls are gated `#if defined(ZAP_PLATFORM_POSIX)`
 * and raise `OSError` "not supported on Windows" on the MSVC/MinGW CRT, matching
 * the existing os/fs surface (CPython makes those names AttributeError on
 * Windows; Zap keeps the compile-time surface uniform and diverges at runtime —
 * see docs/PYTHON_DIFFERENCES.md). Flag/mode constants that are libc-numeric
 * (O_*, access modes) are Zap-STABLE codes (defined once in the lowering's
 * const table) translated to the native values here, so a program is never
 * built with a foreign libc's flag bits (the D-0211 portability policy).
 * ========================================================================== */

/* zap_crypto_random_bytes lives in crypto.inc.c, which is #include'd AFTER this
 * fragment in the single runtime TU; forward-declare it so os.urandom can reuse
 * the one audited CSPRNG rather than duplicate the entropy plumbing. */
void *zap_crypto_random_bytes(int64_t n);

static void zap_os_not_on_windows(const char *op) {
    zap_sys_fail_typed(ZAP_EXC_OS_ERROR, op, "not supported on Windows");
}

/* --- #1784: system queries ------------------------------------------------- */

/* os.cpu_count() -> int64: logical CPUs, or 0 when indeterminable (CPython
 * returns None there; Zap has no None scalar, so 0 is the sentinel — doc). */
int64_t zap_os_cpu_count(void) {
#if defined(ZAP_PLATFORM_WINDOWS)
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    return (int64_t)si.dwNumberOfProcessors;
#else
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n > 0 ? (int64_t)n : 0;
#endif
}

/* os.process_cpu_count() -> int64: CPUs usable by this process. Zap currently
 * reports the logical-CPU count (it does not yet consult the CPU-affinity mask);
 * an affinity-aware refinement is a documented follow-up. Matches CPython's own
 * fallback when affinity is unavailable. */
int64_t zap_os_process_cpu_count(void) { return zap_os_cpu_count(); }

/* os.urandom(size) -> bytes: `size` cryptographically-random bytes from the OS
 * CSPRNG. A negative size is a ValueError (CPython parity); zero yields b"". */
void *zap_os_urandom(int64_t size) {
    if (size < 0) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "os.urandom", "negative byte count");
    }
    return zap_crypto_random_bytes(size);
}

/* os.uname() -> UnameResult. One uname(2) cached in an opaque handle so the five
 * field reads are a snapshot of one syscall. POSIX only. */
void *zap_os_uname(void) {
#if defined(ZAP_PLATFORM_POSIX)
    struct utsname u;
    if (uname(&u) != 0) {
        zap_sys_fail_errno("os.uname", errno);
    }
    ZapStr *h = zap_str_alloc((int64_t)sizeof(struct utsname));
    memcpy(h->data, &u, sizeof u);
    return h;
#else
    zap_os_not_on_windows("os.uname");
    return NULL;
#endif
}
#if defined(ZAP_PLATFORM_POSIX)
static void *zap_os_uname_field(void *h, size_t off) {
    const struct utsname *u = (const struct utsname *)(const void *)((ZapStr *)h)->data;
    const char *f = (const char *)((const char *)u + off);
    return zap_str_new(f, (int64_t)strlen(f));
}
void *zap_os_uname_sysname(void *h) { return zap_os_uname_field(h, offsetof(struct utsname, sysname)); }
void *zap_os_uname_nodename(void *h) { return zap_os_uname_field(h, offsetof(struct utsname, nodename)); }
void *zap_os_uname_release(void *h) { return zap_os_uname_field(h, offsetof(struct utsname, release)); }
void *zap_os_uname_version(void *h) { return zap_os_uname_field(h, offsetof(struct utsname, version)); }
void *zap_os_uname_machine(void *h) { return zap_os_uname_field(h, offsetof(struct utsname, machine)); }
#else
void *zap_os_uname_sysname(void *h) { (void)h; return zap_str_new("", 0); }
void *zap_os_uname_nodename(void *h) { (void)h; return zap_str_new("", 0); }
void *zap_os_uname_release(void *h) { (void)h; return zap_str_new("", 0); }
void *zap_os_uname_version(void *h) { (void)h; return zap_str_new("", 0); }
void *zap_os_uname_machine(void *h) { (void)h; return zap_str_new("", 0); }
#endif

/* os.get_terminal_size(fd=1) -> TerminalSize. One query cached as two int64
 * (columns, lines) in an opaque handle. Raises OSError when `fd` is not a
 * terminal (CPython parity — os.get_terminal_size does NOT consult env, unlike
 * shutil.get_terminal_size). */
void *zap_os_term_open(int64_t fd) {
    ZapStr *h = zap_str_alloc((int64_t)(2 * sizeof(int64_t)));
    int64_t *slot = (int64_t *)(void *)h->data;
#if defined(ZAP_PLATFORM_WINDOWS)
    DWORD which = (fd == 2) ? STD_ERROR_HANDLE : (fd == 0 ? STD_INPUT_HANDLE : STD_OUTPUT_HANDLE);
    HANDLE con = GetStdHandle(which);
    CONSOLE_SCREEN_BUFFER_INFO info;
    if (con == INVALID_HANDLE_VALUE || !GetConsoleScreenBufferInfo(con, &info)) {
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "os.get_terminal_size", "not a terminal");
    }
    slot[0] = (int64_t)(info.srWindow.Right - info.srWindow.Left + 1);
    slot[1] = (int64_t)(info.srWindow.Bottom - info.srWindow.Top + 1);
#else
    struct winsize ws;
    if (ioctl((int)fd, TIOCGWINSZ, &ws) != 0) {
        zap_sys_fail_errno("os.get_terminal_size", errno);
    }
    slot[0] = (int64_t)ws.ws_col;
    slot[1] = (int64_t)ws.ws_row;
#endif
    return h;
}
int64_t zap_os_term_columns(void *h) { return ((const int64_t *)(const void *)((ZapStr *)h)->data)[0]; }
int64_t zap_os_term_lines(void *h) { return ((const int64_t *)(const void *)((ZapStr *)h)->data)[1]; }

/* --- #1780: permission / ownership / link / timestamp -------------------- */

/* os.chmod(path, mode): set the file mode bits. POSIX chmod; on Windows the CRT
 * only tracks the read-only attribute, so the write bit (0o200) is mapped to
 * _S_IWRITE (matching CPython's own Windows os.chmod). */
void zap_os_chmod(void *path_, int64_t mode) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.chmod");
#if defined(ZAP_PLATFORM_WINDOWS)
    int wmode = (mode & 0200) ? (_S_IREAD | _S_IWRITE) : _S_IREAD;
    if (_chmod(path, wmode) != 0) {
        zap_sys_fail_path("os.chmod", errno, path);
    }
#else
    if (chmod(path, (mode_t)mode) != 0) {
        zap_sys_fail_path("os.chmod", errno, path);
    }
#endif
}

/* os.access(path, mode) -> int64 0/1: real-uid access check. Never raises — any
 * failure (including a bad path) is False, matching CPython. `mode` is a
 * Zap-stable code (F_OK=0, X_OK=1, W_OK=2, R_OK=4), translated here to the
 * native access() bits; Windows _access has no execute bit, so X_OK degrades to
 * an existence check (CPython parity). */
int64_t zap_os_access(void *path_, int64_t mode) {
    const ZapStr *s = (const ZapStr *)path_;
    if (zap_sys_has_nul(s)) {
        return 0;
    }
    const char *path = zap_sys_cstr_copy(s);
#if defined(ZAP_PLATFORM_WINDOWS)
    int nm = 0;
    if (mode & 4) nm |= 4; /* R_OK */
    if (mode & 2) nm |= 2; /* W_OK */
    return _access(path, nm) == 0 ? 1 : 0;
#else
    int nm = (mode == 0) ? F_OK : 0;
    if (mode & 4) nm |= R_OK;
    if (mode & 2) nm |= W_OK;
    if (mode & 1) nm |= X_OK;
    return access(path, nm) == 0 ? 1 : 0;
#endif
}

/* os.chown(path, uid, gid): change ownership. POSIX only. */
void zap_os_chown(void *path_, int64_t uid, int64_t gid) {
#if defined(ZAP_PLATFORM_POSIX)
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.chown");
    if (chown(path, (uid_t)uid, (gid_t)gid) != 0) {
        zap_sys_fail_path("os.chown", errno, path);
    }
#else
    (void)path_;
    (void)uid;
    (void)gid;
    zap_os_not_on_windows("os.chown");
#endif
}

/* os.umask(mask) -> int64: set the process file-creation mask, returning the
 * previous value. Available on both platforms (_umask on Windows). */
int64_t zap_os_umask(int64_t mask) {
#if defined(ZAP_PLATFORM_WINDOWS)
    return (int64_t)_umask((int)mask);
#else
    return (int64_t)umask((mode_t)mask);
#endif
}

/* os.symlink(src, dst): create `dst` as a symlink to `src`. POSIX only. */
void zap_os_symlink(void *src_, void *dst_) {
#if defined(ZAP_PLATFORM_POSIX)
    const char *src = zap_sys_cstr((const ZapStr *)src_, "os.symlink");
    const char *dst = zap_sys_cstr((const ZapStr *)dst_, "os.symlink");
    if (symlink(src, dst) != 0) {
        zap_sys_fail_errno_paths("os.symlink", errno, src, dst);
    }
#else
    (void)src_;
    (void)dst_;
    zap_os_not_on_windows("os.symlink");
#endif
}

/* os.readlink(path) -> str: the target of a symlink. POSIX only. Grows the
 * buffer until the link content fits (readlink does not NUL-terminate and
 * returns the number of bytes written, truncated to the buffer size). */
void *zap_os_readlink(void *path_) {
#if defined(ZAP_PLATFORM_POSIX)
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.readlink");
    size_t cap = 256;
    for (;;) {
        char *buf = (char *)zap_buf((int64_t)cap);
        ssize_t n = readlink(path, buf, cap);
        if (n < 0) {
            zap_sys_fail_path("os.readlink", errno, path);
        }
        if ((size_t)n < cap) {
            return zap_str_new(buf, (int64_t)n);
        }
        cap *= 2; /* possibly truncated — retry with a larger buffer */
    }
#else
    (void)path_;
    zap_os_not_on_windows("os.readlink");
    return NULL;
#endif
}

/* os.link(src, dst): create `dst` as a hard link to `src`. POSIX only. */
void zap_os_link(void *src_, void *dst_) {
#if defined(ZAP_PLATFORM_POSIX)
    const char *src = zap_sys_cstr((const ZapStr *)src_, "os.link");
    const char *dst = zap_sys_cstr((const ZapStr *)dst_, "os.link");
    if (link(src, dst) != 0) {
        zap_sys_fail_errno_paths("os.link", errno, src, dst);
    }
#else
    (void)src_;
    (void)dst_;
    zap_os_not_on_windows("os.link");
#endif
}

/* os.utime(path, atime, mtime, now): set access/modification times (whole
 * seconds). now != 0 sets both to the current time (the arity-1 os.utime(path)
 * form), ignoring atime/mtime. */
void zap_os_utime(void *path_, int64_t atime, int64_t mtime, int64_t now) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.utime");
#if defined(ZAP_PLATFORM_WINDOWS)
    struct _utimbuf tb;
    if (now) {
        if (_utime(path, NULL) != 0) {
            zap_sys_fail_path("os.utime", errno, path);
        }
        return;
    }
    tb.actime = (time_t)atime;
    tb.modtime = (time_t)mtime;
    if (_utime(path, &tb) != 0) {
        zap_sys_fail_path("os.utime", errno, path);
    }
#else
    if (now) {
        if (utimensat(AT_FDCWD, path, NULL, 0) != 0) {
            zap_sys_fail_path("os.utime", errno, path);
        }
        return;
    }
    struct timespec ts[2];
    ts[0].tv_sec = (time_t)atime;
    ts[0].tv_nsec = 0;
    ts[1].tv_sec = (time_t)mtime;
    ts[1].tv_nsec = 0;
    if (utimensat(AT_FDCWD, path, ts, 0) != 0) {
        zap_sys_fail_path("os.utime", errno, path);
    }
#endif
}

/* os.truncate(path, length): set the file's size. */
void zap_os_truncate(void *path_, int64_t length) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.truncate");
#if defined(ZAP_PLATFORM_WINDOWS)
    int fd = open(path, O_RDWR | ZAP_O_BINARY);
    if (fd < 0) {
        zap_sys_fail_path("os.truncate", errno, path);
    }
    int rc = _chsize_s(fd, (int64_t)length);
    close(fd);
    if (rc != 0) {
        zap_sys_fail_path("os.truncate", rc, path);
    }
#else
    if (truncate(path, (off_t)length) != 0) {
        zap_sys_fail_path("os.truncate", errno, path);
    }
#endif
}

/* --- #1782: file-descriptor operations ----------------------------------- */

/* Zap-stable os.open flag codes. These are NOT the host libc's O_* values; the
 * low two bits are the access mode and the rest are feature bits, translated to
 * native flags in zap_os_open. Keep in lockstep with the lowering const table
 * (crates/ir/src/lower/modules/os.rs). */
#define ZAP_OPEN_RDONLY 0
#define ZAP_OPEN_WRONLY 1
#define ZAP_OPEN_RDWR 2
#define ZAP_OPEN_ACCMODE 3
#define ZAP_OPEN_CREAT (1 << 6)
#define ZAP_OPEN_EXCL (1 << 7)
#define ZAP_OPEN_TRUNC (1 << 9)
#define ZAP_OPEN_APPEND (1 << 10)
#define ZAP_OPEN_NONBLOCK (1 << 11)
#define ZAP_OPEN_SYNC (1 << 12)
#define ZAP_OPEN_CLOEXEC (1 << 19)

/* os.open(path, flags, mode=0o777) -> fd. Translates the Zap-stable flag set to
 * native open() flags (O_BINARY added on Windows, as for io.open). */
int64_t zap_os_open(void *path_, int64_t zflags, int64_t mode) {
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.open");
    int acc = (int)(zflags & ZAP_OPEN_ACCMODE);
    int flags = (acc == ZAP_OPEN_RDWR) ? O_RDWR : (acc == ZAP_OPEN_WRONLY ? O_WRONLY : O_RDONLY);
    if (zflags & ZAP_OPEN_CREAT) flags |= O_CREAT;
    if (zflags & ZAP_OPEN_EXCL) flags |= O_EXCL;
    if (zflags & ZAP_OPEN_TRUNC) flags |= O_TRUNC;
    if (zflags & ZAP_OPEN_APPEND) flags |= O_APPEND;
#ifdef O_NONBLOCK
    if (zflags & ZAP_OPEN_NONBLOCK) flags |= O_NONBLOCK;
#endif
#ifdef O_SYNC
    if (zflags & ZAP_OPEN_SYNC) flags |= O_SYNC;
#endif
#ifdef O_CLOEXEC
    if (zflags & ZAP_OPEN_CLOEXEC) flags |= O_CLOEXEC;
#endif
    int fd = open(path, flags | ZAP_O_BINARY, (mode_t)mode);
    if (fd < 0) {
        zap_sys_fail_path("os.open", errno, path);
    }
    return (int64_t)fd;
}

/* os.read(fd, n) -> bytes: up to `n` bytes (b"" at EOF). Binary-safe (unlike
 * io.read, which types its result str). */
void *zap_os_read(int64_t fd, int64_t n) {
    if (n < 0) {
        n = 0;
    }
    char *buf = (char *)zap_buf(n > 0 ? n : 1);
    ssize_t got;
    do {
        got = read((int)fd, buf, (size_t)n);
    } while (got < 0 && errno == EINTR);
    if (got < 0) {
        zap_sys_fail_errno("os.read", errno);
    }
    return zap_str_new(buf, (int64_t)got);
}

/* os.write(fd, data) -> int64: bytes written (the whole buffer). */
int64_t zap_os_write(int64_t fd, void *data_) { return zap_io_write(fd, data_); }

/* os.close(fd). */
void zap_os_close(int64_t fd) {
    int pending = zap_io_writers_flush_fd(fd);
    if (close((int)fd) != 0) {
        zap_sys_fail_errno("os.close", errno);
    }
    if (pending) {
        zap_sys_fail_errno("os.close", pending);
    }
}

/* os.lseek(fd, pos, how) -> int64 new offset. `how` is the Zap-stable
 * SEEK_SET/CUR/END (0/1/2), translated to native whence (the C-standard values
 * are 0/1/2 too, but translate explicitly for portability). */
int64_t zap_os_lseek(int64_t fd, int64_t pos, int64_t how) {
    int whence = (how == 1) ? SEEK_CUR : (how == 2 ? SEEK_END : SEEK_SET);
    off_t r = lseek((int)fd, (off_t)pos, whence);
    if (r == (off_t)-1) {
        zap_sys_fail_errno("os.lseek", errno);
    }
    return (int64_t)r;
}

/* os.pipe() -> (r, w): a new pipe, returned via a 2-int64 handle the lowering
 * reads into a tuple. */
void *zap_os_pipe_open(void) {
    int fds[2];
#if defined(ZAP_PLATFORM_WINDOWS)
    if (_pipe(fds, 4096, _O_BINARY) != 0) {
        zap_sys_fail_errno("os.pipe", errno);
    }
#else
    if (pipe(fds) != 0) {
        zap_sys_fail_errno("os.pipe", errno);
    }
#endif
    ZapStr *h = zap_str_alloc((int64_t)(2 * sizeof(int64_t)));
    int64_t *slot = (int64_t *)(void *)h->data;
    slot[0] = (int64_t)fds[0];
    slot[1] = (int64_t)fds[1];
    return h;
}
int64_t zap_os_pipe_r(void *h) { return ((const int64_t *)(const void *)((ZapStr *)h)->data)[0]; }
int64_t zap_os_pipe_w(void *h) { return ((const int64_t *)(const void *)((ZapStr *)h)->data)[1]; }

/* os.dup(fd) -> fd2; os.dup2(fd, fd2) -> fd2. */
int64_t zap_os_dup(int64_t fd) {
#if defined(ZAP_PLATFORM_WINDOWS)
    int r = _dup((int)fd);
#else
    int r = dup((int)fd);
#endif
    if (r < 0) {
        zap_sys_fail_errno("os.dup", errno);
    }
    return (int64_t)r;
}
int64_t zap_os_dup2(int64_t fd, int64_t fd2) {
#if defined(ZAP_PLATFORM_WINDOWS)
    int r = _dup2((int)fd, (int)fd2);
    if (r != 0) {
        zap_sys_fail_errno("os.dup2", errno);
    }
    return fd2;
#else
    int r = dup2((int)fd, (int)fd2);
    if (r < 0) {
        zap_sys_fail_errno("os.dup2", errno);
    }
    return (int64_t)r;
#endif
}

/* os.fsync(fd): flush file data to disk. */
void zap_os_fsync(int64_t fd) {
#if defined(ZAP_PLATFORM_WINDOWS)
    if (_commit((int)fd) != 0) {
        zap_sys_fail_errno("os.fsync", errno);
    }
#else
    if (fsync((int)fd) != 0) {
        zap_sys_fail_errno("os.fsync", errno);
    }
#endif
}

/* os.ftruncate(fd, length): set the size of an open descriptor. */
void zap_os_ftruncate(int64_t fd, int64_t length) {
#if defined(ZAP_PLATFORM_WINDOWS)
    int rc = _chsize_s((int)fd, (int64_t)length);
    if (rc != 0) {
        zap_sys_fail_errno("os.ftruncate", rc);
    }
#else
    if (ftruncate((int)fd, (off_t)length) != 0) {
        zap_sys_fail_errno("os.ftruncate", errno);
    }
#endif
}

/* os.isatty(fd) -> int64 0/1 (reuses the io.isatty query; never raises). */
int64_t zap_os_isatty(int64_t fd) { return zap_io_isatty(fd); }

/* os.pread(fd, n, offset) -> bytes; os.pwrite(fd, data, offset) -> int64.
 * Positioned, atomic I/O that does not move the descriptor offset. POSIX only. */
void *zap_os_pread(int64_t fd, int64_t n, int64_t offset) {
#if defined(ZAP_PLATFORM_POSIX)
    if (n < 0) {
        n = 0;
    }
    char *buf = (char *)zap_buf(n > 0 ? n : 1);
    ssize_t got;
    do {
        got = pread((int)fd, buf, (size_t)n, (off_t)offset);
    } while (got < 0 && errno == EINTR);
    if (got < 0) {
        zap_sys_fail_errno("os.pread", errno);
    }
    return zap_str_new(buf, (int64_t)got);
#else
    (void)fd;
    (void)n;
    (void)offset;
    zap_os_not_on_windows("os.pread");
    return NULL;
#endif
}
int64_t zap_os_pwrite(int64_t fd, void *data_, int64_t offset) {
#if defined(ZAP_PLATFORM_POSIX)
    ZapStr *s = (ZapStr *)data_;
    size_t off = 0;
    while (off < (size_t)s->len) {
        ssize_t w = pwrite((int)fd, s->data + off, (size_t)s->len - off, (off_t)offset + (off_t)off);
        if (w < 0) {
            if (errno == EINTR) {
                continue;
            }
            zap_sys_fail_errno("os.pwrite", errno);
        }
        off += (size_t)w;
    }
    return (int64_t)off;
#else
    (void)fd;
    (void)data_;
    (void)offset;
    zap_os_not_on_windows("os.pwrite");
    return 0;
#endif
}

/* --- #1783: process identity, signalling and wait ------------------------- */

/* The credential, session and signal calls are POSIX with no portable Windows
 * equivalent, so on Windows they raise OSError (not supported) via
 * zap_os_not_on_windows. os._exit / os.abort map to the C-library primitives on
 * every platform. Signal numbers are the raw POSIX numbers the caller passes
 * (0 is a liveness probe), the same ints the process module uses for
 * terminate(15) / kill(9). */

int64_t zap_os_getppid(void) {
#if defined(ZAP_PLATFORM_POSIX)
    return (int64_t)getppid();
#else
    zap_os_not_on_windows("os.getppid");
    return 0;
#endif
}

int64_t zap_os_getuid(void) {
#if defined(ZAP_PLATFORM_POSIX)
    return (int64_t)getuid();
#else
    zap_os_not_on_windows("os.getuid");
    return 0;
#endif
}

int64_t zap_os_geteuid(void) {
#if defined(ZAP_PLATFORM_POSIX)
    return (int64_t)geteuid();
#else
    zap_os_not_on_windows("os.geteuid");
    return 0;
#endif
}

int64_t zap_os_getgid(void) {
#if defined(ZAP_PLATFORM_POSIX)
    return (int64_t)getgid();
#else
    zap_os_not_on_windows("os.getgid");
    return 0;
#endif
}

int64_t zap_os_getegid(void) {
#if defined(ZAP_PLATFORM_POSIX)
    return (int64_t)getegid();
#else
    zap_os_not_on_windows("os.getegid");
    return 0;
#endif
}

/* os.getgroups() -> list[int64]: the process's supplementary group ids. */
void *zap_os_getgroups(void) {
#if defined(ZAP_PLATFORM_POSIX)
    int n = getgroups(0, NULL);
    if (n < 0) {
        zap_sys_fail_errno("os.getgroups", errno);
    }
    void *out = zap_list_new();
    if (n > 0) {
        gid_t *buf = (gid_t *)malloc((size_t)n * sizeof(gid_t));
        if (!buf) {
            zap_sys_fail_typed(ZAP_EXC_MEMORY_ERROR, "os.getgroups", "out of memory");
        }
        int m = getgroups(n, buf);
        if (m < 0) {
            int saved = errno;
            free(buf);
            zap_sys_fail_errno("os.getgroups", saved);
        }
        for (int i = 0; i < m; i++) {
            zap_list_push_i64(out, (int64_t)buf[i]);
        }
        free(buf);
    }
    return out;
#else
    zap_os_not_on_windows("os.getgroups");
    return NULL;
#endif
}

/* os.getlogin() -> str: the login name of the controlling terminal. Uses the
 * reentrant getlogin_r (plain getlogin shares a static buffer). */
void *zap_os_getlogin(void) {
#if defined(ZAP_PLATFORM_POSIX)
    char buf[256];
    int rc = getlogin_r(buf, sizeof(buf));
    if (rc != 0) {
        zap_sys_fail_errno("os.getlogin", rc);
    }
    return zap_str_new(buf, (int64_t)strlen(buf));
#else
    zap_os_not_on_windows("os.getlogin");
    return NULL;
#endif
}

/* os.getpgid(pid) -> int64: pid 0 means the calling process (POSIX). */
int64_t zap_os_getpgid(int64_t pid) {
#if defined(ZAP_PLATFORM_POSIX)
    pid_t r = getpgid((pid_t)pid);
    if (r < 0) {
        zap_sys_fail_errno("os.getpgid", errno);
    }
    return (int64_t)r;
#else
    (void)pid;
    zap_os_not_on_windows("os.getpgid");
    return 0;
#endif
}

/* os.setsid() -> int64: start a new session, returning its id. */
int64_t zap_os_setsid(void) {
#if defined(ZAP_PLATFORM_POSIX)
    pid_t r = setsid();
    if (r < 0) {
        zap_sys_fail_errno("os.setsid", errno);
    }
    return (int64_t)r;
#else
    zap_os_not_on_windows("os.setsid");
    return 0;
#endif
}

void zap_os_setuid(int64_t uid) {
#if defined(ZAP_PLATFORM_POSIX)
    if (setuid((uid_t)uid) != 0) {
        zap_sys_fail_errno("os.setuid", errno);
    }
#else
    (void)uid;
    zap_os_not_on_windows("os.setuid");
#endif
}

void zap_os_setgid(int64_t gid) {
#if defined(ZAP_PLATFORM_POSIX)
    if (setgid((gid_t)gid) != 0) {
        zap_sys_fail_errno("os.setgid", errno);
    }
#else
    (void)gid;
    zap_os_not_on_windows("os.setgid");
#endif
}

/* os.kill(pid, sig): sig 0 probes liveness without delivering a signal. */
void zap_os_kill(int64_t pid, int64_t sig) {
#if defined(ZAP_PLATFORM_POSIX)
    if (kill((pid_t)pid, (int)sig) != 0) {
        zap_sys_fail_errno("os.kill", errno);
    }
#else
    (void)pid;
    (void)sig;
    zap_os_not_on_windows("os.kill");
#endif
}

/* os.waitpid(pid, options) -> (pid, status): wait for a child and return the
 * reaped pid with its raw wait status, via a two-int64 handle. With WNOHANG and
 * no child ready, the reaped pid is 0 and status 0 (CPython parity). The wait
 * is wrapped in enter/leave_blocking so a concurrent STW GC need not stall on
 * it. NOTE: this must not target a process.Popen child — the Popen machinery
 * reaps its own children, and a double wait here would race it (ECHILD). */
void *zap_os_waitpid_open(int64_t pid, int64_t options) {
#if defined(ZAP_PLATFORM_POSIX)
    int zopts = 0;
    if (options & 1) {
        zopts |= WNOHANG; /* ZAP WNOHANG == 1 */
    }
    int status = 0;
    pid_t w;
    zap_enter_blocking();
    do {
        w = waitpid((pid_t)pid, &status, zopts);
    } while (w < 0 && errno == EINTR);
    zap_leave_blocking();
    if (w < 0) {
        zap_sys_fail_errno("os.waitpid", errno);
    }
    ZapStr *h = zap_str_alloc((int64_t)(2 * sizeof(int64_t)));
    int64_t *slot = (int64_t *)(void *)h->data;
    slot[0] = (int64_t)w;
    slot[1] = (int64_t)status;
    return h;
#else
    (void)pid;
    (void)options;
    zap_os_not_on_windows("os.waitpid");
    return NULL;
#endif
}
int64_t zap_os_waitpid_pid(void *h) {
    return ((const int64_t *)(const void *)((ZapStr *)h)->data)[0];
}
int64_t zap_os_waitpid_status(void *h) {
    return ((const int64_t *)(const void *)((ZapStr *)h)->data)[1];
}

/* os._exit(code): terminate immediately without flushing C stdio or running
 * atexit handlers (CPython parity). os.abort(): raise SIGABRT. Neither returns;
 * neither flushes buffered output. */
void zap_os_exit(int64_t code) { _exit((int)code); }
void zap_os_abort(void) { abort(); }

/* --- #1789: system / spawn / exec ----------------------------------------- */

/* os.system(cmd) -> int64: run cmd through the system shell, inheriting the
 * parent's stdio, and return the raw platform status (a wait-encoded status on
 * POSIX, the command's exit code on Windows) — CPython parity per platform.
 * Wrapped in enter/leave_blocking so a concurrent STW GC need not wait for the
 * child. system()'s internal waitpid targets only its own child, so it does not
 * disturb the process module's per-pid Popen reaping. */
int64_t zap_os_system(void *cmd_) {
    const char *cmd = zap_sys_cstr((const ZapStr *)cmd_, "os.system");
#if defined(ZAP_PLATFORM_POSIX)
    /* #1801: system() would hand the shell (and everything it runs) the
     * SIGPIPE ignore this process installed, and a shell cannot undo an ignore
     * it inherited. Spawn `/bin/sh -c cmd` with the default disposition
     * instead; the result is the same wait status system() returns. */
    posix_spawnattr_t spawn_attr;
    if (zap_spawn_sigattr(&spawn_attr)) {
        char *argv[] = {(char *)"sh", (char *)"-c", (char *)cmd, NULL};
        pid_t pid = 0;
        pthread_mutex_lock(&zap_os_env_lock);
        int rc = posix_spawn(&pid, "/bin/sh", NULL, &spawn_attr, argv, environ);
        pthread_mutex_unlock(&zap_os_env_lock);
        posix_spawnattr_destroy(&spawn_attr);
        if (rc != 0) {
            return (int64_t)(127 << 8); /* what system() reports for a shell that cannot run */
        }
        int status = 0;
        pid_t got;
        zap_enter_blocking();
        do {
            got = waitpid(pid, &status, 0);
        } while (got < 0 && errno == EINTR);
        zap_leave_blocking();
        return got < 0 ? -1 : (int64_t)status;
    }
#endif
    zap_enter_blocking();
    int rc = system(cmd);
    zap_leave_blocking();
    return (int64_t)rc;
}

#if defined(ZAP_PLATFORM_POSIX)
/* Marshal a list[str] argv into a malloc'd NULL-terminated char** (the string
 * bodies are GC buffers via zap_sys_cstr_copy, so only the array is freed). An
 * empty list or an embedded NUL raises before any allocation the caller must
 * undo. Shared by os.posix_spawn and the exec* family (#1789). */
static char **zap_os_spawn_argv(void *argv_, const char *op, int64_t *out_n) {
    int64_t n = zap_list_len(argv_);
    if (n < 1) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, op, "empty argument list");
    }
    zap_proc_check_argv(argv_, n, op);
    char **cargv = (char **)malloc(sizeof(char *) * (size_t)(n + 1));
    if (!cargv) {
        zap_sys_oom(op);
    }
    for (int64_t i = 0; i < n; i++) {
        cargv[i] = zap_sys_cstr_copy((const ZapStr *)zap_list_get_ptr(argv_, i));
    }
    cargv[n] = NULL;
    *out_n = n;
    return cargv;
}
#endif

/* os.posix_spawn(path, argv, env) -> int64 pid: launch `path` without forking
 * (the fork replacement). An empty env dict inherits the parent environment
 * (the Zap process convention). Raises OSError on failure (posix_spawn returns
 * the error number directly). */
int64_t zap_os_posix_spawn(void *path_, void *argv_, void *env_) {
#if defined(ZAP_PLATFORM_POSIX)
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.posix_spawn");
    int64_t n = 0;
    char **cargv = zap_os_spawn_argv(argv_, "os.posix_spawn", &n);
    pthread_mutex_lock(&zap_os_env_lock);
    char **built = zap_proc_build_envp((const ZapDict *)env_);
    char **envp = built ? built : environ;
    pid_t pid = 0;
    posix_spawnattr_t spawn_attr;
    int has_spawn_attr = zap_spawn_sigattr(&spawn_attr);
    int rc = posix_spawn(&pid, path, NULL, has_spawn_attr ? &spawn_attr : NULL, cargv, envp);
    if (has_spawn_attr) {
        posix_spawnattr_destroy(&spawn_attr);
    }
    pthread_mutex_unlock(&zap_os_env_lock);
    zap_proc_free_envp(built);
    free(cargv);
    if (rc != 0) {
        zap_sys_fail_errno("os.posix_spawn", rc);
    }
    return (int64_t)pid;
#else
    (void)path_;
    (void)argv_;
    (void)env_;
    zap_os_not_on_windows("os.posix_spawn");
    return 0;
#endif
}

/* os.execv(path, argv) / os.execvp(file, argv) / os.execve(path, argv, env):
 * replace the current process image. On success they never return; any return
 * is a failure and raises OSError. execvp searches PATH; execve takes an
 * explicit environment (empty dict inherits, the Zap process convention). */
void zap_os_execv(void *path_, void *argv_) {
#if defined(ZAP_PLATFORM_POSIX)
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.execv");
    int64_t n = 0;
    char **cargv = zap_os_spawn_argv(argv_, "os.execv", &n);
    pthread_mutex_lock(&zap_os_env_lock);
    int sigpipe_changed = zap_exec_sigpipe_default();
    execv(path, cargv);
    int e = errno;
    zap_exec_sigpipe_restore(sigpipe_changed);
    pthread_mutex_unlock(&zap_os_env_lock);
    free(cargv);
    zap_sys_fail_errno("os.execv", e);
#else
    (void)path_;
    (void)argv_;
    zap_os_not_on_windows("os.execv");
#endif
}

void zap_os_execvp(void *file_, void *argv_) {
#if defined(ZAP_PLATFORM_POSIX)
    const char *file = zap_sys_cstr((const ZapStr *)file_, "os.execvp");
    int64_t n = 0;
    char **cargv = zap_os_spawn_argv(argv_, "os.execvp", &n);
    pthread_mutex_lock(&zap_os_env_lock);
    int sigpipe_changed = zap_exec_sigpipe_default();
    execvp(file, cargv);
    int e = errno;
    zap_exec_sigpipe_restore(sigpipe_changed);
    pthread_mutex_unlock(&zap_os_env_lock);
    free(cargv);
    zap_sys_fail_errno("os.execvp", e);
#else
    (void)file_;
    (void)argv_;
    zap_os_not_on_windows("os.execvp");
#endif
}

void zap_os_execve(void *path_, void *argv_, void *env_) {
#if defined(ZAP_PLATFORM_POSIX)
    const char *path = zap_sys_cstr((const ZapStr *)path_, "os.execve");
    int64_t n = 0;
    char **cargv = zap_os_spawn_argv(argv_, "os.execve", &n);
    pthread_mutex_lock(&zap_os_env_lock);
    char **built = zap_proc_build_envp((const ZapDict *)env_);
    char **envp = built ? built : environ;
    int sigpipe_changed = zap_exec_sigpipe_default();
    execve(path, cargv, envp);
    int e = errno;
    zap_exec_sigpipe_restore(sigpipe_changed);
    pthread_mutex_unlock(&zap_os_env_lock);
    zap_proc_free_envp(built);
    free(cargv);
    zap_sys_fail_errno("os.execve", e);
#else
    (void)path_;
    (void)argv_;
    (void)env_;
    zap_os_not_on_windows("os.execve");
#endif
}

