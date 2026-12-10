/* Leveled logging (D-0056, epic #1897). Included by zaprt.c.
 * The native mutex protects both configuration and complete record writes.
 * Persistent configuration owns native copies of strings. */

/* --- shared: a tiny malloc-backed string builder --------------------------- */

typedef struct {
    char *p;
    size_t len;
    size_t cap;
} ZapSB;

static void zap_sb_ensure(ZapSB *b, size_t extra) {
    if (b->len + extra <= b->cap) {
        return;
    }
    size_t cap = b->cap ? b->cap : 64;
    while (cap < b->len + extra) {
        cap *= 2;
    }
    char *p = (char *)realloc(b->p, cap);
    if (p == NULL) {
        perror("zap: realloc");
        abort();
    }
    b->p = p;
    b->cap = cap;
}

static void zap_sb_add(ZapSB *b, const char *s, size_t n) {
    if (n == 0) {
        return;
    }
    zap_sb_ensure(b, n);
    memcpy(b->p + b->len, s, n);
    b->len += n;
}

static void zap_sb_addc(ZapSB *b, const char *s) { zap_sb_add(b, s, strlen(s)); }

#if defined(ZAP_PLATFORM_POSIX)
#include <poll.h>
#endif

typedef struct {
    const char *data;
    size_t len;
} ZapLogText;

#define ZAP_LOG_TEXT(s) ((ZapLogText){(s), sizeof(s) - 1})

static ZapLogText zap_log_text(const ZapStr *s) {
    return (ZapLogText){s->data, (size_t)s->len};
}

static int zap_log_equal(ZapLogText a, ZapLogText b) {
    return a.len == b.len && (a.len == 0 || memcmp(a.data, b.data, a.len) == 0);
}

static ZapLogText zap_log_copy(ZapLogText text) {
    char *data = malloc(text.len + 1);
    if (!data) {
        perror("zap: malloc");
        abort();
    }
    if (text.len) memcpy(data, text.data, text.len);
    data[text.len] = 0;
    return (ZapLogText){data, text.len};
}

static void zap_log_free(ZapLogText text) { free((void *)text.data); }

/* A parsed %-style conversion. The explicit buffer boundaries also allow NUL
 * bytes in literals and field values. */
typedef struct {
    ZapLogText key;
    int left;
    int width;
    int precision;
    char kind;
} ZapLogSpec;

static int zap_log_decimal(const char **cursor, const char *end) {
    int value = 0;
    while (*cursor < end && **cursor >= '0' && **cursor <= '9') {
        value = 10 * value + (*(*cursor)++ - '0');
        if (value > 1000000) return -1;
    }
    return value;
}

static int zap_log_spec(const char **cursor, const char *end, ZapLogSpec *spec) {
    const char *p = *cursor;
    *spec = (ZapLogSpec){.precision = -1};
    if (p < end && *p == '(') {
        const char *key = ++p;
        const char *close = memchr(key, ')', (size_t)(end - key));
        if (!close || close == key) return 0;
        spec->key = (ZapLogText){key, (size_t)(close - key)};
        p = close + 1;
    }
    while (p < end && (*p == '-' || *p == '+' || *p == ' ' || *p == '#' || *p == '0')) {
        if (*p == '-') spec->left = 1;
        ++p;
    }
    spec->width = zap_log_decimal(&p, end);
    if (spec->width < 0) return 0;
    if (p < end && *p == '.') {
        ++p;
        spec->precision = zap_log_decimal(&p, end);
        if (spec->precision < 0) return 0;
    }
    if (p == end) return 0;
    spec->kind = *p++;
    *cursor = p;
    return 1;
}

/* Count and truncate by code point, preserving the original UTF-8 bytes. */
static void zap_log_string(ZapSB *out, ZapLogText value, const ZapLogSpec *spec) {
    size_t width = 0, n = 0;
    while (n < value.len) {
        if (((unsigned char)value.data[n] & 0xc0) != 0x80) {
            if (spec->precision >= 0 && width == (size_t)spec->precision) break;
            ++width;
        }
        ++n;
    }
    size_t pad = (size_t)spec->width > width ? (size_t)spec->width - width : 0;
    zap_sb_ensure(out, n + pad);
    if (pad && !spec->left) {
        memset(out->p + out->len, ' ', pad);
        out->len += pad;
    }
    zap_sb_add(out, value.data, n);
    if (pad && spec->left) {
        memset(out->p + out->len, ' ', pad);
        out->len += pad;
    }
}

