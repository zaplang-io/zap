/* Standalone C unit test for the `datetime` runtime fragment
 * (`crates/codegen/src/runtime/time_datetime.inc.c`), compiled host-side without
 * the LLVM backend (the datetime-parity epic's verification method, #1740). It
 * provides the handful of declarations the fragment relies on from `zaprt.c`
 * (ZapStr, the allocator, the panic/raise hooks, the scheduler/poller stubs for
 * the sleep+timer paths, the bundled tz tables), then #includes the fragment
 * verbatim and exercises every runtime value the module produces.
 *
 * The harness holds the assertions; the `zapdatetime_c` Rust test builds it,
 * runs it (under AddressSanitizer + UBSan when the toolchain supports it, so the
 * formatter buffer-safety fixes of #1741 are checked), and fails if it exits
 * non-zero. Range validation (#1746) keeps real public-API fields small, so the
 * extreme-field formatter cases here are the only place INT64_MIN reaches the
 * formatters — exactly what #1741 must stay safe against. */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stddef.h>
#include <time.h>
#include <unistd.h>
#include <errno.h>
#include <math.h>
#include <setjmp.h>

/* --- ZapStr: exact layout from zaprt.c (flexible array member) --- */
typedef struct {
    int64_t len;
    char data[];
} ZapStr;

static void *zap_str_new(const char *data, int64_t len) {
    if (len < 0) len = 0;
    ZapStr *s = (ZapStr *)malloc(sizeof(ZapStr) + (size_t)len + 1);
    s->len = len;
    if (len > 0) memcpy(s->data, data, (size_t)len);
    s->data[len] = '\0'; /* harness convenience; real runtime does not NUL-term */
    return s;
}

/* Built-in exception ids the fragment raises (mirror zaprt.c's ZAP_EXC_*). */
enum {
    ZAP_EXC_EXCEPTION = 2,
    ZAP_EXC_VALUE_ERROR = 3,
    ZAP_EXC_KEY_ERROR = 7,
    ZAP_EXC_OVERFLOW_ERROR = 25,
};

/* --- panic / typed raise: capture + longjmp so raising paths are testable --- */
static jmp_buf g_panic_jmp;
static char g_panic_msg[512];
static int g_panicked;
static int64_t g_panic_exc_id;
static void zap_panic_typed(int64_t exc_id, void *message) {
    ZapStr *z = (ZapStr *)message;
    int64_t n = z->len < 0 ? 0 : z->len;
    if (n > 511) n = 511;
    memcpy(g_panic_msg, z->data, (size_t)n);
    g_panic_msg[n] = '\0';
    g_panic_exc_id = exc_id;
    g_panicked = 1;
    longjmp(g_panic_jmp, 1);
}
static void zap_panic(void *exc) { zap_panic_typed(ZAP_EXC_EXCEPTION, exc); }

/* --- ZapTypeDesc + allocator (only needed so the TU compiles) --- */
typedef struct ZapTypeDesc {
    int64_t size;
    int32_t kind;
    int32_t n_ptrs;
    const int32_t *ptr_offsets;
    uint64_t type_id;
    const char *name;
} ZapTypeDesc;
enum { ZAP_TD_PRECISE = 0, ZAP_TD_ATOMIC = 1, ZAP_TD_LIST = 2 };
static inline void *zap_obj(const ZapTypeDesc *d) { return calloc(1, (size_t)d->size); }

/* --- scheduler / poller stubs (sleep + timer paths; not exercised here) --- */
typedef struct G { int dummy; } G;
typedef struct M { G *current; } M;
static M *cur_m = NULL;
enum { ZAP_POLL_OK = 0, ZAP_POLL_TIMEOUT = 1, ZAP_POLL_CLOSED = 2, ZAP_POLL_CANCELLED = 3 };
static void zap_enter_blocking(void) {}
static void zap_leave_blocking(void) {}
static void zap_checkpoint(void) {}
static void zap_check_cancel(void) {}
static int64_t np_now_ns(void) { return 0; }
static int64_t zap_time_timer_wait(int64_t deadline) { (void)deadline; return ZAP_POLL_TIMEOUT; }
static void *cancelled_exc(void) { return NULL; }
static void zap_raise(void *e) { (void)e; }
static void *zap_chan_new(int64_t cap) { (void)cap; return NULL; }
static void zap_chan_send_i64(void *ch, int64_t v) { (void)ch; (void)v; }
static void zap_spawn_detached(void *(*fn)(void *), void *arg) { (void)fn; (void)arg; }

/* --- the bundled tz types + tables (defines ZAP_TZ_ZONES/NZONES/ABBRS) --- */
#include "tzdata_generated.inc.c"

