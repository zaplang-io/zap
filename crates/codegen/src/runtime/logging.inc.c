/* Leveled logging (D-0056, epic #1897). Included by zaprt.c.
 * The native mutex protects both configuration and complete record writes.
 * Persistent configuration owns native copies of strings.
 *
 * Known limitation: the mutex is held across the destination write (including
 * the blocking `poll()` retry on a full non-blocking stream), so a stalled
 * destination serializes logging on every coroutine until it drains. This
 * keeps whole-line writes atomic and matches the pre-hierarchy behavior; it is
 * not a per-handler lock. */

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

typedef struct ZapLogFilter {
    ZapLogText prefix, replacement;
    int64_t predicate, transform;
} ZapLogFilter;

typedef struct ZapLogFilterLink {
    ZapLogFilter *filter;
    struct ZapLogFilterLink *next;
} ZapLogFilterLink;

typedef struct ZapLogHandler ZapLogHandler;
typedef struct ZapLogHandlerLink {
    ZapLogHandler *handler;
    struct ZapLogHandlerLink *next;
} ZapLogHandlerLink;

typedef struct ZapLogger {
    ZapLogText name;
    int64_t level;
    int propagate, disabled;
    struct ZapLogger *parent, *next;
    ZapLogHandlerLink *handlers;
    ZapLogFilterLink *filters;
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
    return !logger->disabled && level > 0 && level > g_log_disable && level >= zap_log_effective_level(logger);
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

static void zap_log_enable_default(void);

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

typedef struct {
    ZapLogText format, datefmt;
    int utc, uses_time;
    int64_t render;
} ZapLogFormatter;

typedef struct {
    ZapLogText name, message, raw, pathname, function, arguments;
    ZapLogText exc_text, exc_message, task_name, extras;
    int64_t level, lineno, created, relative_ns, thread;
} ZapLogRecordView;

static int g_log_utc;
static int64_t g_log_start_ns;
static int g_log_started;

static ZapLogText zap_log_time(int64_t now, const ZapLogFormatter *formatter, char *buffer, size_t size) {
    int64_t whole = now / INT64_C(1000000000);
    int64_t fraction = now % INT64_C(1000000000);
    if (fraction < 0) { --whole; fraction += INT64_C(1000000000); }
    time_t seconds = (time_t)whole;
    struct tm tmv;
    int utc = formatter && formatter->utc >= 0 ? formatter->utc : g_log_utc;
    if (!(utc ? gmtime_r(&seconds, &tmv) : localtime_r(&seconds, &tmv))) return ZAP_LOG_TEXT("");
    ZapLogText datefmt = formatter ? formatter->datefmt : (ZapLogText){0};
    size_t n = strftime(buffer, size, datefmt.len ? datefmt.data : "%Y-%m-%d %H:%M:%S", &tmv);
    if (!datefmt.len && n && size - n >= 5) {
        snprintf(buffer + n, size - n, ",%03d", (int)(fraction / 1000000));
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

static int zap_log_map_value(ZapLogMapping mapping, int64_t slot, char *kind,
                             ZapLogText *text, char *scratch, size_t capacity) {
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

static int zap_log_map_item(ZapLogMapping mapping, ZapLogText key, char *kind,
                            ZapLogText *text, char *scratch, size_t capacity) {
    if (!mapping.dict || !mapping.kind) return 0;
    int64_t slot = zap_dict_sv_slot((ZapDict *)mapping.dict, key.data, (int64_t)key.len);
    return slot >= 0 && zap_log_map_value(mapping, slot, kind, text, scratch, capacity);
}

/* A callback record owns the extra values it observed at capture time, even
 * if its source dictionary is later changed or the record escapes. */
typedef struct {
    size_t key_len, value_len;
    char kind;
} ZapLogExtra;

static void zap_log_pack_extras(ZapSB *out, ZapLogMapping mapping) {
    if (!mapping.dict || !mapping.kind) return;
    const ZapDict *dict = mapping.dict;
    for (int64_t slot = 0; slot < dict->cap; ++slot) {
        if (zap_d_tags(dict)[slot] <= ZAP_TAG_TOMB) continue;
        ZapLogText key = zap_log_text((const ZapStr *)(intptr_t)zap_d_keys(dict)[slot]);
        char kind, scratch[64];
        ZapLogText value;
        if (!zap_log_map_value(mapping, slot, &kind, &value, scratch, sizeof scratch)) continue;
        ZapLogExtra field = {key.len, value.len, kind};
        zap_sb_add(out, (const char *)&field, sizeof field);
        zap_sb_add(out, key.data, key.len);
        zap_sb_add(out, value.data, value.len);
    }
}

static int zap_log_find_extra(ZapLogText extras, ZapLogText key, char *kind, ZapLogText *value) {
    size_t offset = 0;
    while (offset < extras.len) {
        ZapLogExtra field;
        memcpy(&field, extras.data + offset, sizeof field);
        offset += sizeof field;
        ZapLogText name = {extras.data + offset, field.key_len};
        offset += field.key_len;
        if (zap_log_equal(name, key)) {
            *kind = field.kind;
            *value = (ZapLogText){extras.data + offset, field.value_len};
            return 1;
        }
        offset += field.value_len;
    }
    return 0;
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

enum {
    LOG_NAME, LOG_MESSAGE, LOG_MSG, LOG_LEVELNAME, LOG_LEVELNO, LOG_ASCTIME,
    LOG_PATHNAME, LOG_FILENAME, LOG_MODULE, LOG_LINENO, LOG_FUNCTION,
    LOG_CREATED, LOG_MSECS, LOG_RELATIVE, LOG_PROCESS, LOG_PROCESS_NAME,
    LOG_THREAD, LOG_THREAD_NAME, LOG_TASK_NAME, LOG_ARGS, LOG_EXC_INFO,
    LOG_EXC_TEXT, LOG_STACK_INFO
};

static const char *zap_log_fields[] = {
    [LOG_NAME] = "name", [LOG_MESSAGE] = "message", [LOG_MSG] = "msg",
    [LOG_LEVELNAME] = "levelname", [LOG_LEVELNO] = "levelno", [LOG_ASCTIME] = "asctime",
    [LOG_PATHNAME] = "pathname", [LOG_FILENAME] = "filename", [LOG_MODULE] = "module",
    [LOG_LINENO] = "lineno", [LOG_FUNCTION] = "funcName",
    [LOG_CREATED] = "created", [LOG_MSECS] = "msecs", [LOG_RELATIVE] = "relativeCreated",
    [LOG_PROCESS] = "process", [LOG_PROCESS_NAME] = "processName",
    [LOG_THREAD] = "thread", [LOG_THREAD_NAME] = "threadName", [LOG_TASK_NAME] = "taskName",
    [LOG_ARGS] = "args", [LOG_EXC_INFO] = "exc_info", [LOG_EXC_TEXT] = "exc_text",
    [LOG_STACK_INFO] = "stack_info",
};

static int zap_log_field(ZapLogText key) {
    for (size_t i = 0; i < sizeof zap_log_fields / sizeof *zap_log_fields; ++i) {
        const char *name = zap_log_fields[i];
        if (zap_log_equal(key, (ZapLogText){name, strlen(name)})) return (int)i;
    }
    return -1;
}

static char zap_log_field_kind(int field) {
    switch (field) {
    case LOG_LEVELNO: case LOG_LINENO: case LOG_MSECS: case LOG_PROCESS: case LOG_THREAD: return 'i';
    case LOG_CREATED: case LOG_RELATIVE: return 'f';
    default: return 's';
    }
}

static ZapLogText zap_log_field_value(int field, const ZapLogRecordView *r,
                                      const ZapLogFormatter *formatter, char *scratch, size_t size) {
    int n;
    switch (field) {
    case LOG_NAME: return r->name;
    case LOG_MESSAGE: return r->message;
    case LOG_MSG: return r->raw;
    case LOG_LEVELNAME: return zap_log_levelname(r->level, scratch, size);
    case LOG_ASCTIME: return zap_log_time(r->created, formatter, scratch, size);
    case LOG_PATHNAME: return r->pathname;
    case LOG_FUNCTION: return r->function;
    case LOG_ARGS: return r->arguments.data ? r->arguments : ZAP_LOG_TEXT("()");
    case LOG_EXC_INFO: return r->exc_text.data ? r->exc_message : ZAP_LOG_TEXT("None");
    case LOG_EXC_TEXT: return r->exc_text.data ? r->exc_text : ZAP_LOG_TEXT("None");
    case LOG_STACK_INFO: return ZAP_LOG_TEXT("None");
    case LOG_PROCESS_NAME: return ZAP_LOG_TEXT("MainProcess");
    case LOG_THREAD: n = snprintf(scratch, size, "%lld", (long long)r->thread); break;
    case LOG_THREAD_NAME: n = snprintf(scratch, size, "Thread-%lld", (long long)r->thread); break;
    case LOG_TASK_NAME: return r->task_name.data ? r->task_name : ZAP_LOG_TEXT("None");
    case LOG_FILENAME: case LOG_MODULE: {
        ZapLogText base = r->pathname;
        for (size_t i = 0; i < r->pathname.len; ++i) {
            if (r->pathname.data[i] == '/' || r->pathname.data[i] == '\\') {
                base = (ZapLogText){r->pathname.data + i + 1, r->pathname.len - i - 1};
            }
        }
        if (field == LOG_MODULE) {
            for (size_t i = base.len; i > 1; --i) {
                if (base.data[i - 1] == '.') { base.len = i - 1; break; }
            }
        }
        return base;
    }
    case LOG_LEVELNO: n = snprintf(scratch, size, "%lld", (long long)r->level); break;
    case LOG_LINENO: n = snprintf(scratch, size, "%lld", (long long)r->lineno); break;
    case LOG_MSECS: {
        int64_t ms = r->created % INT64_C(1000000000);
        if (ms < 0) ms += INT64_C(1000000000);
        n = snprintf(scratch, size, "%lld", (long long)(ms / 1000000));
        break;
    }
    case LOG_CREATED: n = snprintf(scratch, size, "%.17g", (double)r->created / 1e9); break;
    case LOG_RELATIVE: n = snprintf(scratch, size, "%.17g", (double)r->relative_ns / 1e6); break;
    case LOG_PROCESS: n = snprintf(scratch, size, "%lld", (long long)zap_os_getpid()); break;
    default: return ZAP_LOG_TEXT("");
    }
    return (ZapLogText){scratch, (size_t)n};
}

static int zap_log_format(ZapSB *out, ZapLogText format, const ZapLogRecordView *record,
                          const ZapList *fields, ZapLogMapping extra, const ZapLogFormatter *formatter) {
    unsigned rendered = 0;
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
        int field = zap_log_field(spec.key);
        char kind = zap_log_field_kind(field);
        if (out) {
            char scratch[1024];
            ZapLogText value;
            if (field >= 0) {
                value = zap_log_field_value(field, record, formatter, scratch, sizeof scratch);
            } else if (!zap_log_find_extra(record->extras, spec.key, &kind, &value) &&
                       !zap_log_map_item(extra, spec.key, &kind, &value, scratch, sizeof scratch)) {
                return 0;
            }
            if (!zap_log_value(out, &spec, kind, value)) return 0;
        } else if (spec.kind == 0 || !strchr("sdifFeEgG", spec.kind)
                   || (field < 0 && !zap_log_declares(fields, spec.key))
                   || (field >= 0 && kind == 's' && spec.kind != 's')
                   || (field >= 0 && kind == 'f' && strchr("di", spec.kind))) {
            return 0;
        }
        rendered |= 1;
        if (field == LOG_EXC_TEXT) rendered |= 2;
        if (field == LOG_ASCTIME) rendered |= 4;
    }
    return (int)rendered;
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
    zap_log_enable_default();
    zap_np_unlock(&g_log_mu);
}

void zap_logging_set_format_fields(void *fmt_, void *fields) {
    ZapLogText fmt = zap_log_text(fmt_);
    if (!fmt.len) fmt = ZAP_LOG_TEXT("%(message)s");
    if (!zap_log_format(NULL, fmt, NULL, fields, (ZapLogMapping){0}, NULL)) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.set_format", "invalid logging format");
    }
    ZapLogText copy = zap_log_copy(fmt);
    zap_np_lock(&g_log_mu);
    zap_log_free(g_log_fmt);
    g_log_fmt = copy;
    zap_log_enable_default();
    zap_np_unlock(&g_log_mu);
}

static int zap_log_write(int fd, const char *data, size_t len) {
    int error = fd == 1 || fd == 2 ? zap_output(fd, NULL, 1) : 0;
    size_t off = 0;
    while (!error && off < len) {
        size_t chunk = len - off;
        if (chunk > INT_MAX) chunk = INT_MAX;

        ZapPipeGuard guard;
        error = zap_pipe_guard_begin(&guard, fd);
        if (error) break;
        ssize_t wrote = write(fd, data + off, chunk);
        error = wrote < 0 ? errno : 0;
        zap_pipe_guard_end(&guard, error);

        if (wrote > 0) {
            off += (size_t)wrote;
        } else if (wrote == 0) {
            error = EIO;
        } else if (error == EINTR) {
            error = 0;
        }
#if defined(ZAP_PLATFORM_POSIX)
        else if (error == EAGAIN || error == EWOULDBLOCK) {
            /* Wait with the original thread signal mask restored. */
            struct pollfd p = {.fd = fd, .events = POLLOUT};
            int ready;
            do { ready = poll(&p, 1, -1); } while (ready < 0 && errno == EINTR);
            error = ready > 0 ? 0 : errno;
        }
#endif
    }
    return error;
}

static void zap_log_write_error(void) {
    static const char message[] = "--- Logging error ---\n";
    /* A failure on stderr cannot be reported anywhere else. Do not recurse. */
    (void)zap_log_write(2, message, sizeof(message) - 1);
}

enum { ZAP_LOG_STREAM, ZAP_LOG_FILE, ZAP_LOG_NULL, ZAP_LOG_CALLBACK };
struct ZapLogHandler {
    ZapLogText name, format, terminator, path;
    int kind, fd, closed, backups;
    int64_t level, max_bytes;
    FILE *file;
    ZapLogHandler *next;
    ZapLogFormatter *formatter;
    ZapLogFilterLink *filters;
    int64_t emit;
};

static ZapLogHandler *g_log_handlers;
static int g_log_atexit;
static ZapLogHandler g_log_legacy = {.kind = ZAP_LOG_STREAM};
static ZapLogHandler g_log_last_resort = {.kind = ZAP_LOG_STREAM, .fd = 2, .level = 30};
static ZapLogHandlerLink g_log_legacy_link = {&g_log_legacy, NULL};

static void zap_log_enable_default(void) {
    if (!g_log_root.handlers) {
        g_log_legacy_link.next = NULL;
        g_log_root.handlers = &g_log_legacy_link;
    }
}

int64_t zap_logging_prepare(void *logger, int64_t level) {
    zap_np_lock(&g_log_mu);
    if (!logger) zap_log_enable_default();
    int enabled = zap_log_enabled(zap_log_logger(logger), level);
    zap_np_unlock(&g_log_mu);
    return enabled;
}

static void zap_log_close(ZapLogHandler *handler) {
    if (handler->file) {
        fclose(handler->file);
        handler->file = NULL;
    }
    handler->closed = 1;
}

void zap_logging_shutdown(void) {
    zap_np_lock(&g_log_mu);
    for (ZapLogHandler *handler = g_log_handlers; handler; handler = handler->next) {
        zap_log_close(handler);
    }
    zap_np_unlock(&g_log_mu);
}

static void zap_log_register_handler(ZapLogHandler *handler) {
    if (!g_log_atexit) {
        if (atexit(zap_logging_shutdown) != 0) abort();
        g_log_atexit = 1;
    }
    handler->next = g_log_handlers;
    g_log_handlers = handler;
}

static ZapLogHandler *zap_log_new_handler(int kind) {
    ZapLogHandler *handler = calloc(1, sizeof *handler);
    if (!handler) {
        perror("zap: calloc");
        abort();
    }
    handler->kind = kind;
    return handler;
}

static int zap_log_valid_fd(int64_t fd) { return fd >= 0 && fd <= INT_MAX; }

void *zap_logging_stream_handler(int64_t fd) {
    if (!zap_log_valid_fd(fd)) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.StreamHandler", "descriptor is outside the native int range");
    }
    ZapLogHandler *handler = zap_log_new_handler(ZAP_LOG_STREAM);
    handler->fd = (int)fd;
    zap_np_lock(&g_log_mu);
    zap_log_register_handler(handler);
    zap_np_unlock(&g_log_mu);
    return handler;
}

void *zap_logging_null_handler(void) {
    ZapLogHandler *handler = zap_log_new_handler(ZAP_LOG_NULL);
    zap_np_lock(&g_log_mu);
    zap_log_register_handler(handler);
    zap_np_unlock(&g_log_mu);
    return handler;
}

#if defined(ZAP_PLATFORM_WINDOWS)
static wchar_t *zap_log_wide(const char *path) {
    int len = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, NULL, 0);
    if (!len) {
        errno = EINVAL;
        return NULL;
    }
    wchar_t *out = malloc((size_t)len * sizeof *out);
    if (!out) {
        errno = ENOMEM;
        return NULL;
    }
    if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, out, len)) {
        free(out);
        errno = EINVAL;
        return NULL;
    }
    return out;
}
#endif

