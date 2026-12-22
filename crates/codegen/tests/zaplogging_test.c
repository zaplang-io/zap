#define _POSIX_C_SOURCE 200809L
#if defined(__APPLE__)
#define _DARWIN_C_SOURCE 1
#endif
#define ZAP_PLATFORM_POSIX 1
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <pthread.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

/* The GC stubs below (`zap_buf`/`zap_obj`) are bump/`malloc` allocators that
 * never free, and the module config persists to exit, so the deliberate leaks
 * are expected. Switch off LeakSanitizer (ASan on Linux enables it by default)
 * while keeping the address and undefined-behavior checks on.
 * `__asan_default_options` is the weak hook ASan reads at startup. */
const char *__asan_default_options(void) { return "detect_leaks=0"; }

typedef struct { int64_t len; char data[]; } ZapStr;
enum { ZAP_EXC_BASE = 1, ZAP_EXC_EXCEPTION = 2, ZAP_EXC_VALUE_ERROR = 3, ZAP_EXC_TYPE_ERROR = 4, ZAP_EXC_LOOKUP_ERROR = 5, ZAP_EXC_INDEX_ERROR = 6, ZAP_EXC_KEY_ERROR = 7, ZAP_EXC_ARITHMETIC_ERROR = 8, ZAP_EXC_ZERO_DIVISION_ERROR = 9, ZAP_EXC_RUNTIME_ERROR = 10, ZAP_EXC_STOP_ITERATION = 11, ZAP_EXC_CANCELLED = 12, ZAP_EXC_EXCEPTION_GROUP = 13, ZAP_EXC_SCOPE_TIMEOUT = 14, ZAP_EXC_TIMEOUT_ERROR = 15, ZAP_EXC_ASSERTION_ERROR = 16, ZAP_EXC_EOF_ERROR = 17, ZAP_EXC_MEMORY_ERROR = 18, ZAP_EXC_OS_ERROR = 19, ZAP_EXC_FILE_NOT_FOUND_ERROR = 20, ZAP_EXC_RESPONSE_TOO_LARGE_ERROR = 21, ZAP_EXC_NULL_REFERENCE_ERROR = 22, ZAP_EXC_REGEX_ERROR = 23, ZAP_EXC_ATTRIBUTE_ERROR = 24, ZAP_EXC_OVERFLOW_ERROR = 25, ZAP_EXC_BROKEN_BARRIER_ERROR = 26, ZAP_EXC_FILE_EXISTS_ERROR = 27, ZAP_EXC_PERMISSION_ERROR = 28, ZAP_EXC_IS_A_DIRECTORY_ERROR = 29, ZAP_EXC_NOT_A_DIRECTORY_ERROR = 30, ZAP_EXC_ZLIB_ERROR = 31, ZAP_EXC_LINALG_ERROR = 32, ZAP_EXC_HTTP_ERROR = 33, ZAP_EXC_CONNECTION_ERROR = 34, ZAP_EXC_BROKEN_PIPE_ERROR = 35, ZAP_EXC_CONNECTION_ABORTED_ERROR = 36, ZAP_EXC_CONNECTION_REFUSED_ERROR = 37, ZAP_EXC_CONNECTION_RESET_ERROR = 38, ZAP_EXC_GAI_ERROR = 39,
    ZAP_EXC_ITIMER_ERROR = 43,
    /* #2016: the shutil copy error leaves, referenced by zap_log_exception_name's
     * id->name table in logging.inc.c (this harness compiles that fragment in
     * isolation, so it must stub every ZAP_EXC_* the table indexes). */
    ZAP_EXC_SAME_FILE_ERROR = 47,
    ZAP_EXC_SPECIAL_FILE_ERROR = 48,
    /* #1950: AEAD authentication failure, also indexed by that table. */
    ZAP_EXC_INVALID_TAG = 49,
    ZAP_EXC_STATISTICS_ERROR = 50,
    /* #1796/#1791: io text-decode fault + wrong-direction file op, also indexed. */
    ZAP_EXC_UNICODE_DECODE_ERROR = 51,
    ZAP_EXC_UNSUPPORTED_OPERATION = 52,
    /* #2073: concurrent.futures failure types, also indexed by that table. */
    ZAP_EXC_CANCELLED_ERROR = 53,
    ZAP_EXC_INVALID_STATE_ERROR = 54,
    ZAP_EXC_BROKEN_EXECUTOR = 55,
    ZAP_EXC_BROKEN_THREAD_POOL = 56,
    ZAP_EXC_ARGUMENT_ERROR = 57,
    ZAP_EXC_JSON_DECODE_ERROR = 58,
    /* #2519: str.encode strict failure, also indexed by that table. */
    ZAP_EXC_UNICODE_ENCODE_ERROR = 59,
    ZAP_EXC_XML_PARSE_ERROR = 60,
    /* #2053: the process failure types, also indexed by that table. */
    ZAP_EXC_SUBPROCESS_ERROR = 61,
    ZAP_EXC_CALLED_PROCESS_ERROR = 62,
    ZAP_EXC_TIMEOUT_EXPIRED = 63,
    /* #2129: the YAML failure type, also indexed by that table. */
    ZAP_EXC_YAML_ERROR = 64,
};