/* --- the fragment under test, verbatim --- */
#include "time_datetime.inc.c"

/* --- assertion helpers --- */
static int g_tests, g_fails;
static const char *zs(void *p) { return p ? ((ZapStr *)p)->data : "(null)"; }
static int64_t zlen(void *p) { return p ? ((ZapStr *)p)->len : -1; }

#define CHECK_STR(expr, want)                                                  \
    do {                                                                       \
        g_tests++;                                                             \
        g_panicked = 0;                                                        \
        if (setjmp(g_panic_jmp) == 0) {                                        \
            const char *got = zs(expr);                                        \
            if (strcmp(got, (want)) != 0) {                                    \
                g_fails++;                                                     \
                printf("FAIL %s:%d  got=\"%s\"  want=\"%s\"\n", __FILE__,      \
                       __LINE__, got, (want));                                 \
            }                                                                  \
        } else {                                                               \
            g_fails++;                                                         \
            printf("FAIL %s:%d  raised=\"%s\"  want-str=\"%s\"\n", __FILE__,   \
                   __LINE__, g_panic_msg, (want));                             \
        }                                                                      \
    } while (0)

#define CHECK_I64(expr, want)                                                  \
    do {                                                                       \
        g_tests++;                                                             \
        g_panicked = 0;                                                        \
        if (setjmp(g_panic_jmp) == 0) {                                        \
            int64_t got = (expr);                                              \
            if (got != (want)) {                                               \
                g_fails++;                                                     \
                printf("FAIL %s:%d  got=%lld  want=%lld\n", __FILE__,          \
                       __LINE__, (long long)got, (long long)(want));           \
            }                                                                  \
        } else {                                                               \
            g_fails++;                                                         \
            printf("FAIL %s:%d  raised=\"%s\"  want-i64=%lld\n", __FILE__,     \
                   __LINE__, g_panic_msg, (long long)(want));                  \
        }                                                                      \
    } while (0)

/* Expect `stmt` to raise exception id `exc` with `substr` in the message. */
#define CHECK_RAISES(stmt, exc, substr)                                        \
    do {                                                                       \
        g_tests++;                                                             \
        g_panicked = 0;                                                        \
        g_panic_exc_id = 0;                                                    \
        if (setjmp(g_panic_jmp) == 0) {                                        \
            (void)(stmt);                                                      \
            g_fails++;                                                         \
            printf("FAIL %s:%d  did not raise  want id=%d substr=\"%s\"\n",    \
                   __FILE__, __LINE__, (int)(exc), (substr));                  \
        } else if (g_panic_exc_id != (exc) || !strstr(g_panic_msg, (substr))) {\
            g_fails++;                                                         \
            printf("FAIL %s:%d  raised id=%lld \"%s\"  want id=%d substr=\"%s\"\n",\
                   __FILE__, __LINE__, (long long)g_panic_exc_id, g_panic_msg, \
                   (int)(exc), (substr));                                      \
        }                                                                      \
    } while (0)

/* Expect `stmt` NOT to raise (a valid boundary value). */
#define CHECK_OK(stmt)                                                         \
    do {                                                                       \
        g_tests++;                                                             \
        g_panicked = 0;                                                        \
        if (setjmp(g_panic_jmp) == 0) {                                        \
            (void)(stmt);                                                      \
        } else {                                                               \
            g_fails++;                                                         \
            printf("FAIL %s:%d  unexpectedly raised \"%s\"\n", __FILE__,       \
                   __LINE__, g_panic_msg);                                     \
        }                                                                      \
    } while (0)

/* The length of a formatted string must stay strictly inside its buffer; a
 * negative/huge length would mean a truncating snprintf leaked (#1741). */
#define CHECK_LEN_BOUND(expr, max_len)                                         \
    do {                                                                       \
        g_tests++;                                                             \
        int64_t l = zlen(expr);                                                \
        if (l < 0 || l > (max_len)) {                                          \
            g_fails++;                                                         \
            printf("FAIL %s:%d  len=%lld out of [0,%d]\n", __FILE__, __LINE__, \
                   (long long)l, (int)(max_len));                             \
        }                                                                      \
    } while (0)

