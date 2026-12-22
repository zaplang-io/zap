/* =============================================================================
 * Windows A4 runtime integration smoke test (ticket #198, platform epic #158).
 *
 * This is the on-`windows-latest` verification that the A4 port of the C runtime
 * (`zaprt.c`) compiles, LINKS into a real executable against the MinGW-w64 /
 * MSYS2 runtime libraries, and RUNS — the milestone A4 is responsible for: a Zap
 * program can run on Windows. It drives the public runtime ABI directly from C
 * (the LLVM-backed Zap compiler is not yet built on Windows — see the PR body),
 * exercising exactly the subsystems A4 ported behind the `ZAP_PLATFORM_WINDOWS`
 * seam, end to end and integrated with the A1 context switch, A2 IOCP netpoller
 * and A3 primitives the same link pulls in:
 *
 *   T1  fs/io:   mkdtemp -> write_file -> read_file (byte-exact, O_BINARY) ->
 *                size -> is_file/exists -> listdir.
 *   T2  os/env:  setenv -> getenv/hasenv round-trip.
 *   T3  path:    os.path_join keeps '/'-joined output and tolerates a '\\' or a
 *                drive-absolute right operand (the logged Path::join gap).
 *   T4  crypto:  BCryptGenRandom-backed secure random fills the requested length.
 *   T5  net:     a Winsock listener binds an ephemeral port (socket/bind/listen/
 *                getsockname + IOCP/AFD netpoller registration) and closes.
 *   T6  sched:   a coroutine spawned on the M:N scheduler (A1 hand-asm context
 *                switch + Windows preempt wiring) sends over a channel and the
 *                main thread receives it — the headline "the scheduler runs on
 *                Windows" check — then zap_rt_join_all tears everything down.
 *   T7  timer:   a coroutine time.sleep parks on the fd-less IOCP scheduler timer
 *                (#1422) and resumes at its deadline, then hands a sentinel to
 *                main — proving the netpoller deadline park works on IOCP rather
 *                than falling back to the thread-pinning blocking sleep.
 *
 * Build (see the `windows-runtime` CI job): the shipping runtime TUs plus this
 * harness, linked against the MSYS2 mingw-w64-x86_64-{gc,pcre2,zlib,openssl}
 * import libraries and Winsock/BCrypt/DbgHelp. CPython is gated off for Windows
 * v1, so no `-lpython`. Exit 0 on success; any runtime fault/panic aborts (the
 * CI step fails), which is the intended pass/fail signal.
 * ========================================================================== */
#include <fcntl.h>
#include <io.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>
#include <windows.h>

/* The one-object string (RUNTIME-ABI.md, #837/D-0145): header + inline byte
 * payload as a flexible array member, matching the runtime layout so `z->data`
 * reads the contiguous bytes. */
typedef struct {
    int64_t len;
    char data[];
} ZapStr;

/* Public runtime ABI (subset) — defined in zaprt.c. */
extern void *zap_str_new(const char *data, int64_t len);
extern int64_t zap_str_len(void *s);
/* random (#1814) */
extern void *zap_random_new(int64_t system);
extern void zap_random_seed(void *handle, int64_t n);
extern double zap_random_f64(void *handle);
extern void *zap_random_randbytes(void *handle, int64_t n);
/* os / env */
extern void *zap_os_getcwd(void);
extern void zap_os_setenv(void *name, void *val);
extern void *zap_os_getenv(void *key, void *fallback);
extern void zap_os_putenv(void *key, void *value);
extern void zap_os_unsetenv(void *key);
extern int64_t zap_os_hasenv(void *name);
extern void *zap_os_path_join(void *a, void *b);
extern void *zap_os_listdir(void *path);
extern void zap_os_replace(void *src, void *dst);
/* sys metadata and streams */
extern void *zap_sys_argv(void);
extern void *zap_sys_executable(void);
extern void *zap_sys_stdout(void);
extern void *zap_sys_stderr(void);
extern void zap_sys_flush(void *stream);
extern void zap_print_options(int64_t fd, void *data, int64_t flush);
extern void *zap_list_get_ptr(void *list, int64_t i);
extern void *zap_sys_stdin(void);
extern void *zap_io_reader_new(int64_t fd);
extern void *zap_io_readline(void *reader);
extern void *zap_input(void *prompt);
extern void *zap_io_read(int64_t fd, int64_t n);
/* fs / io */
extern void *zap_fs_mkdtemp(void *prefix, void *suffix, void *dir);
extern void zap_fs_makedirs(void *path, int64_t mode, int64_t exist_ok);
extern int64_t zap_fs_is_dir(void *path);
extern void *zap_fs_walk(void *root, int64_t topdown, int64_t followlinks);
extern int64_t zap_fs_walk_count(void *handle);
extern int64_t zap_fs_write_file(void *path, void *data);
extern void *zap_fs_read_file(void *path);
extern int64_t zap_fs_size(void *path);
extern int64_t zap_fs_is_file(void *path);
extern int64_t zap_fs_exists(void *path);
/* collections */
extern int64_t zap_list_len(void *l);
extern void *zap_list_new(void);
extern void zap_list_push_ptr(void *l, void *v);
/* subprocess */
extern int64_t zap_popen_spawn(void *, void *, int64_t, void *, int64_t, int64_t, int64_t,
                              void *, void *, int64_t, int64_t, int64_t);