typedef struct { int64_t len; int64_t *data; } ZapList;
typedef struct {
    int64_t len, cap;
    int64_t *data, *keys;
    uint8_t *tags;
} ZapDict;
enum { ZAP_TAG_TOMB = 1 };
static const uint8_t *zap_d_tags(const ZapDict *dict) { return dict->tags; }
static const int64_t *zap_d_keys(const ZapDict *dict) { return dict->keys; }
typedef struct { int64_t type_id; const ZapStr *message; } ZapException;
static int64_t zap_dict_sv_slot(ZapDict *dict, const char *data, int64_t len) {
    (void)dict;
    (void)data;
    (void)len;
    return -1;
}
static int64_t *zap_d_vals(const ZapDict *dict) { return dict->data; }

static jmp_buf caught;

static _Noreturn void zap_sys_fail_typed(int code, const char *op, const char *detail) {
    assert((code == ZAP_EXC_VALUE_ERROR || code == ZAP_EXC_OS_ERROR) && op && detail);
    longjmp(caught, 1);
}

static void zap_np_lock(pthread_mutex_t *m) { assert(pthread_mutex_lock(m) == 0); }
static void zap_np_unlock(pthread_mutex_t *m) { assert(pthread_mutex_unlock(m) == 0); }
static int64_t zap_time_wall_ns(void) { return INT64_C(123456789); }
static int64_t zap_time_monotonic_ns(void) { return 7; }
static int64_t zap_os_getpid(void) { return (int64_t)getpid(); }
int64_t zap_threading_get_native_id(void) { return 17; }
static const char *zap_log_task_name(void) { return "test-task"; }
static void *zap_buf(int64_t n) { return malloc((size_t)n); }

static void *zap_str_new(const char *data, int64_t len) {
    ZapStr *result = malloc(sizeof(*result) + (size_t)len);
    assert(result);
    result->len = len;
    memcpy(result->data, data, (size_t)len);
    return result;
}

/* Dictionary operations are covered by the compiled golden. */
static void *zap_list_new(void) { abort(); }
static void zap_list_push_ptr(void *list, void *ptr) { (void)list; (void)ptr; abort(); }
static void *zap_set_new(void) { abort(); }
static void zap_set_add_str(void *set, void *value) { (void)set; (void)value; abort(); }
static void *zap_dict_new(void) { abort(); }
static void zap_dict_set_str_i64(void *dict, void *key, int64_t value) {
    (void)dict;
    (void)key;
    (void)value;
    abort();
}

#include <stddef.h>
typedef struct {
    size_t size;
    int kind, n_ptrs;
    const int32_t *offsets;
    uint64_t type_id;
    const char *name;
} ZapTypeDesc;
enum { ZAP_TD_PRECISE };
static void *zap_obj(const ZapTypeDesc *desc) { return calloc(1, desc->size); }
static void zap_gc_add_root(void **slot) { (void)slot; }
static void zap_gc_write_barrier(void **slot) { (void)slot; }

#if !defined(__APPLE__)
static void zap_np_enter(void) {}
static void zap_np_leave(void) {}
#endif
#include "../src/runtime/pipe_write.inc.c"
#include "../src/runtime/logging.inc.c"
#include "../src/runtime/logging_dispatch.inc.c"

static ZapStr *str(ZapLogText text) {
    ZapStr *result = malloc(sizeof(*result) + text.len);
    assert(result);
    result->len = (int64_t)text.len;
    memcpy(result->data, text.data, text.len);
    return result;
}