static FILE *zap_log_open(const char *path, int append) {
#if defined(ZAP_PLATFORM_WINDOWS)
    wchar_t *wide = zap_log_wide(path);
    if (!wide) return NULL;
    FILE *file = _wfopen(wide, append ? L"ab" : L"wb");
    int error = errno;
    free(wide);
    errno = error;
    return file;
#else
    return fopen(path, append ? "ab" : "wb");
#endif
}

static int zap_log_rename(const char *from, const char *to) {
#if defined(ZAP_PLATFORM_WINDOWS)
    wchar_t *source = zap_log_wide(from);
    if (!source) return -1;
    wchar_t *dest = zap_log_wide(to);
    if (!dest) { free(source); return -1; }
    int ok = MoveFileExW(source, dest, MOVEFILE_REPLACE_EXISTING);
    DWORD error = ok ? ERROR_SUCCESS : GetLastError();
    free(source);
    free(dest);
    if (ok) return 0;
    errno = error == ERROR_FILE_NOT_FOUND || error == ERROR_PATH_NOT_FOUND ? ENOENT : EACCES;
    return -1;
#else
    return rename(from, to);
#endif
}

static ZapLogHandler *zap_log_make_file(ZapLogText path, ZapLogText mode,
                                        int64_t max_bytes, int64_t backups) {
    if (!path.len || memchr(path.data, 0, path.len) ||
        (!zap_log_equal(mode, ZAP_LOG_TEXT("a")) && !zap_log_equal(mode, ZAP_LOG_TEXT("w"))) ||
        max_bytes < 0 || backups < 0 || backups > INT_MAX) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.FileHandler", "invalid filename, file mode, or rotation limit");
    }
    ZapLogText filename = zap_log_copy(path);
    FILE *file = zap_log_open(filename.data, max_bytes > 0 || *mode.data == 'a');
    if (!file) {
        int error = errno;
        zap_log_free(filename);
        zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "logging.FileHandler", strerror(error));
    }
    ZapLogHandler *handler = zap_log_new_handler(ZAP_LOG_FILE);
    handler->file = file;
    handler->path = filename;
    handler->max_bytes = max_bytes;
    handler->backups = (int)backups;
    return handler;
}

