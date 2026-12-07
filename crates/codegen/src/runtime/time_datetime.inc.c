/* zap runtime fragment: time_datetime.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * time & datetime (ticket #99, D-0056). Clocks, sleep, duration-unit helpers,
 * and civil-time conversion. Durations are plain int64 nanoseconds (Go
 * time.Duration style), so arithmetic needs no runtime support; the helpers
 * here just convert between a unit and nanoseconds. Civil time uses the C
 * library's gmtime_r/localtime_r/timegm, so timezone support is UTC + local
 * only (a full tz database is a follow-up, see #99). <time.h>/<unistd.h>/
 * <errno.h> are included near the top of this file.
 * =========================================================================== */

static void zap_dt_raise_value(const char *msg);
static void zap_dt_raise_overflow(const char *msg);

int64_t zap_time_unsigned_to_i64(uint64_t value) {
    if (value > INT64_MAX) {
        zap_dt_raise_overflow("time integer exceeds int64 range");
        return 0;
    }
    return (int64_t)value;
}

int64_t zap_time_fraction_to_ns(double value, int64_t scale) {
    if (isnan(value)) {
        zap_dt_raise_value("time value cannot be NaN");
        return 0;
    }
    double ns = value * (double)scale;
    /* INT64_MAX rounds up to 2^63 as a double. The upper bound is exclusive. */
    if (ns < -0x1p63 || ns >= 0x1p63) {
        zap_dt_raise_overflow("time value exceeds int64 nanosecond range");
        return 0;
    }
    return (int64_t)ns;
}

/* --- clocks --- */
int64_t zap_time_monotonic_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
}
double zap_time_monotonic_seconds(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}
int64_t zap_time_wall_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
}
double zap_time_wall_seconds(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}

static struct timespec zap_clock_read(clockid_t clock, const char *op) {
    struct timespec ts = {0};
    if (clock_gettime(clock, &ts) != 0) {
        zap_sys_fail_errno(op, errno);
    }
    return ts;
}

static int64_t zap_clock_ns(struct timespec ts) {
    __int128 ns = (__int128)ts.tv_sec * 1000000000 + ts.tv_nsec;
    if (ns < INT64_MIN || ns > INT64_MAX) {
        zap_dt_raise_overflow("clock reading exceeds int64 nanosecond range");
        return 0;
    }
    return (int64_t)ns;
}

static double zap_clock_seconds(struct timespec ts) {
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}

int64_t zap_time_process_cpu_ns(void) {
    return zap_clock_ns(zap_clock_read(CLOCK_PROCESS_CPUTIME_ID, "time.process_time_ns"));
}
double zap_time_process_cpu_seconds(void) {
    return zap_clock_seconds(zap_clock_read(CLOCK_PROCESS_CPUTIME_ID, "time.process_time"));
}
int64_t zap_time_thread_cpu_ns(void) {
    return zap_clock_ns(zap_clock_read(CLOCK_THREAD_CPUTIME_ID, "time.thread_time_ns"));
}
double zap_time_thread_cpu_seconds(void) {
    return zap_clock_seconds(zap_clock_read(CLOCK_THREAD_CPUTIME_ID, "time.thread_time"));
}

/* Selectors match time_clock_selector in zapc_syntax. These are looked up
 * in the target runtime, so cross-compilation uses the target's <time.h>. */
int64_t zap_clock_constant(int64_t selector) {
    const char *name;
    switch (selector) {
    case 0:
        return CLOCK_REALTIME;
    case 1:
        return CLOCK_MONOTONIC;
    case 2:
        return CLOCK_PROCESS_CPUTIME_ID;
    case 3:
        return CLOCK_THREAD_CPUTIME_ID;
    case 4:
#ifdef CLOCK_MONOTONIC_RAW
        return CLOCK_MONOTONIC_RAW;
#else
        name = "time.CLOCK_MONOTONIC_RAW is unavailable on this platform";
        break;
#endif
    case 5:
#ifdef CLOCK_BOOTTIME
        return CLOCK_BOOTTIME;
#else
        name = "time.CLOCK_BOOTTIME is unavailable on this platform";
        break;
#endif
    case 6:
#ifdef CLOCK_TAI
        return CLOCK_TAI;
#else
        name = "time.CLOCK_TAI is unavailable on this platform";
        break;
#endif
    case 7:
#ifdef CLOCK_REALTIME_COARSE
        return CLOCK_REALTIME_COARSE;
#else
        name = "time.CLOCK_REALTIME_COARSE is unavailable on this platform";
        break;
#endif
    case 8:
#ifdef CLOCK_MONOTONIC_COARSE
        return CLOCK_MONOTONIC_COARSE;
#else
        name = "time.CLOCK_MONOTONIC_COARSE is unavailable on this platform";
        break;
#endif
    case 9:
#ifdef CLOCK_UPTIME_RAW
        return CLOCK_UPTIME_RAW;
#else
        name = "time.CLOCK_UPTIME_RAW is unavailable on this platform";
        break;
#endif
    case 10:
#ifdef CLOCK_MONOTONIC_RAW_APPROX
        return CLOCK_MONOTONIC_RAW_APPROX;
#else
        name = "time.CLOCK_MONOTONIC_RAW_APPROX is unavailable on this platform";
        break;
#endif
    case 11:
#ifdef CLOCK_UPTIME_RAW_APPROX
        return CLOCK_UPTIME_RAW_APPROX;
#else
        name = "time.CLOCK_UPTIME_RAW_APPROX is unavailable on this platform";
        break;
#endif
    case 12:
#ifdef CLOCK_HIGHRES
        return CLOCK_HIGHRES;
#else
        name = "time.CLOCK_HIGHRES is unavailable on this platform";
        break;
#endif
    case 13:
#ifdef CLOCK_PROF
        return CLOCK_PROF;
#else
        name = "time.CLOCK_PROF is unavailable on this platform";
        break;
#endif
    default:
        name = "unknown time clock constant";
        break;
    }
    zap_sys_fail_errno(name, ENOTSUP);
    return 0;
}

static clockid_t zap_clock_id(int64_t id, const char *op) {
    if (id < INT32_MIN || id > INT32_MAX) {
        zap_sys_fail_errno(op, EINVAL);
        return CLOCK_REALTIME;
    }
    return (clockid_t)id;
}

double zap_clock_gettime(int64_t id) {
    const char *op = "time.clock_gettime";
    return zap_clock_seconds(zap_clock_read(zap_clock_id(id, op), op));
}

int64_t zap_clock_gettime_ns(int64_t id) {
    const char *op = "time.clock_gettime_ns";
    return zap_clock_ns(zap_clock_read(zap_clock_id(id, op), op));
}

double zap_clock_getres(int64_t id) {
    const char *op = "time.clock_getres";
    struct timespec ts = {0};
    if (clock_getres(zap_clock_id(id, op), &ts) != 0) {
        zap_sys_fail_errno(op, errno);
    }
    return zap_clock_seconds(ts);
}

int64_t zap_clock_info_id(void *name) {
    static const struct {
        const char *name;
        clockid_t id;
    } clocks[] = {
        {"time", CLOCK_REALTIME}, {"monotonic", CLOCK_MONOTONIC},
        {"perf_counter", CLOCK_MONOTONIC}, {"process_time", CLOCK_PROCESS_CPUTIME_ID},
        {"thread_time", CLOCK_THREAD_CPUTIME_ID},
    };
    ZapStr *s = (ZapStr *)name;
    for (size_t i = 0; i < sizeof clocks / sizeof clocks[0]; i++) {
        size_t len = strlen(clocks[i].name);
        if (s->len == (int64_t)len && memcmp(s->data, clocks[i].name, len) == 0) {
            return clocks[i].id;
        }
    }
    zap_dt_raise_value("unknown clock name");
    return CLOCK_REALTIME;
}

void *zap_clock_info_implementation(int64_t id) {
    const char *name = id == CLOCK_REALTIME ? "clock_gettime(CLOCK_REALTIME)"
                     : id == CLOCK_MONOTONIC ? "clock_gettime(CLOCK_MONOTONIC)"
                     : id == CLOCK_PROCESS_CPUTIME_ID ? "clock_gettime(CLOCK_PROCESS_CPUTIME_ID)"
                     : "clock_gettime(CLOCK_THREAD_CPUTIME_ID)";
    return zap_str_new(name, (int64_t)strlen(name));
}
int64_t zap_clock_info_monotonic(int64_t id) { return id != CLOCK_REALTIME; }
int64_t zap_clock_info_adjustable(int64_t id) { return id == CLOCK_REALTIME; }

/* --- sleep ---
 * This is the plain blocking nanosleep (EINTR-resuming): it blocks the current
 * OS thread, so under the M:N scheduler it pins that thread rather than yielding
 * cooperatively. It is the FALLBACK path used on a native thread (`main`, which
 * is not on an M, so there is nothing to free) or where the cooperative timer is
 * unavailable (non-Linux v1). Every COROUTINE sleep instead takes
 * `zap_time_sleep_cancellable_ns` below, which parks on the fd-less scheduler
 * timer and frees its M (#1357 for in-scope cancellable sleeps, generalized to
 * every coroutine sleep in #1360).
 *
 * Precise GC (#48/#188): the nanosleep is bracketed in zap_enter_blocking/
 * zap_leave_blocking so a sleeping mutator is marked GC-safe (roots flushed to
 * its shadow chain) and the collector need not wait on it to reach a safepoint.
 * Without this, a coroutine asleep in nanosleep stays ACTIVE, so when several
 * coroutines sit in tight time.sleep_ns loops a stop-the-world collection can
 * never catch them all at a safepoint at once and STW stalls indefinitely
 * (gc-immix hang, #188 bug 2). Same discipline as the netpoller (#80), the
 * timed park (#175) and every other blocking primitive. */
void zap_time_sleep_ns(int64_t ns) {
    if (ns <= 0) {
        return;
    }
    struct timespec req;
    req.tv_sec = (time_t)(ns / 1000000000LL);
    req.tv_nsec = (long)(ns % 1000000000LL);
    struct timespec rem;
    zap_enter_blocking();
    while (nanosleep(&req, &rem) != 0 && errno == EINTR) {
        req = rem;
    }
    zap_leave_blocking();
}
static int64_t zap_sleep_seconds_to_ns(double seconds) {
    if (isnan(seconds)) {
        zap_dt_raise_value("sleep length cannot be NaN");
        return 0;
    }
    double ns = ceil(seconds * 1e9);
    if (ns <= -0x1p63 || ns >= 0x1p63) {
        zap_dt_raise_overflow("sleep length exceeds int64 nanosecond range");
        return 0;
    }
    if (seconds < 0) {
        zap_dt_raise_value("sleep length must be non-negative");
        return 0;
    }
    return (int64_t)ns;
}

void zap_time_sleep_seconds(double s) {
    zap_time_sleep_ns(zap_sleep_seconds_to_ns(s));
}

/* --- cancellable, scheduler-aware sleep (#1357, generalized #1360) ---
 * A coroutine sleep parks on the fd-less scheduler timer (`zap_time_timer_wait`)
 * until the monotonic deadline, which (a) FREES its worker M so sibling
 * coroutines on that worker keep running (unlike the blocking `nanosleep` above,
 * which pins the OS thread for the whole duration), and (b) when the coroutine
 * has an owning `scope:`, observes caller-scope cancellation — a
 * `scope(timeout=)` deadline, a signal, or a sibling failure wakes the wait at
 * once and raises `Cancelled` (surfaced to the caller as `ScopeTimeout` under a
 * timed scope, per #825 sever rules). #1360 widened the park to EVERY coroutine
 * sleep: a sleep with no owning scope now parks and frees its M too (it simply
 * has nothing to cancel), fd-lessly so many concurrent sleepers cannot exhaust
 * file descriptors.
 *
 * The wake rides the poller's epoll tick, so resolution is MILLISECOND-class.
 * The blocking `zap_time_sleep_ns` path stays nanosecond-exact and is the
 * fallback where there is no M to free or no cooperative timer: a native thread
 * (`main`), or a platform without the epoll poller (non-Linux v1). `ns == 0` on
 * a coroutine is a cooperative checkpoint (observe a pending cancel, then yield
 * once), not a silent no-op, so a tight `sleep(0)` loop both cancels promptly
 * and lets siblings progress. */
void zap_time_sleep_cancellable_ns(int64_t ns) {
    if (ns < 0) {
        zap_dt_raise_value("sleep length must be non-negative");
        return;
    }
    M *m = cur_m;
    G *g = m ? m->current : NULL;
    if (!g) {
        /* Native thread (`main`): not on an M, so there is nothing to free and
         * no scheduler to park on; keep the precise blocking sleep. */
        zap_time_sleep_ns(ns);
        return;
    }
    if (ns == 0) {
        zap_checkpoint(); /* cancel-or-yield; never a no-op on a coroutine */
        return;
    }
    int64_t now = np_now_ns();
    /* Absolute CLOCK_MONOTONIC deadline; clamp so a very long duration cannot
     * overflow to a past (or negative) deadline and wake early. */
    int64_t deadline = (ns > INT64_MAX - now) ? INT64_MAX : now + ns;
    int64_t st = zap_time_timer_wait(deadline);
    if (st == ZAP_POLL_CANCELLED) {
        zap_raise(cancelled_exc());
    }
    if (st == ZAP_POLL_CLOSED) {
        /* No cooperative timer (non-Linux, or the poller could not start):
         * observe a pending cancel, then take the blocking fallback. */
        zap_check_cancel();
        zap_time_sleep_ns(ns);
    }
    /* ZAP_POLL_TIMEOUT: the deadline passed — normal wake, return. */
}

void zap_time_sleep_cancellable_seconds(double seconds) {
    zap_time_sleep_cancellable_ns(zap_sleep_seconds_to_ns(seconds));
}

/* --- one-shot timer channel: `time.after(d) -> channel[int64]` (#1395) ---
 * Returns a cap-1 buffered channel that receives exactly one value — the
 * monotonic-clock instant (ns) at which the timer fired — after `ns`
 * nanoseconds, then blocks on any further receive (the channel is never
 * closed). This is the Go `time.After` shape and the `after()` half of the
 * General timer API (design/0005; the `sleep()` half is #1357/#1360).
 *
 * The timer is a detached firing coroutine that parks on the same fd-less
 * scheduler timer as the cancellable sleep (`zap_time_timer_wait`, #1360), so
 * it frees its worker M while waiting and consumes no file descriptor — many
 * concurrent `after` timers cannot exhaust fds. The cap-1 buffer means the
 * single send never blocks, so a timer nobody receives neither leaks nor
 * stalls; being `spawn detached` it is not joined at program exit, so a pending
 * long timer never delays `main` returning (it is simply terminated).
 * Resolution is millisecond-class (it rides the poller's epoll tick); on a
 * non-epoll platform `zap_time_timer_wait` returns CLOSED and the firing
 * coroutine falls back to a blocking sleep on its own M, exactly as
 * `time.sleep` does there. */
typedef struct ZapAfterArg {
    void *chan;          /* ZapChan* (cap 1); receives the fire instant (i64 ns)  */
    int64_t deadline_ns; /* absolute CLOCK_MONOTONIC deadline                      */
} ZapAfterArg;
static const int32_t zap_off_after_arg[] = {
    (int32_t)offsetof(ZapAfterArg, chan),
};
static const ZapTypeDesc zap_desc_after_arg = {
    (int64_t)sizeof(ZapAfterArg), ZAP_TD_PRECISE, 1, zap_off_after_arg};

/* The detached firing coroutine: wait out the deadline, then deliver one
 * timestamp. It must NEVER raise — a detached coroutine (no owning scope) that
 * propagates an exception aborts the whole program (D-0044). A detached G has
 * `scope == NULL`, so the park is not a cancellation target and the cap-1 send
 * cannot block or be cancelled; the CANCELLED branch is therefore defensive and
 * simply drops the timer without raising. */
static void *zap_time_after_fire(void *arg) {
    ZapAfterArg *a = (ZapAfterArg *)arg;
    int64_t st = zap_time_timer_wait(a->deadline_ns);
    if (st == ZAP_POLL_CANCELLED) {
        return NULL; /* not expected for a detached timer; never raise here */
    }
    if (st == ZAP_POLL_CLOSED) {
        /* No cooperative timer on this platform: block the remaining time on
         * this M, matching the sleep fallback. */
        int64_t rem = a->deadline_ns - np_now_ns();
        if (rem > 0) {
            zap_time_sleep_ns(rem);
        }
    }
    /* ZAP_POLL_TIMEOUT (or the fallback above elapsed): deliver the fire instant
     * once. Cap-1 buffer => the send never blocks; no scope => never cancelled. */
    zap_chan_send_i64(a->chan, np_now_ns());
    return NULL;
}