static void expect_format(ZapLogText format, ZapLogText message, ZapLogText expected) {
    ZapSB out = {0};
    ZapLogRecordView record = {.level = 30, .name = g_log_root.name,
                               .created = zap_time_wall_ns(), .message = message};
    assert(zap_log_format(&out, format, &record, NULL, (ZapLogMapping){0}, NULL));
    assert(zap_log_equal((ZapLogText){out.p, out.len}, expected));
    free(out.p);
}

static void test_formats(void) {
    expect_format(ZAP_LOG_TEXT(ZAP_LOG_DEFAULT_FMT), ZAP_LOG_TEXT("m"),
                  ZAP_LOG_TEXT("WARNING:root:m"));
    expect_format(ZAP_LOG_TEXT("%(levelname)-8s|%(message)5s|%%"),
                  ZAP_LOG_TEXT("m"), ZAP_LOG_TEXT("WARNING |    m|%"));
    expect_format(ZAP_LOG_TEXT("%(message)4.2s"),
                  ZAP_LOG_TEXT("é🙂a"), ZAP_LOG_TEXT("  é🙂"));
    expect_format(ZAP_LOG_TEXT("A\0B%(message)s"), ZAP_LOG_TEXT("a\0b"),
                  ZAP_LOG_TEXT("A\0Ba\0b"));
    assert(setenv("TZ", "UTC0", 1) == 0);
    tzset();
    expect_format(ZAP_LOG_TEXT("%(asctime)s %(message)s"), ZAP_LOG_TEXT("m"),
                  ZAP_LOG_TEXT("1970-01-01 00:00:00,123 m"));

    const char *invalid[] = {
        "plain", "%%", "%s", "%(name)d", "%(message)*s", "%(message)1000001s",
        "%(missing)s %(message)s", "%(message)s %", "%(message", "%()s",
    };
    for (size_t i = 0; i < sizeof invalid / sizeof *invalid; ++i) {
        assert(!zap_log_format(NULL, (ZapLogText){invalid[i], strlen(invalid[i])},
                               NULL, NULL, (ZapLogMapping){0}, NULL));
    }
}

static void test_configuration(void) {
    int fds[2];
    assert(pipe(fds) == 0);
    zap_logging_set_stream(fds[1]);
    zap_logging_set_level(10);
    assert(zap_logging_get_level() == 10);
    ZapStr *fmt = str(ZAP_LOG_TEXT(""));
    zap_logging_set_format_fields(fmt, NULL);
    free(fmt);
    ZapStr *invalid = str(ZAP_LOG_TEXT("%(missing)s"));
    if (setjmp(caught) == 0) {
        zap_logging_set_format_fields(invalid, NULL);
        abort();
    }
    free(invalid);
    ZapStr *msg = str(ZAP_LOG_TEXT("a\0b"));
    zap_logging_log(9, msg);
    zap_logging_log(10, msg);
    free(msg);
    assert(close(fds[1]) == 0);
    char data[32];
    assert(read(fds[0], data, sizeof data) == 4);
    assert(memcmp(data, "a\0b\n", 4) == 0);
    assert(close(fds[0]) == 0);
    zap_log_free(g_log_fmt);
    g_log_fmt = (ZapLogText){0};
}

static void *drain_pipe(void *context) {
    int fd = *(int *)context;
    char data[4096];
    size_t total = 0;
    ssize_t got;
    while ((got = read(fd, data, sizeof data)) > 0) {
        for (ssize_t i = 0; i < got; ++i) assert(data[i] == 'x');
        total += (size_t)got;
    }
    assert(got == 0 && total == 256 * 1024);
    return NULL;
}

static void test_stream_errors(void) {
    /* `fd` is modified and read across setjmp/longjmp, so it must be volatile
     * (its value after longjmp is otherwise indeterminate; GCC -Wclobbered). */
    for (volatile int64_t fd = -1; fd != 0; fd = fd < 0 ? INT64_C(4294967297) : 0) {
        if (setjmp(caught) == 0) {
            zap_logging_set_stream(fd);
            abort();
        }
    }

    int fds[2], errors[2];
    assert(pipe(fds) == 0 && pipe(errors) == 0);
    assert(close(fds[0]) == 0);
    int saved_err = dup(STDERR_FILENO);
    assert(saved_err >= 0 && dup2(errors[1], STDERR_FILENO) == STDERR_FILENO);
    assert(close(errors[1]) == 0);
    zap_logging_set_stream(fds[1]);
    ZapStr *msg = str(ZAP_LOG_TEXT("broken"));
    zap_logging_log(30, msg);  /* A broken pipe must not deliver SIGPIPE. */
    assert(close(fds[1]) == 0);
    zap_logging_log(30, msg);  /* A closed descriptor also reports one error. */
    free(msg);
    assert(dup2(saved_err, STDERR_FILENO) == STDERR_FILENO);
    assert(close(saved_err) == 0);
    char data[256] = {0};
    assert(read(errors[0], data, sizeof data - 1) > 0);
    char *first = strstr(data, "--- Logging error ---");
    assert(first);
    char *second = strstr(first + 1, "--- Logging error ---");
    assert(second && !strstr(second + 1, "--- Logging error ---"));
    assert(close(errors[0]) == 0);
}

