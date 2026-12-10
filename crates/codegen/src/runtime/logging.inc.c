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
    return s ? (ZapLogText){s->data, (size_t)s->len} : ZAP_LOG_TEXT("");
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
    char flags[6];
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
    size_t flags = 0;
    while (p < end && (*p == '-' || *p == '+' || *p == ' ' || *p == '#' || *p == '0')) {
        if (*p == '-') spec->left = 1;
        if (!strchr(spec->flags, *p)) spec->flags[flags++] = *p;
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

typedef struct ZapLogger {
    ZapLogText name;
    int64_t level;
    int propagate, disabled;
    struct ZapLogger *parent, *next;
} ZapLogger;

static ZapLogger g_log_root = {.name = {"root", 4}, .level = 30, .propagate = 1};
static ZapLogger *g_loggers;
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

static ZapLogger *zap_log_logger(void *logger) { return logger ? logger : &g_log_root; }

static int zap_log_descends(ZapLogText child, ZapLogText parent) {
    return child.len > parent.len && child.data[parent.len] == '.' &&
           memcmp(child.data, parent.data, parent.len) == 0;
}

static ZapLogger *zap_log_find_parent(ZapLogText name) {
    ZapLogger *parent = &g_log_root;
    size_t longest = 0;
    for (ZapLogger *logger = g_loggers; logger; logger = logger->next) {
        if (logger->name.len > longest && zap_log_descends(name, logger->name)) {
            parent = logger;
            longest = logger->name.len;
        }
    }
    return parent;
}

static ZapLogger *zap_log_get_logger(ZapLogText name) {
    if (!name.len || zap_log_equal(name, g_log_root.name)) return &g_log_root;
    for (ZapLogger *logger = g_loggers; logger; logger = logger->next) {
        if (zap_log_equal(name, logger->name)) return logger;
    }
    ZapLogger *logger = malloc(sizeof *logger);
    if (!logger) {
        perror("zap: malloc");
        abort();
    }
    *logger = (ZapLogger){.name = zap_log_copy(name), .propagate = 1,
                          .parent = zap_log_find_parent(name), .next = g_loggers};
    for (ZapLogger *child = g_loggers; child; child = child->next) {
        if (zap_log_descends(child->name, name) &&
            (child->parent == &g_log_root || child->parent->name.len < name.len)) {
            child->parent = logger;
        }
    }
    g_loggers = logger;
    return logger;
}

void *zap_logging_get_logger(void *name_) {
    zap_np_lock(&g_log_mu);
    ZapLogger *logger = zap_log_get_logger(zap_log_text(name_));
    zap_np_unlock(&g_log_mu);
    return logger;
}

void *zap_logging_logger_child(void *logger_, void *suffix_) {
    ZapLogger *logger = zap_log_logger(logger_);
    ZapLogText suffix = zap_log_text(suffix_);
    if (logger == &g_log_root) return zap_logging_get_logger(suffix_);
    ZapSB name = {0};
    zap_sb_add(&name, logger->name.data, logger->name.len);
    zap_sb_add(&name, ".", 1);
    zap_sb_add(&name, suffix.data, suffix.len);
    zap_np_lock(&g_log_mu);
    ZapLogger *child = zap_log_get_logger((ZapLogText){name.p, name.len});
    zap_np_unlock(&g_log_mu);
    free(name.p);
    return child;
}

void *zap_logging_logger_name(void *logger_) {
    ZapLogText name = zap_log_logger(logger_)->name;
    return zap_str_new(name.data, (int64_t)name.len);
}

void *zap_logging_logger_parent(void *logger_) {
    zap_np_lock(&g_log_mu);
    ZapLogger *logger = zap_log_logger(logger_);
    ZapLogger *parent = logger->parent ? logger->parent : &g_log_root;
    zap_np_unlock(&g_log_mu);
    return parent;
}

void *zap_logging_logger_children(void *logger_) {
    ZapLogger *logger = zap_log_logger(logger_);
    ZapSB children = {0};
    zap_np_lock(&g_log_mu);
    for (ZapLogger *child = g_loggers; child; child = child->next) {
        if (child->parent == logger) zap_sb_add(&children, (const char *)&child, sizeof child);
    }
    zap_np_unlock(&g_log_mu);
    void *list = zap_list_new();
    for (size_t i = 0; i < children.len; i += sizeof(ZapLogger *)) {
        ZapLogger *child;
        memcpy(&child, children.p + i, sizeof child);
        zap_list_push_ptr(list, child);
    }
    free(children.p);
    return list;
}

static int64_t zap_log_effective_level(const ZapLogger *logger) {
    while (logger->level == 0 && logger->parent) logger = logger->parent;
    return logger->level;
}

static int zap_log_enabled(const ZapLogger *logger, int64_t level) {
    return !logger->disabled && level > g_log_disable && level >= zap_log_effective_level(logger);
}

void zap_logging_logger_set_level(void *logger, int64_t level) {
    zap_np_lock(&g_log_mu);
    zap_log_logger(logger)->level = level;
    zap_np_unlock(&g_log_mu);
}

void zap_logging_logger_set_level_name(void *logger, void *name) {
    zap_np_lock(&g_log_mu);
    int found = zap_log_level_number(zap_log_text(name), &zap_log_logger(logger)->level);
    zap_np_unlock(&g_log_mu);
    if (!found) zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.setLevel", "unknown level name");
}

void zap_logging_set_level_name(void *name) { zap_logging_logger_set_level_name(NULL, name); }

int64_t zap_logging_logger_effective_level(void *logger) {
    zap_np_lock(&g_log_mu);
    int64_t level = zap_log_effective_level(zap_log_logger(logger));
    zap_np_unlock(&g_log_mu);
    return level;
}

void zap_logging_logger_set_propagate(void *logger, int64_t propagate) {
    zap_np_lock(&g_log_mu);
    zap_log_logger(logger)->propagate = propagate != 0;
    zap_np_unlock(&g_log_mu);
}

int64_t zap_logging_logger_propagate(void *logger) {
    zap_np_lock(&g_log_mu);
    int value = zap_log_logger(logger)->propagate;
    zap_np_unlock(&g_log_mu);
    return value;
}

void zap_logging_logger_set_disabled(void *logger, int64_t disabled) {
    zap_np_lock(&g_log_mu);
    zap_log_logger(logger)->disabled = disabled != 0;
    zap_np_unlock(&g_log_mu);
}

int64_t zap_logging_logger_disabled(void *logger) {
    zap_np_lock(&g_log_mu);
    int value = zap_log_logger(logger)->disabled;
    zap_np_unlock(&g_log_mu);
    return value;
}

void zap_logging_disable(int64_t level) {
    zap_np_lock(&g_log_mu);
    g_log_disable = level;
    zap_np_unlock(&g_log_mu);
}

int64_t zap_logging_logger_enabled(void *logger, int64_t level) {
    zap_np_lock(&g_log_mu);
    int enabled = zap_log_enabled(zap_log_logger(logger), level);
    zap_np_unlock(&g_log_mu);
    return enabled;
}

int64_t zap_logging_enabled(int64_t level) { return zap_logging_logger_enabled(NULL, level); }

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

typedef struct {
    const ZapDict *dict;
    int kind;
} ZapLogMapping;

static const ZapStr *zap_log_list_item(const ZapList *list, int64_t i) {
    return (const ZapStr *)(intptr_t)list->data[i];
}

static int zap_log_map_item(ZapLogMapping mapping, ZapLogText key, char *kind,
                            ZapLogText *text, char *scratch, size_t capacity) {
    if (!mapping.dict || !mapping.kind) return 0;
    int64_t slot = zap_dict_sv_slot((ZapDict *)mapping.dict, key.data, (int64_t)key.len);
    if (slot < 0) return 0;
    int64_t word = zap_d_vals(mapping.dict)[slot];
    int n;
    switch (mapping.kind) {
    case 1:
        *kind = 's';
        *text = zap_log_text((const ZapStr *)(intptr_t)word);
        return 1;
    case 2:
        *kind = 'i';
        n = snprintf(scratch, capacity, "%lld", (long long)word);
        break;
    case 3: {
        *kind = 'f';
        double value;
        memcpy(&value, &word, sizeof value);
        n = snprintf(scratch, capacity, "%.17g", value);
        break;
    }
    case 4:
        *kind = 'b';
        *text = word ? ZAP_LOG_TEXT("True") : ZAP_LOG_TEXT("False");
        return 1;
    default: return 0;
    }
    *text = (ZapLogText){scratch, (size_t)n};
    return 1;
}

static int zap_log_value(ZapSB *out, const ZapLogSpec *spec, char kind, ZapLogText text) {
    if (spec->kind == 's') {
        zap_log_string(out, text, spec);
        return 1;
    }
    if (spec->kind == 0) return 0;
    int integral = strchr("di", spec->kind) != NULL;
    int real = strchr("fFeEgG", spec->kind) != NULL;
    if ((!integral && !real) || kind == 's' || (integral && kind == 'f')) return 0;
    char input[128];
    if (text.len >= sizeof input) return 0;
    memcpy(input, text.data, text.len);
    input[text.len] = 0;

    char precision[16] = "";
    if (spec->precision >= 0) snprintf(precision, sizeof precision, ".%d", spec->precision);
    char format[48];
    snprintf(format, sizeof format, "%%%s%d%s%s%c", spec->flags, spec->width, precision,
             integral ? "ll" : "", integral && kind == 'u' ? 'u' : spec->kind);
    size_t capacity = (size_t)spec->width + (spec->precision < 0 ? 6u : (size_t)spec->precision) + 384;
    zap_sb_ensure(out, capacity);
    char *target = out->p + out->len;
    int n;
    if (integral && kind == 'u') {
        n = snprintf(target, capacity, format, strtoull(input, NULL, 10));
    } else if (integral) {
        long long value = kind == 'b' ? (text.len == 4) : strtoll(input, NULL, 10);
        n = snprintf(target, capacity, format, value);
    } else {
        double value = kind == 'b' ? (double)(text.len == 4) : strtod(input, NULL);
        n = snprintf(target, capacity, format, value);
    }
    if (n < 0 || (size_t)n >= capacity) return 0;
    out->len += (size_t)n;
    return 1;
}

static int zap_log_message(ZapSB *out, ZapLogText msg, const ZapList *args, ZapLogMapping mapping) {
    if ((!args || !args->len) && (!mapping.dict || !mapping.dict->len)) {
        zap_sb_add(out, msg.data, msg.len);
        return 1;
    }
    int64_t i = 0;
    const char *p = msg.data, *end = p + msg.len;
    while (p < end) {
        const char *literal = p;
        const char *percent = memchr(p, '%', (size_t)(end - p));
        p = percent ? percent : end;
        zap_sb_add(out, literal, (size_t)(p - literal));
        if (p == end) break;
        ++p;
        if (p < end && *p == '%') {
            zap_sb_add(out, p++, 1);
            continue;
        }
        ZapLogSpec spec;
        if (!zap_log_spec(&p, end, &spec)) return 0;
        char scratch[64], kind;
        ZapLogText text;
        if (spec.key.data) {
            if (!zap_log_map_item(mapping, spec.key, &kind, &text, scratch, sizeof scratch)) return 0;
        } else {
            if (!args || i >= args->len) return 0;
            kind = zap_log_list_item(args, i++)->data[0];
            text = zap_log_text(zap_log_list_item(args, i++));
        }
        if (!zap_log_value(out, &spec, kind, text)) return 0;
    }
    return !args || i == args->len;
}

static int zap_log_declares(const ZapList *fields, ZapLogText name) {
    for (int64_t i = 0; fields && i < fields->len; ++i) {
        if (zap_log_equal(name, zap_log_text(zap_log_list_item(fields, i)))) return 1;
    }
    return 0;
}

/* Walk the same grammar for validation and output so a valid configuration
 * cannot get out of sync with the renderer. */
static int zap_log_format(ZapSB *out, ZapLogText format, int64_t level, ZapLogText message,
                          const ZapList *fields, ZapLogMapping extra, ZapLogText logger) {
    int replacements = 0;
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
        if (!zap_log_spec(&p, end, &spec) || !spec.key.data) return 0;
        char scratch[64], kind = 's';
        ZapLogText value = message;
        if (zap_log_equal(spec.key, ZAP_LOG_TEXT("name"))) {
            value = logger;
        } else if (zap_log_equal(spec.key, ZAP_LOG_TEXT("levelname"))) {
            if (out) value = zap_log_levelname(level, scratch, sizeof scratch);
        } else if (zap_log_equal(spec.key, ZAP_LOG_TEXT("asctime"))) {
            if (out) value = zap_log_time(zap_time_wall_ns(), scratch, sizeof scratch);
        } else if (!zap_log_equal(spec.key, ZAP_LOG_TEXT("message"))) {
            if (out) {
                if (!zap_log_map_item(extra, spec.key, &kind, &value, scratch, sizeof scratch)) return 0;
            } else if (!zap_log_declares(fields, spec.key)) {
                return 0;
            }
        }
        if (out && !zap_log_value(out, &spec, kind, value)) return 0;
        if (!out && kind == 's' && !zap_log_declares(fields, spec.key) && spec.kind != 's') return 0;
        ++replacements;
    }
    return replacements != 0;
}