void *zap_logging_file_handler(void *path, void *mode, int64_t max_bytes, int64_t backups) {
    ZapLogHandler *handler = zap_log_make_file(zap_log_text(path), zap_log_text(mode), max_bytes, backups);
    zap_np_lock(&g_log_mu);
    zap_log_register_handler(handler);
    zap_np_unlock(&g_log_mu);
    return handler;
}

static char *zap_log_backup_path(const ZapLogHandler *handler, int index) {
    char *path = malloc(handler->path.len + 16);
    if (!path) { perror("zap: malloc"); abort(); }
    memcpy(path, handler->path.data, handler->path.len);
    snprintf(path + handler->path.len, 16, ".%d", index);
    return path;
}

static int zap_log_rotate(ZapLogHandler *handler, size_t incoming) {
    if (!handler->max_bytes || !handler->backups) return 1;
#if defined(ZAP_PLATFORM_WINDOWS)
    if (_fseeki64(handler->file, 0, SEEK_END) != 0) return 0;
    int64_t position = _ftelli64(handler->file);
#else
    if (fseeko(handler->file, 0, SEEK_END) != 0) return 0;
    off_t position = ftello(handler->file);
#endif
    if (position < 0) return 0;
    if (!position || (position < handler->max_bytes &&
                      incoming < (uint64_t)(handler->max_bytes - position))) return 1;

    fclose(handler->file);
    int ok = 1;
    for (int i = handler->backups; i > 0 && ok; --i) {
        char *dest = zap_log_backup_path(handler, i);
        char *source = i > 1 ? zap_log_backup_path(handler, i - 1) : NULL;
        if (zap_log_rename(source ? source : handler->path.data, dest) != 0 && errno != ENOENT) ok = 0;
        free(source);
        free(dest);
    }
    handler->file = zap_log_open(handler->path.data, 1);
    return ok && handler->file;
}