static void test_nonblocking_stream(void) {
    int fds[2];
    assert(pipe(fds) == 0);
    int flags = fcntl(fds[1], F_GETFL);
    assert(flags >= 0 && fcntl(fds[1], F_SETFL, flags | O_NONBLOCK) == 0);
    char *data = malloc(256 * 1024);
    assert(data);
    memset(data, 'x', 256 * 1024);
    pthread_t reader;
    assert(pthread_create(&reader, NULL, drain_pipe, &fds[0]) == 0);
    assert(zap_log_write(fds[1], data, 256 * 1024) == 0);
    free(data);
    assert(close(fds[1]) == 0);
    assert(pthread_join(reader, NULL) == 0);
    assert(close(fds[0]) == 0);
}

static void test_levels(void) {
    zap_logging_set_level(-10);
    assert(!zap_logging_enabled(-1) && !zap_logging_enabled(0));
    assert(zap_logging_enabled(1));
    zap_logging_disable(50);
    assert(!zap_logging_enabled(50) && zap_logging_enabled(51));
    zap_logging_disable(0);

    ZapStr *registered = str(ZAP_LOG_TEXT("NOTICE"));
    zap_logging_add_level_name(25, registered);
    zap_logging_set_level_name(registered);
    assert(zap_logging_get_level() == 25);
    free(registered);
    ZapStr *name = zap_logging_get_level_name(25);
    assert(zap_log_equal(zap_log_text(name), ZAP_LOG_TEXT("NOTICE")));
    free(name);
    name = zap_logging_get_level_name(INT64_MIN);
    assert(zap_log_equal(zap_log_text(name), ZAP_LOG_TEXT("Level -9223372036854775808")));
    free(name);
    ZapStr *alias = str(ZAP_LOG_TEXT("WARN"));
    zap_logging_set_level_name(alias);
    assert(zap_logging_get_level() == 30);
    free(alias);
}

static void test_message_formatting(void) {
    ZapStr *kind = str(ZAP_LOG_TEXT("i"));
    ZapStr *word = str(ZAP_LOG_TEXT("27"));
    int64_t data[] = {(int64_t)(intptr_t)kind, (int64_t)(intptr_t)word};
    ZapList args = {2, data};
    ZapSB out = {0};
    assert(zap_log_message(&out, ZAP_LOG_TEXT("num=%05d %%"), &args, (ZapLogMapping){0}));
    assert(zap_log_equal((ZapLogText){out.p, out.len}, ZAP_LOG_TEXT("num=00027 %")));
    assert(!zap_log_message(&out, ZAP_LOG_TEXT("%d %d"), &args, (ZapLogMapping){0}));
    assert(!zap_log_message(&out, ZAP_LOG_TEXT("extra"), &args, (ZapLogMapping){0}));
    assert(!zap_log_message(&out, ZAP_LOG_TEXT("%(key)s"), &args, (ZapLogMapping){0}));
    assert(!zap_log_message(&out, ZAP_LOG_TEXT("%"), &args, (ZapLogMapping){0}));
    free(out.p);
    free(kind);
    free(word);
}

