#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <errno.h>
#include <pthread.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

typedef struct { int64_t len; char data[]; } ZapStr;
enum { ZAP_EXC_VALUE_ERROR = 3 };
static jmp_buf caught;

static _Noreturn void zap_sys_fail_typed(int code, const char *op, const char *detail) {
    assert(code == ZAP_EXC_VALUE_ERROR && op && detail);
    longjmp(caught, 1);
}

static void zap_np_lock(pthread_mutex_t *m) { assert(pthread_mutex_lock(m) == 0); }
static void zap_np_unlock(pthread_mutex_t *m) { assert(pthread_mutex_unlock(m) == 0); }
static int64_t zap_time_wall_ns(void) { return INT64_C(123456789); }

#include "../src/runtime/logging.inc.c"

static ZapStr *str(ZapLogText text) {
    ZapStr *result = malloc(sizeof(*result) + text.len);
    assert(result);
    result->len = (int64_t)text.len;
    memcpy(result->data, text.data, text.len);
    return result;
}

static void expect_format(ZapLogText format, ZapLogText message, ZapLogText expected) {
    ZapSB out = {0};
    assert(zap_log_format(&out, format, 30, message));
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
                               30, ZAP_LOG_TEXT("m")));
    }
}

static void test_configuration(void) {
    int fds[2];
    assert(pipe(fds) == 0);
    zap_logging_set_stream(fds[1]);
    zap_logging_set_level(10);
    assert(zap_logging_get_level() == 10);
    ZapStr *fmt = str(ZAP_LOG_TEXT(""));
    zap_logging_set_format(fmt);
    free(fmt);
    ZapStr *invalid = str(ZAP_LOG_TEXT("%(missing)s"));
    if (setjmp(caught) == 0) {
        zap_logging_set_format(invalid);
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

int main(void) {
    ZapSB text = {0};
    zap_sb_addc(&text, "logging");
    free(text.p);
    test_formats();
    test_configuration();
    return 0;
}