/* `ns <= 0` fires effectively immediately (the deadline is already in the past,
 * so the firing coroutine's wait returns at once). Mirrors the cancellable
 * sleep's overflow clamp so a very long duration cannot wrap to a past
 * deadline. Channel-then-wrapper allocation order follows `zap_signal_notify`. */
void *zap_time_after(int64_t ns) {
    void *ch = zap_chan_new(1);
    ZapAfterArg *a = (ZapAfterArg *)zap_obj(&zap_desc_after_arg);
    a->chan = ch;
    int64_t now = np_now_ns();
    a->deadline_ns = (ns > 0 && ns > INT64_MAX - now) ? INT64_MAX
                                                      : now + (ns > 0 ? ns : 0);
    zap_spawn_detached(zap_time_after_fire, a);
    return ch;
}

/* --- duration unit constructors (-> nanoseconds) --- */
static int64_t zap_time_scale_to_ns(int64_t value, int64_t scale) {
    int64_t ns;
    if (__builtin_mul_overflow(value, scale, &ns)) {
        zap_dt_raise_overflow("duration exceeds int64 nanosecond range");
        return 0;
    }
    return ns;
}

int64_t zap_time_seconds_to_ns(int64_t s) { return zap_time_scale_to_ns(s, 1000000000); }
int64_t zap_time_millis_to_ns(int64_t ms) { return zap_time_scale_to_ns(ms, 1000000); }
int64_t zap_time_micros_to_ns(int64_t us) { return zap_time_scale_to_ns(us, 1000); }

/* --- duration unit converters (nanoseconds -> unit as float) --- */
double zap_time_ns_to_seconds(int64_t ns) { return (double)ns / 1e9; }
double zap_time_ns_to_millis(int64_t ns) { return (double)ns / 1e6; }
double zap_time_ns_to_micros(int64_t ns) { return (double)ns / 1e3; }

/* The Windows CRT rejects pre-epoch UTC dates. Gregorian month/day and
 * weekday repeat every 400 years, so decode a non-negative representative
 * in 1970..2369 and restore the year. */
static struct tm *zap_utc_tm(const time_t *ts, struct tm *out) {
#ifdef _WIN32
    const int64_t cycle = 146097LL * 86400;
    int64_t turns = (int64_t)*ts / cycle;
    time_t within = (time_t)((int64_t)*ts % cycle);
    if (within < 0) {
        within += cycle;
        turns--;
    }
    if (!gmtime_r(&within, out)) {
        return NULL;
    }
    int64_t year = out->tm_year + turns * 400;
    if (year < INT32_MIN || year > INT32_MAX) {
        return NULL;
    }
    out->tm_year = (int)year;
    return out;
#else
    return gmtime_r(ts, out);
#endif
}

/* --- civil (calendar) time ---
 * `is_local` selects local time (localtime_r) over UTC (gmtime_r). */
static void zap_civil(int64_t ts, int64_t is_local, struct tm *out) {
    time_t t = (time_t)ts;
    if (is_local) {
        localtime_r(&t, out);
    } else {
        zap_utc_tm(&t, out);
    }
}
int64_t zap_datetime_year(int64_t ts, int64_t is_local) {
    struct tm tm;
    zap_civil(ts, is_local, &tm);
    return (int64_t)tm.tm_year + 1900;
}
int64_t zap_datetime_month(int64_t ts, int64_t is_local) {
    struct tm tm;
    zap_civil(ts, is_local, &tm);
    return (int64_t)tm.tm_mon + 1;
}
int64_t zap_datetime_day(int64_t ts, int64_t is_local) {
    struct tm tm;
    zap_civil(ts, is_local, &tm);
    return (int64_t)tm.tm_mday;
}
int64_t zap_datetime_hour(int64_t ts, int64_t is_local) {
    struct tm tm;
    zap_civil(ts, is_local, &tm);
    return (int64_t)tm.tm_hour;
}
int64_t zap_datetime_minute(int64_t ts, int64_t is_local) {
    struct tm tm;
    zap_civil(ts, is_local, &tm);
    return (int64_t)tm.tm_min;
}
int64_t zap_datetime_second(int64_t ts, int64_t is_local) {
    struct tm tm;
    zap_civil(ts, is_local, &tm);
    return (int64_t)tm.tm_sec;
}

int64_t zap_datetime_now_unix(void) { return (int64_t)time(NULL); }

/* Forward declaration: the civil-field validators (defined in the range-check
 * section below) are used by the float-timestamp split just under here (#1745). */
static void zap_dt_raise_value(const char *msg);
/* Forward declaration: `strftime`'s `%Z` uses the zone-abbreviation lookup
 * defined in the timezone section below (#1749). */
void *zap_tz_abbr_at_id(int64_t zone_id, int64_t inst);

/* Current wall-clock instant in nanoseconds since the epoch, for the sub-second
 * `now()` / `now_local()` (#1745). One CLOCK_REALTIME reading, so the whole
 * second (`zap_datetime_nanos_carry(0, w)`) and the nanoseconds-of-second
 * (`zap_datetime_nanos_of_second(0, w)`) the lowering derives are consistent.
 * Reuses `zap_time_wall_ns` above. */
int64_t zap_datetime_now_wall_ns(void) { return zap_time_wall_ns(); }

/* Split a float Unix timestamp into a FLOORED whole second (toward negative
 * infinity, so a negative fractional timestamp borrows correctly) and a
 * nanoseconds-of-second in [0, 1e9) (#1745). The fraction is rounded to whole
 * microseconds with round-half-to-even, exactly as CPython's `fromtimestamp`
 * does, carrying into the second when rounding reaches 1e6 µs. A non-finite or
 * out-of-int64-range timestamp raises a catchable `ValueError` (CPython raises
 * `OverflowError`/`OSError`). */
static void zap_float_ts_split(double ts, int64_t *sec, int64_t *nanos) {
    if (!isfinite(ts) || ts >= 9.2e18 || ts <= -9.2e18) {
        zap_dt_raise_value("timestamp out of range");
    }
    double fl = floor(ts);
    double us_d = nearbyint((ts - fl) * 1e6); /* to-nearest-even (default mode) */
    int64_t s = (int64_t)fl;
    int64_t us = (int64_t)us_d;
    if (us >= 1000000) {
        us -= 1000000;
        s += 1;
    }
    *sec = s;
    *nanos = us * 1000;
}
int64_t zap_datetime_float_ts_sec(double ts) {
    int64_t s, ns;
    zap_float_ts_split(ts, &s, &ns);
    return s;
}
int64_t zap_datetime_float_ts_nanos(double ts) {
    int64_t s, ns;
    zap_float_ts_split(ts, &s, &ns);
    return ns;
}

/* `to_timestamp_float(dt)` backing (#1745): the UTC instant (whole seconds) plus
 * the sub-second fraction as a float second count, so a fractional timestamp
 * round-trips (CPython `datetime.timestamp() -> float`). */
double zap_datetime_to_timestamp_float(int64_t inst_seconds, int64_t nanos) {
    return (double)inst_seconds + (double)nanos / 1e9;
}

static int64_t zap_days_from_civil(int64_t y, int64_t m, int64_t d);

/* Civil components interpreted as UTC. Normalize the month and use Gregorian
 * arithmetic so pre-epoch dates work on MinGW too. */
int64_t zap_datetime_to_unix(int64_t y, int64_t mo, int64_t d, int64_t h,
                             int64_t mi, int64_t s) {
    /* The datetime module's constructors validate these fields. Callers that
     * accept a directly constructed value can still supply unchecked fields.
     * The fallback -1 is also a valid timestamp, so it is not an error test. */
    if (y < INT32_MIN || y > INT32_MAX || mo < INT32_MIN || mo > INT32_MAX ||
        d < INT32_MIN || d > INT32_MAX) {
        return -1;
    }
    int64_t month0 = mo - 1;
    y += (month0 >= 0 ? month0 : month0 - 11) / 12;
    mo = (month0 % 12 + 12) % 12 + 1;
    __int128 seconds = (__int128)zap_days_from_civil(y, mo, d) * 86400 +
                       (__int128)h * 3600 + (__int128)mi * 60 + s;
    return (seconds < INT64_MIN || seconds > INT64_MAX) ? -1 : (int64_t)seconds;
}

/* --- subsecond carry/borrow (#1148) ---
 * Combine a `DateTime`'s nanoseconds-of-second (`base_nanos`, always in
 * [0,1e9)) with a signed nanosecond delta (a `Duration`, D-0227) into a whole-
 * second carry and a normalized nanoseconds-of-second. The split is FLOORED, so
 * a negative delta borrows correctly (e.g. -1000 ns at .000000000 -> carry -1,
 * nanos 999_999_000); C's `/` and `%` truncate toward zero, which would borrow
 * wrongly, so the floor adjustment is explicit. These are the reason the `add`
 * lowering no longer divides the Duration to whole seconds. */
int64_t zap_datetime_nanos_carry(int64_t base_nanos, int64_t delta_nanos) {
    int64_t total = base_nanos + delta_nanos;
    int64_t q = total / 1000000000LL;
    int64_t r = total % 1000000000LL;
    if (r < 0) {
        q -= 1; /* floor toward negative infinity */
    }
    return q;
}
int64_t zap_datetime_nanos_of_second(int64_t base_nanos, int64_t delta_nanos) {
    int64_t r = (base_nanos + delta_nanos) % 1000000000LL;
    if (r < 0) {
        r += 1000000000LL;
    }
    return r;
}

/* Days since 1970-01-01 for a proleptic-Gregorian civil date (Howard Hinnant's
 * algorithm), and the proleptic-Gregorian ordinal (0001-01-01 == 1), matching
 * CPython `date.toordinal()` / `fromordinal()` (#1751). */
static int64_t zap_days_from_civil(int64_t y, int64_t m, int64_t d) {
    y -= (m <= 2);
    int64_t era = (y >= 0 ? y : y - 399) / 400;
    int64_t yoe = y - era * 400;
    int64_t doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    int64_t doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + doe - 719468;
}
int64_t zap_datetime_to_ordinal(int64_t y, int64_t mo, int64_t d) {
    return zap_days_from_civil(y, mo, d) + 719163;
}

/* ISO-8601 calendar (iso_year, iso_week 1..53, iso_weekday 1..7) of a civil
 * date, CPython `date.isocalendar()` (#1751). Forward-declares the ISO-weeks
 * helper defined with the strftime section. */
static int zap_iso_weeks_in_year(int64_t y);
static void zap_iso_calendar(int64_t y, int64_t mo, int64_t d, int64_t *iy,
                             int64_t *iw, int64_t *iwd) {
    time_t t = (time_t)zap_datetime_to_unix(y, mo, d, 0, 0, 0);
    struct tm norm;
    zap_utc_tm(&t, &norm);
    int wday_mon0 = (norm.tm_wday + 6) % 7;
    int64_t iso_week = (norm.tm_yday - wday_mon0 + 10) / 7;
    int64_t iso_year = y;
    if (iso_week < 1) {
        iso_year = y - 1;
        iso_week = zap_iso_weeks_in_year(iso_year);
    } else if (iso_week > zap_iso_weeks_in_year(y)) {
        iso_year = y + 1;
        iso_week = 1;
    }
    *iy = iso_year;
    *iw = iso_week;
    *iwd = wday_mon0 + 1;
}
int64_t zap_datetime_iso_year(int64_t y, int64_t mo, int64_t d) {
    int64_t iy, iw, iwd;
    zap_iso_calendar(y, mo, d, &iy, &iw, &iwd);
    return iy;
}
int64_t zap_datetime_iso_week(int64_t y, int64_t mo, int64_t d) {
    int64_t iy, iw, iwd;
    zap_iso_calendar(y, mo, d, &iy, &iw, &iwd);
    return iw;
}
int64_t zap_datetime_iso_weekday(int64_t y, int64_t mo, int64_t d) {
    int64_t iy, iw, iwd;
    zap_iso_calendar(y, mo, d, &iy, &iw, &iwd);
    return iwd;
}

/* Day-of-week for a civil date (#974, D-0221): Python's `weekday()`, Monday=0 …
 * Sunday=6. The date is recomposed in UTC (`timegm` then `gmtime_r`, the same
 * path `strftime` uses for `%A`/`%j`); C's `tm_wday` is Sunday=0, shifted to
 * Monday=0. Only y/mo/d matter, but all six components are taken so the lowerer
 * can reuse its `DateTime` field read. */
int64_t zap_datetime_weekday(int64_t y, int64_t mo, int64_t d, int64_t h,
                             int64_t mi, int64_t s) {
    (void)h;
    (void)mi;
    (void)s;
    time_t ts = (time_t)zap_datetime_to_unix(y, mo, d, 0, 0, 0);
    struct tm tm;
    zap_utc_tm(&ts, &tm);
    return (int64_t)((tm.tm_wday + 6) % 7);
}

/* Day of the year for a civil date (#974, D-0221): 1..=366 (Python
 * `timetuple().tm_yday` / `%j`), leap years handled by the libc civil math. */
int64_t zap_datetime_day_of_year(int64_t y, int64_t mo, int64_t d, int64_t h,
                                 int64_t mi, int64_t s) {
    (void)h;
    (void)mi;
    (void)s;
    time_t ts = (time_t)zap_datetime_to_unix(y, mo, d, 0, 0, 0);
    struct tm tm;
    zap_utc_tm(&ts, &tm);
    return (int64_t)(tm.tm_yday + 1);
}

/* ===========================================================================
 * Civil-field range validation (#1746, supersedes D-0226's "no range
 * validation"). The public constructors / mutators that take user civil fields
 * (`date`, `time`, `datetime`, `replace`, `resolve`, `combine` via its parts,
 * `fixed_offset`) now reject out-of-range values with a catchable `ValueError`,
 * and `datetime` arithmetic that leaves year 1..9999 raises `OverflowError` —
 * matching CPython's `datetime`. The INTERNAL constructors (`from_timestamp`,
 * `now`, parsing) feed the formatters already-valid civil fields and are not
 * re-validated. Messages mirror CPython's wording. MINYEAR..MAXYEAR = 1..9999.
 * ===========================================================================*/

#define ZAP_DT_MINYEAR 1
#define ZAP_DT_MAXYEAR 9999