static int64_t g_log_level = 30;
static int g_log_fd = 2;
static ZapLogText g_log_fmt;
static pthread_mutex_t g_log_mu = PTHREAD_MUTEX_INITIALIZER;
#define ZAP_LOG_DEFAULT_FMT "%(levelname)s:%(name)s:%(message)s"

typedef struct ZapLogLevel {
    ZapLogText name;
    int64_t level;
    struct ZapLogLevel *previous;
} ZapLogLevel;

static const ZapLogLevel zap_log_builtin_levels[] = {
    {ZAP_LOG_TEXT("CRITICAL"), 50, NULL}, {ZAP_LOG_TEXT("FATAL"), 50, NULL},
    {ZAP_LOG_TEXT("ERROR"), 40, NULL}, {ZAP_LOG_TEXT("WARNING"), 30, NULL},
    {ZAP_LOG_TEXT("WARN"), 30, NULL}, {ZAP_LOG_TEXT("INFO"), 20, NULL},
    {ZAP_LOG_TEXT("DEBUG"), 10, NULL}, {ZAP_LOG_TEXT("NOTSET"), 0, NULL},
};
#define ZAP_LOG_BUILTIN_LEVELS (sizeof zap_log_builtin_levels / sizeof *zap_log_builtin_levels)
static ZapLogLevel *g_log_levels;
static int64_t g_log_disable;

static ZapLogText zap_log_levelname(int64_t level, char *scratch, size_t n) {
    for (ZapLogLevel *entry = g_log_levels; entry; entry = entry->previous) {
        if (entry->level == level) return entry->name;
    }
    for (size_t i = 0; i < ZAP_LOG_BUILTIN_LEVELS; ++i) {
        if (zap_log_builtin_levels[i].level == level) return zap_log_builtin_levels[i].name;
    }
    int len = snprintf(scratch, n, "Level %lld", (long long)level);
    return (ZapLogText){scratch, (size_t)len};
}

static int zap_log_level_number(ZapLogText name, int64_t *level) {
    for (ZapLogLevel *entry = g_log_levels; entry; entry = entry->previous) {
        if (zap_log_equal(entry->name, name)) {
            *level = entry->level;
            return 1;
        }
    }
    for (size_t i = 0; i < ZAP_LOG_BUILTIN_LEVELS; ++i) {
        if (zap_log_equal(zap_log_builtin_levels[i].name, name)) {
            *level = zap_log_builtin_levels[i].level;
            return 1;
        }
    }
    return 0;
}

static int zap_log_enabled(int64_t level) {
    return level > g_log_disable && level >= g_log_level;
}

void zap_logging_set_level_name(void *name) {
    zap_np_lock(&g_log_mu);
    int found = zap_log_level_number(zap_log_text(name), &g_log_level);
    zap_np_unlock(&g_log_mu);
    if (!found) zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.setLevel", "unknown level name");
}

void zap_logging_disable(int64_t level) {
    zap_np_lock(&g_log_mu);
    g_log_disable = level;
    zap_np_unlock(&g_log_mu);
}

int64_t zap_logging_enabled(int64_t level) {
    zap_np_lock(&g_log_mu);
    int enabled = zap_log_enabled(level);
    zap_np_unlock(&g_log_mu);
    return enabled;
}

void *zap_logging_get_level_name(int64_t level) {
    char scratch[64];
    zap_np_lock(&g_log_mu);
    ZapLogText name = zap_log_copy(zap_log_levelname(level, scratch, sizeof scratch));
    zap_np_unlock(&g_log_mu);
    void *result = zap_str_new(name.data, (int64_t)name.len);
    zap_log_free(name);
    return result;
}