static int zap_log_handler_write(ZapLogHandler *handler, ZapSB *line) {
    if (handler->kind == ZAP_LOG_STREAM) {
        return zap_log_write(handler->fd, line->p, line->len) == 0;
    }
    if (!handler->file) handler->file = zap_log_open(handler->path.data, 1);
    if (!handler->file || !zap_log_rotate(handler, line->len)) return 0;
    if (!line->len) return 1;
    int ok = fwrite(line->p, 1, line->len, handler->file) == line->len &&
             fflush(handler->file) == 0;
    if (!ok) clearerr(handler->file);
    return ok;
}

static ZapLogHandler *zap_log_find_handler(ZapLogText name) {
    for (ZapLogHandler *h = g_log_handlers; name.len && h; h = h->next) {
        if (!h->closed && zap_log_equal(h->name, name)) return h;
    }
    return NULL;
}

void *zap_logging_handler_by_name(void *name) {
    zap_np_lock(&g_log_mu);
    ZapLogHandler *handler = zap_log_find_handler(zap_log_text(name));
    zap_np_unlock(&g_log_mu);
    return handler;
}

void *zap_logging_handler_names(void) {
    ZapSB names = {0};
    zap_np_lock(&g_log_mu);
    for (ZapLogHandler *h = g_log_handlers; h; h = h->next) {
        if (h->closed || !h->name.len) continue;
        ZapLogText copy = zap_log_copy(h->name);
        zap_sb_add(&names, (const char *)&copy, sizeof copy);
    }
    zap_np_unlock(&g_log_mu);
    void *out = zap_set_new();
    for (size_t i = 0; i < names.len; i += sizeof(ZapLogText)) {
        ZapLogText name;
        memcpy(&name, names.p + i, sizeof name);
        zap_set_add_str(out, zap_str_new(name.data, (int64_t)name.len));
        zap_log_free(name);
    }
    free(names.p);
    return out;
}

void zap_logging_handler_set_level(void *handler_, int64_t level) {
    ZapLogHandler *handler = handler_;
    zap_np_lock(&g_log_mu);
    handler->level = level;
    zap_np_unlock(&g_log_mu);
}

void zap_logging_handler_set_level_name(void *handler_, void *name) {
    ZapLogHandler *handler = handler_;
    zap_np_lock(&g_log_mu);
    int found = zap_log_level_number(zap_log_text(name), &handler->level);
    zap_np_unlock(&g_log_mu);
    if (!found) zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.Handler.setLevel", "unknown level name");
}

static void zap_log_set_text(ZapLogText *dest, ZapLogText value) {
    ZapLogText copy = zap_log_copy(value);
    zap_np_lock(&g_log_mu);
    zap_log_free(*dest);
    *dest = copy;
    zap_np_unlock(&g_log_mu);
}

void zap_logging_handler_set_format(void *handler_, void *format) {
    ZapLogHandler *handler = handler_;
    ZapLogText fmt = zap_log_text(format);
    if (!fmt.len) fmt = ZAP_LOG_TEXT("%(message)s");
    if (!zap_log_format(NULL, fmt, NULL, NULL, (ZapLogMapping){0}, NULL)) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.Handler.setFormat", "invalid logging format");
    }
    ZapLogText copy = zap_log_copy(fmt);
    zap_np_lock(&g_log_mu);
    zap_log_free(handler->format);
    handler->format = copy;
    handler->formatter = NULL;
    zap_np_unlock(&g_log_mu);
}

void zap_logging_handler_set_name(void *handler_, void *name) {
    ZapLogHandler *handler = handler_;
    ZapLogText value = zap_log_text(name);
    ZapLogText copy = zap_log_copy(value);
    zap_np_lock(&g_log_mu);
    ZapLogHandler *old = zap_log_find_handler(value);
    if (old && old != handler) {
        zap_log_free(old->name);
        old->name = (ZapLogText){0};
    }
    zap_log_free(handler->name);
    handler->name = copy;
    zap_np_unlock(&g_log_mu);
}

void zap_logging_handler_set_terminator(void *handler_, void *terminator) {
    ZapLogHandler *handler = handler_;
    zap_log_set_text(&handler->terminator, zap_log_text(terminator));
}

static void *zap_log_handler_text(ZapLogText *value, ZapLogText fallback) {
    zap_np_lock(&g_log_mu);
    ZapLogText text = zap_log_copy(value->data ? *value : fallback);
    zap_np_unlock(&g_log_mu);
    void *result = zap_str_new(text.data, (int64_t)text.len);
    zap_log_free(text);
    return result;
}

void *zap_logging_handler_name(void *handler_) {
    ZapLogHandler *handler = handler_;
    return zap_log_handler_text(&handler->name, ZAP_LOG_TEXT(""));
}

void *zap_logging_handler_terminator(void *handler_) {
    ZapLogHandler *handler = handler_;
    return zap_log_handler_text(&handler->terminator, ZAP_LOG_TEXT("\n"));
}

void zap_logging_handler_flush(void *handler_) {
    ZapLogHandler *handler = handler_;
    zap_np_lock(&g_log_mu);
    if (!handler->closed && handler->kind == ZAP_LOG_STREAM) {
        int error = zap_log_write(handler->fd, NULL, 0);
        if (error) zap_log_write_error();
    } else if (handler->file && fflush(handler->file) != 0) {
        zap_log_write_error();
    }
    zap_np_unlock(&g_log_mu);
}

void zap_logging_handler_close(void *handler_) {
    zap_np_lock(&g_log_mu);
    zap_log_close(handler_);
    zap_np_unlock(&g_log_mu);
}

int64_t zap_logging_handler_closed(void *handler_) {
    ZapLogHandler *handler = handler_;
    zap_np_lock(&g_log_mu);
    int closed = handler->closed;
    zap_np_unlock(&g_log_mu);
    return closed;
}

static void zap_log_add_handler(ZapLogger *logger, ZapLogHandler *handler) {
    ZapLogHandlerLink **link = &logger->handlers;
    for (; *link; link = &(*link)->next) {
        if ((*link)->handler == handler) return;
    }
    *link = malloc(sizeof **link);
    if (!*link) { perror("zap: malloc"); abort(); }
    **link = (ZapLogHandlerLink){handler, NULL};
}

void zap_logging_logger_add_handler(void *logger, void *handler) {
    zap_np_lock(&g_log_mu);
    zap_log_add_handler(zap_log_logger(logger), handler);
    zap_np_unlock(&g_log_mu);
}

void zap_logging_logger_remove_handler(void *logger_, void *handler) {
    zap_np_lock(&g_log_mu);
    ZapLogger *logger = zap_log_logger(logger_);
    for (ZapLogHandlerLink **link = &logger->handlers; *link; link = &(*link)->next) {
        if ((*link)->handler == handler) {
            ZapLogHandlerLink *old = *link;
            *link = old->next;
            if (old != &g_log_legacy_link) free(old);
            break;
        }
    }
    zap_np_unlock(&g_log_mu);
}