static void test_named_loggers(void) {
    ZapStr *name = str(ZAP_LOG_TEXT("org.db.query"));
    ZapLogger *child = zap_logging_get_logger(name);
    assert(child == zap_logging_get_logger(name));
    assert(zap_logging_logger_parent(child) == &g_log_root);
    free(name);
    name = str(ZAP_LOG_TEXT("org"));
    ZapLogger *org = zap_logging_get_logger(name);
    free(name);
    assert(zap_logging_logger_parent(child) == org);
    name = str(ZAP_LOG_TEXT("db"));
    ZapLogger *db = zap_logging_logger_child(org, name);
    free(name);
    assert(zap_logging_logger_parent(child) == db);
    assert(zap_logging_logger_parent(db) == org);
    zap_logging_logger_set_level(org, 10);
    assert(zap_logging_logger_enabled(child, 10));
    zap_logging_logger_set_propagate(db, 0);
    assert(!zap_logging_logger_propagate(db));
    assert(zap_logging_logger_enabled(child, 10)); /* propagation is independent */
    zap_logging_logger_set_disabled(child, 1);
    assert(!zap_logging_logger_enabled(child, 50));
    assert(zap_logging_logger_enabled(db, 10));
}

static void expect_file(const char *path, ZapLogText expected) {
    FILE *file = fopen(path, "rb");
    assert(file);
    char data[128];
    size_t n = fread(data, 1, sizeof data, file);
    assert(zap_log_equal((ZapLogText){data, n}, expected));
    assert(fclose(file) == 0);
}

static void test_handlers(void) {
    char path[] = "/tmp/zaplogging-XXXXXX";
    int fd = mkstemp(path);
    assert(fd >= 0 && close(fd) == 0);
    ZapStr *filename = str((ZapLogText){path, strlen(path)});
    ZapStr *mode = str(ZAP_LOG_TEXT("a"));
    ZapLogHandler *file = zap_logging_file_handler(filename, mode, 8, 2);
    ZapLogHandler *quiet = zap_logging_null_handler();
    ZapStr *name = str(ZAP_LOG_TEXT("files"));
    ZapLogger *logger = zap_logging_get_logger(name);
    zap_logging_logger_set_propagate(logger, 0);
    ZapStr *msg = str(ZAP_LOG_TEXT("abc"));
    zap_logging_logger_add_handler(logger, file);
    zap_logging_logger_add_handler(logger, file);
    zap_logging_logger_add_handler(logger, quiet);
    zap_logging_handler_set_name(file, name);
    assert(zap_logging_handler_by_name(name) == file);
    zap_logging_logger_record(logger, 30, msg, NULL, NULL, 0, NULL, 0, 0, NULL, NULL, 0, NULL);
    zap_logging_logger_record(logger, 30, msg, NULL, NULL, 0, NULL, 0, 0, NULL, NULL, 0, NULL);
    ZapStr *second = str(ZAP_LOG_TEXT("def"));
    zap_logging_logger_record(logger, 30, second, NULL, NULL, 0, NULL, 0, 0, NULL, NULL, 0, NULL);
    zap_logging_handler_close(file);
    assert(zap_logging_handler_closed(file) && !zap_logging_handler_by_name(name));
    assert(zap_logging_logger_has_handlers(logger));
    zap_logging_logger_remove_handler(logger, file);
    zap_logging_logger_remove_handler(logger, quiet);
    assert(!zap_logging_logger_has_handlers(logger));
    expect_file(path, ZAP_LOG_TEXT("def\n"));
    char *one = zap_log_backup_path(file, 1), *two = zap_log_backup_path(file, 2);
    expect_file(one, ZAP_LOG_TEXT("abc\n"));
    expect_file(two, ZAP_LOG_TEXT("abc\n"));
    assert(unlink(one) == 0 && unlink(two) == 0);
    free(one);
    free(two);
    file = zap_logging_file_handler(filename, mode, 1, 0);
    zap_logging_logger_add_handler(logger, file);
    zap_logging_logger_record(logger, 30, msg, NULL, NULL, 0, NULL, 0, 0, NULL, NULL, 0, NULL);
    zap_logging_shutdown();
    assert(zap_logging_handler_closed(file));
    expect_file(path, ZAP_LOG_TEXT("def\nabc\n"));
    assert(unlink(path) == 0);
    free(filename);
    free(mode);
    free(name);
    free(msg);
    free(second);
}

enum { LOG_THREADS = 4, RECORDS_PER_THREAD = 40 };

typedef struct {
    ZapLogger *logger;
    int id;
} LogThread;

static void *write_records(void *context) {
    const LogThread *thread = context;
    for (int i = 0; i < RECORDS_PER_THREAD; ++i) {
        char buffer[32];
        int n = snprintf(buffer, sizeof buffer, "worker %d record %d", thread->id, i);
        ZapStr *message = str((ZapLogText){buffer, (size_t)n});
        zap_logging_logger_record(thread->logger, 30, message,
                                  NULL, NULL, 0, NULL, 0, 0, NULL, NULL, 0, NULL);
        free(message);
    }
    return NULL;
}