void zap_logging_add_level_name(int64_t level, void *name) {
    ZapLogLevel *entry = malloc(sizeof *entry);
    if (!entry) {
        perror("zap: malloc");
        abort();
    }
    *entry = (ZapLogLevel){zap_log_copy(zap_log_text(name)), level, NULL};
    zap_np_lock(&g_log_mu);
    entry->previous = g_log_levels;
    g_log_levels = entry;
    zap_np_unlock(&g_log_mu);
}

void *zap_logging_level_names(void) {
    /* Entries are immutable and live until exit. Capture the head before
     * allocating any GC objects. */
    zap_np_lock(&g_log_mu);
    ZapLogLevel *head = g_log_levels;
    zap_np_unlock(&g_log_mu);
    void *out = zap_dict_new();
    for (size_t i = 0; i < ZAP_LOG_BUILTIN_LEVELS; ++i) {
        const ZapLogLevel *entry = &zap_log_builtin_levels[i];
        void *key = zap_str_new(entry->name.data, (int64_t)entry->name.len);
        zap_dict_set_str_i64(out, key, entry->level);
    }
    size_t size = 0;
    for (ZapLogLevel *entry = head; entry; entry = entry->previous) ++size;
    if (size) {
        const ZapLogLevel **ordered = malloc(size * sizeof *ordered);
        if (!ordered) {
            perror("zap: malloc");
            abort();
        }
        for (size_t i = size; i > 0; --i, head = head->previous) ordered[i - 1] = head;
        for (size_t i = 0; i < size; ++i) {
            const ZapLogLevel *entry = ordered[i];
            void *key = zap_str_new(entry->name.data, (int64_t)entry->name.len);
            zap_dict_set_str_i64(out, key, entry->level);
        }
        free(ordered);
    }
    return out;
}

static ZapLogText zap_log_time(int64_t now, char *buffer, size_t size) {
    time_t seconds = (time_t)(now / INT64_C(1000000000));
    int millis = (int)(now % INT64_C(1000000000) / 1000000);
    if (millis < 0) {
        --seconds;
        millis += 1000;
    }
    struct tm tmv;
    if (!localtime_r(&seconds, &tmv)) return ZAP_LOG_TEXT("");
    size_t n = strftime(buffer, size, "%Y-%m-%d %H:%M:%S", &tmv);
    if (n && size - n >= 5) {
        snprintf(buffer + n, size - n, ",%03d", millis);
        n += 4;
    }
    return (ZapLogText){buffer, n};
}

/* Walk the same grammar for validation and output so a valid configuration
 * cannot get out of sync with the renderer. */
static int zap_log_format(ZapSB *out, ZapLogText format, int64_t level, ZapLogText message) {
    int fields = 0;
    const char *p = format.data, *end = p + format.len;
    while (p < end) {
        const char *literal = p;
        const char *percent = memchr(p, '%', (size_t)(end - p));
        p = percent ? percent : end;
        if (out) zap_sb_add(out, literal, (size_t)(p - literal));
        if (p == end) break;
        ++p;
        if (p < end && *p == '%') {
            if (out) zap_sb_add(out, p, 1);
            ++p;
            continue;
        }
        ZapLogSpec spec;
        if (!zap_log_spec(&p, end, &spec) || spec.kind != 's') return 0;
        char scratch[64];
        ZapLogText value = message;
        if (zap_log_equal(spec.key, ZAP_LOG_TEXT("name"))) {
            value = ZAP_LOG_TEXT("root");
        } else if (zap_log_equal(spec.key, ZAP_LOG_TEXT("levelname"))) {
            if (out) value = zap_log_levelname(level, scratch, sizeof scratch);
        } else if (zap_log_equal(spec.key, ZAP_LOG_TEXT("asctime"))) {
            if (out) value = zap_log_time(zap_time_wall_ns(), scratch, sizeof scratch);
        } else if (!zap_log_equal(spec.key, ZAP_LOG_TEXT("message"))) {
            return 0;
        }
        if (out) zap_log_string(out, value, &spec);
        ++fields;
    }
    return fields != 0;
}

