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

/* POSIX feature-test macros, set BEFORE any system header: the fragment's clock
 * paths use clock_gettime(CLOCK_MONOTONIC/CLOCK_REALTIME), which glibc's
 * <time.h> hides under a strict `-std=c11` (it defines __STRICT_ANSI__). The
 * real build's top-level TU (zaprt) sets an equivalent feature level before it
 * #includes this fragment; this harness plays that role for the standalone
 * build. _POSIX_C_SOURCE>=199309L is what exposes the monotonic clocks. */
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif
#ifndef _DEFAULT_SOURCE
#define _DEFAULT_SOURCE 1
#endif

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
#include <pthread.h>

static pthread_mutex_t zap_os_env_lock = PTHREAD_MUTEX_INITIALIZER;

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
    ZAP_EXC_TYPE_ERROR = 4,
    ZAP_EXC_KEY_ERROR = 7,
    ZAP_EXC_OS_ERROR = 19,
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

static void zap_sys_fail_errno(const char *op, int err) {
    char message[256];
    snprintf(message, sizeof message, "%s: %s", op, strerror(err));
    zap_panic_typed(ZAP_EXC_OS_ERROR, zap_str_new(message, (int64_t)strlen(message)));
}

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
static void *ZSTR(const char *s) { return zap_str_new(s, (int64_t)strlen(s)); }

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

    CHECK_LEN_BOUND(zap_time_isoformat(BIG, 0, 0, 0, 0), 95);
    CHECK_LEN_BOUND(zap_time_isoformat(MIN, MIN, MIN, 999999999, 0), 95);
    CHECK_LEN_BOUND(zap_time_isoformat(MAX, MAX, MAX, 123456789, 0), 95);
    CHECK_LEN_BOUND(zap_date_isoformat(MIN, MIN, MIN), 79);
    CHECK_LEN_BOUND(zap_date_isoformat(MAX, MAX, MAX), 79);
    CHECK_LEN_BOUND(zap_datetime_format_iso(MIN, MIN, MIN, MIN, MIN, MIN), 159);
    CHECK_LEN_BOUND(zap_datetime_format_iso(MAX, MAX, MAX, MAX, MAX, MAX), 159);
    CHECK_LEN_BOUND(zap_datetime_isoformat(BIG, BIG, BIG, BIG, BIG, 1, MIN, 1, 999999999, 'T', 0), 255);
    CHECK_LEN_BOUND(zap_datetime_isoformat(MIN, MIN, MIN, MIN, MIN, MIN, MAX, 1, 123456789, 'T', 0), 255);
    CHECK_LEN_BOUND(zap_datetime_strftime(MIN, 1, 1, 0, 0, 0, fmt, MIN, 1, 999999999, -1), (int64_t)36 * 64 + 64);
    CHECK_LEN_BOUND(zap_datetime_strftime(MAX, 13, 40, 25, 61, 61, fmt, MAX, 1, 123456789, -1), (int64_t)36 * 64 + 64);

    /* Valid-range values still format exactly (the common path). */
    CHECK_STR(zap_time_isoformat(14, 7, 9, 0, 0), "14:07:09");
    CHECK_STR(zap_date_isoformat(2024, 3, 5), "2024-03-05");
    CHECK_STR(zap_datetime_format_iso(2024, 3, 5, 14, 7, 9), "2024-03-05T14:07:09");
    CHECK_STR(zap_datetime_isoformat(2024, 3, 5, 14, 7, 9, 0, 0, 0, 'T', 0),
              "2024-03-05T14:07:09");
    CHECK_STR(zap_datetime_isoformat(2024, 3, 5, 14, 7, 9, 19800, 1, 250000000, 'T', 0),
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
    CHECK_STR(zap_time_isoformat(14, 7, 9, 0, 0), "14:07:09");
    CHECK_STR(zap_time_isoformat(14, 7, 9, 250000000, 0), "14:07:09.250000");
    CHECK_STR(zap_time_isoformat(0, 0, 0, 123456789, 0), "00:00:00.123456789");
    CHECK_STR(zap_time_isoformat(0, 0, 1, 1000, 0), "00:00:01.000001");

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

static void test_1744_strict_parse(void) {
    /* Valid forms read correctly (incl. basic + ISO week date). */
    CHECK_I64(zap_datetime_parse_iso(ZSTR("2024-01-15")),
              zap_datetime_to_unix(2024, 1, 15, 0, 0, 0));
    CHECK_I64(zap_datetime_parse_iso(ZSTR("20240115T103000")),
              zap_datetime_to_unix(2024, 1, 15, 10, 30, 0));
    CHECK_I64(zap_datetime_parse_iso(ZSTR("2024-W03-1")),
              zap_datetime_to_unix(2024, 1, 15, 0, 0, 0)); /* week 3 Monday */
    CHECK_I64(zap_datetime_parse_iso(ZSTR("2024W031")),
              zap_datetime_to_unix(2024, 1, 15, 0, 0, 0)); /* basic week date */
    CHECK_I64(zap_datetime_parse_iso(ZSTR("2024-01-15 10:30:00")),
              zap_datetime_to_unix(2024, 1, 15, 10, 30, 0)); /* space sep */

    /* Offsets (incl. sub-minute seconds), and naive vs aware. */
    CHECK_I64(zap_datetime_rfc3339_offset(ZSTR("2024-01-15T10:30:00+05:30")), 19800);
    CHECK_I64(zap_datetime_parse_has_offset(ZSTR("2024-01-15T10:30:00+05:30")), 1);
    CHECK_I64(zap_datetime_parse_has_offset(ZSTR("2024-01-15T10:30:00")), 0);
    CHECK_I64(zap_datetime_rfc3339_offset(ZSTR("1900-01-01T00:00:00+05:21:10")),
              5 * 3600 + 21 * 60 + 10);
    CHECK_I64(zap_datetime_rfc3339_offset(ZSTR("2024-01-15T10:30:00Z")), 0);
    CHECK_I64(zap_datetime_parse_has_offset(ZSTR("2024-01-15T10:30:00Z")), 1);

    /* Fraction, nanos-padded + 10th digit truncated. */
    CHECK_I64(zap_datetime_parse_nanos(ZSTR("2024-01-01T00:00:00.1")), 100000000);
    CHECK_I64(zap_datetime_parse_nanos(ZSTR("2024-01-01T00:00:00.123456789")), 123456789);
    CHECK_I64(zap_datetime_parse_nanos(ZSTR("2024-01-01T00:00:00.1234567899")), 123456789);

    /* validate: structural errors / out-of-range / trailing all raise. */
    CHECK_RAISES(zap_datetime_parse_validate(ZSTR("garbage"), 0), ZAP_EXC_VALUE_ERROR, "invalid");
    CHECK_RAISES(zap_datetime_parse_validate(ZSTR(""), 0), ZAP_EXC_VALUE_ERROR, "invalid");
    CHECK_RAISES(zap_datetime_parse_validate(ZSTR("2024-13-45"), 0), ZAP_EXC_VALUE_ERROR, "month");
    CHECK_RAISES(zap_datetime_parse_validate(ZSTR("2024-02-30"), 0), ZAP_EXC_VALUE_ERROR, "day");
    CHECK_RAISES(zap_datetime_parse_validate(ZSTR("2024-01-15xyz"), 0), ZAP_EXC_VALUE_ERROR, "invalid");
    CHECK_RAISES(zap_datetime_parse_validate(ZSTR("2024-01-15T10:30:00trailing"), 0), ZAP_EXC_VALUE_ERROR, "invalid");
    CHECK_OK(zap_datetime_parse_validate(ZSTR("2024-01-15"), 0));            /* naive date-only ok */
    CHECK_OK(zap_datetime_parse_validate(ZSTR("2024-01-15T10:30:00"), 0));   /* naive ok */
    CHECK_OK(zap_datetime_parse_validate(ZSTR("2024-01-15T10:30:00+05:30"), 0));

    /* rfc3339 requires an offset. */
    CHECK_RAISES(zap_datetime_parse_validate(ZSTR("2024-01-15T10:30:00"), 1), ZAP_EXC_VALUE_ERROR, "offset");
    CHECK_OK(zap_datetime_parse_validate(ZSTR("2024-01-15T10:30:00Z"), 1));
    CHECK_OK(zap_datetime_parse_validate(ZSTR("2024-01-15T10:30:00+05:30"), 1));

    /* Date.fromisoformat / Time.fromisoformat equivalents. */
    CHECK_OK(zap_datetime_parse_date_validate(ZSTR("2024-01-15")));
    CHECK_RAISES(zap_datetime_parse_date_validate(ZSTR("2024-01-15T10:00:00")), ZAP_EXC_VALUE_ERROR, "date");
    CHECK_RAISES(zap_datetime_parse_date_validate(ZSTR("2024-13-01")), ZAP_EXC_VALUE_ERROR, "month");
    CHECK_OK(zap_datetime_parse_time_validate(ZSTR("10:30:00.5")));
    CHECK_I64(zap_datetime_parse_time_field(ZSTR("10:30:00.5"), 0), 10);
    CHECK_I64(zap_datetime_parse_time_field(ZSTR("10:30:00.5"), 1), 30);
    CHECK_I64(zap_datetime_parse_time_field(ZSTR("10:30:00.5"), 2), 0);
    CHECK_I64(zap_datetime_parse_time_field(ZSTR("10:30:00.5"), 3), 500000000);
    CHECK_I64(zap_datetime_parse_time_field(ZSTR("103000"), 0), 10);  /* basic */
    CHECK_RAISES(zap_datetime_parse_time_validate(ZSTR("25:00:00")), ZAP_EXC_VALUE_ERROR, "hour");
    CHECK_RAISES(zap_datetime_parse_time_validate(ZSTR("10:30:00xyz")), ZAP_EXC_VALUE_ERROR, "invalid");
}

static void test_1743_strptime(void) {
    /* Existing valid full-field forms unchanged (SigV4 / iso8601 / rfc822). */
    CHECK_I64(zap_datetime_strptime(ZSTR("20231114T221320Z"), ZSTR("%Y%m%dT%H%M%SZ")),
              zap_datetime_to_unix(2023, 11, 14, 22, 13, 20));
    CHECK_I64(zap_datetime_strptime(ZSTR("20231114"), ZSTR("%Y%m%d")),
              zap_datetime_to_unix(2023, 11, 14, 0, 0, 0));
    CHECK_I64(zap_datetime_strptime(ZSTR("Mon, 14 Nov 1994 08:49:37 GMT"),
                                    ZSTR("%a, %d %b %Y %H:%M:%S GMT")),
              zap_datetime_to_unix(1994, 11, 14, 8, 49, 37));

    /* Strict: mismatch / trailing / out-of-range / unknown directive raise. */
    CHECK_RAISES(zap_datetime_strptime_validate(ZSTR("2024/01/15"), ZSTR("%Y-%m-%d")),
                 ZAP_EXC_VALUE_ERROR, "match");
    CHECK_RAISES(zap_datetime_strptime_validate(ZSTR("2024-13-45"), ZSTR("%Y-%m-%d")),
                 ZAP_EXC_VALUE_ERROR, "month");
    CHECK_RAISES(zap_datetime_strptime_validate(ZSTR("2024-02-30"), ZSTR("%Y-%m-%d")),
                 ZAP_EXC_VALUE_ERROR, "day");
    CHECK_RAISES(zap_datetime_strptime_validate(ZSTR("2024-01-15xyz"), ZSTR("%Y-%m-%d")),
                 ZAP_EXC_VALUE_ERROR, "match");
    CHECK_RAISES(zap_datetime_strptime_validate(ZSTR("25:99"), ZSTR("%H:%M")),
                 ZAP_EXC_VALUE_ERROR, "hour");

    /* Defaults 1900-01-01 (CPython), not 1970. */
    CHECK_I64(zap_datetime_strptime(ZSTR("12:30"), ZSTR("%H:%M")),
              zap_datetime_to_unix(1900, 1, 1, 12, 30, 0));

    /* %y pivot: 69..99 -> 19xx, 00..68 -> 20xx. */
    CHECK_I64(zap_datetime_strptime(ZSTR("99"), ZSTR("%y")),
              zap_datetime_to_unix(1999, 1, 1, 0, 0, 0));
    CHECK_I64(zap_datetime_strptime(ZSTR("68"), ZSTR("%y")),
              zap_datetime_to_unix(2068, 1, 1, 0, 0, 0));

    /* %j day-of-year -> Feb 29 (2024 leap). */
    CHECK_I64(zap_datetime_strptime(ZSTR("2024 060"), ZSTR("%Y %j")),
              zap_datetime_to_unix(2024, 2, 29, 0, 0, 0));

    /* %f -> nanos. */
    CHECK_I64(zap_datetime_strptime_nanos(ZSTR("2024-01-15 10:00:00.250000"),
                                          ZSTR("%Y-%m-%d %H:%M:%S.%f")),
              250000000);
    CHECK_I64(zap_datetime_strptime_nanos(ZSTR("00.5"), ZSTR("%S.%f")), 500000000);

    /* %z -> aware offset. */
    CHECK_I64(zap_datetime_strptime_offset(ZSTR("2024-01-15 10:00:00+05:30"),
                                           ZSTR("%Y-%m-%d %H:%M:%S%z")),
              19800);
    CHECK_I64(zap_datetime_strptime_has_offset(ZSTR("2024-01-15 10:00:00+05:30"),
                                               ZSTR("%Y-%m-%d %H:%M:%S%z")),
              1);

    /* %U/%W/%w and %G/%V/%u week dates. */
    CHECK_I64(zap_datetime_strptime(ZSTR("2024 10 2"), ZSTR("%Y %U %w")),
              zap_datetime_to_unix(2024, 3, 12, 0, 0, 0));
    CHECK_I64(zap_datetime_strptime(ZSTR("2024-W10-2"), ZSTR("%G-W%V-%u")),
              zap_datetime_to_unix(2024, 3, 5, 0, 0, 0));

    /* %I + %p 12-hour clock. */
    CHECK_I64(zap_datetime_strptime(ZSTR("2024-01-15 02:30 PM"),
                                    ZSTR("%Y-%m-%d %I:%M %p")),
              zap_datetime_to_unix(2024, 1, 15, 14, 30, 0));
}

static void test_1749_strftime(void) {
    /* 2024-03-05 14:07:09, Tuesday, aware +05:30, nanos .000000, no named zone. */
    void *dt = ZSTR("2024-03-05 14:07:09"); (void)dt;
    #define SF(fmtstr, Y,MO,D,H,MI,S,OFF,AW,NS,ZID) \
        zap_datetime_strftime((Y),(MO),(D),(H),(MI),(S), ZSTR(fmtstr), (OFF),(AW),(NS),(ZID))
    /* Previously-literal directives now expand (naive 2024-03-05 14:07:09). */
    CHECK_STR(SF("%f", 2024,3,5,14,7,9, 0,0,0,-1), "000000");
    CHECK_STR(SF("%f", 2024,3,5,14,7,9, 0,0,250000000,-1), "250000");
    CHECK_STR(SF("%w", 2024,3,5,14,7,9, 0,0,0,-1), "2");       /* Tue, Sun=0 */
    CHECK_STR(SF("%u", 2024,3,5,14,7,9, 0,0,0,-1), "2");       /* Tue, Mon=1 */
    CHECK_STR(SF("%U", 2024,3,5,14,7,9, 0,0,0,-1), "09");
    CHECK_STR(SF("%W", 2024,3,5,14,7,9, 0,0,0,-1), "10");
    CHECK_STR(SF("%V", 2024,3,5,14,7,9, 0,0,0,-1), "10");
    CHECK_STR(SF("%G", 2024,3,5,14,7,9, 0,0,0,-1), "2024");
    CHECK_STR(SF("%c", 2024,3,5,14,7,9, 0,0,0,-1), "Tue Mar  5 14:07:09 2024");
    CHECK_STR(SF("%x", 2024,3,5,14,7,9, 0,0,0,-1), "03/05/24");
    CHECK_STR(SF("%X", 2024,3,5,14,7,9, 0,0,0,-1), "14:07:09");
    CHECK_STR(SF("%F", 2024,3,5,14,7,9, 0,0,0,-1), "2024-03-05");
    CHECK_STR(SF("%T", 2024,3,5,14,7,9, 0,0,0,-1), "14:07:09");
    CHECK_STR(SF("%D", 2024,3,5,14,7,9, 0,0,0,-1), "03/05/24");
    CHECK_STR(SF("%R", 2024,3,5,14,7,9, 0,0,0,-1), "14:07");
    CHECK_STR(SF("%e", 2024,3,5,14,7,9, 0,0,0,-1), " 5");
    CHECK_STR(SF("%h", 2024,3,5,14,7,9, 0,0,0,-1), "Mar");
    /* %z / %:z need an aware value (+05:30 = 19800s). */
    CHECK_STR(SF("%z", 2024,3,5,14,7,9, 19800,1,0,-1), "+0530");
    CHECK_STR(SF("%:z", 2024,3,5,14,7,9, 19800,1,0,-1), "+05:30");
    CHECK_STR(SF("%z", 2024,3,5,14,7,9, 0,0,0,-1), ""); /* naive: empty */
    /* %Z: fixed-offset aware -> UTC / UTC±HH:MM; named zone -> abbreviation. */
    CHECK_STR(SF("%Z", 2024,3,5,14,7,9, 0,1,0,-1), "UTC");
    CHECK_STR(SF("%Z", 2024,3,5,14,7,9, 19800,1,0,-1), "UTC+05:30");
    /* %Z for a named zone: America/New_York on 2024-07-01 12:00 UTC-4 -> EDT.
     * zone id looked up from the sorted table. */
    {
        int64_t ny = zap_tz_zone_id(ZSTR("America/New_York"), 0);
        g_tests++;
        if (ny < 0) { g_fails++; printf("FAIL: America/New_York not found\n"); }
        /* 2024-07-01 12:00 local -04:00 => offset -14400 */
        else CHECK_STR(SF("%Z", 2024,7,1,12,0,0, -14400,1,0, ny), "EDT");
    }
    /* %s epoch of a naive value = timegm(civil). */
    CHECK_STR(SF("%s", 1970,1,1,0,0,1, 0,0,0,-1), "1");
    /* %Y/%m/%d combined still work; unknown directive verbatim. */
    CHECK_STR(SF("%Y-%m-%dT%H:%M:%S|%Q", 2024,3,5,14,7,9, 0,0,0,-1),
              "2024-03-05T14:07:09|%Q");
    #undef SF

    /* isoformat(sep=, timespec=) (#1749). sep ' ' = 32; timespec 0 auto, 1
     * hours, 2 minutes, 3 seconds, 4 ms, 5 us. */
    CHECK_STR(zap_datetime_isoformat(2024,3,5,14,7,9, 0,0,0, 'T', 0), "2024-03-05T14:07:09");
    CHECK_STR(zap_datetime_isoformat(2024,3,5,14,7,9, 0,0,0, ' ', 0), "2024-03-05 14:07:09");
    CHECK_STR(zap_datetime_isoformat(2024,3,5,14,7,9, 0,0,0, 'T', 1), "2024-03-05T14");
    CHECK_STR(zap_datetime_isoformat(2024,3,5,14,7,9, 0,0,0, 'T', 2), "2024-03-05T14:07");
    CHECK_STR(zap_datetime_isoformat(2024,3,5,14,7,9, 0,0,250000000, 'T', 4), "2024-03-05T14:07:09.250");
    CHECK_STR(zap_datetime_isoformat(2024,3,5,14,7,9, 0,0,250000000, 'T', 5), "2024-03-05T14:07:09.250000");
    CHECK_STR(zap_datetime_isoformat(2024,3,5,14,7,9, 19800,1,0, ' ', 3), "2024-03-05 14:07:09+05:30");
    /* Time.isoformat timespec. */
    CHECK_STR(zap_time_isoformat(14,7,9,250000000, 0), "14:07:09.250000");
    CHECK_STR(zap_time_isoformat(14,7,9,250000000, 2), "14:07");
    CHECK_STR(zap_time_isoformat(14,7,9,250000000, 4), "14:07:09.250");
    /* sep / timespec decoders. */
    CHECK_I64(zap_datetime_sep_char(ZSTR(" ")), 32);
    CHECK_I64(zap_datetime_sep_char(ZSTR("")), (int64_t)'T');
    CHECK_I64(zap_datetime_timespec_code(ZSTR("microseconds")), 5);
    CHECK_I64(zap_datetime_timespec_code(ZSTR("auto")), 0);
    CHECK_RAISES(zap_datetime_timespec_code(ZSTR("bogus")), ZAP_EXC_VALUE_ERROR, "timespec");
}

static void test_1750_duration(void) {
    const int64_t DAY = 86400000000000LL;
    /* Python-normalized components: 1 day 1:01:01 = 90061 s. */
    int64_t d = 90061LL * 1000000000LL;
    CHECK_I64(zap_duration_days(d), 1);
    CHECK_I64(zap_duration_seconds(d), 3661);   /* 1*3600 + 1*60 + 1 */
    CHECK_I64(zap_duration_micros(d), 0);
    CHECK_STR(zap_duration_pystr(d), "1 day, 1:01:01");
    CHECK_STR(zap_duration_pystr(2 * DAY), "2 days, 0:00:00");
    CHECK_STR(zap_duration_pystr(3661LL * 1000000000LL + 250000000LL), "1:01:01.250000");
    CHECK_STR(zap_duration_pystr(0), "0:00:00");
    /* Negative normalizes like CPython: -1s -> "-1 day, 23:59:59". */
    CHECK_I64(zap_duration_days(-1000000000LL), -1);
    CHECK_I64(zap_duration_seconds(-1000000000LL), 86399);
    CHECK_STR(zap_duration_pystr(-1000000000LL), "-1 day, 23:59:59");

    /* Combined constructor. */
    CHECK_I64(zap_duration_from_components(0, 1, 2, 3, 0, 0, 0, 0),
              (DAY + 2LL * 3600000000000LL + 3LL * 60000000000LL));
    CHECK_I64(zap_duration_from_components(1, 0, 0, 0, 0, 0, 0, 0), 7 * DAY); /* weeks */
    CHECK_I64(zap_duration_from_components(0, 0, 0, 0, 0, 1, 1, 1),
              1000000LL + 1000LL + 1LL);
    /* Overflow -> OverflowError (past ~292 years). */
    CHECK_RAISES(zap_duration_from_components(0, 1000000000000LL, 0, 0, 0, 0, 0, 0),
                 ZAP_EXC_OVERFLOW_ERROR, "out of range");
    /* checked_span: diff overflow. */
    CHECK_I64(zap_duration_checked_span(90061, 250000000), d + 250000000LL);
    CHECK_RAISES(zap_duration_checked_span(500LL * 365 * 86400, 0),
                 ZAP_EXC_OVERFLOW_ERROR, "out of range");
}

static void test_1751_calendar(void) {
    /* Proleptic Gregorian ordinal (CPython .toordinal()). */
    CHECK_I64(zap_datetime_to_ordinal(1, 1, 1), 1);
    CHECK_I64(zap_datetime_to_ordinal(1970, 1, 1), 719163);
    CHECK_I64(zap_datetime_to_ordinal(2024, 3, 5), 738950);
    /* ISO calendar (CPython .isocalendar()). */
    CHECK_I64(zap_datetime_iso_year(2024, 3, 5), 2024);
    CHECK_I64(zap_datetime_iso_week(2024, 3, 5), 10);
    CHECK_I64(zap_datetime_iso_weekday(2024, 3, 5), 2); /* Tuesday */
    /* 2021-01-01 (Friday) belongs to ISO week 53 of 2020. */
    CHECK_I64(zap_datetime_iso_year(2021, 1, 1), 2020);
    CHECK_I64(zap_datetime_iso_week(2021, 1, 1), 53);
    CHECK_I64(zap_datetime_iso_weekday(2021, 1, 1), 5);
    /* from_isocalendar round-trips to the civil date. */
    CHECK_I64(zap_datetime_from_isocalendar(2024, 10, 2),
              zap_datetime_to_unix(2024, 3, 5, 0, 0, 0));
    CHECK_I64(zap_datetime_from_isocalendar(2020, 53, 5),
              zap_datetime_to_unix(2021, 1, 1, 0, 0, 0));
}

static void test_1752_tzname(void) {
    int64_t ny = zap_tz_zone_id(ZSTR("America/New_York"), 0);
    g_tests++;
    if (ny < 0) { g_fails++; printf("FAIL: America/New_York not found\n"); }
    /* Named zone -> abbreviation at the instant (summer 2024 -> EDT). */
    int64_t summer = zap_datetime_to_unix(2024, 7, 1, 12, 0, 0);
    CHECK_STR(zap_datetime_tzname(ny, summer, -14400, 1), "EDT");
    /* Fixed-offset aware -> UTC / UTC±HH:MM. */
    CHECK_STR(zap_datetime_tzname(-1, 0, 0, 1), "UTC");
    CHECK_STR(zap_datetime_tzname(-1, 0, 19800, 1), "UTC+05:30");
    CHECK_STR(zap_datetime_tzname(-1, 0, -18000, 1), "UTC-05:00");
    /* Naive -> NULL (None). */
    g_tests++;
    if (zap_datetime_tzname(-1, 0, 0, 0) != NULL) {
        g_fails++;
        printf("FAIL: tzname(naive) should be NULL\n");
    }
}

static void test_1748_naive_aware(void) {
    /* Mixing naive (0) and aware (1) in ordering/subtraction -> TypeError. */
    CHECK_RAISES(zap_datetime_require_comparable(1, 0), ZAP_EXC_TYPE_ERROR, "naive");
    CHECK_RAISES(zap_datetime_require_comparable(0, 1), ZAP_EXC_TYPE_ERROR, "naive");
    CHECK_OK(zap_datetime_require_comparable(1, 1));
    CHECK_OK(zap_datetime_require_comparable(0, 0));

    /* replace preserves the overlap side: America/New_York fall-back 2024-11-03
     * 01:30 is ambiguous (EDT -04:00 fold=0, EST -05:00 fold=1). Re-resolving
     * while carrying the -05:00 side keeps -05:00; carrying -04:00 keeps -04:00. */
    int64_t ny = zap_tz_zone_id(ZSTR("America/New_York"), 0);
    CHECK_I64(zap_tz_resolve_preserve(ny, 2024, 11, 3, 1, 30, 1, -18000, -18000), -18000);
    CHECK_I64(zap_tz_resolve_preserve(ny, 2024, 11, 3, 1, 30, 1, -14400, -14400), -14400);
    /* A unique wall clock ignores the hint (July, EDT -04:00). */
    CHECK_I64(zap_tz_resolve_preserve(ny, 2024, 7, 15, 12, 0, 0, -18000, -18000), -14400);
    /* Naive/fixed (zone_id -1) returns the carried fixed offset. */
    CHECK_I64(zap_tz_resolve_preserve(-1, 2024, 11, 3, 1, 30, 1, 3600, 3600), 3600);
}

static void test_1747_cmp(void) {
    /* Instant-based three-way compare (DateTime.__cmp__ backing). */
    CHECK_I64(zap_datetime_cmp(100, 0, 200, 0), -1);
    CHECK_I64(zap_datetime_cmp(200, 0, 100, 0), 1);
    CHECK_I64(zap_datetime_cmp(100, 0, 100, 0), 0);
    CHECK_I64(zap_datetime_cmp(100, 5, 100, 9), -1);   /* tie broken by nanos */
    CHECK_I64(zap_datetime_cmp(100, 9, 100, 5), 1);
    CHECK_I64(zap_datetime_cmp(100, 7, 100, 7), 0);
}

static void test_time_numeric(void) {
    CHECK_I64(zap_time_fraction_to_ns(1.5, 1000000000), 1500000000);
    CHECK_I64(zap_time_fraction_to_ns(-1.5, 1000000), -1500000);
    CHECK_I64(zap_time_fraction_to_ns(0.0015, 1000), 1);
    CHECK_I64(zap_time_fraction_to_ns(-0.0015, 1000), -1);
    CHECK_I64(zap_time_fraction_to_ns(-0x1p63, 1), INT64_MIN);
    CHECK_RAISES(zap_time_fraction_to_ns(0x1p63, 1), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_fraction_to_ns(INFINITY, 1000), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_fraction_to_ns(NAN, 1000), ZAP_EXC_VALUE_ERROR, "NaN");
    CHECK_I64(zap_time_unsigned_to_i64(INT64_MAX), INT64_MAX);
    CHECK_RAISES(zap_time_unsigned_to_i64((uint64_t)INT64_MAX + 1),
                 ZAP_EXC_OVERFLOW_ERROR, "range");
}

static void test_time_sleep_and_unit_bounds(void) {
    CHECK_I64(zap_time_seconds_to_ns(INT64_MAX / 1000000000), 9223372036000000000LL);
    CHECK_I64(zap_time_seconds_to_ns(INT64_MIN / 1000000000), -9223372036000000000LL);
    CHECK_I64(zap_time_millis_to_ns(INT64_MAX / 1000000), 9223372036854000000LL);
    CHECK_I64(zap_time_millis_to_ns(INT64_MIN / 1000000), -9223372036854000000LL);
    CHECK_I64(zap_time_micros_to_ns(INT64_MAX / 1000), 9223372036854775000LL);
    CHECK_I64(zap_time_micros_to_ns(INT64_MIN / 1000), -9223372036854775000LL);
    CHECK_RAISES(zap_time_seconds_to_ns(INT64_MAX / 1000000000 + 1), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_seconds_to_ns(INT64_MIN / 1000000000 - 1), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_millis_to_ns(INT64_MAX / 1000000 + 1), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_millis_to_ns(INT64_MIN / 1000000 - 1), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_micros_to_ns(INT64_MAX / 1000 + 1), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_micros_to_ns(INT64_MIN / 1000 - 1), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_sleep_cancellable_ns(-1), ZAP_EXC_VALUE_ERROR, "non-negative");
    CHECK_RAISES(zap_time_sleep_cancellable_seconds(-0.1), ZAP_EXC_VALUE_ERROR, "non-negative");
    CHECK_RAISES(zap_time_sleep_cancellable_seconds(NAN), ZAP_EXC_VALUE_ERROR, "NaN");
    CHECK_RAISES(zap_time_sleep_cancellable_seconds(INFINITY), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_sleep_cancellable_seconds(-INFINITY), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_sleep_cancellable_seconds(9223372037.0), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_OK(zap_time_sleep_cancellable_ns(0));
    CHECK_OK(zap_time_sleep_cancellable_seconds(-0.0));
}

static void test_cpu_clocks(void) {
    int64_t wall_start = zap_time_monotonic_ns();
    int64_t process_start = zap_time_process_cpu_ns();
    int64_t thread_start = zap_time_thread_cpu_ns();
    zap_time_sleep_ns(50000000);
    int64_t thread_elapsed = zap_time_thread_cpu_ns() - thread_start;
    int64_t process_elapsed = zap_time_process_cpu_ns() - process_start;
    int64_t wall_elapsed = zap_time_monotonic_ns() - wall_start;
    CHECK_I64(wall_elapsed >= 50000000, 1);
    CHECK_I64(thread_elapsed >= 0 && thread_elapsed < wall_elapsed, 1);
    CHECK_I64(process_elapsed >= 0 && process_elapsed < wall_elapsed, 1);
    CHECK_I64(zap_time_thread_cpu_seconds() >= 0, 1);
    CHECK_I64(zap_time_process_cpu_seconds() >= 0, 1);
}

static void test_clock_ids(void) {
    CHECK_I64(zap_clock_constant(0), CLOCK_REALTIME);
    CHECK_I64(zap_clock_constant(1), CLOCK_MONOTONIC);
    CHECK_I64(zap_clock_constant(2), CLOCK_PROCESS_CPUTIME_ID);
    CHECK_I64(zap_clock_constant(3), CLOCK_THREAD_CPUTIME_ID);
#ifdef CLOCK_MONOTONIC_RAW
    CHECK_I64(zap_clock_constant(4), CLOCK_MONOTONIC_RAW);
#else
    CHECK_RAISES(zap_clock_constant(4), ZAP_EXC_OS_ERROR, "CLOCK_MONOTONIC_RAW");
#endif
#ifdef CLOCK_TAI
    CHECK_I64(zap_clock_constant(6), CLOCK_TAI);
#else
    CHECK_RAISES(zap_clock_constant(6), ZAP_EXC_OS_ERROR, "CLOCK_TAI");
#endif
    CHECK_I64(zap_clock_info_id(ZSTR("perf_counter")), CLOCK_MONOTONIC);
    CHECK_I64(zap_clock_info_id(ZSTR("process_time")), CLOCK_PROCESS_CPUTIME_ID);
    CHECK_I64(zap_clock_info_id(ZSTR("thread_time")), CLOCK_THREAD_CPUTIME_ID);
    CHECK_I64(zap_clock_info_id(ZSTR("time")), CLOCK_REALTIME);
    CHECK_STR(zap_clock_info_implementation(CLOCK_MONOTONIC), "clock_gettime(CLOCK_MONOTONIC)");
    CHECK_I64(zap_clock_info_monotonic(CLOCK_REALTIME), 0);
    CHECK_I64(zap_clock_info_adjustable(CLOCK_REALTIME), 1);
    CHECK_I64(zap_clock_info_adjustable(CLOCK_MONOTONIC), 0);
    CHECK_I64(zap_clock_getres(CLOCK_MONOTONIC) > 0.0, 1);
    CHECK_I64(zap_clock_gettime(CLOCK_REALTIME) > 1577836800.0, 1);
    CHECK_I64(zap_clock_gettime_ns(CLOCK_MONOTONIC) > 0, 1);
    CHECK_RAISES(zap_clock_info_id(ZSTR("monotonic_ns")), ZAP_EXC_VALUE_ERROR, "unknown clock");
    CHECK_RAISES(zap_clock_info_id(zap_str_new("time\0", 5)), ZAP_EXC_VALUE_ERROR, "unknown clock");
    CHECK_RAISES(zap_clock_gettime_ns(INT64_MAX), ZAP_EXC_OS_ERROR, "time.clock_gettime_ns");
    CHECK_RAISES(zap_clock_gettime(INT32_MAX), ZAP_EXC_OS_ERROR, "time.clock_gettime");
    CHECK_RAISES(zap_clock_getres(INT32_MAX), ZAP_EXC_OS_ERROR, "time.clock_getres");
}

static void test_time_calendar(void) {
    ZapCalendar *epoch = zap_time_calendar_open(0, 0);
    CHECK_I64(epoch->fields[0], 1970);
    CHECK_I64(epoch->fields[6], 3);
    CHECK_I64(epoch->fields[7], 1);
    CHECK_STR(zap_time_calendar_zone(epoch), "UTC");
    CHECK_STR(zap_time_asctime_handle(epoch), "Thu Jan  1 00:00:00 1970");
    CHECK_I64(zap_time_floor_timestamp(-0.01), -1);
    CHECK_I64(zap_time_floor_timestamp(0.99), 0);
    ZapCalendar *before = zap_time_calendar_open(-1, 0);
    CHECK_I64(before->fields[0], 1969);
    CHECK_I64(before->fields[5], 59);
    CHECK_I64(before->fields[7], 365);
    CHECK_RAISES(zap_time_calendar_open(INT64_MIN, 0), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_floor_timestamp(NAN), ZAP_EXC_VALUE_ERROR, "NaN");
    CHECK_RAISES(zap_time_floor_timestamp(INFINITY), ZAP_EXC_OVERFLOW_ERROR, "range");
    CHECK_RAISES(zap_time_calendar_from_fields(2023, 2, 29, 0, 0, 0, 0, 60, -1),
                 ZAP_EXC_VALUE_ERROR, "day");

#ifndef _WIN32
    setenv("TZ", "EST5EDT,M3.2.0/2,M11.1.0/2", 1);
    zap_time_tzset();
    CHECK_I64(zap_time_timezone_value(0), 18000);
    CHECK_I64(zap_time_timezone_value(1), 14400);
    CHECK_I64(zap_time_timezone_value(2), 1);
    void *names = zap_time_tzname_open();
    CHECK_STR(zap_time_tzname_part(names, 0), "EST");
    CHECK_STR(zap_time_tzname_part(names, 1), "EDT");
    CHECK_I64(zap_time_mktime(1969, 12, 31, 18, 59, 59, 2, 365, 0), -1);
    /* 01:30 occurs twice during the autumn DST fold. */
    double first = zap_time_mktime(2024, 11, 3, 1, 30, 0, 6, 308, 1);
    double second = zap_time_mktime(2024, 11, 3, 1, 30, 0, 6, 308, 0);
    CHECK_I64(second - first, 3600);
    CHECK_I64(zap_time_calendar_offset(zap_time_calendar_open((int64_t)first, 1)), -14400);
    CHECK_I64(zap_time_calendar_offset(zap_time_calendar_open((int64_t)second, 1)), -18000);
    /* At the spring gap, an explicit standard-time hint maps to 03:30 DST. */
    double gap = zap_time_mktime(2024, 3, 10, 2, 30, 0, 6, 70, 0);
    ZapCalendar *normalized = zap_time_calendar_open((int64_t)gap, 1);
    CHECK_I64(normalized->fields[3], 3);
    CHECK_I64(normalized->fields[8], 1);
    setenv("TZ", "UTC0", 1);
    zap_time_tzset();
    CHECK_I64(zap_time_timezone_value(0), 0);
    CHECK_I64(zap_time_timezone_value(1), 0);
    CHECK_I64(zap_time_timezone_value(2), 0);
    CHECK_STR(zap_time_tzname_part(zap_time_tzname_open(), 0), "UTC");
    CHECK_STR(zap_time_tzname_part(names, 0), "EST");
#endif
}

static void test_time_format_parse(void) {
    ZapCalendar *leap = zap_time_calendar_open(1709210096, 0);
    const char *formats = "%a|%A|%b|%B|%d|%m|%y|%Y|%H|%I|%p|%M|%S|%j|%w|%u|%U|%W|%G|%V|%z|%Z|%%|%c|%x|%X";
    CHECK_STR(zap_time_strftime_handle(leap, ZSTR(formats)),
              "Thu|Thursday|Feb|February|29|02|24|2024|12|12|PM|34|56|060|4|4|08|09|2024|09|+0000|UTC|%|Thu Feb 29 12:34:56 2024|02/29/24|12:34:56");
    CHECK_STR(zap_time_strftime_handle(leap, ZSTR("%f")), "%f");
    CHECK_STR(zap_time_strftime_handle(leap, ZSTR("")), "");

    const struct { const char *input, *format; } leap_cases[] = {
        {"2024-02-29", "%Y-%m-%d"},
        {"2024 060", "%Y %j"},
        {"2024-W09-4", "%G-W%V-%u"},
        {"2024 08 4", "%Y %U %w"},
        {"2024 08 Thu", "%Y %U %a"},
        {"2024 09 Thursday", "%Y %W %A"},
        {"Thu Feb 29 12:34:56 2024", "%c"},
        {"02/29/24 12:34:56", "%x %X"},
        {"29 February 2024 12:34:56.2 PM %", "%d %B %Y %I:%M:%S.%f %p %%"},
        {"FEB  29  2024", "%b %d %Y"},
    };
    for (size_t i = 0; i < sizeof leap_cases / sizeof leap_cases[0]; i++) {
        ZapCalendar *t = zap_time_strptime(ZSTR(leap_cases[i].input), ZSTR(leap_cases[i].format));
        CHECK_I64(t->fields[0], 2024);
        CHECK_I64(t->fields[1], 2);
        CHECK_I64(t->fields[2], 29);
        CHECK_I64(t->fields[6], 3);
        CHECK_I64(t->fields[7], 60);
        CHECK_I64(t->fields[8], -1);
    }
    ZapCalendar *default_format = zap_time_strptime(ZSTR("Thu Jan  1 00:00:00 1970"), NULL);
    CHECK_STR(zap_time_asctime_handle(default_format), "Thu Jan  1 00:00:00 1970");
    ZapCalendar *default_date = zap_time_strptime(ZSTR("12:30 AM"), ZSTR("%I:%M %p"));
    CHECK_I64(default_date->fields[0], 1900);
    CHECK_I64(default_date->fields[1], 1);
    CHECK_I64(default_date->fields[2], 1);
    CHECK_I64(default_date->fields[3], 0);
    CHECK_I64(default_date->fields[6], 0);
    CHECK_I64(default_date->fields[7], 1);
    CHECK_I64(default_date->fields[8], -1);
    CHECK_STR(zap_time_strftime_handle(default_date, ZSTR("%z|%Z")), "|");
    CHECK_I64(((ZapCalendar *)zap_time_strptime(ZSTR("61"), ZSTR("%S")))->fields[5], 61);
    CHECK_I64(((ZapCalendar *)zap_time_strptime(ZSTR("Feb 29"), ZSTR("%b %d")))->fields[0], 1900);
    CHECK_I64(((ZapCalendar *)zap_time_strptime(ZSTR("1900 366"), ZSTR("%Y %j")))->fields[7], 366);

    ZapCalendar *zone = zap_time_strptime(ZSTR("-05:30:45.5 GMT"), ZSTR("%z %Z"));
    CHECK_I64(zone->offset, -19845);
    CHECK_I64(zone->has_offset, 1);
    CHECK_I64(zone->fields[8], 0);
    CHECK_STR(zap_time_calendar_zone(zone), "GMT");
    CHECK_STR(zap_time_strftime_handle(zone, ZSTR("%z %:z %Z")), "-053045 -05:30:45 GMT");
    CHECK_I64(((ZapCalendar *)zap_time_strptime(ZSTR("Z"), ZSTR("%z")))->has_offset, 1);
    ZapCalendar *roundtrip = zap_time_strptime(
        zap_time_strftime_handle(leap, ZSTR("%Y-%m-%d %H:%M:%S %z %Z")),
        ZSTR("%Y-%m-%d %H:%M:%S %z %Z"));
    CHECK_I64(zap_calendar_tm_unix(&(struct tm){.tm_year = (int)roundtrip->fields[0] - 1900,
                .tm_mon = (int)roundtrip->fields[1] - 1, .tm_mday = (int)roundtrip->fields[2],
                .tm_hour = (int)roundtrip->fields[3], .tm_min = (int)roundtrip->fields[4],
                .tm_sec = (int)roundtrip->fields[5]}), 1709210096);
    CHECK_STR(zap_time_calendar_zone(roundtrip), "UTC");

    const struct { const char *input, *format; } invalid[] = {
        {"2024-02-29extra", "%Y-%m-%d"}, {"2024/02/29", "%Y-%m-%d"}, {"2024", "%Q"},
        {"2024%", "%Y%"}, {"24", "%Y"}, {"4", "%y"}, {"12:00", "%H %M"}, {"1230", "%H %M"},
        {"00 PM", "%I %p"}, {"13 AM", "%I %p"}, {"62", "%S"},
        {"2024 000", "%Y %j"}, {"2024 367", "%Y %j"}, {"7", "%w"}, {"0", "%u"},
        {"2024-W00-1", "%G-W%V-%u"}, {"2024-W54-1", "%G-W%V-%u"}, {"2024-W01", "%G-W%V"},
        {"+05", "%z"}, {"+0560", "%z"}, {"+24:00", "%z"}, {"+05:3045", "%z"},
        {"+0530:45", "%z"}, {"+05:30:60", "%z"}, {"BADZONE", "%Z"}, {"January", "%b"},
    };
    for (size_t i = 0; i < sizeof invalid / sizeof invalid[0]; i++) {
        CHECK_RAISES(zap_time_strptime(ZSTR(invalid[i].input), ZSTR(invalid[i].format)),
                     ZAP_EXC_VALUE_ERROR, "");
    }
    CHECK_RAISES(zap_time_strptime(ZSTR("2024-02-30"), ZSTR("%Y-%m-%d")),
                 ZAP_EXC_VALUE_ERROR, "day");
#ifndef _WIN32
    setenv("TZ", "EST5EDT,M3.2.0/2,M11.1.0/2", 1);
    zap_time_tzset();
    CHECK_I64(((ZapCalendar *)zap_time_strptime(ZSTR("EST"), ZSTR("%Z")))->fields[8], 0);
    CHECK_I64(((ZapCalendar *)zap_time_strptime(ZSTR("edt"), ZSTR("%Z")))->fields[8], 1);
    setenv("TZ", "UTC0", 1);
    zap_time_tzset();
#endif
}

int main(void) {
    test_time_numeric();
    test_cpu_clocks();
    test_clock_ids();
    test_time_calendar();
    test_time_format_parse();
    test_time_sleep_and_unit_bounds();
    test_1741_formatter_safety();
    test_1746_validation();
    test_1745_subsecond();
    test_1744_strict_parse();
    test_1743_strptime();
    test_1749_strftime();
    test_1750_duration();
    test_1751_calendar();
    test_1752_tzname();
    test_1748_naive_aware();
    test_1747_cmp();

    if (g_fails == 0) {
        printf("zapdatetime_test: all %d checks passed\n", g_tests);
        return 0;
    }
    printf("zapdatetime_test: %d/%d checks FAILED\n", g_fails, g_tests);
    return 1;
}