int64_t zap_logging_logger_has_handlers(void *logger_) {
    int found = 0;
    zap_np_lock(&g_log_mu);
    for (ZapLogger *logger = zap_log_logger(logger_); logger; logger = logger->parent) {
        if (logger->handlers) { found = 1; break; }
        if (!logger->propagate) break;
    }
    zap_np_unlock(&g_log_mu);
    return found;
}

/* User `@exception` class display names (#2463), keyed by their name-hash type
 * id and registered once at startup from `@__zap_init_globals` (beside the
 * family edges, #1278). The names are copied to malloc'd C strings, so the
 * table holds no GC references. Written only during single-threaded init. */
typedef struct {
    int64_t id;
    char *name;
} ZapExcName;
static ZapExcName *g_exc_names;
static size_t g_exc_name_count, g_exc_name_cap;

void zap_exception_register_name(int64_t id, void *name) {
    for (size_t i = 0; i < g_exc_name_count; i++) {
        if (g_exc_names[i].id == id) return;
    }
    if (g_exc_name_count == g_exc_name_cap) {
        size_t ncap = g_exc_name_cap ? g_exc_name_cap * 2 : 8;
        ZapExcName *n = (ZapExcName *)realloc(g_exc_names, ncap * sizeof(ZapExcName));
        if (!n) return; /* OOM: the class renders under its nearest built-in name */
        g_exc_names = n;
        g_exc_name_cap = ncap;
    }
    ZapLogText copy = zap_log_copy(zap_log_text((const ZapStr *)name));
    g_exc_names[g_exc_name_count].id = id;
    g_exc_names[g_exc_name_count].name = (char *)copy.data;
    g_exc_name_count++;
}

static const char *zap_exception_user_name(int64_t type) {
    for (size_t i = 0; i < g_exc_name_count; i++) {
        if (g_exc_names[i].id == type) return g_exc_names[i].name;
    }
    return NULL;
}

/* The builtin exception IDs are stable across the runtime ABI. */
static const char *zap_log_builtin_exception_name(int64_t type);
static const char *zap_log_exception_name(int64_t type) {
    const char *user = zap_exception_user_name(type);
    return user ? user : zap_log_builtin_exception_name(type);
}

/* The dynamic class name of an exception object (#2463): what `repr(e)` of an
 * exception value prints, whatever static class the value is held as. */
void *zap_exception_type_name(void *exc) {
    const char *name = exc ? zap_log_exception_name(((const ZapException *)exc)->type_id)
                           : "Exception";
    return zap_str_new(name, (int64_t)strlen(name));
}

static const char *zap_log_builtin_exception_name(int64_t type) {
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
        [ZAP_EXC_UNICODE_DECODE_ERROR] = "UnicodeDecodeError",
        [ZAP_EXC_UNSUPPORTED_OPERATION] = "UnsupportedOperation",
        [ZAP_EXC_HTTP_ERROR] = "HTTPError",
        /* #2394: the connection-error subtree + resolver error. */
        [ZAP_EXC_CONNECTION_ERROR] = "ConnectionError",
        [ZAP_EXC_BROKEN_PIPE_ERROR] = "BrokenPipeError",
        [ZAP_EXC_CONNECTION_ABORTED_ERROR] = "ConnectionAbortedError",
        [ZAP_EXC_CONNECTION_REFUSED_ERROR] = "ConnectionRefusedError",
        [ZAP_EXC_CONNECTION_RESET_ERROR] = "ConnectionResetError",
        [ZAP_EXC_GAI_ERROR] = "gaierror",
        [ZAP_EXC_ITIMER_ERROR] = "ItimerError",
        /* #2016: the shutil copy error leaves (displayed bare, like the errno
         * subtree; source spelling is module-qualified `fs.SameFileError`). */
        [ZAP_EXC_SAME_FILE_ERROR] = "SameFileError",
        [ZAP_EXC_SPECIAL_FILE_ERROR] = "SpecialFileError",
        /* #1950: AEAD authentication failure (crypto.InvalidTag ⊂ ValueError). */
        [ZAP_EXC_INVALID_TAG] = "InvalidTag",
        [ZAP_EXC_STATISTICS_ERROR] = "StatisticsError",
        /* #2073: concurrent.futures failure types. */
        [ZAP_EXC_CANCELLED_ERROR] = "CancelledError",
        [ZAP_EXC_INVALID_STATE_ERROR] = "InvalidStateError",
        [ZAP_EXC_BROKEN_EXECUTOR] = "BrokenExecutor",
        [ZAP_EXC_BROKEN_THREAD_POOL] = "BrokenThreadPool",
        [ZAP_EXC_ARGUMENT_ERROR] = "ArgumentError",
        [ZAP_EXC_JSON_DECODE_ERROR] = "JSONDecodeError",
        [ZAP_EXC_UNICODE_ENCODE_ERROR] = "UnicodeEncodeError",
        [ZAP_EXC_XML_PARSE_ERROR] = "ParseError",
        /* #2053: the process (subprocess) failure types. */
        [ZAP_EXC_SUBPROCESS_ERROR] = "SubprocessError",
        [ZAP_EXC_CALLED_PROCESS_ERROR] = "CalledProcessError",
        [ZAP_EXC_TIMEOUT_EXPIRED] = "TimeoutExpired",
        [ZAP_EXC_YAML_ERROR] = "YAMLError",
    };
    return type > 0 && (size_t)type < sizeof names / sizeof *names && names[type]
        ? names[type] : "Exception";
}

void zap_logging_set_utc(int64_t utc) {
    zap_np_lock(&g_log_mu);
    g_log_utc = utc != 0;
    zap_np_unlock(&g_log_mu);
}

static ZapLogFormatter *zap_log_new_formatter(ZapLogText format, ZapLogText datefmt,
                                              ZapLogText style, int64_t utc, const ZapList *fields) {
    if (!format.len) format = ZAP_LOG_TEXT("%(message)s");
    int valid = zap_log_format(NULL, format, NULL, fields, (ZapLogMapping){0}, NULL);
    if (!zap_log_equal(style, ZAP_LOG_TEXT("%")) || !valid ||
        (datefmt.len && memchr(datefmt.data, 0, datefmt.len))) {
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.Formatter", "invalid percent format, datefmt, or style");
    }
    ZapLogFormatter *formatter = malloc(sizeof *formatter);
    if (!formatter) { perror("zap: malloc"); abort(); }
    *formatter = (ZapLogFormatter){zap_log_copy(format), zap_log_copy(datefmt), (int)utc, (valid & 4) != 0, 0};
    return formatter;
}

void *zap_logging_formatter(void *format, void *datefmt, void *style, int64_t utc) {
    return zap_log_new_formatter(zap_log_text(format), zap_log_text(datefmt), zap_log_text(style), utc, NULL);
}

void zap_logging_formatter_set_utc(void *formatter_, int64_t utc) {
    ZapLogFormatter *formatter = formatter_;
    zap_np_lock(&g_log_mu);
    formatter->utc = utc != 0;
    zap_np_unlock(&g_log_mu);
}