static void zap_dt_raise_value(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

static void zap_dt_raise_overflow(const char *msg) {
    zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

void zap_datetime_check_date(int64_t y, int64_t mo, int64_t d);

typedef struct {
    int64_t fields[9];
    char zone[64];
    int64_t offset;
    int has_offset;
} ZapCalendar;

static const ZapTypeDesc zap_calendar_desc = {
    .size = sizeof(ZapCalendar), .kind = ZAP_TD_ATOMIC,
};

static void *zap_calendar_copy(const ZapCalendar *calendar) {
    ZapCalendar *out = (ZapCalendar *)zap_obj(&zap_calendar_desc);
    *out = *calendar;
    return out;
}

static void zap_calendar_read_tm(ZapCalendar *out, const struct tm *tm) {
    *out = (ZapCalendar){.fields = {
        (int64_t)tm->tm_year + 1900, tm->tm_mon + 1, tm->tm_mday,
        tm->tm_hour, tm->tm_min, tm->tm_sec, (tm->tm_wday + 6) % 7,
        tm->tm_yday + 1, tm->tm_isdst,
    }};
}

static void zap_calendar_zone(char *out, size_t size, const struct tm *tm) {
    if (!strftime(out, size, "%Z", tm)) {
        out[0] = 0;
    }
}

static int64_t zap_calendar_tm_unix(const struct tm *tm) {
    return zap_datetime_to_unix((int64_t)tm->tm_year + 1900, tm->tm_mon + 1,
                                tm->tm_mday, tm->tm_hour, tm->tm_min, tm->tm_sec);
}

int64_t zap_time_floor_timestamp(double seconds) {
    if (isnan(seconds)) {
        zap_dt_raise_value("timestamp cannot be NaN");
        return 0;
    }
    if (seconds < -0x1p63 || seconds >= 0x1p63) {
        zap_dt_raise_overflow("timestamp is out of range");
        return 0;
    }
    return (int64_t)floor(seconds);
}

int64_t zap_time_calendar_now(void) {
    return (int64_t)zap_clock_read(CLOCK_REALTIME, "time").tv_sec;
}

void *zap_time_calendar_open(int64_t seconds, int64_t local) {
    time_t ts = (time_t)seconds;
    if ((int64_t)ts != seconds || seconds < -62135596800LL || seconds > 253402300799LL) {
        zap_dt_raise_overflow("timestamp is out of calendar range");
        return NULL;
    }
    ZapCalendar calendar;
    struct tm tm;
    if (local) {
        pthread_mutex_lock(&zap_os_env_lock);
        int ok = localtime_r(&ts, &tm) != NULL;
        if (ok) {
            zap_calendar_read_tm(&calendar, &tm);
            calendar.offset = zap_calendar_tm_unix(&tm) - seconds;
            zap_calendar_zone(calendar.zone, sizeof calendar.zone, &tm);
        }
        pthread_mutex_unlock(&zap_os_env_lock);
        if (!ok || calendar.fields[0] < 1 || calendar.fields[0] > 9999) {
            zap_dt_raise_overflow("timestamp is out of local calendar range");
            return NULL;
        }
    } else {
        if (!zap_utc_tm(&ts, &tm)) {
            zap_dt_raise_overflow("timestamp is out of UTC calendar range");
            return NULL;
        }
        zap_calendar_read_tm(&calendar, &tm);
        memcpy(calendar.zone, "UTC", sizeof "UTC");
    }
    calendar.has_offset = 1;
    return zap_calendar_copy(&calendar);
}

int64_t zap_time_calendar_field(const ZapCalendar *calendar, int64_t index) {
    return calendar->fields[index];
}
void *zap_time_calendar_zone(const ZapCalendar *calendar) {
    return zap_str_new(calendar->zone, (int64_t)strlen(calendar->zone));
}
int64_t zap_time_calendar_offset(const ZapCalendar *calendar) {
    return calendar->offset;
}
int64_t zap_time_calendar_has_offset(const ZapCalendar *calendar) {
    return calendar->has_offset;
}

static int zap_calendar_validate(const ZapCalendar *calendar) {
    const int64_t *f = calendar->fields;
    zap_datetime_check_date(f[0], f[1], f[2]);
    if (f[3] < 0 || f[3] > 23 || f[4] < 0 || f[4] > 59 ||
        f[5] < 0 || f[5] > 61 || f[6] < 0 || f[6] > 6 ||
        f[7] < 1 || f[7] > 366 || f[8] < -1 || f[8] > 1) {
        zap_dt_raise_value("calendar time field is out of range");
        return 0;
    }
    return 1;
}

void *zap_time_calendar_from_fields(int64_t y, int64_t mo, int64_t d, int64_t h,
                                     int64_t mi, int64_t s, int64_t wd,
                                     int64_t yd, int64_t dst) {
    ZapCalendar calendar = {.fields = {y, mo, d, h, mi, s, wd, yd, dst}};
    return zap_calendar_validate(&calendar) ? zap_calendar_copy(&calendar) : NULL;
}

double zap_time_mktime(int64_t y, int64_t mo, int64_t d, int64_t h, int64_t mi,
                       int64_t s, int64_t wd, int64_t yd, int64_t dst) {
    ZapCalendar calendar = {.fields = {y, mo, d, h, mi, s, wd, yd, dst}};
    if (!zap_calendar_validate(&calendar)) {
        return 0;
    }
    struct tm tm = {
        .tm_year = (int)y - 1900, .tm_mon = (int)mo - 1, .tm_mday = (int)d,
        .tm_hour = (int)h, .tm_min = (int)mi, .tm_sec = (int)s, .tm_isdst = (int)dst,
        .tm_wday = -1,
    };
    pthread_mutex_lock(&zap_os_env_lock);
    time_t seconds = mktime(&tm);
    pthread_mutex_unlock(&zap_os_env_lock);
    /* -1 is a valid pre-epoch instant. mktime updates the weekday on success. */
    if (seconds == (time_t)-1 && tm.tm_wday == -1) {
        zap_dt_raise_overflow("local time is out of range");
        return 0;
    }
    return (double)seconds;
}

static const char *const ZAP_TIME_WEEKDAYS[] = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"};
static const char *const ZAP_TIME_MONTHS[] = {"Jan", "Feb", "Mar", "Apr", "May", "Jun",
                                            "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"};

void *zap_time_asctime_handle(const ZapCalendar *calendar) {
    const int64_t *f = calendar->fields;
    char text[64];
    int len = snprintf(text, sizeof text, "%s %s %2d %02d:%02d:%02d %d",
                       ZAP_TIME_WEEKDAYS[(f[6] + 1) % 7], ZAP_TIME_MONTHS[f[1] - 1],
                       (int)f[2], (int)f[3], (int)f[4], (int)f[5], (int)f[0]);
    return zap_str_new(text, len);
}

void *zap_time_asctime(int64_t y, int64_t mo, int64_t d, int64_t h, int64_t mi,
                       int64_t s, int64_t wd, int64_t yd, int64_t dst) {
    ZapCalendar calendar = {.fields = {y, mo, d, h, mi, s, wd, yd, dst}};
    return zap_calendar_validate(&calendar) ? zap_time_asctime_handle(&calendar) : NULL;
}

typedef struct {
    int64_t offsets[2];
    int64_t daylight;
    char names[2][64];
} ZapTimeZone;

static ZapTimeZone zap_time_zone;
static int zap_time_zone_ready;
static const ZapTypeDesc zap_time_zone_desc = {
    .size = sizeof(ZapTimeZone), .kind = ZAP_TD_ATOMIC,
};

/* The environment lock also serializes a TZ reload with local conversions and
 * readers of the snapshot. No Zap allocation or exception occurs in the lock. */
static void zap_time_reload_zone_locked(void) {
#ifdef _WIN32
    _tzset();
#else
    tzset();
#endif
    time_t now = time(NULL);
    struct tm utc;
    ZapTimeZone zone = {0};
    int found[2] = {0};
    if (zap_utc_tm(&now, &utc)) {
        for (int month = 1; month <= 12; month++) {
            time_t sample = (time_t)zap_datetime_to_unix((int64_t)utc.tm_year + 1900,
                                                        month, 15, 12, 0, 0);
            struct tm tm;
            if (!localtime_r(&sample, &tm)) {
                continue;
            }
            int dst = tm.tm_isdst > 0;
            if (!found[dst]) {
                found[dst] = 1;
                zone.offsets[dst] = (int64_t)sample - zap_calendar_tm_unix(&tm);
                zap_calendar_zone(zone.names[dst], sizeof zone.names[dst], &tm);
            }
        }
    }
    zone.daylight = found[1];
    for (int i = 0; i < 2; i++) {
        if (!found[i]) {
            zone.offsets[i] = zone.offsets[1 - i];
            memcpy(zone.names[i], zone.names[1 - i], sizeof zone.names[i]);
        }
    }
    zap_time_zone = zone;
    zap_time_zone_ready = 1;
}

void zap_time_tzset(void) {
    pthread_mutex_lock(&zap_os_env_lock);
    zap_time_reload_zone_locked();
    pthread_mutex_unlock(&zap_os_env_lock);
}

static ZapTimeZone zap_time_zone_snapshot(void) {
    pthread_mutex_lock(&zap_os_env_lock);
    if (!zap_time_zone_ready) {
        zap_time_reload_zone_locked();
    }
    ZapTimeZone zone = zap_time_zone;
    pthread_mutex_unlock(&zap_os_env_lock);
    return zone;
}

int64_t zap_time_timezone_value(int64_t selector) {
    ZapTimeZone zone = zap_time_zone_snapshot();
    return selector == 2 ? zone.daylight : zone.offsets[selector];
}

void *zap_time_tzname_open(void) {
    ZapTimeZone zone = zap_time_zone_snapshot();
    ZapTimeZone *snapshot = (ZapTimeZone *)zap_obj(&zap_time_zone_desc);
    *snapshot = zone;
    return snapshot;
}

void *zap_time_tzname_part(const ZapTimeZone *zone, int64_t index) {
    return zap_str_new(zone->names[index], (int64_t)strlen(zone->names[index]));
}

/* Instant-based three-way compare of two `DateTime`s by (instant, nanos),
 * lexicographic, for `DateTime.__cmp__` (#1747): -1 / 0 / +1. The caller has
 * already rejected a naive/aware mismatch (#1748). */
int64_t zap_datetime_cmp(int64_t a_inst, int64_t a_ns, int64_t b_inst,
                         int64_t b_ns) {
    if (a_inst != b_inst) {
        return a_inst < b_inst ? -1 : 1;
    }
    if (a_ns != b_ns) {
        return a_ns < b_ns ? -1 : 1;
    }
    return 0;
}

/* Reject mixing a naive and an aware `DateTime` in ordering / subtraction
 * (#1748): CPython raises `TypeError` for `aware < naive`, `aware - naive`, etc.
 * (`==` is handled separately — it returns False, not an error). */
void zap_datetime_require_comparable(int64_t a_aware, int64_t b_aware) {
    if ((a_aware != 0) != (b_aware != 0)) {
        const char *m = "can't compare or subtract offset-naive and offset-aware datetimes";
        zap_panic_typed(ZAP_EXC_TYPE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
}

/* Floored integer division / modulo (toward negative infinity; C truncates
 * toward zero), for the Python-normalized `Duration` accessors (#1750). */
static int64_t zap_dt_ifloordiv(int64_t a, int64_t b) {
    int64_t q = a / b, r = a % b;
    if (r != 0 && ((r < 0) != (b < 0))) {
        q--;
    }
    return q;
}
static int64_t zap_dt_ifloormod(int64_t a, int64_t b) {
    int64_t r = a % b;
    if (r != 0 && ((r < 0) != (b < 0))) {
        r += b;
    }
    return r;
}

#define ZAP_NS_PER_DAY 86400000000000LL

/* Python-normalized `timedelta` components of a nanosecond `Duration` (#1750):
 * `days` (signed), `seconds` in 0..86399, `microseconds` in 0..999999. */
int64_t zap_duration_days(int64_t nanos) {
    return zap_dt_ifloordiv(nanos, ZAP_NS_PER_DAY);
}
int64_t zap_duration_seconds(int64_t nanos) {
    return zap_dt_ifloormod(nanos, ZAP_NS_PER_DAY) / 1000000000LL;
}
int64_t zap_duration_micros(int64_t nanos) {
    return zap_dt_ifloormod(nanos, 1000000000LL) / 1000LL;
}

/* `str(Duration)` — CPython `str(timedelta)`: `[D day[s], ]H:MM:SS[.ffffff]`,
 * using the normalized (days, seconds, microseconds) so a negative duration
 * reads like `-1 day, 23:59:59` (#1750). The microsecond fraction is shown only
 * when non-zero (CPython), 6 digits. */
void *zap_duration_pystr(int64_t nanos) {
    int64_t days = zap_dt_ifloordiv(nanos, ZAP_NS_PER_DAY);
    int64_t rem = zap_dt_ifloormod(nanos, ZAP_NS_PER_DAY); /* 0..86400e9-1 */
    int64_t secs = rem / 1000000000LL;                  /* 0..86399 */
    int64_t us = (rem % 1000000000LL) / 1000LL;         /* 0..999999 */
    long long hh = (long long)(secs / 3600);
    long long mm = (long long)((secs % 3600) / 60);
    long long ss = (long long)(secs % 60);
    char buf[96];
    int n = 0;
    if (days != 0) {
        n += snprintf(buf + n, sizeof buf - (size_t)n, "%lld day%s, ",
                      (long long)days, (days == 1 || days == -1) ? "" : "s");
    }
    n += snprintf(buf + n, sizeof buf - (size_t)n, "%lld:%02lld:%02lld", hh, mm, ss);
    if (us != 0) {
        n += snprintf(buf + n, sizeof buf - (size_t)n, ".%06lld", (long long)us);
    }
    if (n < 0) {
        n = 0;
    } else if (n > (int)sizeof buf - 1) {
        n = (int)sizeof buf - 1;
    }
    return zap_str_new(buf, (int64_t)n);
}

/* `whole_seconds * 1e9 + frac_ns` with overflow raising an `OverflowError`
 * (#1750): `datetime.diff` of two far-apart instants exceeds the ±292-year
 * int64-nanosecond `Duration` range (D-0227) and used to wrap silently. */
int64_t zap_duration_checked_span(int64_t secs, int64_t frac_ns) {
    int64_t p;
    if (__builtin_mul_overflow(secs, 1000000000LL, &p) ||
        __builtin_add_overflow(p, frac_ns, &p)) {
        zap_dt_raise_overflow("Duration out of range (exceeds ~292 years)");
    }
    return p;
}

/* `time.duration(...)` backing (#1750): combine the keyword components into a
 * nanosecond `Duration`, raising `OverflowError` past the int64-ns range. */
int64_t zap_duration_from_components(int64_t weeks, int64_t days, int64_t hours,
                                     int64_t minutes, int64_t seconds,
                                     int64_t millis, int64_t micros,
                                     int64_t nanos) {
    int64_t total_days, acc, ns = 0, tmp;
    int ov = 0;
    ov |= __builtin_mul_overflow(weeks, 7LL, &total_days);
    ov |= __builtin_add_overflow(total_days, days, &total_days);
    /* days -> hours -> minutes -> seconds */
    ov |= __builtin_mul_overflow(total_days, 24LL, &acc);
    ov |= __builtin_add_overflow(acc, hours, &acc);
    ov |= __builtin_mul_overflow(acc, 60LL, &acc);
    ov |= __builtin_add_overflow(acc, minutes, &acc);
    ov |= __builtin_mul_overflow(acc, 60LL, &acc);
    ov |= __builtin_add_overflow(acc, seconds, &acc);
    /* seconds -> ns, plus the sub-second units */
    ov |= __builtin_mul_overflow(acc, 1000000000LL, &ns);
    ov |= __builtin_mul_overflow(millis, 1000000LL, &tmp);
    ov |= __builtin_add_overflow(ns, tmp, &ns);
    ov |= __builtin_mul_overflow(micros, 1000LL, &tmp);
    ov |= __builtin_add_overflow(ns, tmp, &ns);
    ov |= __builtin_add_overflow(ns, nanos, &ns);
    if (ov) {
        zap_dt_raise_overflow("Duration out of range (exceeds ~292 years)");
    }
    return ns;
}

/* Days in civil month `mo` (1..12) of year `y`, Gregorian leap rules. */
static int zap_days_in_month(int64_t y, int64_t mo) {
    static const int DIM[13] = {0, 31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    if (mo < 1 || mo > 12) {
        return 0;
    }
    if (mo == 2) {
        int leap = (y % 4 == 0 && (y % 100 != 0 || y % 400 == 0));
        return leap ? 29 : 28;
    }
    return DIM[mo];
}

/* Validate a calendar date (year/month/day), CPython `date()` ranges. */
void zap_datetime_check_date(int64_t y, int64_t mo, int64_t d) {
    if (y < ZAP_DT_MINYEAR || y > ZAP_DT_MAXYEAR) {
        zap_dt_raise_value("year is out of range (must be in 1..9999)");
    }
    if (mo < 1 || mo > 12) {
        zap_dt_raise_value("month must be in 1..12");
    }
    int dim = zap_days_in_month(y, mo);
    if (d < 1 || d > dim) {
        zap_dt_raise_value("day is out of range for month");
    }
}

/* Validate a wall-clock time (hour/minute/second + nanosecond-of-second).
 * CPython `time()` ranges; `nanosecond` is the Zap sub-second extension
 * (0..=999_999_999, i.e. a microsecond 0..=999_999 scaled by #1148). */
void zap_datetime_check_time(int64_t h, int64_t mi, int64_t s, int64_t nanos) {
    if (h < 0 || h > 23) {
        zap_dt_raise_value("hour must be in 0..23");
    }
    if (mi < 0 || mi > 59) {
        zap_dt_raise_value("minute must be in 0..59");
    }
    if (s < 0 || s > 59) {
        zap_dt_raise_value("second must be in 0..59");
    }
    if (nanos < 0 || nanos > 999999999) {
        zap_dt_raise_value("nanosecond must be in 0..999999999");
    }
}

/* Validate a full civil date-time. */
void zap_datetime_check_datetime(int64_t y, int64_t mo, int64_t d, int64_t h,
                                 int64_t mi, int64_t s, int64_t nanos) {
    zap_datetime_check_date(y, mo, d);
    zap_datetime_check_time(h, mi, s, nanos);
}

/* Validate a PEP-495 `fold` selector (0 or 1), CPython `resolve`/constructors. */
void zap_datetime_check_fold(int64_t fold) {
    if (fold != 0 && fold != 1) {
        zap_dt_raise_value("fold must be 0 or 1");
    }
}

/* Validate a fixed-offset magnitude in minutes: CPython requires the offset be
 * strictly within ±24h, so |minutes| < 1440 (1439 ok, 1440 == 24h rejected). */
void zap_datetime_check_offset_minutes(int64_t mins) {
    if (mins <= -1440 || mins >= 1440) {
        zap_dt_raise_value(
            "fixed offset must be strictly within -24:00..+24:00");
    }
}

/* Validate that an arithmetic RESULT year is representable (1..9999); else a
 * catchable `OverflowError` (CPython raises `OverflowError` when `date`/`add`
 * leaves the range), #1746/#1750. */
void zap_datetime_check_year_overflow(int64_t y) {
    if (y < ZAP_DT_MINYEAR || y > ZAP_DT_MAXYEAR) {
        const char *msg = "date value out of range";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR,
                        zap_str_new(msg, (int64_t)strlen(msg)));
    }
}

/* Split a signed UTC offset (seconds east of UTC) into a sign and whole
 * hour/minute/second magnitude. INT64_MIN-safe (negating it directly is UB, as
 * in `zap_duration_format`): the magnitude is taken in uint64 first. Shared by
 * every offset-rendering path (#1741). */
static void zap_off_split(int64_t offset, char *sign, int *hh, int *mm, int *ss) {
    uint64_t a = offset < 0 ? ((uint64_t)(-(offset + 1)) + 1u) : (uint64_t)offset;
    *sign = offset < 0 ? '-' : '+';
    *hh = (int)(a / 3600);
    *mm = (int)((a % 3600) / 60);
    *ss = (int)(a % 60);
}

/* Civil components -> ISO-8601 "YYYY-MM-DDTHH:MM:SS" (returns a fresh ZapStr*). */
void *zap_datetime_format_iso(int64_t y, int64_t mo, int64_t d, int64_t h,
                              int64_t mi, int64_t s) {
    /* Six int64 civil fields, each up to 20 chars (INT64_MIN), plus separators:
     * size for the worst case and clamp `n` to what was actually written so a
     * truncating snprintf can never make `zap_str_new` over-read (#1741). */
    char buf[160];
    int n = snprintf(buf, sizeof buf, "%04lld-%02lld-%02lldT%02lld:%02lld:%02lld",
                     (long long)y, (long long)mo, (long long)d, (long long)h,
                     (long long)mi, (long long)s);
    if (n < 0) {
        n = 0;
    } else if (n > (int)sizeof buf - 1) {
        n = (int)sizeof buf - 1;
    }
    return zap_str_new(buf, (int64_t)n);
}

/* Number of ISO-8601 weeks (52 or 53) in Gregorian year `y`: 53 iff Jan 1 is a
 * Thursday, or `y` is a leap year and Jan 1 is a Wednesday. */
static int zap_iso_weeks_in_year(int64_t y) {
    time_t j1 = (time_t)zap_datetime_to_unix(y, 1, 1, 0, 0, 0);
    struct tm t;
    zap_utc_tm(&j1, &t);
    int wd = (t.tm_wday + 6) % 7; /* Mon=0 */
    int leap = (y % 4 == 0 && (y % 100 != 0 || y % 400 == 0));
    return (wd == 3 || (leap && wd == 2)) ? 53 : 52;
}

/* Civil components (+ offset/aware/zone/fraction) -> a `strftime`-formatted
 * string. A CPython-faithful, deterministic, locale-free directive set
 * (English name tables; the C-locale forms for %c/%x/%X) built directly from
 * the integer fields (#286, extended for parity in #1749):
 *
 *   %Y %y %m %d %H %I %M %S %p %j %A %a %B %b %%   (as before)
 *   %f microseconds   %w weekday 0-6(Sun)  %u ISO weekday 1-7(Mon)
 *   %U week(Sun-first) %W week(Mon-first)   %V ISO week   %G ISO year
 *   %z ±HHMM[SS]  %:z ±HH:MM[:SS]  %Z zone abbreviation / "UTC[±HH:MM]"
 *   %c "%a %b %e %H:%M:%S %Y"  %x "%m/%d/%y"  %X "%H:%M:%S"
 *   %F %Y-%m-%d  %T %H:%M:%S  %D %m/%d/%y  %R %H:%M  %e space-padded day
 *   %h = %b  %s epoch seconds
 *
 * `%z`/`%:z`/`%Z` expand empty on a naive value (like CPython); `%Z` renders a
 * retained named zone's abbreviation at the instant (`EDT`/`CET`, #1749,
 * revisiting the numeric `%Z` of D-0225/#1345), else `UTC` / `UTC±HH:MM` for a
 * fixed offset. An unknown directive is emitted verbatim. Returns a fresh
 * `ZapStr*`. `nanos` is the sub-second fraction; `zone_id` the retained zone
 * (−1 = none). */
static void *zap_civil_strftime(int64_t y, int64_t mo, int64_t d, int64_t h,
                                int64_t mi, int64_t s, void *fmt, int64_t offset,
                                int64_t is_aware, int64_t nanos, int64_t zone_id,
                                const ZapCalendar *calendar) {
    static const char *const MON_FULL[12] = {
        "January", "February", "March",     "April",   "May",      "June",
        "July",    "August",   "September", "October", "November", "December"};
    static const char *const DAY_FULL[7] = {"Sunday",   "Monday", "Tuesday",
                                            "Wednesday", "Thursday",
                                            "Friday",   "Saturday"};
    ZapStr *f = (ZapStr *)fmt;
    int64_t flen = f->len < 0 ? 0 : f->len;

    /* Derive weekday / day-of-year / ISO week fields by recomposing the civil
     * components in UTC. Guarded against out-of-range int64 fields (#1741); an
     * out-of-range date simply yields zeros. */
    int wday = 0;        /* 0=Sunday..6 */
    int yday0 = 0;       /* 0-based day-of-year */
    int week_U = 0, week_W = 0;
    int iso_week = 0;
    int64_t iso_year = y;
    int64_t instant = 0;
    if (y >= -10000 && y <= 10000 && mo >= -100 && mo <= 100 && d >= -1000 &&
        d <= 1000 && h >= -1000 && h <= 1000 && mi >= -100000 && mi <= 100000 &&
        s >= -10000000 && s <= 10000000) {
        time_t t = (time_t)zap_datetime_to_unix(y, mo, d, h, mi, s);
        struct tm norm;
        zap_utc_tm(&t, &norm);
        wday = calendar ? (int)(calendar->fields[6] + 1) % 7 : norm.tm_wday;
        yday0 = calendar ? (int)calendar->fields[7] - 1 : norm.tm_yday;
        int wday_mon0 = (wday + 6) % 7;
        week_U = (yday0 + 7 - wday) / 7;
        week_W = (yday0 + 7 - wday_mon0) / 7;
        iso_week = (yday0 - wday_mon0 + 10) / 7;
        if (iso_week < 1) {
            iso_year = y - 1;
            iso_week = zap_iso_weeks_in_year(iso_year);
        } else if (iso_week > zap_iso_weeks_in_year(y)) {
            iso_year = y + 1;
            iso_week = 1;
        }
        instant = (int64_t)t - offset;
    }

    size_t cap = (size_t)flen * 64 + 64;
    char *out = (char *)malloc(cap);
    if (!out) {
        return zap_str_new("", 0);
    }
    size_t n = 0;
    char tmp[64];
#define APP_STR(src, L)                                                        \
    do {                                                                       \
        size_t _l = (size_t)(L);                                               \
        memcpy(out + n, (src), _l);                                            \
        n += _l;                                                               \
    } while (0)
#define APP_FMT(...)                                                           \
    do {                                                                       \
        int _w = snprintf(tmp, sizeof tmp, __VA_ARGS__);                       \
        if (_w < 0) _w = 0;                                                    \
        if (_w > (int)sizeof tmp - 1) _w = (int)sizeof tmp - 1;                \
        memcpy(out + n, tmp, (size_t)_w);                                      \
        n += (size_t)_w;                                                       \
    } while (0)
    for (int64_t i = 0; i < flen; i++) {
        char c = f->data[i];
        if (c != '%' || i + 1 >= flen) {
            out[n++] = c;
            continue;
        }
        char dir = f->data[++i];
        /* Colon-modified directive `%:z`. */
        if (dir == ':' && i + 1 < flen && f->data[i + 1] == 'z') {
            i++;
            if (is_aware) {
                char sign;
                int hh, mm, ss;
                zap_off_split(offset, &sign, &hh, &mm, &ss);
                if (ss != 0) {
                    APP_FMT("%c%02d:%02d:%02d", sign, hh, mm, ss);
                } else {
                    APP_FMT("%c%02d:%02d", sign, hh, mm);
                }
            }
            continue;
        }
        switch (dir) {
        case 'Y':
            APP_FMT("%04lld", (long long)y);
            break;
        case 'y':
            APP_FMT("%02lld", (long long)(((y % 100) + 100) % 100));
            break;
        case 'G':
            APP_FMT("%04lld", (long long)iso_year);
            break;
        case 'm':
            APP_FMT("%02lld", (long long)mo);
            break;
        case 'd':
            APP_FMT("%02lld", (long long)d);
            break;
        case 'e':
            APP_FMT("%2lld", (long long)d);
            break;
        case 'H':
            APP_FMT("%02lld", (long long)h);
            break;
        case 'I': {
            long long h12 = (long long)(((h % 12) + 12) % 12);
            if (h12 == 0) h12 = 12;
            APP_FMT("%02lld", h12);
            break;
        }
        case 'M':
            APP_FMT("%02lld", (long long)mi);
            break;
        case 'S':
            APP_FMT("%02lld", (long long)s);
            break;
        case 'f':
            if (calendar) {
                APP_STR("%f", 2);
                break;
            }
            APP_FMT("%06lld", (long long)((nanos / 1000) % 1000000));
            break;
        case 'j':
            APP_FMT("%03d", yday0 + 1);
            break;
        case 'w':
            APP_FMT("%d", wday);
            break;
        case 'u':
            APP_FMT("%d", (wday + 6) % 7 + 1);
            break;
        case 'U':
            APP_FMT("%02d", week_U);
            break;
        case 'W':
            APP_FMT("%02d", week_W);
            break;
        case 'V':
            APP_FMT("%02d", iso_week);
            break;
        case 'p':
            APP_STR((((h % 24) + 24) % 24) < 12 ? "AM" : "PM", 2);
            break;
        case 'A':
            APP_STR(DAY_FULL[(wday % 7 + 7) % 7], strlen(DAY_FULL[(wday % 7 + 7) % 7]));
            break;
        case 'a':
            APP_STR(ZAP_TIME_WEEKDAYS[(wday % 7 + 7) % 7], strlen(ZAP_TIME_WEEKDAYS[(wday % 7 + 7) % 7]));
            break;
        case 'B':
            APP_STR(MON_FULL[((mo - 1) % 12 + 12) % 12], strlen(MON_FULL[((mo - 1) % 12 + 12) % 12]));
            break;
        case 'b':
        case 'h':
            APP_STR(ZAP_TIME_MONTHS[((mo - 1) % 12 + 12) % 12], strlen(ZAP_TIME_MONTHS[((mo - 1) % 12 + 12) % 12]));
            break;
        case 'c': /* C locale: "%a %b %e %H:%M:%S %Y" */
            APP_FMT("%s %s %2lld %02lld:%02lld:%02lld %04lld",
                    ZAP_TIME_WEEKDAYS[(wday % 7 + 7) % 7], ZAP_TIME_MONTHS[((mo - 1) % 12 + 12) % 12],
                    (long long)d, (long long)h, (long long)mi, (long long)s,
                    (long long)y);
            break;
        case 'x': /* C locale: "%m/%d/%y" */
            APP_FMT("%02lld/%02lld/%02lld", (long long)mo, (long long)d,
                    (long long)(((y % 100) + 100) % 100));
            break;
        case 'X': /* C locale: "%H:%M:%S" */
        case 'T':
            APP_FMT("%02lld:%02lld:%02lld", (long long)h, (long long)mi, (long long)s);
            break;
        case 'F':
            APP_FMT("%04lld-%02lld-%02lld", (long long)y, (long long)mo, (long long)d);
            break;
        case 'D':
            APP_FMT("%02lld/%02lld/%02lld", (long long)mo, (long long)d,
                    (long long)(((y % 100) + 100) % 100));
            break;
        case 'R':
            APP_FMT("%02lld:%02lld", (long long)h, (long long)mi);
            break;
        case 's':
            APP_FMT("%lld", (long long)instant);
            break;
        case 'z':
            if (is_aware) {
                char sign;
                int hh, mm, ss;
                zap_off_split(offset, &sign, &hh, &mm, &ss);
                if (ss != 0) {
                    APP_FMT("%c%02d%02d%02d", sign, hh, mm, ss);
                } else {
                    APP_FMT("%c%02d%02d", sign, hh, mm);
                }
            }
            break;
        case 'Z':
            /* A retained named zone renders its abbreviation at the instant
             * (#1749); a fixed-offset aware value renders `UTC` / `UTC±HH:MM`
             * (CPython `timezone(...).tzname()`); naive is empty. */
            if (calendar) {
                APP_STR(calendar->zone, strlen(calendar->zone));
            } else if (zone_id >= 0) {
                void *ab = zap_tz_abbr_at_id(zone_id, instant);
                if (ab) {
                    ZapStr *a = (ZapStr *)ab;
                    APP_STR(a->data, a->len < 0 ? 0 : a->len);
                }
            } else if (is_aware) {
                char sign;
                int hh, mm, ss;
                zap_off_split(offset, &sign, &hh, &mm, &ss);
                if (offset == 0) {
                    APP_STR("UTC", 3);
                } else if (ss != 0) {
                    APP_FMT("UTC%c%02d:%02d:%02d", sign, hh, mm, ss);
                } else {
                    APP_FMT("UTC%c%02d:%02d", sign, hh, mm);
                }
            }
            break;
        case '%':
            out[n++] = '%';
            break;
        default:
            out[n++] = '%';
            out[n++] = dir;
            break;
        }
    }
#undef APP_STR
#undef APP_FMT
    void *z = zap_str_new(out, (int64_t)n);
    free(out);
    return z;
}

void *zap_datetime_strftime(int64_t y, int64_t mo, int64_t d, int64_t h,
                            int64_t mi, int64_t s, void *fmt, int64_t offset,
                            int64_t is_aware, int64_t nanos, int64_t zone_id) {
    return zap_civil_strftime(y, mo, d, h, mi, s, fmt, offset, is_aware, nanos,
                             zone_id, NULL);
}

void *zap_time_strftime_handle(const ZapCalendar *calendar, void *fmt) {
    const int64_t *f = calendar->fields;
    return zap_civil_strftime(f[0], f[1], f[2], f[3], f[4], f[5], fmt,
                             calendar->offset, calendar->has_offset, 0, -1, calendar);
}

void *zap_time_strftime(int64_t y, int64_t mo, int64_t d, int64_t h, int64_t mi,
                         int64_t s, int64_t wd, int64_t yd, int64_t dst,
                         const ZapStr *zone, int64_t offset, int64_t aware, void *fmt) {
    ZapCalendar calendar = {
        .fields = {y, mo, d, h, mi, s, wd, yd, dst}, .offset = offset, .has_offset = aware != 0,
    };
    if (y == 1900 && mo == 2 && d == 29) {
        calendar.fields[0] = 1904;
    }
    if (!zap_calendar_validate(&calendar)) {
        return NULL;
    }
    calendar.fields[0] = y;
    if (offset <= -86400 || offset >= 86400) {
        zap_dt_raise_value("UTC offset must be strictly within -24:00..+24:00");
        return NULL;
    }
    if (zone && zone->len > 0) {
        size_t n = (size_t)zone->len;
        if (n >= sizeof calendar.zone) n = sizeof calendar.zone - 1;
        memcpy(calendar.zone, zone->data, n);
    }
    return zap_time_strftime_handle(&calendar, fmt);
}


/* ===========================================================================
 * Strict ISO-8601 / RFC-3339 parsing (#1744, supersedes the lenient v1 sscanf
 * contract of #99). A single shared scanner recognises the forms CPython's
 * `fromisoformat` accepts — extended (`2024-01-15`) and basic (`20240115`)
 * calendar dates, ISO week dates (`2024-W03-1` / `2024W031`), a `T`/space/`t`
 * date-time separator, `HH[:MM[:SS]]` / `HHMMSS` times, a `.`/`,` fraction of
 * 1+ digits, and a `Z` / `±HH[:MM[:SS]]` / `±HHMM` / `±HHMMSS` offset — and
 * REJECTS anything else (garbage, trailing data, a half-formed field). A
 * separate strict `validate` wrapper raises `ValueError` on a structural error
 * and range-checks the fields (#1746); the value accessors then extract from a
 * known-good string. The lowering calls `validate` first (throwing), so the
 * accessors only run on valid input. The JSON `iso8601` wire form (#2256) is
 * `datetime.format(dt)` — a full extended date-time with no offset — which this
 * scanner still accepts as a naive value, so `@derive(Json)` round-trips are
 * unchanged.
 * ===========================================================================*/

typedef struct {
    int64_t y, mo, d, h, mi, s, nanos;
    int64_t offset;  /* seconds east of UTC (meaningful iff has_offset)        */
    int has_time;    /* a time component was present                           */
    int has_offset;  /* a `Z` or `±…` offset was present                       */
    int ok;          /* 0 = structurally malformed / trailing data             */
} zap_iso_result;

/* Read exactly `n` ASCII digits at p[*i]; 0 (and leave *i) on a short/non-digit
 * run. */
static int zap_rd_fixed(const char *p, int64_t len, int64_t *i, int n,
                        int64_t *out) {
    int64_t v = 0;
    for (int k = 0; k < n; k++) {
        if (*i >= len || p[*i] < '0' || p[*i] > '9') {
            return 0;
        }
        v = v * 10 + (p[*i] - '0');
        (*i)++;
    }
    *out = v;
    return 1;
}

/* ISO week date (iso_year, week 1..53, weekday 1..7 Mon..Sun) -> Gregorian
 * y/mo/d, via the Jan-4-is-in-week-1 anchor and libc civil math. */
static void zap_iso_week_to_ymd(int64_t iso_year, int64_t week, int64_t wday,
                                int64_t *y, int64_t *mo, int64_t *d) {
    time_t jan4 = (time_t)zap_datetime_to_unix(iso_year, 1, 4, 0, 0, 0);
    struct tm t;
    zap_utc_tm(&jan4, &t);
    int jan4_wday = (t.tm_wday + 6) % 7 + 1; /* Mon=1..Sun=7 */
    time_t week1_mon = jan4 - (time_t)(jan4_wday - 1) * 86400;
    time_t target = week1_mon + (time_t)((week - 1) * 7 + (wday - 1)) * 86400;
    struct tm r;
    zap_utc_tm(&target, &r);
    *y = (int64_t)r.tm_year + 1900;
    *mo = (int64_t)r.tm_mon + 1;
    *d = (int64_t)r.tm_mday;
}

/* `datetime.from_isocalendar(iso_year, week, weekday)` backing (#1751): the
 * midnight Unix timestamp of that ISO week date, so the lowering recomposes the
 * `Date` via the civil getters. */
int64_t zap_datetime_from_isocalendar(int64_t iso_year, int64_t week,
                                      int64_t weekday) {
    int64_t y, mo, d;
    zap_iso_week_to_ymd(iso_year, week, weekday, &y, &mo, &d);
    return zap_datetime_to_unix(y, mo, d, 0, 0, 0);
}

/* The shared strict scanner. Fills `*r` and sets `r->ok`. Structure only — the
 * caller range-checks the fields. */
static void zap_iso_parse(const char *p, int64_t len, zap_iso_result *r) {
    memset(r, 0, sizeof *r);
    r->mo = 1;
    r->d = 1;
    int64_t i = 0;
    int64_t year = 0;
    if (!zap_rd_fixed(p, len, &i, 4, &year)) {
        return;
    }
    r->y = year;
    int ext = 0; /* extended (hyphenated) date form */
    if (i < len && p[i] == '-') {
        ext = 1;
    }
    if (i < len && ((ext && i + 1 < len && p[i + 1] == 'W') || (!ext && p[i] == 'W'))) {
        /* ISO week date: [-]W ww [-] d */
        if (ext) {
            i++; /* consume '-' */
        }
        i++; /* consume 'W' */
        int64_t week = 0, wday = 0;
        if (!zap_rd_fixed(p, len, &i, 2, &week)) {
            return;
        }
        if (ext) {
            if (i >= len || p[i] != '-') {
                return;
            }
            i++;
        }
        if (!zap_rd_fixed(p, len, &i, 1, &wday)) {
            return;
        }
        if (week < 1 || week > 53 || wday < 1 || wday > 7) {
            return;
        }
        zap_iso_week_to_ymd(year, week, wday, &r->y, &r->mo, &r->d);
    } else {
        /* Calendar date: YYYY[-]MM[-]DD */
        if (ext) {
            i++; /* '-' */
        }
        if (!zap_rd_fixed(p, len, &i, 2, &r->mo)) {
            return;
        }
        if (ext) {
            if (i >= len || p[i] != '-') {
                return;
            }
            i++;
        }
        if (!zap_rd_fixed(p, len, &i, 2, &r->d)) {
            return;
        }
    }
    /* Date-only? */
    if (i >= len) {
        r->ok = 1;
        return;
    }
    /* Date-time separator. */
    if (p[i] != 'T' && p[i] != 't' && p[i] != ' ') {
        return;
    }
    i++;
    r->has_time = 1;
    int text = 0; /* extended (colon) time form */
    if (!zap_rd_fixed(p, len, &i, 2, &r->h)) {
        return;
    }
    if (i < len && p[i] == ':') {
        text = 1;
        i++;
    }
    if (i < len && p[i] >= '0' && p[i] <= '9') {
        if (!zap_rd_fixed(p, len, &i, 2, &r->mi)) {
            return;
        }
        if (text) {
            if (i < len && p[i] == ':') {
                i++;
                if (!zap_rd_fixed(p, len, &i, 2, &r->s)) {
                    return;
                }
            }
        } else if (i < len && p[i] >= '0' && p[i] <= '9') {
            if (!zap_rd_fixed(p, len, &i, 2, &r->s)) {
                return;
            }
        }
    }
    /* Fractional second (after seconds): `.`/`,` then 1+ digits, nanos-padded,
     * digits past the 9th truncated (#1148 policy). */
    if (i < len && (p[i] == '.' || p[i] == ',')) {
        i++;
        int64_t v = 0, count = 0;
        while (i < len && p[i] >= '0' && p[i] <= '9') {
            if (count < 9) {
                v = v * 10 + (p[i] - '0');
                count++;
            }
            i++;
        }
        if (count == 0) {
            return; /* a lone `.` is malformed */
        }
        for (int64_t k = count; k < 9; k++) {
            v *= 10;
        }
        r->nanos = v;
    }
    /* Offset. */
    if (i < len && (p[i] == 'Z' || p[i] == 'z')) {
        r->has_offset = 1;
        r->offset = 0;
        i++;
    } else if (i < len && (p[i] == '+' || p[i] == '-')) {
        int sign = p[i] == '-' ? -1 : 1;
        i++;
        int64_t oh = 0, om = 0, os = 0;
        if (!zap_rd_fixed(p, len, &i, 2, &oh)) {
            return;
        }
        int oext = 0;
        if (i < len && p[i] == ':') {
            oext = 1;
            i++;
        }
        if (i < len && p[i] >= '0' && p[i] <= '9') {
            if (!zap_rd_fixed(p, len, &i, 2, &om)) {
                return;
            }
            if (oext) {
                if (i < len && p[i] == ':') {
                    i++;
                    if (!zap_rd_fixed(p, len, &i, 2, &os)) {
                        return;
                    }
                }
            } else if (i < len && p[i] >= '0' && p[i] <= '9') {
                if (!zap_rd_fixed(p, len, &i, 2, &os)) {
                    return;
                }
            }
        }
        r->has_offset = 1;
        r->offset = (int64_t)sign * (oh * 3600 + om * 60 + os);
    }
    /* No trailing data allowed. */
    if (i != len) {
        return;
    }
    r->ok = 1;
}

/* Parse `s` strictly; the result (on success) is left in `*r`. */
static void zap_iso_parse_str(void *s, zap_iso_result *r) {
    ZapStr *z = (ZapStr *)s;
    int64_t len = z->len < 0 ? 0 : z->len;
    zap_iso_parse(z->data, len, r);
}

/* Strict `validate` for `datetime.parse` / `rfc3339_parse` (#1744): raise a
 * catchable `ValueError` on a structural error, an out-of-range field (#1746),
 * an offset not strictly within ±24h, or — when `require_offset` — a missing
 * offset (RFC-3339 mandates one). The lowering calls this (throwing) before the
 * value accessors. */
void zap_datetime_parse_validate(void *s, int64_t require_offset) {
    zap_iso_result r;
    zap_iso_parse_str(s, &r);
    if (!r.ok) {
        zap_dt_raise_value("invalid ISO-8601 datetime string");
    }
    zap_datetime_check_datetime(r.y, r.mo, r.d, r.h, r.mi, r.s, r.nanos);
    if (r.has_offset && (r.offset <= -86400 || r.offset >= 86400)) {
        zap_dt_raise_value("UTC offset must be strictly within -24:00..+24:00");
    }
    if (require_offset && !r.has_offset) {
        zap_dt_raise_value("RFC-3339 datetime requires a UTC offset or 'Z'");
    }
}

/* ISO-8601 string -> the naive wall-clock instant (timegm of the civil fields;
 * the lowering subtracts any offset). Assumes already validated. */
int64_t zap_datetime_parse_iso(void *s) {
    zap_iso_result r;
    zap_iso_parse_str(s, &r);
    return zap_datetime_to_unix(r.y, r.mo, r.d, r.h, r.mi, r.s);
}

/* The sub-second fraction (nanoseconds-of-second), 0 when absent (#1148/#1744). */
int64_t zap_datetime_parse_nanos(void *s) {
    zap_iso_result r;
    zap_iso_parse_str(s, &r);
    return r.nanos;
}

/* Whether the string carried a `Z`/`±…` offset (so `parse` knows naive vs aware,
 * #1744). */
int64_t zap_datetime_parse_has_offset(void *s) {
    zap_iso_result r;
    zap_iso_parse_str(s, &r);
    return r.has_offset ? 1 : 0;
}

/* Strict `Date.fromisoformat` (#1744): a calendar/week date with NO time or
 * offset. Raises `ValueError` on anything else. The lowering reads the date
 * back through `zap_datetime_parse_iso` (midnight wall clock). */
void zap_datetime_parse_date_validate(void *s) {
    zap_iso_result r;
    zap_iso_parse_str(s, &r);
    if (!r.ok || r.has_time || r.has_offset) {
        zap_dt_raise_value("invalid ISO-8601 date string");
    }
    zap_datetime_check_date(r.y, r.mo, r.d);
}

/* Strict time-only scanner for `Time.fromisoformat` (#1744): `HH[:MM[:SS]]` /
 * `HHMMSS` with an optional `.`/`,` fraction, no date and no offset. */
static void zap_time_only_parse(const char *p, int64_t len, zap_iso_result *r) {
    memset(r, 0, sizeof *r);
    int64_t i = 0;
    int text = 0;
    if (!zap_rd_fixed(p, len, &i, 2, &r->h)) {
        return;
    }
    if (i < len && p[i] == ':') {
        text = 1;
        i++;
    }
    if (i < len && p[i] >= '0' && p[i] <= '9') {
        if (!zap_rd_fixed(p, len, &i, 2, &r->mi)) {
            return;
        }
        if (text) {
            if (i < len && p[i] == ':') {
                i++;
                if (!zap_rd_fixed(p, len, &i, 2, &r->s)) {
                    return;
                }
            }
        } else if (i < len && p[i] >= '0' && p[i] <= '9') {
            if (!zap_rd_fixed(p, len, &i, 2, &r->s)) {
                return;
            }
        }
    }
    if (i < len && (p[i] == '.' || p[i] == ',')) {
        i++;
        int64_t v = 0, count = 0;
        while (i < len && p[i] >= '0' && p[i] <= '9') {
            if (count < 9) {
                v = v * 10 + (p[i] - '0');
                count++;
            }
            i++;
        }
        if (count == 0) {
            return;
        }
        for (int64_t k = count; k < 9; k++) {
            v *= 10;
        }
        r->nanos = v;
    }
    if (i != len) {
        return;
    }
    r->ok = 1;
}

/* Strict `Time.fromisoformat` validate (#1744): raise on a malformed time or an
 * out-of-range field. */
void zap_datetime_parse_time_validate(void *s) {
    ZapStr *z = (ZapStr *)s;
    int64_t len = z->len < 0 ? 0 : z->len;
    zap_iso_result r;
    zap_time_only_parse(z->data, len, &r);
    if (!r.ok) {
        zap_dt_raise_value("invalid ISO-8601 time string");
    }
    zap_datetime_check_time(r.h, r.mi, r.s, r.nanos);
}

/* A time-only field by index (0=hour, 1=minute, 2=second, 3=nanosecond), for
 * building the `Time` after a successful `zap_datetime_parse_time_validate`. */
int64_t zap_datetime_parse_time_field(void *s, int64_t which) {
    ZapStr *z = (ZapStr *)s;
    int64_t len = z->len < 0 ? 0 : z->len;
    zap_iso_result r;
    zap_time_only_parse(z->data, len, &r);
    switch (which) {
    case 0:
        return r.h;
    case 1:
        return r.mi;
    case 2:
        return r.s;
    default:
        return r.nanos;
    }
}

/* --- strptime support (#338, strict since #1743) --- */

/* If `word` occurs at `p[pos..]` (ASCII case-insensitive), return its length,
 * else 0. Used for the English weekday/month name directives so parsing stays
 * locale-free and deterministic. */
static int zap_ci_prefix(const char *p, int64_t plen, int64_t pos,
                         const char *word) {
    int64_t wl = (int64_t)strlen(word);
    if (pos + wl > plen) {
        return 0;
    }
    for (int64_t k = 0; k < wl; k++) {
        char a = p[pos + k];
        char b = word[k];
        if (a >= 'A' && a <= 'Z') {
            a = (char)(a - 'A' + 'a');
        }
        if (b >= 'A' && b <= 'Z') {
            b = (char)(b - 'A' + 'a');
        }
        if (a != b) {
            return 0;
        }
    }
    return (int)wl;
}

/* Convert a 1-based day-of-year (possibly out of 1..365/366, rolling across
 * year boundaries like CPython's `date(year,1,1)+timedelta(days=doy-1)`) to a
 * Gregorian y/mo/d, via libc civil math. */
static void zap_doy_to_ymd(int64_t year, int64_t doy, int64_t *y, int64_t *mo,
                           int64_t *d) {
    time_t base = (time_t)zap_datetime_to_unix(year, 1, 1, 0, 0, 0);
    time_t t = base + (time_t)(doy - 1) * 86400;
    struct tm r;
    zap_utc_tm(&t, &r);
    *y = (int64_t)r.tm_year + 1900;
    *mo = (int64_t)r.tm_mon + 1;
    *d = (int64_t)r.tm_mday;
}

/* CPython `_strptime._calc_julian_from_U_or_W`: a 1-based day-of-year from a
 * %U/%W week number and a Monday=0 weekday. `week_starts_mon` selects %W over
 * %U. */
static int64_t zap_julian_from_uw(int64_t year, int64_t week,
                                  int64_t wday_mon0, int week_starts_mon) {
    time_t jan1 = (time_t)zap_datetime_to_unix(year, 1, 1, 0, 0, 0);
    struct tm t;
    zap_utc_tm(&jan1, &t);
    int64_t first_weekday = (t.tm_wday + 6) % 7; /* Mon=0 */
    if (!week_starts_mon) {
        first_weekday = (first_weekday + 1) % 7;
        wday_mon0 = (wday_mon0 + 1) % 7;
    }
    int64_t week_0_length = (7 - first_weekday) % 7;
    if (week == 0) {
        return 1 + wday_mon0 - first_weekday;
    }
    return 1 + week_0_length + 7 * (week - 1) + wday_mon0;
}

/* Read up to `maxw` digits strictly; returns the count read (0 = none). */
static int zap_rd_num(const char *p, int64_t len, int64_t *i, int maxw,
                      int64_t *out) {
    int64_t v = 0;
    int c = 0;
    while (*i < len && c < maxw && p[*i] >= '0' && p[*i] <= '9') {
        v = v * 10 + (p[*i] - '0');
        (*i)++;
        c++;
    }
    *out = v;
    return c;
}

typedef struct {
    int64_t y, mo, d, h, mi, s, nanos, offset;
    int has_offset, ok;
    int weekday, dst, year_present;
    int64_t input_yday;
    char zone[64];
} zap_strptime_result;

/* CPython's %z accepts signed HHMM[SS[.ffffff]], either with consistent
 * colons or with no colons. StructTime carries a whole-second offset. */
static int zap_strptime_offset(const char *in, int64_t len, int64_t *pos,
                               zap_strptime_result *r) {
    int64_t i = *pos;
    if (i == len) return 0;
    if (in[i] == 'Z') {
        r->has_offset = 1;
        r->offset = 0;
        *pos = i + 1;
        return 1;
    }
    if (in[i] != '+' && in[i] != '-') return 0;
    int sign = in[i++] == '-' ? -1 : 1;
    int64_t h, m, s = 0;
    if (!zap_rd_fixed(in, len, &i, 2, &h) || h > 23) return 0;
    int colon = i < len && in[i] == ':';
    if (colon) i++;
    if (!zap_rd_fixed(in, len, &i, 2, &m) || m > 59) return 0;
    if (i < len && (in[i] == ':' || (in[i] >= '0' && in[i] <= '9'))) {
        if ((in[i] == ':') != colon) return 0;
        if (colon) i++;
        if (!zap_rd_fixed(in, len, &i, 2, &s) || s > 59) return 0;
        if (i < len && in[i] == '.') {
            int64_t fraction;
            i++;
            if (!zap_rd_num(in, len, &i, 6, &fraction)) return 0;
        }
    }
    r->has_offset = 1;
    r->offset = sign * (h * 3600 + m * 60 + s);
    *pos = i;
    return 1;
}

static int zap_strptime_zone(const char *in, int64_t len, int64_t *pos,
                             const ZapTimeZone *local, zap_strptime_result *r) {
    const char *names[] = {"UTC", "GMT", local->names[0], local->names[1]};
    int longest = 0;
    for (int i = 0; i < (local->daylight ? 4 : 3); i++) {
        if (!names[i][0]) continue;
        int n = zap_ci_prefix(in, len, *pos, names[i]);
        if (n > longest) {
            longest = n;
            r->dst = i == 3;
            if (i >= 2 && strcmp(local->names[0], local->names[1]) == 0 && local->daylight) {
                r->dst = -1;
            }
        }
    }
    if (!longest) return 0;
    memcpy(r->zone, in + *pos, (size_t)longest);
    r->zone[longest] = 0;
    *pos += longest;
    return 1;
}

/* Strict `strptime` scanner (#1743, supersedes the lenient #99/#338 contract).
 * The inverse of `zap_datetime_strftime`, locale-free (English tables). Sets
 * `R->ok = 0` on any mismatch, unconverted trailing data, unknown directive, or
 * (left to the validate wrapper) out-of-range field. Omitted fields default to
 * 1900-01-01 00:00:00 (CPython). Handles %Y %y(pivot) %m %d %H %I %p %M %S
 * %f(µs) %j %z(->aware) %Z %A %a %B %b %U %W %w %G %V %u %%. */
static void zap_strptime_scan(const char *in, int64_t ilen, const char *f,
                              int64_t flen, const ZapTimeZone *local, zap_strptime_result *R) {
    static const char *const MON_FULL[12] = {
        "January", "February", "March",     "April",   "May",      "June",
        "July",    "August",   "September", "October", "November", "December"};
    static const char *const DAY_FULL[7] = {
        "Sunday",   "Monday", "Tuesday",  "Wednesday",
        "Thursday", "Friday", "Saturday"};
    memset(R, 0, sizeof *R);
    R->weekday = -1;
    R->input_yday = -1;
    R->dst = -1;
    int64_t ip = 0, fp = 0;
    const char *outer = NULL;
    int64_t outer_len = 0, outer_pos = 0;
    int64_t year = 1900, mo = 1, d = 1, h = 0, mi = 0, sec = 0, nanos = 0;
    int have_year = 0;
    int hour12 = -1, pm = -1;
    int64_t yday = -1;             /* %j */
    int64_t uw_week = -1, uw_mon0 = 0; /* %U/%W + weekday */
    int uw_starts_mon = 0, have_wday = 0;
    int64_t iso_year = -1, iso_week = -1, iso_wday = 1; /* %G/%V/%u */

    while (fp < flen || outer) {
        if (fp == flen) {
            f = outer;
            flen = outer_len;
            fp = outer_pos;
            outer = NULL;
            continue;
        }
        char fc = f[fp];
        if (fc == '%') {
            if (fp + 1 == flen) return;
            char dir = f[fp + 1];
            fp += 2;
            const char *composite = dir == 'c' ? "%a %b %d %H:%M:%S %Y"
                                  : dir == 'x' ? "%m/%d/%y"
                                  : dir == 'X' ? "%H:%M:%S" : NULL;
            if (composite) {
                outer = f;
                outer_len = flen;
                outer_pos = fp;
                f = composite;
                flen = (int64_t)strlen(composite);
                fp = 0;
                continue;
            }
            switch (dir) {
            case 'Y':
                if (zap_rd_num(in, ilen, &ip, 4, &year) < (local ? 4 : 1)) return;
                have_year = 1;
                break;
            case 'y': {
                int64_t yy;
                if (zap_rd_num(in, ilen, &ip, 2, &yy) < (local ? 2 : 1)) return;
                /* CPython pivot: 69..99 -> 1900+, 00..68 -> 2000+. */
                year = (yy <= 68) ? 2000 + yy : 1900 + yy;
                have_year = 1;
                break;
            }
            case 'm':
                if (zap_rd_num(in, ilen, &ip, 2, &mo) == 0) return;
                break;
            case 'd':
                if (local && ip < ilen && in[ip] == ' ') ip++;
                if (zap_rd_num(in, ilen, &ip, 2, &d) == 0) return;
                break;
            case 'H':
                if (zap_rd_num(in, ilen, &ip, 2, &h) == 0) return;
                break;
            case 'I': {
                int64_t v;
                if (zap_rd_num(in, ilen, &ip, 2, &v) == 0) return;
                if (local && (v < 1 || v > 12)) return;
                hour12 = (int)v;
                break;
            }
            case 'M':
                if (zap_rd_num(in, ilen, &ip, 2, &mi) == 0) return;
                break;
            case 'S':
                if (zap_rd_num(in, ilen, &ip, 2, &sec) == 0) return;
                break;
            case 'f': {
                int64_t v;
                int c = zap_rd_num(in, ilen, &ip, 6, &v);
                if (c == 0) return;
                for (int k = c; k < 6; k++) v *= 10; /* -> microseconds */
                nanos = v * 1000;
                break;
            }
            case 'j':
                if (zap_rd_num(in, ilen, &ip, 3, &yday) == 0) return;
                if (local && (yday < 1 || yday > 366)) return;
                break;
            case 'w': {
                int64_t v;
                if (zap_rd_num(in, ilen, &ip, 1, &v) == 0) return;
                if (local && v > 6) return;
                uw_mon0 = (v == 0) ? 6 : v - 1; /* %w Sun=0 -> Mon=0 */
                have_wday = 1;
                break;
            }
            case 'u': {
                int64_t v;
                if (zap_rd_num(in, ilen, &ip, 1, &v) == 0) return;
                if (local && (v < 1 || v > 7)) return;
                uw_mon0 = v - 1; /* %u Mon=1 -> Mon=0 */
                iso_wday = v;
                have_wday = 1;
                break;
            }
            case 'U':
                if (zap_rd_num(in, ilen, &ip, 2, &uw_week) == 0) return;
                if (local && uw_week > 53) return;
                uw_starts_mon = 0;
                break;
            case 'W':
                if (zap_rd_num(in, ilen, &ip, 2, &uw_week) == 0) return;
                if (local && uw_week > 53) return;
                uw_starts_mon = 1;
                break;
            case 'G':
                if (zap_rd_num(in, ilen, &ip, 4, &iso_year) < (local ? 4 : 1)) return;
                break;
            case 'V':
                if (zap_rd_num(in, ilen, &ip, 2, &iso_week) == 0) return;
                if (local && (iso_week < 1 || iso_week > 53)) return;
                break;
            case 'p':
                if (zap_ci_prefix(in, ilen, ip, "AM")) {
                    pm = 0;
                    ip += 2;
                } else if (zap_ci_prefix(in, ilen, ip, "PM")) {
                    pm = 1;
                    ip += 2;
                } else {
                    return;
                }
                break;
            case 'B':
            case 'b': {
                int matched = 0;
                for (int k = 0; k < 12; k++) {
                    int l = zap_ci_prefix(in, ilen, ip,
                                          !local || dir == 'B' ? MON_FULL[k] : ZAP_TIME_MONTHS[k]);
                    if (!local && !l) l = zap_ci_prefix(in, ilen, ip, ZAP_TIME_MONTHS[k]);
                    if (l) {
                        mo = k + 1;
                        ip += l;
                        matched = 1;
                        break;
                    }
                }
                if (!matched) return;
                break;
            }
            case 'A':
            case 'a': {
                int matched = 0;
                for (int k = 0; k < 7; k++) {
                    int l = zap_ci_prefix(in, ilen, ip,
                                          !local || dir == 'A' ? DAY_FULL[k] : ZAP_TIME_WEEKDAYS[k]);
                    if (!local && !l) l = zap_ci_prefix(in, ilen, ip, ZAP_TIME_WEEKDAYS[k]);
                    if (l) {
                        if (local) {
                            uw_mon0 = (k + 6) % 7;
                            have_wday = 1;
                        }
                        ip += l;
                        matched = 1;
                        break;
                    }
                }
                if (!matched) return;
                break;
            }
            case 'z':
                if (local) {
                    if (!zap_strptime_offset(in, ilen, &ip, R)) return;
                    break;
                }
                if (ip < ilen && (in[ip] == 'Z' || in[ip] == 'z')) {
                    R->has_offset = 1;
                    R->offset = 0;
                    ip++;
                } else if (ip < ilen && (in[ip] == '+' || in[ip] == '-')) {
                    int sign = in[ip] == '-' ? -1 : 1;
                    ip++;
                    int64_t oh = 0, om = 0, os = 0;
                    if (zap_rd_num(in, ilen, &ip, 2, &oh) == 0) return;
                    if (ip < ilen && in[ip] == ':') ip++;
                    (void)zap_rd_num(in, ilen, &ip, 2, &om);
                    if (ip < ilen && in[ip] == ':') ip++;
                    (void)zap_rd_num(in, ilen, &ip, 2, &os);
                    R->has_offset = 1;
                    R->offset = (int64_t)sign * (oh * 3600 + om * 60 + os);
                } else {
                    return;
                }
                break;
            case 'Z': {
                if (local) {
                    if (!zap_strptime_zone(in, ilen, &ip, local, R)) return;
                    break;
                }
                int cnt = 0;
                while (ip < ilen && ((in[ip] >= 'A' && in[ip] <= 'Z') ||
                                     (in[ip] >= 'a' && in[ip] <= 'z'))) {
                    ip++;
                    cnt++;
                }
                if (cnt == 0) return;
                break;
            }
            case '%':
                if (ip < ilen && in[ip] == '%') {
                    ip++;
                } else {
                    return;
                }
                break;
            default:
                /* Unknown directive -> ValueError (CPython "bad directive"). */
                return;
            }
        } else if (fc == ' ' || fc == '\t' || fc == '\n') {
            int64_t before = ip;
            do { fp++; } while (fp < flen && (f[fp] == ' ' || f[fp] == '\t' || f[fp] == '\n'));
            while (ip < ilen &&
                   (in[ip] == ' ' || in[ip] == '\t' || in[ip] == '\n')) {
                ip++;
            }
            if (local && before == ip) return;
        } else {
            if (ip < ilen && in[ip] == fc) {
                ip++;
                fp++;
            } else {
                return;
            }
        }
    }
    /* Unconverted trailing input is an error (CPython). */
    if (ip != ilen) {
        return;
    }
    if (hour12 >= 0) {
        h = hour12 % 12;
        if (pm == 1) h += 12;
    }
    if (local) {
        if ((iso_year >= 0 || iso_week >= 0) && (iso_year < 0 || iso_week < 0 || !have_wday)) return;
        if (have_wday) {
            R->weekday = (int)uw_mon0;
            iso_wday = uw_mon0 + 1;
        }
    }
    R->year_present = have_year || iso_year >= 0;
    /* Resolve the date from the strongest source present (ISO week > %U/%W week
     * > %j day-of-year > explicit month/day). */
    if (iso_week >= 0) {
        int64_t iy = (iso_year >= 0) ? iso_year : (have_year ? year : 1900);
        zap_iso_week_to_ymd(iy, iso_week, iso_wday, &R->y, &R->mo, &R->d);
    } else if (uw_week >= 0 && have_wday && (!local || have_year)) {
        int64_t doy = zap_julian_from_uw(year, uw_week, uw_mon0, uw_starts_mon);
        zap_doy_to_ymd(year, doy, &R->y, &R->mo, &R->d);
    } else if (yday >= 0) {
        zap_doy_to_ymd(year, yday, &R->y, &R->mo, &R->d);
        R->input_yday = yday;
    } else {
        R->y = year;
        R->mo = mo;
        R->d = d;
    }
    R->h = h;
    R->mi = mi;
    R->s = sec;
    R->nanos = nanos;
    R->ok = 1;
}

static void zap_strptime_scan_str(void *s, void *fmt, zap_strptime_result *R) {
    ZapStr *zs = (ZapStr *)s;
    ZapStr *zf = (ZapStr *)fmt;
    zap_strptime_scan(zs->data, zs->len < 0 ? 0 : zs->len, zf->data,
                      zf->len < 0 ? 0 : zf->len, NULL, R);
}

void *zap_time_strptime(const ZapStr *input, const ZapStr *format) {
    static const char default_format[] = "%a %b %d %H:%M:%S %Y";
    ZapTimeZone zone = zap_time_zone_snapshot();
    zap_strptime_result parsed;
    zap_strptime_scan(input->data, input->len, format ? format->data : default_format,
                      format ? format->len : (int64_t)(sizeof default_format - 1), &zone, &parsed);
    if (!parsed.ok) {
        zap_dt_raise_value("strptime: input does not match format");
        return NULL;
    }
    /* Python accepts February 29 without a year, using a leap year to derive
     * weekday and day-of-year and retaining 1900 as the default result year. */
    int64_t civil_year = parsed.y;
    if (!parsed.year_present && parsed.mo == 2 && parsed.d == 29) {
        civil_year = 1904;
    }
    zap_datetime_check_date(civil_year, parsed.mo, parsed.d);
    time_t midnight = (time_t)zap_datetime_to_unix(civil_year, parsed.mo, parsed.d, 0, 0, 0);
    struct tm tm;
    if (!zap_utc_tm(&midnight, &tm)) {
        zap_dt_raise_overflow("parsed date is out of UTC calendar range");
        return NULL;
    }
    int64_t weekday = parsed.weekday < 0 ? (tm.tm_wday + 6) % 7 : parsed.weekday;
    int64_t yearday = parsed.input_yday < 0 ? tm.tm_yday + 1 : parsed.input_yday;
    ZapCalendar calendar = {
        .fields = {civil_year, parsed.mo, parsed.d, parsed.h, parsed.mi, parsed.s,
                   weekday, yearday, parsed.dst},
        .offset = parsed.offset, .has_offset = parsed.has_offset,
    };
    if (!zap_calendar_validate(&calendar)) {
        return NULL;
    }
    calendar.fields[0] = parsed.y;
    memcpy(calendar.zone, parsed.zone, sizeof calendar.zone);
    return zap_calendar_copy(&calendar);
}

/* Strict `strptime` validate (#1743): raise a catchable `ValueError` on a
 * mismatch / trailing data / unknown directive / out-of-range field. */
void zap_datetime_strptime_validate(void *s, void *fmt) {
    zap_strptime_result R;
    zap_strptime_scan_str(s, fmt, &R);
    if (!R.ok) {
        zap_dt_raise_value("strptime: input does not match format");
    }
    zap_datetime_check_datetime(R.y, R.mo, R.d, R.h, R.mi, R.s, R.nanos);
    if (R.has_offset && (R.offset <= -86400 || R.offset >= 86400)) {
        zap_dt_raise_value("UTC offset must be strictly within -24:00..+24:00");
    }
}

/* strptime value accessors (after a successful validate): naive wall-clock
 * instant, sub-second fraction, offset, and whether an offset was present. */
int64_t zap_datetime_strptime(void *s, void *fmt) {
    zap_strptime_result R;
    zap_strptime_scan_str(s, fmt, &R);
    return zap_datetime_to_unix(R.y, R.mo, R.d, R.h, R.mi, R.s);
}
int64_t zap_datetime_strptime_nanos(void *s, void *fmt) {
    zap_strptime_result R;
    zap_strptime_scan_str(s, fmt, &R);
    return R.nanos;
}
int64_t zap_datetime_strptime_offset(void *s, void *fmt) {
    zap_strptime_result R;
    zap_strptime_scan_str(s, fmt, &R);
    return R.has_offset ? R.offset : 0;
}
int64_t zap_datetime_strptime_has_offset(void *s, void *fmt) {
    zap_strptime_result R;
    zap_strptime_scan_str(s, fmt, &R);
    return R.has_offset ? 1 : 0;
}


/* ===========================================================================
 * Timezone database (#1045, D-0225).
 *
 * Offsets are a pure function of (zone, UTC instant): there is NO "zone default
 * offset", which is exactly what avoids the classic pytz footgun of surfacing a
 * zone's first/LMT offset for a modern date. The bundled IANA tables live in
 * `tzdata_generated.inc.c` (included by `zaprt.c` immediately before this
 * fragment): `ZAP_TZ_ZONES[]` is sorted by name; each zone is a flat list of
 * `(at, off)` intervals with `trans[0].at == INT64_MIN`, so a binary search for
 * the last interval whose `at <= instant` always resolves. All TZif/POSIX-rule
 * parsing was done offline by `tools/gen_tzdata.py`; the runtime only searches.
 * ===========================================================================*/

/* Host UTC offset (seconds east of UTC) at `ts`, computed portably as
 * `timegm(localtime(ts)) - ts` (no reliance on the `tm_gmtoff` extension). Used
 * by the `*_local` constructors to make a host-local `DateTime` zone-aware. */
int64_t zap_datetime_local_offset(int64_t ts) {
    time_t t = (time_t)ts;
    struct tm lt;
    localtime_r(&t, &lt);
    return zap_datetime_to_unix((int64_t)lt.tm_year + 1900, lt.tm_mon + 1,
                                lt.tm_mday, lt.tm_hour, lt.tm_min, lt.tm_sec) - t;
}

/* Civil components + offset/aware -> RFC-3339 / ISO-8601 string. Aware values
 * carry a `±HH:MM` suffix (`+00:00` for a zero offset); a naive value is the
 * bare civil ISO form. `sep` is the date/time separator character code (`'T'`
 * default, `' '` for `__str__`); `timespec` selects the time precision (#1749):
 * 0 auto (seconds, plus the fraction when non-zero — the #1148 policy), 1 hours,
 * 2 minutes, 3 seconds, 4 milliseconds (3 digits), 5 microseconds (6 digits),
 * 6 nanoseconds (9 digits). Sub-minute offsets render to the second. Buffers
 * sized for the worst case and `n` clamped after every write (#1741). */
void *zap_datetime_isoformat(int64_t y, int64_t mo, int64_t d, int64_t h,
                             int64_t mi, int64_t s, int64_t offset,
                             int64_t is_aware, int64_t nanos, int64_t sep,
                             int64_t timespec) {
    char buf[256];
    char sc = (sep >= 32 && sep < 127) ? (char)sep : 'T';
    int n;
    if (timespec == 1) { /* hours */
        n = snprintf(buf, sizeof buf, "%04lld-%02lld-%02lld%c%02lld",
                     (long long)y, (long long)mo, (long long)d, sc, (long long)h);
    } else if (timespec == 2) { /* minutes */
        n = snprintf(buf, sizeof buf, "%04lld-%02lld-%02lld%c%02lld:%02lld",
                     (long long)y, (long long)mo, (long long)d, sc, (long long)h,
                     (long long)mi);
    } else {
        n = snprintf(buf, sizeof buf, "%04lld-%02lld-%02lld%c%02lld:%02lld:%02lld",
                     (long long)y, (long long)mo, (long long)d, sc, (long long)h,
                     (long long)mi, (long long)s);
    }
    if (n < 0) {
        n = 0;
    } else if (n > (int)sizeof buf - 1) {
        n = (int)sizeof buf - 1;
    }
    /* Fractional second (before the offset). `auto` (0) emits iff non-zero: 6
     * digits for whole microseconds, 9 for finer (the #1148 policy); an explicit
     * `timespec` emits a fixed width (3/6/9), always, like CPython. */
    int frac_digits = 0;
    if (timespec == 4) {
        frac_digits = 3;
    } else if (timespec == 5) {
        frac_digits = 6;
    } else if (timespec == 6) {
        frac_digits = 9;
    } else if (timespec == 0 && nanos > 0 && nanos < 1000000000LL) {
        frac_digits = (nanos % 1000 == 0) ? 6 : 9;
    }
    if (frac_digits > 0) {
        long long fv = (frac_digits == 3)   ? (long long)(nanos / 1000000)
                       : (frac_digits == 6) ? (long long)(nanos / 1000)
                                            : (long long)nanos;
        int m = snprintf(buf + n, sizeof buf - (size_t)n, ".%0*lld", frac_digits, fv);
        if (m > 0) {
            n += m;
            if (n > (int)sizeof buf - 1) {
                n = (int)sizeof buf - 1;
            }
        }
    }
    if (is_aware) {
        char sign;
        int hh, mm, ss;
        zap_off_split(offset, &sign, &hh, &mm, &ss);
        int m;
        if (ss != 0) {
            /* Sub-minute offset (a historical LMT): RFC-3339 `±HH:MM:SS` (#1055). */
            m = snprintf(buf + n, sizeof buf - (size_t)n, "%c%02d:%02d:%02d", sign,
                         hh, mm, ss);
        } else {
            m = snprintf(buf + n, sizeof buf - (size_t)n, "%c%02d:%02d", sign, hh,
                         mm);
        }
        if (m > 0) {
            n += m;
            if (n > (int)sizeof buf - 1) {
                n = (int)sizeof buf - 1;
            }
        }
    }
    return zap_str_new(buf, (int64_t)n);
}

/* `isoformat(sep=)` separator character (#1749): the first byte of the sep
 * string, or `'T'` for an empty string. */
int64_t zap_datetime_sep_char(void *s) {
    ZapStr *z = (ZapStr *)s;
    if (!z || z->len <= 0) {
        return (int64_t)'T';
    }
    return (int64_t)(unsigned char)z->data[0];
}

/* `isoformat(timespec=)` precision code (#1749): maps the CPython timespec name
 * to 0 auto / 1 hours / 2 minutes / 3 seconds / 4 milliseconds / 5 microseconds
 * / 6 nanoseconds (a Zap extension for the sub-microsecond fraction). An unknown
 * name raises a catchable `ValueError`, matching CPython. */
int64_t zap_datetime_timespec_code(void *s) {
    ZapStr *z = (ZapStr *)s;
    int64_t len = z ? (z->len < 0 ? 0 : z->len) : 0;
    const char *p = z ? z->data : "";
    struct {
        const char *name;
        int64_t code;
    } T[] = {{"auto", 0},         {"hours", 1},        {"minutes", 2},
             {"seconds", 3},      {"milliseconds", 4}, {"microseconds", 5},
             {"nanoseconds", 6}};
    for (size_t k = 0; k < sizeof T / sizeof T[0]; k++) {
        if ((int64_t)strlen(T[k].name) == len &&
            memcmp(p, T[k].name, (size_t)len) == 0) {
            return T[k].code;
        }
    }
    zap_dt_raise_value("invalid timespec (expected auto/hours/minutes/seconds/"
                       "milliseconds/microseconds/nanoseconds)");
    return 0; /* unreachable */
}

/* The RFC-3339 offset of `s` in seconds east of UTC (`Z` / no offset -> 0),
 * including sub-minute `±HH:MM:SS` seconds so a historical LMT offset round-trips
 * (#1744). Delegates to the shared strict scanner. Assumes already validated. */
int64_t zap_datetime_rfc3339_offset(void *s) {
    zap_iso_result r;
    zap_iso_parse_str(s, &r);
    return r.has_offset ? r.offset : 0;
}

/* Binary search the name-sorted zone index; NULL if the zone is not bundled. */
static const zap_tz_zone *zap_tz_find_zone(const char *name) {
    int lo = 0, hi = ZAP_TZ_NZONES - 1;
    while (lo <= hi) {
        int mid = (lo + hi) / 2;
        int c = strcmp(name, ZAP_TZ_ZONES[mid].name);
        if (c == 0) {
            return &ZAP_TZ_ZONES[mid];
        }
        if (c < 0) {
            hi = mid - 1;
        } else {
            lo = mid + 1;
        }
    }
    return NULL;
}

/* The zone's UTC offset (seconds) at `inst`: the `off` of the last interval
 * whose `at <= inst`. `trans[0].at == INT64_MIN`, so this always resolves (an
 * instant before the first real transition takes the LMT interval). */
static int64_t zap_tz_offset_for(const zap_tz_zone *z, int64_t inst) {
    int lo = 0, hi = z->n - 1, ans = 0;
    while (lo <= hi) {
        int mid = (lo + hi) / 2;
        if (z->trans[mid].at <= inst) {
            ans = mid;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    return (int64_t)z->trans[ans].off;
}

/* Copy a `ZapStr*` zone name into a NUL-terminated C buffer, validating the
 * WHOLE length-delimited string (#1172). Returns 1 when the name is usable as a
 * bundled-zone key, 0 when it is not: an embedded NUL (which would let the
 * downstream `strcmp` silently match only the truncated prefix) or a length that
 * overflows the buffer (which would truncate to a possibly-valid zone). A real
 * IANA key carries no NUL and is far shorter than `cap`, so a rejected name is
 * never a bundled zone — callers treat 0 as "unknown zone". `buf` is still
 * filled with a bounded, best-effort copy for the diagnostic message. */
static int zap_tz_name_cstr(void *name, char *buf, size_t cap) {
    ZapStr *z = (ZapStr *)name;
    int64_t len = z->len < 0 ? 0 : z->len;
    int ok = 1;
    if ((size_t)len > cap - 1) {
        len = (int64_t)(cap - 1);
        ok = 0; /* overlong: must not truncate to a valid zone */
    }
    for (int64_t i = 0; i < len; i++) {
        if (z->data[i] == '\0') {
            ok = 0; /* embedded NUL: the full string is not a bundled key */
            break;
        }
    }
    memcpy(buf, z->data, (size_t)len);
    buf[len] = '\0';
    return ok;
}

/* Resolve a zone's offset at `inst`. A fixed zone returns its constant offset;
 * a named zone looks the instant up in the bundled table. An unknown named zone
 * — including one with an embedded NUL or an overlong name (#1172) — raises a
 * catchable error (Python `ZoneInfoNotFoundError`). */
int64_t zap_tz_resolve(void *name, int64_t fixed_off, int64_t is_fixed,
                       int64_t inst) {
    if (is_fixed) {
        return fixed_off;
    }
    char buf[128];
    int ok = zap_tz_name_cstr(name, buf, sizeof buf);
    const zap_tz_zone *zn = ok ? zap_tz_find_zone(buf) : NULL;
    if (!zn) {
        char msg[192];
        int m = snprintf(msg, sizeof msg, "unknown time zone: %s", buf);
        if (m < 0) {
            m = 0;
        }
        zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_str_new(msg, (int64_t)m));
        return 0; /* unreachable: zap_panic does not return */
    }
    return zap_tz_offset_for(zn, inst);
}

/* Validate a named zone against the bundled index, returning the name back so
 * `zone(name)` can both check and carry it; raises for an unknown zone,
 * including an embedded-NUL or overlong name (#1172). */
void *zap_tz_zone_require(void *name) {
    char buf[128];
    int ok = zap_tz_name_cstr(name, buf, sizeof buf);
    if (!ok || !zap_tz_find_zone(buf)) {
        char msg[192];
        int m = snprintf(msg, sizeof msg, "unknown time zone: %s", buf);
        if (m < 0) {
            m = 0;
        }
        zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_str_new(msg, (int64_t)m));
    }
    return name;
}

/* The host system's configured local zone as a bundled IANA name (#1171), or
 * NULL if it cannot be resolved to a bundled key. Unix sources, tried in order:
 *   1. the `TZ` environment variable (a leading ':' stripped);
 *   2. the `/etc/localtime` symlink target (the suffix after the last
 *      "zoneinfo/");
 *   3. `/etc/timezone`'s first trimmed line (Debian/Ubuntu).
 * Each candidate must be present in the bundled table, so a POSIX rule string
 * (e.g. "EST5EDT") or a non-bundled zone falls through. On a match the name is
 * copied into `buf` (stable storage the caller can read); the returned pointer
 * is either into `buf` or into the environment (copied immediately by the
 * caller). */
static const char *zap_tz_local_name_lookup(char *buf, size_t cap) {
    /* 1. TZ — portable (all platforms). */
    const char *tz = getenv("TZ");
    if (tz && tz[0] != '\0') {
        if (tz[0] == ':') {
            tz++;
        }
        if (tz[0] != '\0' && zap_tz_find_zone(tz)) {
            return tz;
        }
    }
#ifndef _WIN32
    /* 2. /etc/localtime symlink (POSIX: `readlink` is not available on Windows,
     * which also has no zoneinfo symlink; there TZ above is the only source). */
    ssize_t rl = readlink("/etc/localtime", buf, cap - 1);
    if (rl > 0) {
        buf[rl] = '\0';
        const char *marker = "zoneinfo/";
        char *z = strstr(buf, marker);
        if (z) {
            const char *name = z + strlen(marker);
            if (name[0] != '\0' && zap_tz_find_zone(name)) {
                return name;
            }
        }
    }
    /* 3. /etc/timezone (Debian/Ubuntu). */
    FILE *f = fopen("/etc/timezone", "r");
    if (f) {
        char line[128];
        char *got = fgets(line, sizeof line, f);
        fclose(f);
        if (got) {
            size_t l = strlen(line);
            while (l > 0 && (line[l - 1] == '\n' || line[l - 1] == '\r' ||
                             line[l - 1] == ' ' || line[l - 1] == '\t')) {
                line[--l] = '\0';
            }
            if (l > 0 && l < cap && zap_tz_find_zone(line)) {
                memcpy(buf, line, l + 1);
                return buf;
            }
        }
    }
#else
    (void)buf;
    (void)cap;
#endif
    return NULL;
}

/* `datetime.local_zone()` backing (#1171): the host local zone's bundled IANA
 * name as a fresh ZapStr*, raising the same catchable error family as an unknown
 * `zone()` when the host zone cannot be resolved to a bundled key. */
void *zap_datetime_local_zone_name(void) {
    char buf[256];
    const char *name = zap_tz_local_name_lookup(buf, sizeof buf);
    if (!name) {
        const char *msg = "cannot determine system local zone";
        zap_panic_typed(ZAP_EXC_KEY_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
        return NULL; /* unreachable: zap_panic does not return */
    }
    return zap_str_new(name, (int64_t)strlen(name));
}

/* ===========================================================================
 * Named-zone retention + civil-time resolution (#1149).
 *
 * A `DateTime` retains its IANA zone as an `int64 zone_id`: `-1` for a naive or
 * fixed-offset value, else an index into the name-sorted `ZAP_TZ_ZONES[]`. The
 * resolution helpers derive gap / unique / overlap entirely from the already
 * bundled `(at, off)` intervals (no separate DST flag, no table regeneration):
 * a wall time `w = timegm(civil)` is realised by interval `i` iff
 * `trans[i].at <= w - trans[i].off < trans[i+1].at`. Counting the matches gives
 * 0 = gap (imaginary), 1 = unique, 2 = overlap (ambiguous); the two overlap
 * instants are `w - off` for each match. Tables are small, so a linear scan is
 * used for exactness (this is not a hot path).
 * ===========================================================================*/

/* The bundled zone at index `id`, or NULL if out of range (id < 0 = none). */
static const zap_tz_zone *zap_tz_zone_at(int64_t id) {
    if (id < 0 || id >= ZAP_TZ_NZONES) {
        return NULL;
    }
    return &ZAP_TZ_ZONES[id];
}

/* The `zone_id` handle for a `TimeZone`: a fixed zone (or an empty/unknown name)
 * is -1; a bundled named zone is its index in the sorted table. Non-raising —
 * the name was validated by `zone()`; an unexpected miss simply yields -1. */
int64_t zap_tz_zone_id(void *name, int64_t is_fixed) {
    if (is_fixed) {
        return -1;
    }
    char buf[128];
    /* An embedded-NUL / overlong name is not a bundled key (#1172) -> none. */
    if (!zap_tz_name_cstr(name, buf, sizeof buf)) {
        return -1;
    }
    if (buf[0] == '\0') {
        return -1;
    }
    int lo = 0, hi = ZAP_TZ_NZONES - 1;
    while (lo <= hi) {
        int mid = (lo + hi) / 2;
        int c = strcmp(buf, ZAP_TZ_ZONES[mid].name);
        if (c == 0) {
            return (int64_t)mid;
        }
        if (c < 0) {
            hi = mid - 1;
        } else {
            lo = mid + 1;
        }
    }
    return -1;
}

/* A zone's offset at UTC instant `inst` by zone id. A naive / fixed value
 * (id < 0) returns `fixed_off` unchanged — so instant arithmetic on such values
 * is byte-for-byte the pre-#1149 math. */
int64_t zap_tz_offset_at_id(int64_t zone_id, int64_t inst, int64_t fixed_off) {
    const zap_tz_zone *z = zap_tz_zone_at(zone_id);
    if (!z) {
        return fixed_off;
    }
    return zap_tz_offset_for(z, inst);
}

/* The IANA abbreviation of zone `zone_id` at UTC instant `inst`, as a fresh
 * `ZapStr*` — the `abbr` of the last interval whose `at <= inst` (the same
 * binary search `zap_tz_offset_for` uses). Returns NULL when the value carries
 * no named zone (`zone_id < 0`: naive, fixed-offset, or unknown); the caller
 * (`datetime.zone_abbreviation`) maps NULL to `Optional.None` and a non-NULL
 * pointer to `Optional.Some(str)` via the niche layout, so no abbreviation is
 * ever derived from an offset alone. Faithful to the bundled tz database,
 * including numeric forms (`-04`, `+0530`) and `LMT` for pre-standard intervals
 * (CPython `zoneinfo.tzname()` parity). Non-raising; not a hot path (#1345). */
void *zap_tz_abbr_at_id(int64_t zone_id, int64_t inst) {
    const zap_tz_zone *z = zap_tz_zone_at(zone_id);
    if (!z) {
        return NULL;
    }
    int lo = 0, hi = z->n - 1, ans = 0;
    while (lo <= hi) {
        int mid = (lo + hi) / 2;
        if (z->trans[mid].at <= inst) {
            ans = mid;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    const char *abbr = ZAP_TZ_ABBRS[z->trans[ans].abbr];
    return zap_str_new(abbr, (int64_t)strlen(abbr));
}

/* `dt.tzname()` (#1752): a retained named zone renders its abbreviation at the
 * instant (`EDT`/`CET`); a fixed-offset aware value renders `UTC` / `UTC±HH:MM`
 * (CPython `timezone(...).tzname()`); a naive value yields NULL (→ `None`). The
 * caller maps NULL/non-NULL to a niche `Optional[str]`, like `zone_abbreviation`. */
void *zap_datetime_tzname(int64_t zone_id, int64_t inst, int64_t offset,
                          int64_t is_aware) {
    if (zone_id >= 0) {
        return zap_tz_abbr_at_id(zone_id, inst);
    }
    if (!is_aware) {
        return NULL;
    }
    char sign;
    int hh, mm, ss;
    zap_off_split(offset, &sign, &hh, &mm, &ss);
    char buf[32];
    int n;
    if (offset == 0) {
        n = snprintf(buf, sizeof buf, "UTC");
    } else if (ss != 0) {
        n = snprintf(buf, sizeof buf, "UTC%c%02d:%02d:%02d", sign, hh, mm, ss);
    } else {
        n = snprintf(buf, sizeof buf, "UTC%c%02d:%02d", sign, hh, mm);
    }
    if (n < 0) {
        n = 0;
    }
    return zap_str_new(buf, (int64_t)n);
}

/* Count the intervals that realise wall time `w`, recording the first match's
 * offset in `*off0` (the earlier instant / larger offset) and a second, if any,
 * in `*off1` (the later instant / smaller offset). Returns 0, 1 or 2. */
static int zap_tz_wall_candidates(const zap_tz_zone *z, int64_t w, int64_t *off0,
                                  int64_t *off1) {
    int count = 0;
    for (int i = 0; i < z->n; i++) {
        int64_t lo = z->trans[i].at;
        int64_t hi = (i + 1 < z->n) ? z->trans[i + 1].at : INT64_MAX;
        int64_t off = z->trans[i].off;
        int64_t inst = w - off;
        if (inst >= lo && inst < hi) {
            if (count == 0) {
                *off0 = off;
            } else {
                *off1 = off;
            }
            count++;
            if (count == 2) {
                break;
            }
        }
    }
    return count;
}

/* For a wall time `w` with no matching interval (a spring-forward gap), find the
 * surrounding offsets: `*ob` just before the transition, `*oa` just after
 * (`oa > ob`). Returns 1 on success, 0 if `w` is not actually in a gap. */
static int zap_tz_gap_offsets(const zap_tz_zone *z, int64_t w, int64_t *ob,
                              int64_t *oa) {
    for (int i = 1; i < z->n; i++) {
        int64_t t = z->trans[i].at;
        int64_t b = z->trans[i - 1].off;
        int64_t a = z->trans[i].off;
        if (a > b && w >= t + b && w < t + a) {
            *ob = b;
            *oa = a;
            return 1;
        }
    }
    return 0;
}

/* Classify a civil wall clock in a zone: 0 unique, 1 gap (imaginary), 2 overlap
 * (ambiguous). A naive / fixed value (zone_id < 0) is always unique. */
int64_t zap_tz_civil_kind(int64_t zone_id, int64_t y, int64_t mo, int64_t d,
                          int64_t h, int64_t mi, int64_t s) {
    const zap_tz_zone *z = zap_tz_zone_at(zone_id);
    if (!z) {
        return 0;
    }
    int64_t w = zap_datetime_to_unix(y, mo, d, h, mi, s);
    int64_t a = 0, b = 0;
    int c = zap_tz_wall_candidates(z, w, &a, &b);
    if (c == 0) {
        return 1;
    }
    if (c >= 2) {
        return 2;
    }
    return 0;
}

/* Resolve the UTC offset for a wall clock in a zone, with `fold` selecting the
 * instant on an overlap (0 = earlier, 1 = later) and the pre/post offset in a
 * gap (0 = pre, 1 = post, PEP 495). A naive / fixed value (zone_id < 0) returns
 * `fixed_off` unchanged. */
int64_t zap_tz_resolve_local(int64_t zone_id, int64_t y, int64_t mo, int64_t d,
                             int64_t h, int64_t mi, int64_t s, int64_t fold,
                             int64_t fixed_off) {
    const zap_tz_zone *z = zap_tz_zone_at(zone_id);
    if (!z) {
        return fixed_off;
    }
    int64_t w = zap_datetime_to_unix(y, mo, d, h, mi, s);
    int64_t off0 = 0, off1 = 0;
    int c = zap_tz_wall_candidates(z, w, &off0, &off1);
    if (c == 1) {
        return off0;
    }
    if (c >= 2) {
        return fold ? off1 : off0;
    }
    int64_t ob = 0, oa = 0;
    if (zap_tz_gap_offsets(z, w, &ob, &oa)) {
        return fold ? oa : ob;
    }
    /* No match and not a classic gap (should not occur): fall back to the
     * instant-based lookup so a value is always produced. */
    return zap_tz_offset_for(z, w);
}

/* Like `zap_tz_resolve_local`, but on an OVERLAP (ambiguous wall clock) prefer
 * the candidate offset that equals `old_off` — so `replace(dt, …)` keeps dt's
 * side of a fall-back overlap (its carried offset identifies the fold), instead
 * of always snapping to `fold=0` (#1748). A unique/gap wall clock, or an overlap
 * where neither candidate matches `old_off` (e.g. the edit left the overlap),
 * is the `fold=0` result. A naive/fixed value (zone_id < 0) returns `fixed_off`. */
int64_t zap_tz_resolve_preserve(int64_t zone_id, int64_t y, int64_t mo, int64_t d,
                                int64_t h, int64_t mi, int64_t s, int64_t old_off,
                                int64_t fixed_off) {
    const zap_tz_zone *z = zap_tz_zone_at(zone_id);
    if (!z) {
        return fixed_off;
    }
    int64_t w = zap_datetime_to_unix(y, mo, d, h, mi, s);
    int64_t off0 = 0, off1 = 0;
    int c = zap_tz_wall_candidates(z, w, &off0, &off1);
    if (c >= 2) {
        if (old_off == off1) {
            return off1;
        }
        return off0;
    }
    if (c == 1) {
        return off0;
    }
    int64_t ob = 0, oa = 0;
    if (zap_tz_gap_offsets(z, w, &ob, &oa)) {
        return ob;
    }
    return zap_tz_offset_for(z, w);
}

/* The canonical real UTC instant for a wall clock in a zone, used by
 * `resolve_imaginary`: a real time (unique OR overlap) is a strict no-op — it
 * maps to the instant denoted by the value's OWN carried offset (`fixed_off`),
 * so rebuilding reproduces the same offset and instant (#1173). This matters on
 * a fall-back overlap, where both `fold=0` and `fold=1` are real: the supplied
 * value already picked its side, and `resolve_imaginary` must leave it there
 * rather than snapping it to the earlier (`off0`) instant. A gap time (no
 * matching interval) maps just past the transition, so rebuilding shifts the
 * wall clock forward by the gap length onto the real post-transition time
 * (dateutil `resolve_imaginary`). Mirrors `is_imaginary` (true only for a gap),
 * the predicate `resolve_imaginary` keys off. */
int64_t zap_tz_imaginary_instant(int64_t zone_id, int64_t y, int64_t mo,
                                 int64_t d, int64_t h, int64_t mi, int64_t s,
                                 int64_t fixed_off) {
    int64_t w = zap_datetime_to_unix(y, mo, d, h, mi, s);
    const zap_tz_zone *z = zap_tz_zone_at(zone_id);
    if (!z) {
        return w - fixed_off;
    }
    int64_t off0 = 0, off1 = 0;
    int c = zap_tz_wall_candidates(z, w, &off0, &off1);
    if (c >= 1) {
        /* Real (unique or ambiguous): preserve the value's own offset/instant.
         * For a unique time `fixed_off == off0`; on an overlap it is whichever
         * fold the value carries, so we must not collapse it to `off0`. */
        return w - fixed_off;
    }
    int64_t ob = 0, oa = 0;
    if (zap_tz_gap_offsets(z, w, &ob, &oa)) {
        return w - ob;
    }
    return w - zap_tz_offset_for(z, w);
}

/* Separate date / time-of-day renderers (#1046, D-0226). `Date` -> "YYYY-MM-DD",
 * `Time` -> "HH:MM:SS" (zero-padded, no zone — these types carry none). */
void *zap_date_isoformat(int64_t y, int64_t mo, int64_t d) {
    /* Worst case: three int64 fields (20 chars each) + two hyphens (#1741). */
    char buf[80];
    int n = snprintf(buf, sizeof buf, "%04lld-%02lld-%02lld", (long long)y,
                     (long long)mo, (long long)d);
    if (n < 0) {
        n = 0;
    } else if (n > (int)sizeof buf - 1) {
        n = (int)sizeof buf - 1;
    }
    return zap_str_new(buf, (int64_t)n);
}

void *zap_time_isoformat(int64_t h, int64_t mi, int64_t s, int64_t nanos,
                         int64_t timespec) {
    /* Worst case: three int64 fields (20 chars each) + two colons + an optional
     * fractional second (#1745); size generously and clamp (#1741). `timespec`
     * selects the precision (#1749): 0 auto, 1 hours, 2 minutes, 3 seconds,
     * 4 ms, 5 µs, 6 ns. */
    char buf[96];
    int n;
    if (timespec == 1) {
        n = snprintf(buf, sizeof buf, "%02lld", (long long)h);
    } else if (timespec == 2) {
        n = snprintf(buf, sizeof buf, "%02lld:%02lld", (long long)h, (long long)mi);
    } else {
        n = snprintf(buf, sizeof buf, "%02lld:%02lld:%02lld", (long long)h,
                     (long long)mi, (long long)s);
    }
    if (n < 0) {
        n = 0;
    } else if (n > (int)sizeof buf - 1) {
        n = (int)sizeof buf - 1;
    }
    int frac_digits = 0;
    if (timespec == 4) {
        frac_digits = 3;
    } else if (timespec == 5) {
        frac_digits = 6;
    } else if (timespec == 6) {
        frac_digits = 9;
    } else if (timespec == 0 && nanos > 0 && nanos < 1000000000LL) {
        frac_digits = (nanos % 1000 == 0) ? 6 : 9;
    }
    if (frac_digits > 0) {
        long long fv = (frac_digits == 3)   ? (long long)(nanos / 1000000)
                       : (frac_digits == 6) ? (long long)(nanos / 1000)
                                            : (long long)nanos;
        int m = snprintf(buf + n, sizeof buf - (size_t)n, ".%0*lld", frac_digits, fv);
        if (m > 0) {
            n += m;
            if (n > (int)sizeof buf - 1) {
                n = (int)sizeof buf - 1;
            }
        }
    }
    return zap_str_new(buf, (int64_t)n);
}

/* Human-readable Duration formatting (Go `time.Duration.String()` style, #1055,
 * D-0228). "0s"; sub-second uses ns / us / ms with a trimmed fraction
 * ("7.5us", "250ms"); >=1s is "<h>h<m>m<s>s" with a trimmed fractional-second
 * ("1.5s", "1m30.5s", "1h1m1s"). ASCII "us" (not "µs") for golden/terminal
 * portability. Negative durations get a leading '-'. */
void *zap_duration_format(int64_t nanos) {
    if (nanos == 0) {
        return zap_str_new("0s", 2);
    }
    int neg = nanos < 0;
    /* abs into uint64, INT64_MIN-safe */
    uint64_t u = neg ? ((uint64_t)(-(nanos + 1)) + 1u) : (uint64_t)nanos;
    char buf[64];
    int n = 0;
    if (u < 1000000000ULL) {
        const char *unit;
        uint64_t scale;
        int digits;
        if (u < 1000ULL) {
            unit = "ns";
            scale = 1;
            digits = 0;
        } else if (u < 1000000ULL) {
            unit = "us";
            scale = 1000;
            digits = 3;
        } else {
            unit = "ms";
            scale = 1000000;
            digits = 6;
        }
        n += snprintf(buf + n, sizeof buf - (size_t)n, "%llu",
                      (unsigned long long)(u / scale));
        uint64_t frac = u % scale;
        if (frac != 0) {
            char fb[16];
            int fw = snprintf(fb, sizeof fb, "%0*llu", digits,
                              (unsigned long long)frac);
            while (fw > 0 && fb[fw - 1] == '0') {
                fw--;
            }
            n += snprintf(buf + n, sizeof buf - (size_t)n, ".%.*s", fw, fb);
        }
        n += snprintf(buf + n, sizeof buf - (size_t)n, "%s", unit);
    } else {
        uint64_t sec_total = u / 1000000000ULL;
        uint64_t frac = u % 1000000000ULL;
        uint64_t s = sec_total % 60;
        uint64_t min_total = sec_total / 60;
        uint64_t m = min_total % 60;
        uint64_t h = min_total / 60;
        if (h > 0) {
            n += snprintf(buf + n, sizeof buf - (size_t)n, "%lluh",
                          (unsigned long long)h);
        }
        if (min_total > 0) {
            n += snprintf(buf + n, sizeof buf - (size_t)n, "%llum",
                          (unsigned long long)m);
        }
        n += snprintf(buf + n, sizeof buf - (size_t)n, "%llu",
                      (unsigned long long)s);
        if (frac != 0) {
            char fb[16];
            int fw = snprintf(fb, sizeof fb, "%09llu", (unsigned long long)frac);
            while (fw > 0 && fb[fw - 1] == '0') {
                fw--;
            }
            n += snprintf(buf + n, sizeof buf - (size_t)n, ".%.*s", fw, fb);
        }
        n += snprintf(buf + n, sizeof buf - (size_t)n, "s");
    }
    if (n < 0) {
        n = 0;
    }
    if (neg) {
        char out[66];
        out[0] = '-';
        memcpy(out + 1, buf, (size_t)n);
        return zap_str_new(out, (int64_t)n + 1);
    }
    return zap_str_new(buf, (int64_t)n);
}