static void test_concurrent_rotation(void) {
    char path[] = "/tmp/zaplogging-rotation-XXXXXX";
    int fd = mkstemp(path);
    assert(fd >= 0 && close(fd) == 0);
    ZapStr *filename = str((ZapLogText){path, strlen(path)});
    ZapStr *mode = str(ZAP_LOG_TEXT("a"));
    ZapStr *name = str(ZAP_LOG_TEXT("rotation"));
    ZapLogger *logger = zap_logging_get_logger(name);
    ZapLogHandler *file = zap_logging_file_handler(filename, mode, 256, 32);
    zap_logging_logger_set_propagate(logger, 0);
    zap_logging_logger_add_handler(logger, file);
    free(filename);
    free(mode);
    free(name);

    pthread_t threads[LOG_THREADS];
    LogThread context[LOG_THREADS];
    for (int i = 0; i < LOG_THREADS; ++i) {
        context[i] = (LogThread){logger, i};
        assert(pthread_create(&threads[i], NULL, write_records, &context[i]) == 0);
    }
    for (int i = 0; i < LOG_THREADS; ++i) assert(pthread_join(threads[i], NULL) == 0);
    zap_logging_handler_close(file);
    zap_logging_logger_remove_handler(logger, file);

    int seen[LOG_THREADS][RECORDS_PER_THREAD] = {{0}};
    int count = 0;
    for (int i = 0; i <= 32; ++i) {
        char *backup = i ? zap_log_backup_path(file, i) : NULL;
        const char *current = backup ? backup : path;
        FILE *output = fopen(current, "rb");
        if (!output) {
            assert(i > 0 && errno == ENOENT);
            free(backup);
            break;
        }
        char line[64];
        while (fgets(line, sizeof line, output)) {
            int owner, sequence, parsed;
            assert(sscanf(line, "worker %d record %d%n", &owner, &sequence, &parsed) == 2);
            assert(line[parsed] == '\n' && line[parsed + 1] == 0);
            assert(owner >= 0 && owner < LOG_THREADS);
            assert(sequence >= 0 && sequence < RECORDS_PER_THREAD);
            assert(seen[owner][sequence]++ == 0);
            ++count;
        }
        assert(fclose(output) == 0 && unlink(current) == 0);
        free(backup);
    }
    assert(count == LOG_THREADS * RECORDS_PER_THREAD);
}

static void test_records_and_filters(void) {
    assert(setenv("TZ", "EST5", 1) == 0);
    tzset();
    ZapStr *fmt = str(ZAP_LOG_TEXT("%(asctime)s|%(levelno)03d|%(msecs)03d|%(created).3f|%(relativeCreated).0f|%(process)d|%(name)s|%(pathname)s|%(filename)s|%(module)s|%(lineno)d|%(funcName)s|%(msg)s|%(message)s|%(exc_info)s"));
    ZapStr *date = str(ZAP_LOG_TEXT("%H:%M:%S"));
    ZapStr *style = str(ZAP_LOG_TEXT("%"));
    ZapLogFormatter *formatter = zap_logging_formatter(fmt, date, style, 1);
    ZapStr *name = str(ZAP_LOG_TEXT("app.db"));
    ZapStr *message = str(ZAP_LOG_TEXT("written"));
    ZapStr *path = str(ZAP_LOG_TEXT("C:\\source\\app.zap"));
    ZapStr *function = str(ZAP_LOG_TEXT("call"));
    ZapLogSavedRecord *record = zap_logging_saved_record(name, 30, message, path, 21, function);
    ZapStr *rendered = zap_logging_formatter_render(formatter, record);
    char expected[256];
    int n = snprintf(expected, sizeof expected,
                     "00:00:00|030|123|0.123|0|%lld|app.db|C:\\source\\app.zap|app.zap|app|21|call|written|written|None",
                     (long long)zap_os_getpid());
    assert(zap_log_equal(zap_log_text(rendered), (ZapLogText){expected, (size_t)n}));
    free(rendered);
    assert(zap_logging_formatter_uses_time(formatter));
    rendered = zap_logging_formatter_time(formatter, record);
    assert(zap_log_equal(zap_log_text(rendered), ZAP_LOG_TEXT("00:00:00")));
    free(rendered);
    zap_logging_formatter_set_utc(formatter, 0);
    rendered = zap_logging_formatter_render(formatter, record);
    assert(memcmp(rendered->data, "19:00:00", 8) == 0);
    free(rendered);
    ZapStr *parent = str(ZAP_LOG_TEXT("app"));
    ZapStr *unrelated = str(ZAP_LOG_TEXT("ap"));
    ZapStr *replacement = str(ZAP_LOG_TEXT(""));
    ZapLogFilter *filter = zap_logging_filter(parent, replacement);
    assert(zap_logging_filter_accept(filter, record));
    assert(!zap_logging_filter_accept(zap_logging_filter(unrelated, NULL), record));
    ZapLogFilterLink filters = {filter, NULL};
    ZapLogRecordView view = zap_log_record_view(record);
    assert(zap_log_apply_filters(&filters, &view) && view.message.len == 0);
    assert(zap_log_equal(view.raw, ZAP_LOG_TEXT("written")));
    free(record);
    free(parent);
    free(unrelated);
    free(replacement);
    free(fmt);
    free(date);
    free(style);
    free(name);
    free(message);
    free(path);
    free(function);
}