void zap_logging_handler_set_formatter(void *handler_, void *formatter) {
    ZapLogHandler *handler = handler_;
    zap_np_lock(&g_log_mu);
    handler->formatter = formatter;
    zap_np_unlock(&g_log_mu);
}

/* Packed records contain no GC pointers. In particular callback code can keep
 * a record after the dispatch ends, without keeping native scratch alive. */
enum { ZAP_LOG_RECORD_FIELDS = 10 };
typedef struct {
    int64_t level, lineno, created, relative_ns, thread;
    size_t lengths[ZAP_LOG_RECORD_FIELDS];
    unsigned present;
    char data[];
} ZapLogSavedRecord;

static int64_t zap_log_relative_ns(void) {
    int64_t now = zap_time_monotonic_ns();
    if (!g_log_started) { g_log_start_ns = now; g_log_started = 1; }
    return now - g_log_start_ns;
}

static void zap_log_pack_record(ZapSB *packed, const ZapLogRecordView *view) {
    ZapLogSavedRecord header = {
        .level = view->level, .lineno = view->lineno, .created = view->created,
        .relative_ns = view->relative_ns, .thread = view->thread,
    };
    ZapLogText fields[ZAP_LOG_RECORD_FIELDS] = {
        view->name, view->message, view->raw, view->pathname, view->function,
        view->arguments, view->exc_text, view->exc_message, view->task_name, view->extras,
    };
    for (size_t i = 0; i < ZAP_LOG_RECORD_FIELDS; ++i) {
        header.lengths[i] = fields[i].len;
        if (fields[i].data) header.present |= 1u << i;
    }
    zap_sb_add(packed, (const char *)&header, offsetof(ZapLogSavedRecord, data));
    for (size_t i = 0; i < ZAP_LOG_RECORD_FIELDS; ++i)
        zap_sb_add(packed, fields[i].data, fields[i].len);
}

static void *zap_log_save_record(const ZapLogRecordView *view) {
    ZapSB packed = {0};
    zap_log_pack_record(&packed, view);
    void *record = zap_buf((int64_t)packed.len);
    memcpy(record, packed.p, packed.len);
    free(packed.p);
    return record;
}

static ZapLogRecordView zap_log_record_view(const ZapLogSavedRecord *record) {
    ZapLogText f[ZAP_LOG_RECORD_FIELDS];
    const char *data = record->data;
    for (size_t i = 0; i < ZAP_LOG_RECORD_FIELDS; ++i) {
        f[i] = (ZapLogText){record->present & (1u << i) ? data : NULL, record->lengths[i]};
        data += record->lengths[i];
    }
    return (ZapLogRecordView){
        .name = f[0], .message = f[1], .raw = f[2], .pathname = f[3], .function = f[4],
        .arguments = f[5], .exc_text = f[6], .exc_message = f[7], .task_name = f[8], .extras = f[9],
        .level = record->level, .lineno = record->lineno, .created = record->created,
        .relative_ns = record->relative_ns, .thread = record->thread,
    };
}

int64_t zap_threading_get_native_id(void);

static ZapLogText zap_log_current_task_name(void) {
    const char *name = zap_log_task_name();
    return (ZapLogText){name, name ? strlen(name) : 0};
}

void *zap_logging_saved_record(void *name, int64_t level, void *message,
                               void *pathname, int64_t line, void *function) {
    ZapLogRecordView view = {
        .name = zap_log_text(name), .message = zap_log_text(message), .raw = zap_log_text(message),
        .pathname = zap_log_text(pathname), .function = zap_log_text(function),
        .level = level, .lineno = line, .created = zap_time_wall_ns(),
        .thread = zap_threading_get_native_id(), .task_name = zap_log_current_task_name(),
    };
    zap_np_lock(&g_log_mu);
    view.relative_ns = zap_log_relative_ns();
    zap_np_unlock(&g_log_mu);
    return zap_log_save_record(&view);
}

void *zap_logging_record_with_message(void *record, void *message) {
    ZapLogRecordView view = zap_log_record_view(record);
    view.message = zap_log_text(message);
    return zap_log_save_record(&view);
}

static void *zap_log_record_text(ZapLogText text) {
    ZapLogText copy = zap_log_copy(text);
    void *result = zap_str_new(copy.data, (int64_t)copy.len);
    zap_log_free(copy);
    return result;
}

void *zap_logging_record_message(void *record) { return zap_log_record_text(zap_log_record_view(record).message); }
void *zap_logging_record_name(void *record) { return zap_log_record_text(zap_log_record_view(record).name); }
int64_t zap_logging_record_level(void *record) { return ((ZapLogSavedRecord *)record)->level; }

void *zap_logging_record_field(void *record, void *name) {
    ZapLogText key = zap_log_text(name);
    int field = zap_log_field(key);
    char scratch[1024], kind;
    ZapLogRecordView view = zap_log_record_view(record);
    ZapLogText data;
    if (field >= 0) {
        zap_np_lock(&g_log_mu);
        data = zap_log_copy(zap_log_field_value(field, &view, NULL, scratch, sizeof scratch));
        zap_np_unlock(&g_log_mu);
    } else {
        ZapLogText value;
        if (!zap_log_find_extra(view.extras, key, &kind, &value)) {
            zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.LogRecord.getField", "unknown logging field");
        }
        data = zap_log_copy(value);
    }
    void *result = zap_str_new(data.data, (int64_t)data.len);
    zap_log_free(data);
    return result;
}

static int zap_log_render_record(ZapSB *out, ZapLogText format, const ZapLogRecordView *record,
                                 ZapLogMapping extra, const ZapLogFormatter *formatter) {
    int fields = zap_log_format(out, format, record, NULL, extra, formatter);
    if (!fields) return 0;
    if (record->exc_text.data && !(fields & 2)) {
        zap_sb_add(out, "\n", 1);
        zap_sb_add(out, record->exc_text.data, record->exc_text.len);
    }
    return 1;
}

void *zap_logging_formatter_render(void *formatter_, void *record_) {
    const ZapLogFormatter *formatter = formatter_;
    ZapLogRecordView record = zap_log_record_view(record_);
    ZapSB out = {0};
    zap_np_lock(&g_log_mu);
    int ok = zap_log_render_record(&out, formatter->format, &record, (ZapLogMapping){0}, formatter);
    zap_np_unlock(&g_log_mu);
    if (!ok) {
        free(out.p);
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.Formatter.format", "invalid record fields");
    }
    void *result = zap_str_new(out.p ? out.p : "", (int64_t)out.len);
    free(out.p);
    return result;
}

int64_t zap_logging_formatter_uses_time(void *formatter_) {
    const ZapLogFormatter *formatter = formatter_;
    return formatter->uses_time;
}

void *zap_logging_formatter_time(void *formatter, void *record_) {
    const ZapLogSavedRecord *record = record_;
    char output[1024];
    zap_np_lock(&g_log_mu);
    ZapLogText time = zap_log_time(record->created, formatter, output, sizeof output);
    zap_np_unlock(&g_log_mu);
    return zap_str_new(time.data, (int64_t)time.len);
}

void *zap_logging_formatter_exception(void *formatter, void *record) {
    (void)formatter; /* Exception layout is shared by all percent formatters. */
    return zap_log_record_text(zap_log_record_view(record).exc_text);
}