extern int64_t zap_popen_communicate(int64_t, void *, int64_t, double, int64_t);
extern int64_t zap_popen_wait(int64_t, double, int64_t);
extern int64_t zap_popen_write(int64_t, void *);
extern void *zap_popen_read(int64_t, int64_t, int64_t);
extern void *zap_popen_readline(int64_t, int64_t, int64_t);
extern void *zap_popen_take(int64_t, int64_t);
extern int64_t zap_popen_poll(int64_t);
extern int64_t zap_popen_returncode(int64_t);
extern void zap_popen_signal(int64_t, int64_t);
extern void zap_popen_close_stream_at(int64_t, int64_t);
extern void zap_popen_close(int64_t);
#if defined(ZAP_WIN_PROC_TEST)
extern int zap_win_proc_test_cancelled(int64_t, int);
#endif
extern void *zap_process_exec(void *, int64_t, void *, int64_t, void *, double, int64_t,
                              void *, int64_t, int64_t, int64_t, int64_t, void *, void *,
                              int64_t, int64_t);
extern int64_t zap_process_result_code(void *);
extern void *zap_process_result_stdout(void *);
/* crypto */
extern void *zap_crypto_file_digest(void *path, void *name);
extern void *zap_crypto_hexdigest(void *handle);
extern void *zap_crypto_shake_128(void *data, int64_t length);
extern void *zap_crypto_random_bytes(int64_t n);
/* net */
extern void *zap_net_listen(void *host, int64_t port);
extern int64_t zap_net_port(void *s);
extern void zap_net_close(void *s);
/* scheduler + channels */
extern void *zap_chan_new(int64_t cap);
extern void zap_spawn(void *fn, void *arg);
extern void *zap_scope_enter(int64_t);
extern void zap_scope_exit_cancel(void *);
extern void zap_spawn_scoped(void *, void *, void *, const char *);
extern void zap_chan_send_i64(void *ch, int64_t v);
extern int64_t zap_chan_recv_i64(void *ch);
extern void zap_rt_join_all(void);
extern void *zap_waitgroup_new(void);
extern void zap_waitgroup_add(void *wg, int64_t count);
extern int64_t zap_waitgroup_wait_timeout(void *wg, double seconds);
extern void *zap_once_new(void);
extern int64_t zap_once_begin(void *once);
extern void zap_once_abort(void *once);
extern void zap_once_end(void *once);
extern void *zap_rwmutex_new(void);
extern void zap_rwmutex_rlock(void *rw);
extern void zap_rwmutex_runlock(void *rw);
extern void zap_rwmutex_wlock(void *rw);
extern void zap_rwmutex_wunlock(void *rw);
extern void *zap_event_new(void);
extern void zap_event_set(void *event);
extern int64_t zap_event_wait_timeout(void *event, double seconds);
extern void *zap_sem_new(int64_t count);
extern int64_t zap_sem_acquire_timeout(void *sem, double seconds);
extern void zap_sem_release(void *sem);
extern void zap_sem_release_n(void *sem, int64_t n);
extern void *zap_bounded_sem_new(int64_t count);
extern void *zap_cond_new(void);
extern void zap_cond_acquire(void *cond);
extern int64_t zap_cond_wait_timeout(void *cond, double seconds);
extern void zap_cond_release(void *cond);
extern int64_t zap_threading_get_native_id(void);
/* scheduler-aware sleep (parks the coroutine on the netpoller timer, #1357/#1360) */
extern void zap_time_sleep_cancellable_ns(int64_t ns);

/* time runtime reads and calendar conversion (#1881) */
extern int64_t zap_clock_constant(int64_t selector);
extern int64_t zap_clock_gettime_ns(int64_t id);
extern double zap_clock_getres(int64_t id);
extern int64_t zap_time_process_cpu_ns(void);
extern int64_t zap_time_thread_cpu_ns(void);
extern void *zap_time_calendar_open(int64_t seconds, int64_t local);
extern int64_t zap_time_calendar_field(const void *calendar, int64_t index);
extern void *zap_time_strftime_handle(const void *calendar, void *format);
extern void *zap_time_strptime(const void *input, const void *format);
extern void zap_time_tzset(void);
extern int64_t zap_time_timezone_value(int64_t selector);