void zap_logging_set_level(int64_t level) {
    zap_np_lock(&g_log_mu);
    g_log_level = level;
    zap_np_unlock(&g_log_mu);
}

int64_t zap_logging_get_level(void) {
    zap_np_lock(&g_log_mu);
    int64_t level = g_log_level;
    zap_np_unlock(&g_log_mu);
    return level;
}

void zap_logging_set_stream(int64_t fd) {
    if (fd < 0 || fd > INT_MAX) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.set_stream",
                           "descriptor is outside the native int range");
    }
    zap_np_lock(&g_log_mu);
    g_log_fd = (int)fd;
    zap_np_unlock(&g_log_mu);
}

void zap_logging_set_format(void *fmt_) {
    ZapLogText fmt = zap_log_text(fmt_);
    if (!fmt.len) fmt = ZAP_LOG_TEXT("%(message)s");
    if (!zap_log_format(NULL, fmt, 0, ZAP_LOG_TEXT(""))) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.set_format", "invalid logging format");
    }
    ZapLogText copy = zap_log_copy(fmt);
    zap_np_lock(&g_log_mu);
    zap_log_free(g_log_fmt);
    g_log_fmt = copy;
    zap_np_unlock(&g_log_mu);
}

/* Scope SIGPIPE suppression to the worker doing this write. An already
 * pending SIGPIPE belongs to the caller and must survive this operation. */
static int zap_log_write(int fd, const char *data, size_t len, FILE *flush) {
#if defined(ZAP_PLATFORM_POSIX)
    sigset_t blocked, previous, pending;
    sigemptyset(&blocked);
    sigaddset(&blocked, SIGPIPE);
    int mask_error = pthread_sigmask(SIG_BLOCK, &blocked, &previous);
    if (mask_error) return mask_error;
    int was_pending = sigpending(&pending) == 0 && sigismember(&pending, SIGPIPE);
#endif
    int error = 0;
    if (flush && fflush(flush) != 0) error = errno;
    size_t off = 0;
    while (!error && off < len) {
        size_t chunk = len - off;
        if (chunk > INT_MAX) chunk = INT_MAX;
        ssize_t wrote = write(fd, data + off, chunk);
        if (wrote > 0) {
            off += (size_t)wrote;
            continue;
        }
        if (wrote == 0) {
            error = EIO;
            break;
        }
        if (errno == EINTR) continue;
#if defined(ZAP_PLATFORM_POSIX)
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            struct pollfd p = {.fd = fd, .events = POLLOUT};
            int ready;
            do { ready = poll(&p, 1, -1); } while (ready < 0 && errno == EINTR);
            if (ready > 0) continue;
        }
#endif
        error = errno;
    }
#if defined(ZAP_PLATFORM_POSIX)
    if (error == EPIPE && !was_pending && sigpending(&pending) == 0 &&
        sigismember(&pending, SIGPIPE)) {
        int signal_number;
        sigwait(&blocked, &signal_number);
    }
    pthread_sigmask(SIG_SETMASK, &previous, NULL);
#endif
    return error;
}

static void zap_log_write_error(void) {
    static const char message[] = "--- Logging error ---\n";
    /* A failure on stderr cannot be reported anywhere else. Do not recurse. */
    (void)zap_log_write(2, message, sizeof(message) - 1, stderr);
}

void zap_logging_log(int64_t level, void *msg_) {
    zap_np_lock(&g_log_mu);
    if (!zap_log_enabled(level)) {
        zap_np_unlock(&g_log_mu);
        return;
    }
    ZapLogText fmt = g_log_fmt.data ? g_log_fmt : ZAP_LOG_TEXT(ZAP_LOG_DEFAULT_FMT);
    ZapSB line = {0};
    zap_log_format(&line, fmt, level, zap_log_text(msg_));
    zap_sb_add(&line, "\n", 1);

    FILE *stdio_stream = g_log_fd == 1 ? stdout : g_log_fd == 2 ? stderr : NULL;
    if (zap_log_write(g_log_fd, line.p, line.len, stdio_stream)) zap_log_write_error();
    free(line.p);
    zap_np_unlock(&g_log_mu);
}