void *zap_logging_filter(void *name, void *replacement) {
    ZapLogFilter *filter = malloc(sizeof *filter);
    if (!filter) { perror("zap: malloc"); abort(); }
    *filter = (ZapLogFilter){zap_log_copy(zap_log_text(name)),
                             replacement ? zap_log_copy(zap_log_text(replacement)) : (ZapLogText){0},
                             0, 0};
    return filter;
}

static int zap_log_filter_accept(const ZapLogFilter *filter, ZapLogText name) {
    return !filter->prefix.len || zap_log_equal(filter->prefix, name) ||
           zap_log_descends(name, filter->prefix);
}

int64_t zap_logging_filter_accept(void *filter, void *record) {
    return zap_log_filter_accept(filter, zap_log_record_view(record).name);
}

static void zap_log_change_filter(ZapLogFilterLink **link, void *filter, int add) {
    zap_np_lock(&g_log_mu);
    while (*link && (*link)->filter != filter) link = &(*link)->next;
    if (add && !*link) {
        *link = malloc(sizeof **link);
        if (!*link) { perror("zap: malloc"); abort(); }
        **link = (ZapLogFilterLink){filter, NULL};
    } else if (!add && *link) {
        ZapLogFilterLink *old = *link;
        *link = old->next;
        free(old);
    }
    zap_np_unlock(&g_log_mu);
}

void zap_logging_logger_add_filter(void *logger, void *filter) {
    zap_log_change_filter(&zap_log_logger(logger)->filters, filter, 1);
}
void zap_logging_logger_remove_filter(void *logger, void *filter) {
    zap_log_change_filter(&zap_log_logger(logger)->filters, filter, 0);
}
void zap_logging_handler_add_filter(void *handler, void *filter) {
    zap_log_change_filter(&((ZapLogHandler *)handler)->filters, filter, 1);
}
void zap_logging_handler_remove_filter(void *handler, void *filter) {
    zap_log_change_filter(&((ZapLogHandler *)handler)->filters, filter, 0);
}

static int zap_log_apply_filters(const ZapLogFilterLink *filters, ZapLogRecordView *record) {
    for (; filters; filters = filters->next) {
        const ZapLogFilter *filter = filters->filter;
        if (!zap_log_filter_accept(filter, record->name)) return 0;
        if (filter->replacement.data) record->message = filter->replacement;
    }
    return 1;
}

static void zap_log_clear_root(void) {
    ZapLogHandlerLink *next = g_log_root.handlers;
    g_log_root.handlers = NULL;
    while (next) {
        ZapLogHandlerLink *link = next;
        next = link->next;
        if (link == &g_log_legacy_link) {
            link->next = NULL;
        } else {
            zap_log_close(link->handler);
            free(link);
        }
    }
}

void zap_logging_basic_config(int64_t level_kind, int64_t level, void *level_name,
                               void *format_, void *datefmt_, void *filename_, void *filemode_,
                               int64_t has_stream, int64_t fd, void *handlers_,
                               int64_t force, void *style_) {
    zap_np_lock(&g_log_mu);
    if (g_log_root.handlers && !force) {
        zap_np_unlock(&g_log_mu);
        return;
    }
    ZapLogText format = format_ ? zap_log_text(format_) : ZAP_LOG_TEXT(ZAP_LOG_DEFAULT_FMT);
    if (!format.len) format = ZAP_LOG_TEXT("%(message)s");
    ZapLogText datefmt = zap_log_text(datefmt_);
    ZapLogText mode = filemode_ ? zap_log_text(filemode_) : ZAP_LOG_TEXT("a");
    ZapLogText filename = zap_log_text(filename_);
    const ZapList *handlers = handlers_;
    const char *error = NULL;
    if ((has_stream && filename_) || (handlers && (has_stream || filename_))) {
        error = "stream, filename, and handlers are mutually exclusive";
    } else if (!zap_log_valid_fd(fd)) {
        error = "descriptor is outside the native int range";
    } else if (!zap_log_equal(zap_log_text(style_), ZAP_LOG_TEXT("%")) ||
               !zap_log_format(NULL, format, NULL, NULL, (ZapLogMapping){0}, NULL) ||
               (datefmt.len && memchr(datefmt.data, 0, datefmt.len))) {
        error = "invalid percent format, datefmt, or style";
    } else if (filename_ && ((filename.len && memchr(filename.data, 0, filename.len)) ||
               (!zap_log_equal(mode, ZAP_LOG_TEXT("a")) && !zap_log_equal(mode, ZAP_LOG_TEXT("w"))))) {
        error = "invalid filename or file mode";
    } else if (level_kind == 2 && !zap_log_level_number(zap_log_text(level_name), &level)) {
        error = "unknown level name";
    }
    for (int64_t i = 0; !error && handlers && i < handlers->len; ++i) {
        if (!handlers->data[i]) error = "handlers must contain initialized Handler values";
    }
    if (error) {
        zap_np_unlock(&g_log_mu);
        zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.basicConfig", error);
    }

    /* Open before replacing the root links. Every failure leaves the preceding
     * handlers and level usable, even when force=True. */
    ZapLogHandler *handler = NULL;
    if (filename_) {
        ZapLogText path = zap_log_copy(filename);
        FILE *file = zap_log_open(path.data, *mode.data == 'a');
        if (!file) {
            int err = errno;
            zap_log_free(path);
            zap_np_unlock(&g_log_mu);
            zap_sys_fail_typed(ZAP_EXC_OS_ERROR, "logging.basicConfig", strerror(err));
        }
        handler = zap_log_new_handler(ZAP_LOG_FILE);
        handler->file = file;
        handler->path = path;
    } else if (!handlers) {
        handler = zap_log_new_handler(ZAP_LOG_STREAM);
        handler->fd = (int)fd;
    }
    if (force) zap_log_clear_root();
    if (level_kind) g_log_root.level = level;

    /* A handler with its own formatter keeps that formatter. */
    ZapLogFormatter *formatter = NULL;
    for (int64_t i = 0; handler || (handlers && i < handlers->len); ++i) {
        ZapLogHandler *output = handler ? handler : (ZapLogHandler *)(intptr_t)handlers->data[i];
        if (handler) zap_log_register_handler(handler);
        if (!output->format.data && !output->formatter) {
            if (!formatter) {
                formatter = malloc(sizeof *formatter);
                if (!formatter) { perror("zap: malloc"); abort(); }
                int uses_time = (zap_log_format(NULL, format, NULL, NULL, (ZapLogMapping){0}, NULL) & 4) != 0;
                *formatter = (ZapLogFormatter){zap_log_copy(format), zap_log_copy(datefmt), -1, uses_time, 0};
            }
            output->formatter = formatter;
        }
        zap_log_add_handler(&g_log_root, output);
        handler = NULL;
    }
    zap_np_unlock(&g_log_mu);
}

/* Represent substitution values as they were evaluated, without invoking a
 * second user conversion just to populate the optional args field. */