static int g_failures = 0;
#define CHECK(cond, label)                                                                     \
    do {                                                                                       \
        if (cond) {                                                                            \
            printf("ok   - %s\n", label);                                                      \
        } else {                                                                               \
            printf("FAIL - %s\n", label);                                                      \
            g_failures++;                                                                      \
        }                                                                                      \
        fflush(stdout);                                                                        \
    } while (0)

static void *s(const char *c) { return zap_str_new(c, (int64_t)strlen(c)); }
static int streq(void *zs, const char *c) {
    ZapStr *z = (ZapStr *)zs;
    size_t n = strlen(c);
    return z->len == (int64_t)n && memcmp(z->data, c, n) == 0;
}

/* T6 coroutine body: runs on a green stack via the A1 context switch. */
static void *producer(void *arg) {
    void *ch = arg;
    zap_chan_send_i64(ch, 0x5A33); /* 'Z3' */
    return NULL;
}

/* T7 coroutine body: sleep on the scheduler timer (the fd-less IOCP deadline
 * park, #1422), then hand a sentinel to main. If the park were broken the
 * coroutine would hang (CI timeout) rather than resume. */
static void *napper(void *arg) {
    void *ch = arg;
    zap_time_sleep_cancellable_ns(20LL * 1000000LL); /* 20ms */
    zap_chan_send_i64(ch, 0x5A37); /* 'Z7' */
    return NULL;
}

/* Queue a setter on this same worker, then park. With MAXPROCS=1 the only
 * worker must be released by the timed wait before the setter can run. */
static void *timed_setter(void *event) {
    zap_event_set(event);
    return NULL;
}

static void *timed_waiter(void *ch) {
    void *event = zap_event_new();
    zap_spawn((void *)timed_setter, event);
    zap_chan_send_i64(ch, zap_event_wait_timeout(event, 2.0));
    return NULL;
}

/* Inspect the reserved page through the installed Windows stack bounds. */
static void *check_coroutine_guard(void *result) {
    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    const char *usable = tib->StackLimit;
    MEMORY_BASIC_INFORMATION guard, stack;
    int good = usable && VirtualQuery(usable - 1, &guard, sizeof guard) &&
               VirtualQuery(usable, &stack, sizeof stack) &&
               guard.State == MEM_RESERVE && stack.State == MEM_COMMIT &&
               guard.AllocationBase == stack.AllocationBase;
    zap_chan_send_i64(result, good);
    return NULL;
}

static int check_print_flush(int fd, void *stream) {
    int pipefd[2];
    int saved = _dup(fd);
    if (saved < 0) {
        return 0;
    }
    if (_pipe(pipefd, 4096, O_BINARY) != 0) {
        _close(saved);
        return 0;
    }
    /* Drain any buffered output (the earlier `ok - ...` CHECK lines) to the real
     * descriptor first. stdout is full-buffered when piped, so without this the
     * pending bytes would be flushed into the capture pipe ahead of "one". */
    fflush(NULL);
    int ok = _dup2(pipefd[1], fd) == 0;
    _close(pipefd[1]);
    if (ok) {
        zap_print_options(fd, s("one"), 1);
        zap_sys_flush(stream);
        if (_dup2(saved, fd) == 0) {
            char text[3];
            ok = _read(pipefd[0], text, sizeof text) == sizeof text &&
                 memcmp(text, "one", sizeof text) == 0;
        } else {
            ok = 0;
        }
    }
    _close(saved);
    _close(pipefd[0]);
    return ok;
}

/* A child of this harness provides byte-exact I/O without a shell or a
 * separately deployed fixture. stderr is flooded before each echoed block. */