static void test_basic_config(void) {
    ZapStr *style = str(ZAP_LOG_TEXT("%"));
    ZapStr *filename = str(ZAP_LOG_TEXT("/missing-zap-directory/no.log"));
    ZapStr *name = str(ZAP_LOG_TEXT("INFO"));
    ZapLogHandler *handler = zap_logging_null_handler();
    int64_t word = (int64_t)(intptr_t)handler;
    ZapList handlers = {1, &word};
    zap_logging_basic_config(2, 0, name, NULL, NULL, NULL, NULL, 0, 2, &handlers, 1, style);
    assert(zap_logging_get_level() == 20);
    assert(g_log_root.handlers && g_log_root.handlers->handler == handler);
    zap_logging_basic_config(1, 50, NULL, NULL, NULL, filename, NULL, 1, 2, NULL, 0, style);
    assert(zap_logging_get_level() == 20); /* no-op entirely, including validation */
    if (setjmp(caught) == 0) {
        zap_logging_basic_config(1, 50, NULL, NULL, NULL, filename, NULL, 1, 2, NULL, 1, style);
        abort();
    }
    assert(zap_logging_get_level() == 20 && !zap_logging_handler_closed(handler));
    if (setjmp(caught) == 0) {
        zap_logging_basic_config(1, 50, NULL, NULL, NULL, filename, NULL, 0, 2, NULL, 1, style);
        abort();
    }
    assert(!zap_logging_handler_closed(handler));
    zap_logging_basic_config(1, 10, NULL, NULL, NULL, NULL, NULL, 1, 1, NULL, 1, style);
    assert(zap_logging_handler_closed(handler) && zap_logging_get_level() == 10);
    free(style);
    free(filename);
    free(name);
}