static void test_1741_formatter_safety(void) {
    /* #1741: no int64 field value may make a formatter read or write out of
     * bounds. Exercised with huge positive, INT64_MIN and INT64_MAX fields; the
     * assertion is that each returns a bounded-length string (ASan/UBSan, when
     * the Rust runner enables them, catch any actual overflow). */
    const int64_t BIG = 1000000000000000000LL;
    const int64_t MIN = INT64_MIN;
    const int64_t MAX = INT64_MAX;
    void *fmt = zap_str_new("%Y|%y|%m|%d|%H|%M|%S|%z|%Z|%A|%B|%j|%%", 36);

    CHECK_LEN_BOUND(zap_time_isoformat(BIG, 0, 0, 0), 95);
    CHECK_LEN_BOUND(zap_time_isoformat(MIN, MIN, MIN, 999999999), 95);
    CHECK_LEN_BOUND(zap_time_isoformat(MAX, MAX, MAX, 123456789), 95);
    CHECK_LEN_BOUND(zap_date_isoformat(MIN, MIN, MIN), 79);
    CHECK_LEN_BOUND(zap_date_isoformat(MAX, MAX, MAX), 79);
    CHECK_LEN_BOUND(zap_datetime_format_iso(MIN, MIN, MIN, MIN, MIN, MIN), 159);
    CHECK_LEN_BOUND(zap_datetime_format_iso(MAX, MAX, MAX, MAX, MAX, MAX), 159);
    CHECK_LEN_BOUND(zap_datetime_isoformat(BIG, BIG, BIG, BIG, BIG, 1, MIN, 1, 999999999), 255);
    CHECK_LEN_BOUND(zap_datetime_isoformat(MIN, MIN, MIN, MIN, MIN, MIN, MAX, 1, 123456789), 255);
    CHECK_LEN_BOUND(zap_datetime_strftime(MIN, 1, 1, 0, 0, 0, fmt, MIN, 1), (int64_t)36 * 64 + 64);
    CHECK_LEN_BOUND(zap_datetime_strftime(MAX, 13, 40, 25, 61, 61, fmt, MAX, 1), (int64_t)36 * 64 + 64);

    /* Valid-range values still format exactly (the common path). */
    CHECK_STR(zap_time_isoformat(14, 7, 9, 0), "14:07:09");
    CHECK_STR(zap_date_isoformat(2024, 3, 5), "2024-03-05");
    CHECK_STR(zap_datetime_format_iso(2024, 3, 5, 14, 7, 9), "2024-03-05T14:07:09");
    CHECK_STR(zap_datetime_isoformat(2024, 3, 5, 14, 7, 9, 0, 0, 0),
              "2024-03-05T14:07:09");
    CHECK_STR(zap_datetime_isoformat(2024, 3, 5, 14, 7, 9, 19800, 1, 250000000),
              "2024-03-05T14:07:09.250000+05:30");
}

static void test_1746_validation(void) {
    /* #1746: out-of-range civil fields raise a catchable ValueError; arithmetic
     * past the year range raises OverflowError; boundary values are accepted. */
    /* date */
    CHECK_RAISES(zap_datetime_check_date(2024, 2, 30), ZAP_EXC_VALUE_ERROR, "day is out of range");
    CHECK_RAISES(zap_datetime_check_date(2023, 2, 29), ZAP_EXC_VALUE_ERROR, "day is out of range");
    CHECK_OK(zap_datetime_check_date(2024, 2, 29));   /* leap day */
    CHECK_RAISES(zap_datetime_check_date(2024, 4, 31), ZAP_EXC_VALUE_ERROR, "day is out of range");
    CHECK_OK(zap_datetime_check_date(2024, 4, 30));   /* month end */
    CHECK_RAISES(zap_datetime_check_date(2024, 13, 1), ZAP_EXC_VALUE_ERROR, "month");
    CHECK_RAISES(zap_datetime_check_date(2024, 0, 1), ZAP_EXC_VALUE_ERROR, "month");
    CHECK_RAISES(zap_datetime_check_date(0, 1, 1), ZAP_EXC_VALUE_ERROR, "year");
    CHECK_RAISES(zap_datetime_check_date(10000, 1, 1), ZAP_EXC_VALUE_ERROR, "year");
    CHECK_OK(zap_datetime_check_date(1, 1, 1));       /* MINYEAR */
    CHECK_OK(zap_datetime_check_date(9999, 12, 31));  /* MAXYEAR */
    /* time */
    CHECK_RAISES(zap_datetime_check_time(24, 0, 0, 0), ZAP_EXC_VALUE_ERROR, "hour");
    CHECK_OK(zap_datetime_check_time(23, 59, 59, 999999999)); /* hour 23 */
    CHECK_RAISES(zap_datetime_check_time(0, 60, 0, 0), ZAP_EXC_VALUE_ERROR, "minute");
    CHECK_RAISES(zap_datetime_check_time(0, 0, 60, 0), ZAP_EXC_VALUE_ERROR, "second");
    CHECK_RAISES(zap_datetime_check_time(0, 0, 0, -1), ZAP_EXC_VALUE_ERROR, "nanosecond");
    CHECK_RAISES(zap_datetime_check_time(0, 0, 0, 1000000000), ZAP_EXC_VALUE_ERROR, "nanosecond");
    /* fold */
    CHECK_RAISES(zap_datetime_check_fold(7), ZAP_EXC_VALUE_ERROR, "fold");
    CHECK_OK(zap_datetime_check_fold(0));
    CHECK_OK(zap_datetime_check_fold(1));
    /* fixed offset: |minutes| < 1440 */
    CHECK_RAISES(zap_datetime_check_offset_minutes(100000), ZAP_EXC_VALUE_ERROR, "offset");
    CHECK_RAISES(zap_datetime_check_offset_minutes(1440), ZAP_EXC_VALUE_ERROR, "offset");
    CHECK_RAISES(zap_datetime_check_offset_minutes(-1440), ZAP_EXC_VALUE_ERROR, "offset");
    CHECK_OK(zap_datetime_check_offset_minutes(1439));
    CHECK_OK(zap_datetime_check_offset_minutes(-1439));
    CHECK_OK(zap_datetime_check_offset_minutes(0));
    /* arithmetic overflow -> OverflowError */
    CHECK_RAISES(zap_datetime_check_year_overflow(10000), ZAP_EXC_OVERFLOW_ERROR, "out of range");
    CHECK_RAISES(zap_datetime_check_year_overflow(0), ZAP_EXC_OVERFLOW_ERROR, "out of range");
    CHECK_OK(zap_datetime_check_year_overflow(1));
    CHECK_OK(zap_datetime_check_year_overflow(9999));
    /* unknown zone -> KeyError (ZoneInfoNotFoundError ⊂ KeyError) */
    CHECK_RAISES(zap_tz_zone_require(zap_str_new("Nope/Zone", 9)), ZAP_EXC_KEY_ERROR, "unknown time zone");
    CHECK_OK(zap_tz_zone_require(zap_str_new("America/New_York", 16)));
}