static int proc_child(const char *mode) {
    _setmode(0, _O_BINARY);
    _setmode(1, _O_BINARY);
    _setmode(2, _O_BINARY);
    if (strcmp(mode, "lines") == 0) {
        fputs("ready\r", stdout);
        fflush(stdout);
        if (getchar() != 'x') return 20;
        fputs("\nrest\r\n", stdout);
        return 7;
    }
    if (strcmp(mode, "wait") == 0) {
        Sleep(30000);
        return 21;
    }
    if (strcmp(mode, "delayed-echo") == 0) Sleep(200);
    if (strcmp(mode, "late") == 0) {
        Sleep(100);
        fputs("late output", stdout);
        return 0;
    }
    if (strcmp(mode, "grandchild") == 0) {
        char exe[32768], command[32768];
        if (!GetModuleFileNameA(NULL, exe, sizeof exe)) return 24;
        int n = snprintf(command, sizeof command, "\"%s\" --process-child late", exe);
        if (n < 0 || (size_t)n >= sizeof command) return 25;
        STARTUPINFOA si = {0};
        si.cb = sizeof si;
        PROCESS_INFORMATION pi;
        if (!CreateProcessA(exe, command, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 26;
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
        return 0;
    }
    char bytes[4096];
    size_t n;
    while ((n = fread(bytes, 1, sizeof bytes, stdin)) != 0) {
        if (fwrite(bytes, 1, n, stderr) != n ||
            fwrite(bytes, 1, n, stdout) != n || fflush(stdout) != 0) return 22;
    }
    return ferror(stdin) ? 23 : 0;
}

static void *proc_args(const char *mode) {
    char exe[32768];
    if (!GetModuleFileNameA(NULL, exe, sizeof exe)) abort();
    void *args = zap_list_new();
    zap_list_push_ptr(args, s(exe));
    zap_list_push_ptr(args, s("--process-child"));
    zap_list_push_ptr(args, s(mode));
    return args;
}

static int64_t proc_start(const char *mode, int64_t in, int64_t out, int64_t err, int text) {
    return zap_popen_spawn(proc_args(mode), NULL, 0, NULL, in, out, err, NULL, NULL, 0, -1, text);
}

#if defined(ZAP_WIN_PROC_TEST)
typedef struct {
    int64_t p;
    void *ready;
    int read_pipe;
    int cancelled;
} ProcWaitCase;

static void *proc_park(void *arg) {
    ProcWaitCase *test = arg;
    zap_chan_send_i64(test->ready, 1);
    test->cancelled = zap_win_proc_test_cancelled(test->p, test->read_pipe);
    return NULL;
}
#endif

static void test_process(void) {
    static char payload[1000000];
    memset(payload, 'x', sizeof payload);
    payload[0] = '\0';
    int64_t p = proc_start("echo", -1, -1, -1, 0);
    CHECK(zap_popen_communicate(p, zap_str_new(payload, sizeof payload), 1, 15, 1) == 1,
          "T16 communicate moves 1 MB in and drains both outputs");
    ZapStr *out = zap_popen_take(p, 1);
    CHECK(out->len == sizeof payload && memcmp(out->data, payload, sizeof payload) == 0,
          "T16 stdout is byte-exact");
    ZapStr *err = zap_popen_take(p, 2);
    CHECK(err->len == sizeof payload && memcmp(err->data, payload, sizeof payload) == 0,
          "T16 stderr is byte-exact");
    CHECK(zap_popen_poll(p) && zap_popen_returncode(p) == 0, "T16 poll caches exit status");

    p = proc_start("delayed-echo", -1, -1, -3, 0);
    CHECK(!zap_popen_communicate(p, zap_str_new(payload, sizeof payload), 1, 0.01, 1),
          "T16 communicate can time out while feeding stdin");
    CHECK(zap_popen_communicate(p, NULL, 0, 15, 1) == 1,
          "T16 communicate finishes sending pending stdin on retry");
    out = zap_popen_take(p, 1);
    CHECK(out->len == sizeof payload && memcmp(out->data, payload, sizeof payload) == 0,
          "T16 retry preserves every input byte exactly once");

    p = proc_start("lines", -1, -1, -3, 1);
    CHECK(streq(zap_popen_readline(p, 1, -1), "ready\n"), "T16 text readline translates CR");
    CHECK(zap_popen_write(p, s("x")) == 1, "T16 streaming stdin.write");
    zap_popen_close_stream_at(p, 0);
    zap_popen_close_stream_at(p, 0);
    CHECK(streq(zap_popen_read(p, 1, -1), "rest\n"), "T16 split CRLF and read to EOF");
    CHECK(streq(zap_popen_read(p, 1, 1), ""), "T16 repeated EOF");
    CHECK(zap_popen_wait(p, 15, 1) == 1 && zap_popen_wait(p, 0, 1) == 1 &&
              zap_popen_returncode(p) == 7,
          "T16 wait returns and caches the native exit code");
    zap_popen_close(p);

    p = proc_start("wait", -3, -1, -2, 0);
    CHECK(zap_popen_wait(p, 0.01, 1) == 0 && !zap_popen_poll(p),
          "T16 wait deadline leaves the child alive");
    CHECK(!zap_popen_communicate(p, NULL, 0, 0.01, 1),
          "T16 communicate deadline cancels an in-flight read");
    zap_popen_signal(p, 15);
    CHECK(zap_popen_communicate(p, NULL, 0, 15, 1) == 1,
          "T16 communicate can resume after a timeout");
    CHECK(streq(zap_popen_take(p, 1), "") && zap_popen_returncode(p) == 1,
          "T16 terminate produces the Windows exit code");

    void *run = zap_process_exec(proc_args("grandchild"), 0, NULL, 0, NULL, 15, 1, NULL, 0,
                                 -3, -1, -3, NULL, NULL, 0, -1);
    CHECK(zap_process_result_code(run) == 0 &&
              streq(zap_process_result_stdout(run), "late output"),
          "T16 run drains output written after the direct child exits");

#if defined(ZAP_WIN_PROC_TEST)
    p = proc_start("wait", -3, -1, -3, 0);
    ProcWaitCase waits[2] = {{p, zap_chan_new(1), 0, 0}, {p, zap_chan_new(1), 1, 0}};
    void *scope = zap_scope_enter(0);
    zap_spawn_scoped((void *)proc_park, &waits[0], scope, "process wait");
    zap_spawn_scoped((void *)proc_park, &waits[1], scope, "process read");
    for (int i = 0; i < 2; i++) (void)zap_chan_recv_i64(waits[i].ready);
    Sleep(50);
    ULONGLONG start = GetTickCount64();
    zap_scope_exit_cancel(scope);
    CHECK(waits[0].cancelled && waits[1].cancelled && GetTickCount64() - start < 5000 &&
              !zap_popen_poll(p),
          "T16 scope cancellation wakes the parked wait and pipe read, leaving the child alive");
    zap_popen_signal(p, 9);
    CHECK(zap_popen_wait(p, 15, 1) == 1 && zap_popen_returncode(p) == 1,
          "T16 kill and wait still work after cancellation");
    zap_popen_close(p);
#endif
}

int main(int argc, char **argv) {
    if (argc == 3 && strcmp(argv[1], "--process-child") == 0) return proc_child(argv[2]);
    if (argc > 1) {
        void *args = zap_sys_argv();
        CHECK(zap_list_len(args) == 5, "T0 Windows argv count");
        if (zap_list_len(args) == 5) {
            CHECK(streq(zap_list_get_ptr(args, 0), "fixture.zap"), "T0 run source path");
            CHECK(streq(zap_list_get_ptr(args, 1), "two words"), "T0 spaces in argv");
            CHECK(streq(zap_list_get_ptr(args, 2), ""), "T0 empty argv");
            CHECK(streq(zap_list_get_ptr(args, 3), "--"), "T0 literal separator");
            CHECK(streq(zap_list_get_ptr(args, 4), "\xe9\x9b\xaa"), "T0 Unicode argv");
        }
        CHECK(GetEnvironmentVariableW(L"_ZAP_INTERNAL_RUN_ARGV0", NULL, 0) == 0,
              "T0 launch metadata consumed");
    }
    ZapStr *image = zap_sys_executable();
    CHECK(image->len > 4 && memcmp(image->data + image->len - 4, ".exe", 4) == 0,
          "T0 executable identifies the Windows image");
    CHECK(image->len > 3 && (image->data[1] == ':' || image->data[0] == '\\'),
          "T0 Windows executable path is absolute");
    CHECK(check_print_flush(1, zap_sys_stdout()), "T0 flush stdout to pipe");
    CHECK(check_print_flush(2, zap_sys_stderr()), "T0 flush stderr to pipe");

    printf("== Zap Windows A4 runtime smoke ==\n");

    /* T1 fs/io: temp dir, byte-exact write/read, size, predicates, listdir. */
    void *dir = zap_fs_mkdtemp(s("tmp"), s(""), s(""));
    CHECK(((ZapStr *)dir)->len > 0, "T1 mkdtemp returns a path");
    void *file = zap_os_path_join(dir, s("data.bin"));
    const char payload[] = "zap\r\nwin\x00\x01\x02tail"; /* embedded NUL + CRLF */
    void *data = zap_str_new(payload, (int64_t)sizeof(payload) - 1);
    zap_fs_write_file(file, data);
    void *back = zap_fs_read_file(file);
    CHECK(((ZapStr *)back)->len == (int64_t)sizeof(payload) - 1 &&
              memcmp(((ZapStr *)back)->data, payload, sizeof(payload) - 1) == 0,
          "T1 read_file is byte-exact (O_BINARY, no CRLF/NUL mangling)");
    void *digest = zap_crypto_file_digest(file, s("SHA256"));
    CHECK(streq(zap_crypto_hexdigest(digest),
                "dae7cd80a3c8b2e86af65e9126644dea8c5de9251b820ec364361dfdd031b9fd"),
          "T1 file_digest reads binary data unchanged");
    CHECK(streq(zap_crypto_shake_128(s("abc"), 16), "5881092dd818bf5cf8a3ddb793fbcba7"),
          "T1 SHAKE128 uses the Windows OpenSSL backend");
    CHECK(zap_fs_size(file) == (int64_t)sizeof(payload) - 1, "T1 fs.size matches");
    CHECK(zap_fs_is_file(file) == 1 && zap_fs_exists(file) == 1, "T1 is_file/exists");
    void *bad_file = zap_os_path_join(dir, zap_str_new("data.bin\0.bak", 13));
    CHECK(!zap_fs_exists(bad_file) && !zap_fs_is_file(bad_file),
          "T1 path queries reject embedded NUL before looking up the prefix");
    CHECK(zap_list_len(zap_os_listdir(dir)) == 1, "T1 listdir sees the one file");

    void *nested = zap_os_path_join(dir, s("one\\two\\"));
    zap_fs_makedirs(nested, 0700, 0);
    zap_fs_makedirs(nested, 0777, 1);
    CHECK(zap_fs_is_dir(zap_os_path_join(dir, s("one/two"))),
          "T1 makedirs creates nested entries on a drive-qualified path");

    CHECK(zap_fs_walk_count(zap_fs_walk(dir, 1, 0)) == 3,
          "T1 walk visits root and both levels of the nested directory");
    ZapStr *root_path = (ZapStr *)dir;
    char link[MAX_PATH], target[MAX_PATH], cycle[MAX_PATH];
    CHECK(root_path->len < MAX_PATH - 20, "T1 temp path fits Windows link test");
    snprintf(link, sizeof link, "%.*s\\alias", (int)root_path->len, root_path->data);
    snprintf(target, sizeof target, "%.*s\\one\\two", (int)root_path->len, root_path->data);
    snprintf(cycle, sizeof cycle, "%s\\loop", target);
    /* Flag 0x2 enables unprivileged creation when Windows Developer Mode is on. */
    if (CreateSymbolicLinkA(link, target, SYMBOLIC_LINK_FLAG_DIRECTORY | 0x2) ||
        CreateSymbolicLinkA(link, target, SYMBOLIC_LINK_FLAG_DIRECTORY)) {
        CHECK(CreateSymbolicLinkA(cycle, "..\\..", SYMBOLIC_LINK_FLAG_DIRECTORY | 0x2) ||
              CreateSymbolicLinkA(cycle, "..\\..", SYMBOLIC_LINK_FLAG_DIRECTORY),
              "T1 create an ancestor symlink");
        CHECK(zap_fs_walk_count(zap_fs_walk(dir, 1, 0)) == 3,
              "T1 default walk skips directory reparse points");
        CHECK(zap_fs_walk_count(zap_fs_walk(dir, 0, 1)) == 4,
              "T1 following a directory alias still terminates at a cycle");
        CHECK(RemoveDirectoryA(cycle) && RemoveDirectoryA(link), "T1 remove directory links");
    } else {
        CHECK(GetLastError() == ERROR_PRIVILEGE_NOT_HELD, "T1 symlink creation failure");
        puts("T1 directory links require Windows symlink privileges");
    }

    void *replacement = zap_os_path_join(dir, s("replacement.bin"));
    zap_fs_write_file(replacement, s("replacement"));
    zap_os_replace(replacement, file);
    CHECK(streq(zap_fs_read_file(file), "replacement") && !zap_fs_exists(replacement),
          "T1 os.replace overwrites the destination on Windows");

    /* T2 os/env round-trip. */
    zap_os_setenv(s("ZAP_WIN_SMOKE"), s("hello-win"));
    CHECK(zap_os_hasenv(s("ZAP_WIN_SMOKE")) == 1, "T2 hasenv after setenv");
    CHECK(streq(zap_os_getenv(s("ZAP_WIN_SMOKE"), NULL), "hello-win"), "T2 getenv round-trip");
    const char bad_key[] = "ZAP_WIN_SMOKE\0suffix";
    CHECK(!zap_os_hasenv(zap_str_new(bad_key, sizeof(bad_key) - 1)),
          "T2 hasenv rejects embedded NUL before looking up the prefix");
    CHECK(((ZapStr *)zap_os_getcwd())->len > 0, "T2 getcwd");

    void *env_key = s("ZAP_WIN_UNICODE");
    zap_os_unsetenv(env_key);
    CHECK(!zap_os_hasenv(env_key) && zap_os_getenv(env_key, NULL) == NULL,
          "T2 missing variable has a null optional result");
    CHECK(streq(zap_os_getenv(env_key, s("fallback")), "fallback"),
          "T2 missing variable returns its fallback");
    zap_os_putenv(env_key, s(""));
    CHECK(zap_os_hasenv(env_key) && streq(zap_os_getenv(env_key, NULL), ""),
          "T2 empty variable is present in the native Windows environment");
    zap_os_putenv(env_key, s("\xcf\x80=\xe5\x80\xa4"));
    CHECK(streq(zap_os_getenv(env_key, NULL), "\xcf\x80=\xe5\x80\xa4"),
          "T2 Unicode and equals round-trip through Windows environment");
    wchar_t native[16];
    CHECK(GetEnvironmentVariableW(L"ZAP_WIN_UNICODE", native, 16) == 3 &&
              wcscmp(native, L"\x03c0=\x5024") == 0,
          "T2 Windows children inherit the native UTF-16 value");
    zap_os_unsetenv(env_key);
    CHECK(GetEnvironmentVariableW(L"ZAP_WIN_UNICODE", native, 16) == 0 &&
              GetLastError() == ERROR_ENVVAR_NOT_FOUND,
          "T2 unset removes the value from the native Windows environment");

    /* T3 path_join: '/'-joined output; '\\' and drive-absolute right operands. */
    CHECK(streq(zap_os_path_join(s("a/b"), s("c")), "a/b/c"), "T3 join inserts '/'");
    CHECK(streq(zap_os_path_join(s("a/b/"), s("c")), "a/b/c"), "T3 join no double sep ('/')");
    CHECK(streq(zap_os_path_join(s("a\\b"), s("c")), "a\\b/c"),
          "T3 join tolerates a trailing '\\'");
    CHECK(streq(zap_os_path_join(s("a"), s("C:\\x")), "C:\\x"),
          "T3 drive-absolute right operand replaces left");

    /* T4 crypto secure random (BCryptGenRandom). */
    void *rnd = zap_crypto_random_bytes(32);
    CHECK(((ZapStr *)rnd)->len == 32, "T4 crypto.random_bytes length");

    /* T5 net: ephemeral Winsock listener + netpoller registration. */
    void *lst = zap_net_listen(s("127.0.0.1"), 0);
    int64_t port = zap_net_port(lst);
    CHECK(port > 0 && port < 65536, "T5 net.listen binds an ephemeral port");
    zap_net_close(lst);

    zap_os_setenv(s("MAXPROCS"), s("1"));

    /* T6 the M:N scheduler runs a coroutine on Windows (A1 ctx switch + A4). */
    void *ch = zap_chan_new(1);
    zap_spawn((void *)producer, ch);
    int64_t got = zap_chan_recv_i64(ch);
    CHECK(got == 0x5A33, "T6 coroutine -> channel -> main round-trip");

    /* T7 a coroutine time.sleep parks on the fd-less IOCP scheduler timer (#1422)
     * and resumes at its deadline (vs. the thread-pinning blocking fallback). */
    void *ch2 = zap_chan_new(1);
    zap_spawn((void *)napper, ch2);
    int64_t slept = zap_chan_recv_i64(ch2);
    CHECK(slept == 0x5A37, "T7 coroutine time.sleep parks on the IOCP timer and resumes");

    void *ch3 = zap_chan_new(1);
    zap_spawn((void *)timed_waiter, ch3);
    CHECK(zap_chan_recv_i64(ch3) == 1, "T8 timed wait lets the only worker run a setter");

    void *sem = zap_sem_new(0);
    CHECK(!zap_sem_acquire_timeout(sem, 0.005), "T8 native timed waiter expires");
    zap_sem_release(sem);
    CHECK(zap_sem_acquire_timeout(sem, 0.0), "T8 expiry does not consume the next permit");

    void *cond = zap_cond_new();
    zap_cond_acquire(cond);
    zap_cond_acquire(cond);
    CHECK(!zap_cond_wait_timeout(cond, 0.005), "T9 a recursive condition wait expires");
    zap_cond_release(cond);
    zap_cond_release(cond);
    CHECK(zap_threading_get_native_id() > 0, "T9 Windows exposes a native thread id");

    void *bounded = zap_bounded_sem_new(2);
    CHECK(zap_sem_acquire_timeout(bounded, 0.0) &&
              zap_sem_acquire_timeout(bounded, 0.0) &&
              !zap_sem_acquire_timeout(bounded, 0.0),
          "T10 bounded semaphore exhausts its initial permits");
    zap_sem_release_n(bounded, 2);
    CHECK(zap_sem_acquire_timeout(bounded, 0.0) &&
              zap_sem_acquire_timeout(bounded, 0.0),
          "T10 release(n) restores exactly n permits");

    int64_t monotonic = zap_clock_constant(1);
    CHECK(zap_clock_gettime_ns(monotonic) > 0 && zap_clock_getres(monotonic) > 0.0,
          "T11 read the native monotonic clock and resolution");
    int64_t process_cpu = zap_time_process_cpu_ns();
    int64_t thread_cpu = zap_time_thread_cpu_ns();
    CHECK(process_cpu >= 0 && zap_time_process_cpu_ns() >= process_cpu &&
              thread_cpu >= 0 && zap_time_thread_cpu_ns() >= thread_cpu,
          "T11 read process and thread CPU clocks");
    void *before_epoch = zap_time_calendar_open(-1, 0);
    CHECK(zap_time_calendar_field(before_epoch, 0) == 1969 &&
              streq(zap_time_strftime_handle(before_epoch, s("%Y-%m-%d %H:%M:%S %Z")),
                    "1969-12-31 23:59:59 UTC"),
          "T11 UTC calendar and formatter handle pre-epoch timestamps");
    void *parsed = zap_time_strptime(s("1900-01-01"), s("%Y-%m-%d"));
    CHECK(zap_time_calendar_field(parsed, 0) == 1900 &&
              zap_time_calendar_field(parsed, 6) == 0,
          "T11 parser derives weekdays before the epoch");
    zap_os_setenv(s("TZ"), s("UTC0"));
    zap_time_tzset();
    CHECK(zap_time_timezone_value(0) == 0 && zap_time_timezone_value(2) == 0,
          "T11 tzset reloads the CRT timezone");

    /* T12 random: independent seeded handles and the Windows CNG source. */
    void *rng_a = zap_random_new(0);
    void *rng_b = zap_random_new(0);
    zap_random_seed(rng_a, 17);
    zap_random_seed(rng_b, -17);
    CHECK(zap_random_f64(rng_a) == zap_random_f64(rng_b),
          "T12 independent generators use the seed magnitude");
    void *sysrng = zap_random_new(1);
    double draw = zap_random_f64(sysrng);
    CHECK(draw >= 0.0 && draw < 1.0 &&
              zap_str_len(zap_random_randbytes(sysrng, 65537)) == 65537,
          "T12 SystemRandom draws from BCrypt across multiple blocks");

    /* T13 synchronization ABI on both Windows collectors. */
    void *wg = zap_waitgroup_new();
    zap_waitgroup_add(wg, 1);
    CHECK(!zap_waitgroup_wait_timeout(wg, 0.005), "T13 native WaitGroup wait expires");
    zap_waitgroup_add(wg, -1);
    CHECK(zap_waitgroup_wait_timeout(wg, 0), "T13 drained WaitGroup is reusable");
    void *once = zap_once_new();
    CHECK(zap_once_begin(once), "T13 fresh Once elects an initializer");
    zap_once_abort(once);
    CHECK(zap_once_begin(once), "T13 aborted Once can retry");
    zap_once_end(once);
    CHECK(!zap_once_begin(once), "T13 completed Once elects no new initializer");

    void *rw = zap_rwmutex_new();
    zap_rwmutex_rlock(rw);
    zap_rwmutex_rlock(rw);
    zap_rwmutex_runlock(rw);
    zap_rwmutex_runlock(rw);
    zap_rwmutex_wlock(rw);
    zap_rwmutex_wunlock(rw);
    puts("ok   - T13 RWMutex admits shared readers and a subsequent writer");

    /* Exercise the runtime stdin path even when no Windows Zap compiler is built. */
    int input_pipe[2];
    if (_pipe(input_pipe, 4096, O_BINARY) != 0 ||
        _dup2(input_pipe[0], 0) != 0) {
        perror("prepare stdin pipe");
        return 1;
    }
    if (input_pipe[0] != 0) _close(input_pipe[0]);
    const char sample[] = "one\ntwo\r\nxyz";
    CHECK(_write(input_pipe[1], sample, sizeof sample - 1) == sizeof sample - 1,
          "T14 feed stdin");
    _close(input_pipe[1]);
    CHECK(zap_sys_stdin() == zap_io_reader_new(0), "T14 canonical stdin handle");
    CHECK(streq(zap_io_readline(zap_sys_stdin()), "one\n"), "T14 readline");
    CHECK(streq(zap_input(NULL), "two"), "T14 input sees buffered CRLF");
    CHECK(streq(zap_io_read(0, 2), "xy"), "T14 descriptor read sees buffered tail");
    CHECK(streq(zap_io_readline(zap_sys_stdin()), "z"), "T14 unterminated final line");
    CHECK(streq(zap_io_readline(zap_sys_stdin()), ""), "T14 EOF");

    void *guard_result = zap_chan_new(1);
    zap_spawn(check_coroutine_guard, guard_result);
    CHECK(zap_chan_recv_i64(guard_result) == 1, "T15 guard lies outside readable stack pages");

    test_process();
    zap_rt_join_all();

    if (g_failures == 0) {
        printf("ALL PASS: Zap runtime runs on Windows (A4)\n");
        return 0;
    }
    printf("FAILURES: %d\n", g_failures);
    return 1;
}