static void zap_log_display_arg(ZapSB *out, char kind, ZapLogText value) {
    if (kind != 's') {
        zap_sb_add(out, value.data, value.len);
        return;
    }
    zap_sb_addc(out, "'");
    for (size_t i = 0; i < value.len; ++i) {
        char ch = value.data[i];
        switch (ch) {
        case 0: zap_sb_addc(out, "\\x00"); break;
        case '\n': zap_sb_addc(out, "\\n"); break;
        case '\r': zap_sb_addc(out, "\\r"); break;
        case '\t': zap_sb_addc(out, "\\t"); break;
        case '\\': case '\'': zap_sb_addc(out, "\\"); /* fall through */
        default: zap_sb_add(out, &ch, 1); break;
        }
    }
    zap_sb_addc(out, "'");
}

static void zap_log_display_args(ZapSB *out, const ZapList *args, ZapLogMapping mapping) {
    if (mapping.dict && mapping.dict->len) {
        const ZapDict *dict = mapping.dict;
        zap_sb_addc(out, "{");
        int seen = 0;
        for (int64_t slot = 0; slot < dict->cap; ++slot) {
            if (zap_d_tags(dict)[slot] <= ZAP_TAG_TOMB) continue;
            char kind, scratch[64];
            ZapLogText value;
            if (!zap_log_map_value(mapping, slot, &kind, &value, scratch, sizeof scratch)) continue;
            if (seen++) zap_sb_addc(out, ", ");
            zap_log_display_arg(out, 's', zap_log_text((const ZapStr *)(intptr_t)zap_d_keys(dict)[slot]));
            zap_sb_addc(out, ": ");
            zap_log_display_arg(out, kind, value);
        }
        zap_sb_addc(out, "}");
        return;
    }
    if (!args || !args->len) return;
    zap_sb_addc(out, "(");
    for (int64_t i = 0; i < args->len; i += 2) {
        if (i) zap_sb_addc(out, ", ");
        const ZapStr *kind = zap_log_list_item(args, i);
        zap_log_display_arg(out, kind->data[0], zap_log_text(zap_log_list_item(args, i + 1)));
    }
    if (args->len == 2) zap_sb_addc(out, ",");
    zap_sb_addc(out, ")");
}

typedef struct {
    ZapSB message, arguments, exception;
    ZapLogRecordView view;
} ZapLogRecordScratch;

/* Called with the logging mutex, before routing a record or taking a snapshot. */
static int zap_log_prepare_record(ZapLogRecordScratch *scratch, const ZapLogger *logger,
                                  int64_t level, void *msg, void *args, ZapLogMapping mapping,
                                  void *pathname, int64_t lineno, void *function,
                                  const ZapException *exc) {
    ZapLogText raw = zap_log_text(msg);
    if (!zap_log_message(&scratch->message, raw, args, mapping)) {
        zap_log_write_error();
        return 0;
    }
    zap_log_display_args(&scratch->arguments, args, mapping);
    ZapLogText detail = exc ? zap_log_text(exc->message) : (ZapLogText){0};
    if (exc) {
        zap_sb_addc(&scratch->exception, zap_log_exception_name(exc->type_id));
        if (detail.len) {
            zap_sb_addc(&scratch->exception, ": ");
            zap_sb_add(&scratch->exception, detail.data, detail.len);
        }
    }
    scratch->view = (ZapLogRecordView){
        .name = logger->name, .message = {scratch->message.p, scratch->message.len}, .raw = raw,
        .arguments = {scratch->arguments.p, scratch->arguments.len},
        .pathname = zap_log_text(pathname), .function = zap_log_text(function),
        .level = level, .lineno = lineno, .created = zap_time_wall_ns(),
        .relative_ns = zap_log_relative_ns(), .thread = zap_threading_get_native_id(),
        .task_name = zap_log_current_task_name(),
        .exc_text = {scratch->exception.p, scratch->exception.len}, .exc_message = detail,
    };
    return 1;
}

static void zap_log_free_record_scratch(ZapLogRecordScratch *scratch) {
    free(scratch->message.p);
    free(scratch->arguments.p);
    free(scratch->exception.p);
}

static int zap_log_render_line(ZapLogHandler *handler, const ZapLogRecordView *record,
                               ZapLogMapping extra, ZapSB *line) {
    ZapLogText fmt = handler->formatter ? handler->formatter->format
        : handler->format.data ? handler->format : ZAP_LOG_TEXT("%(message)s");
    if (handler == &g_log_legacy) {
        handler->fd = g_log_fd;
        fmt = g_log_fmt.data ? g_log_fmt : ZAP_LOG_TEXT(ZAP_LOG_DEFAULT_FMT);
    }
    if (zap_log_render_record(line, fmt, record, extra, handler->formatter)) return 1;
    zap_log_write_error();
    return 0;
}

static void zap_log_write_line(ZapLogHandler *handler, ZapSB *line) {
    ZapLogText end = handler->terminator.data ? handler->terminator : ZAP_LOG_TEXT("\n");
    zap_sb_add(line, end.data, end.len);
    if (!zap_log_handler_write(handler, line)) zap_log_write_error();
}

static void zap_log_deliver(ZapLogHandler *handler, ZapLogRecordView record, ZapLogMapping extra) {
    if (handler->kind == ZAP_LOG_NULL || handler->kind == ZAP_LOG_CALLBACK || handler->closed ||
        record.level < handler->level || !zap_log_apply_filters(handler->filters, &record)) return;
    ZapSB line = {0};
    if (zap_log_render_line(handler, &record, extra, &line)) zap_log_write_line(handler, &line);
    free(line.p);
}

static void zap_log_deliver_native(ZapLogger *logger, ZapLogRecordView record, ZapLogMapping fields) {
    if (!zap_log_apply_filters(logger->filters, &record)) return;
    int found = 0;
    for (ZapLogger *cursor = logger; cursor; cursor = cursor->parent) {
        for (ZapLogHandlerLink *link = cursor->handlers; link; link = link->next) {
            found = 1;
            zap_log_deliver(link->handler, record, fields);
        }
        if (!cursor->propagate) break;
    }
    if (!found) zap_log_deliver(&g_log_last_resort, record, fields);
}

void zap_logging_logger_record(void *logger_, int64_t level, void *msg, void *args, void *mapping, int64_t mapping_kind,
                        void *extra, int64_t extra_kind, int64_t exc_info, void *exc_,
                        void *pathname, int64_t lineno, void *function) {
    zap_np_lock(&g_log_mu);
    ZapLogger *logger = zap_log_logger(logger_);
    if (!logger_) zap_log_enable_default();
    ZapLogRecordScratch scratch = {0};
    if (zap_log_enabled(logger, level) &&
        zap_log_prepare_record(&scratch, logger, level, msg, args,
            (ZapLogMapping){mapping, (int)mapping_kind}, pathname, lineno,
            function, exc_info ? exc_ : NULL)) {
        zap_log_deliver_native(logger, scratch.view, (ZapLogMapping){extra, (int)extra_kind});
    }
    zap_log_free_record_scratch(&scratch);
    zap_np_unlock(&g_log_mu);
}

void zap_logging_log(int64_t level, void *msg) {
    zap_logging_logger_record(NULL, level, msg, NULL, NULL, 0, NULL, 0, 0, NULL, NULL, 0, NULL);
}