static void test_1745_subsecond(void) {
    /* Time.isoformat renders the fraction (6 digits for whole µs, 9 for finer,
     * omitted for zero), matching CPython `time.isoformat()`. */
    CHECK_STR(zap_time_isoformat(14, 7, 9, 0), "14:07:09");
    CHECK_STR(zap_time_isoformat(14, 7, 9, 250000000), "14:07:09.250000");
    CHECK_STR(zap_time_isoformat(0, 0, 0, 123456789), "00:00:00.123456789");
    CHECK_STR(zap_time_isoformat(0, 0, 1, 1000), "00:00:01.000001");

    /* float fromtimestamp: FLOORED second + round-half-to-even microseconds. */
    CHECK_I64(zap_datetime_float_ts_sec(1.75), 1);
    CHECK_I64(zap_datetime_float_ts_nanos(1.75), 750000000);
    CHECK_I64(zap_datetime_float_ts_sec(-1.5), -2);      /* 23:59:58.5 */
    CHECK_I64(zap_datetime_float_ts_nanos(-1.5), 500000000);
    CHECK_I64(zap_datetime_float_ts_sec(2.0), 2);
    CHECK_I64(zap_datetime_float_ts_nanos(2.0), 0);
    /* rounding to whole microseconds (unambiguous, non-tie values) */
    CHECK_I64(zap_datetime_float_ts_nanos(1.0000004), 0);       /* below .5 µs */
    CHECK_I64(zap_datetime_float_ts_nanos(1.0000006), 1000);    /* above .5 µs */
    /* rounding carries into the next second */
    CHECK_I64(zap_datetime_float_ts_sec(1.9999996), 2);
    CHECK_I64(zap_datetime_float_ts_nanos(1.9999996), 0);
    /* non-finite raises */
    CHECK_RAISES(zap_datetime_float_ts_sec(1.0 / 0.0 - 1.0 / 0.0), ZAP_EXC_VALUE_ERROR, "timestamp");

    /* to_timestamp_float round-trips the fraction. */
    double tf = zap_datetime_to_timestamp_float(1700000000, 250000000);
    g_tests++;
    if (!(tf > 1700000000.2499 && tf < 1700000000.2501)) {
        g_fails++;
        printf("FAIL to_timestamp_float got=%.9f\n", tf);
    }
}

int main(void) {
    test_1741_formatter_safety();
    test_1746_validation();
    test_1745_subsecond();

    if (g_fails == 0) {
        printf("zapdatetime_test: all %d checks passed\n", g_tests);
        return 0;
    }
    printf("zapdatetime_test: %d/%d checks FAILED\n", g_fails, g_tests);
    return 1;
}