static void test_callback_plan(void) {
    int predicate_closure, transform_closure, render_closure, emit_closure;
    int64_t predicate_id = zap_logging_store_callback(&predicate_closure);
    int64_t transform_id = zap_logging_store_callback(&transform_closure);
    int64_t render_id = zap_logging_store_callback(&render_closure);
    int64_t emit_id = zap_logging_store_callback(&emit_closure);
    ZapStr *name = str(ZAP_LOG_TEXT("callbacks"));
    ZapLogger *logger = zap_logging_get_logger(name);
    zap_logging_logger_set_propagate(logger, 0);
    ZapLogFilter *predicate = zap_logging_filter_with_callbacks(NULL, NULL, predicate_id, 0);
    ZapStr *replacement = str(ZAP_LOG_TEXT("redacted"));
    ZapLogFilter *transform = zap_logging_filter_with_callbacks(name, replacement, 0, transform_id);
    ZapLogHandler *handler = zap_logging_callback_handler(emit_id);
    ZapStr *style = str(ZAP_LOG_TEXT("%"));
    ZapLogFormatter *formatter = zap_logging_formatter_with_render(NULL, NULL, style, 0, NULL, render_id);
    zap_logging_handler_set_formatter(handler, formatter);
    zap_logging_logger_add_filter(logger, predicate);
    zap_logging_handler_add_filter(handler, transform);
    zap_logging_logger_add_handler(logger, handler);
    assert(zap_logging_filter_callback(predicate) == &predicate_closure);
    assert(zap_logging_formatter_callback(formatter) == &render_closure);

    ZapStr *key = str(ZAP_LOG_TEXT("ticket")), *detail = str(ZAP_LOG_TEXT("a\0b"));
    int64_t keys[] = {(int64_t)(intptr_t)key}, values[] = {(int64_t)(intptr_t)detail};
    uint8_t tags[] = {2};
    ZapDict fields = {1, 1, values, keys, tags};
    ZapException exception = {ZAP_EXC_VALUE_ERROR, detail};
    ZapStr *message = str(ZAP_LOG_TEXT("raw"));
    ZapLogDispatch *plan = zap_logging_dispatch(logger, 30, message, NULL, NULL, 0, &fields, 1,
                                               1, &exception, NULL, 0, NULL);
    assert(plan);
    free(detail); /* every callback-facing field belongs to the record snapshot */
    ZapLogSavedRecord *record = zap_logging_dispatch_record(plan);
    ZapStr *value = zap_logging_record_field(record, key);
    assert(zap_log_equal(zap_log_text(value), ZAP_LOG_TEXT("a\0b")));
    free(value);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_PREFIX);
    assert(zap_logging_dispatch_prefix(plan, record) == record);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_PREDICATE);
    assert(zap_logging_dispatch_callback(plan) == &predicate_closure);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_LOGGER_END);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_BEGIN_HANDLER);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_PREFIX);
    ZapLogSavedRecord *redacted = zap_logging_dispatch_prefix(plan, record);
    assert(redacted && redacted != record);
    ZapLogRecordView view = zap_log_record_view(redacted);
    assert(zap_log_equal(view.raw, ZAP_LOG_TEXT("raw")));
    assert(zap_log_equal(view.message, ZAP_LOG_TEXT("redacted")));
    assert(zap_log_equal(view.exc_text, ZAP_LOG_TEXT("ValueError: a\0b")));
    assert(zap_log_equal(view.task_name, ZAP_LOG_TEXT("test-task")));
    assert(view.thread == 17);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_TRANSFORM);
    assert(zap_logging_dispatch_callback(plan) == &transform_closure);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_RENDER);
    assert(zap_logging_dispatch_callback(plan) == &render_closure);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_EMIT);
    assert(zap_logging_dispatch_callback(plan) == &emit_closure);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_FINISH);
    free(redacted);
    free(record);
    free(plan);

    plan = zap_logging_dispatch(logger, 30, message, NULL, NULL, 0, NULL, 0, 0, NULL, NULL, 0, NULL);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_PREFIX);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_PREDICATE);
    zap_logging_dispatch_reject(plan);
    assert(zap_logging_dispatch_step(plan) == ZAP_LOG_FINISH);
    free(plan);
    free(message);
    free(key);
    free(name);
    free(replacement);
    free(style);
}

int main(void) {
    ZapSB text = {0};
    zap_sb_addc(&text, "logging");
    free(text.p);
    test_formats();
    test_configuration();
    test_stream_errors();
    test_nonblocking_stream();
    test_levels();
    test_message_formatting();
    test_named_loggers();
    test_handlers();
    test_concurrent_rotation();
    test_records_and_filters();
    test_basic_config();
    test_callback_plan();
    assert(strcmp(zap_log_exception_name(ZAP_EXC_ITIMER_ERROR), "ItimerError") == 0);
    assert(strcmp(zap_log_exception_name(ZAP_EXC_ARGUMENT_ERROR), "ArgumentError") == 0);
    assert(strcmp(zap_log_exception_name(ZAP_EXC_XML_PARSE_ERROR), "ParseError") == 0);
    assert(strcmp(zap_log_exception_name(ZAP_EXC_SUBPROCESS_ERROR), "SubprocessError") == 0);
    assert(strcmp(zap_log_exception_name(ZAP_EXC_CALLED_PROCESS_ERROR), "CalledProcessError") == 0);
    assert(strcmp(zap_log_exception_name(ZAP_EXC_TIMEOUT_EXPIRED), "TimeoutExpired") == 0);
    assert(strcmp(zap_log_exception_name(ZAP_EXC_YAML_ERROR), "YAMLError") == 0);
    assert(strcmp(zap_log_exception_name(ZAP_EXC_VALUE_ERROR), "ValueError") == 0);
    assert(strcmp(zap_log_exception_name(INT64_MAX), "Exception") == 0);
    return 0;
}