void zap_logging_set_level(int64_t level) { zap_logging_logger_set_level(NULL, level); }

int64_t zap_logging_get_level(void) { return zap_logging_logger_effective_level(NULL); }

void zap_logging_set_stream(int64_t fd) {
    if (fd < 0 || fd > INT_MAX) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.set_stream",
                           "descriptor is outside the native int range");
    }
    zap_np_lock(&g_log_mu);
    g_log_fd = (int)fd;
    zap_np_unlock(&g_log_mu);
}

void zap_logging_set_format_fields(void *fmt_, void *fields) {
    ZapLogText fmt = zap_log_text(fmt_);
    if (!fmt.len) fmt = ZAP_LOG_TEXT("%(message)s");
    if (!zap_log_format(NULL, fmt, 0, ZAP_LOG_TEXT(""), fields, (ZapLogMapping){0}, g_log_root.name)) {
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

/* The builtin exception IDs are stable across the runtime ABI. */
static const char *zap_log_exception_name(int64_t type) {
    static const char *names[] = {
        [ZAP_EXC_BASE] = "BaseException", [ZAP_EXC_EXCEPTION] = "Exception",
        [ZAP_EXC_VALUE_ERROR] = "ValueError", [ZAP_EXC_TYPE_ERROR] = "TypeError",
        [ZAP_EXC_LOOKUP_ERROR] = "LookupError", [ZAP_EXC_INDEX_ERROR] = "IndexError",
        [ZAP_EXC_KEY_ERROR] = "KeyError", [ZAP_EXC_ARITHMETIC_ERROR] = "ArithmeticError",
        [ZAP_EXC_ZERO_DIVISION_ERROR] = "ZeroDivisionError",
        [ZAP_EXC_RUNTIME_ERROR] = "RuntimeError", [ZAP_EXC_STOP_ITERATION] = "StopIteration",
        [ZAP_EXC_CANCELLED] = "Cancelled", [ZAP_EXC_EXCEPTION_GROUP] = "ExceptionGroup",
        [ZAP_EXC_SCOPE_TIMEOUT] = "ScopeTimeout", [ZAP_EXC_TIMEOUT_ERROR] = "TimeoutError",
        [ZAP_EXC_ASSERTION_ERROR] = "AssertionError", [ZAP_EXC_EOF_ERROR] = "EOFError",
        [ZAP_EXC_MEMORY_ERROR] = "MemoryError", [ZAP_EXC_OS_ERROR] = "OSError",
        [ZAP_EXC_FILE_NOT_FOUND_ERROR] = "FileNotFoundError",
        [ZAP_EXC_RESPONSE_TOO_LARGE_ERROR] = "ResponseTooLargeError",
        [ZAP_EXC_NULL_REFERENCE_ERROR] = "NullReferenceError", [ZAP_EXC_REGEX_ERROR] = "RegexError",
        [ZAP_EXC_ATTRIBUTE_ERROR] = "AttributeError", [ZAP_EXC_OVERFLOW_ERROR] = "OverflowError",
        [ZAP_EXC_BROKEN_BARRIER_ERROR] = "BrokenBarrierError",
        [ZAP_EXC_FILE_EXISTS_ERROR] = "FileExistsError", [ZAP_EXC_PERMISSION_ERROR] = "PermissionError",
        [ZAP_EXC_IS_A_DIRECTORY_ERROR] = "IsADirectoryError", [ZAP_EXC_NOT_A_DIRECTORY_ERROR] = "NotADirectoryError",
        [ZAP_EXC_ZLIB_ERROR] = "ZlibError", [ZAP_EXC_LINALG_ERROR] = "LinAlgError",
        [ZAP_EXC_HTTP_ERROR] = "HTTPError",
    };
    return type > 0 && (size_t)type < sizeof names / sizeof *names && names[type]
        ? names[type] : "Exception";
}

void zap_logging_logger_record(void *logger_, int64_t level, void *msg, void *args, void *mapping, int64_t mapping_kind,
                        void *extra, int64_t extra_kind, int64_t exc_info, void *exc_) {
    zap_np_lock(&g_log_mu);
    ZapLogger *logger = zap_log_logger(logger_);
    if (!zap_log_enabled(logger, level)) {
        zap_np_unlock(&g_log_mu);
        return;
    }
    ZapLogger *destination = logger;
    while (destination->parent && destination->propagate) destination = destination->parent;
    if (destination != &g_log_root && level < 30) {
        zap_np_unlock(&g_log_mu);
        return;
    }
    ZapSB message = {0}, line = {0};
    ZapLogText fmt = destination != &g_log_root ? ZAP_LOG_TEXT("%(message)s")
        : g_log_fmt.data ? g_log_fmt : ZAP_LOG_TEXT(ZAP_LOG_DEFAULT_FMT);
    int ok = zap_log_message(&message, zap_log_text(msg), args, (ZapLogMapping){mapping, (int)mapping_kind})
          && zap_log_format(&line, fmt, level, (ZapLogText){message.p, message.len},
                            NULL, (ZapLogMapping){extra, (int)extra_kind}, logger->name);
    if (ok) {
        const ZapException *exc = exc_;
        if (exc_info && exc) {
            zap_sb_add(&line, "\n", 1);
            zap_sb_addc(&line, zap_log_exception_name(exc->type_id));
            ZapLogText detail = zap_log_text(exc->message);
            if (detail.len) {
                zap_sb_addc(&line, ": ");
                zap_sb_add(&line, detail.data, detail.len);
            }
        }
        zap_sb_add(&line, "\n", 1);
        int fd = destination == &g_log_root ? g_log_fd : 2;
        FILE *stdio_stream = fd == 1 ? stdout : fd == 2 ? stderr : NULL;
        ok = zap_log_write(fd, line.p, line.len, stdio_stream) == 0;
    }
    if (!ok) zap_log_write_error();
    free(message.p);
    free(line.p);
    zap_np_unlock(&g_log_mu);
}

void zap_logging_log(int64_t level, void *msg) {
    zap_logging_logger_record(NULL, level, msg, NULL, NULL, 0, NULL, 0, 0, NULL);
}
