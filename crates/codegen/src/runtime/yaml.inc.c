/* YAML event adapter. libyaml handles syntax and decoding. The adapter owns the
 * schema, position errors and container limit, and passes a normalized token
 * stream to the existing JsonValue builder. No Zap object layout is used here. */
#if __has_include("../libyaml/zap_libyaml.h")
#include "../libyaml/zap_libyaml.h"
#else
/* Source-tree C contract builds, as opposed to materialized runtime sources. */
#include "../../../../third_party/libyaml/zap_libyaml.h"
#endif

enum { ZAP_YAML_MAX_DEPTH = 128 };

typedef struct {
    char *data;
    size_t len, cap;
    int failed;
} ZapYamlBuffer;

static void zap_yaml_write(ZapYamlBuffer *out, const char *data, size_t len) {
    if (out->failed || !len) return;
    if (len > (size_t)INT64_MAX - out->len || len > SIZE_MAX - out->len) {
        out->failed = 1;
        return;
    }
    size_t needed = out->len + len;
    if (needed > out->cap) {
        size_t cap = out->cap ? out->cap : 128;
        while (cap < needed) {
            if (cap > SIZE_MAX / 2) {
                cap = needed;
                break;
            }
            cap *= 2;
        }
        char *data = (char *)realloc(out->data, cap);
        if (!data) {
            out->failed = 1;
            return;
        }
        out->data = data;
        out->cap = cap;
    }
    memcpy(out->data + out->len, data, len);
    out->len = needed;
}

static void zap_yaml_putc(ZapYamlBuffer *out, char c) {
    zap_yaml_write(out, &c, 1);
}

static void zap_yaml_puts(ZapYamlBuffer *out, const char *s) {
    zap_yaml_write(out, s, strlen(s));
}

static void zap_yaml_json_string(ZapYamlBuffer *out, const unsigned char *p, size_t len) {
    static const char hex[] = "0123456789abcdef";
    zap_yaml_putc(out, '"');
    for (size_t i = 0; i < len; i++) {
        unsigned char c = p[i];
        if (c < 0x20) {
            char escape[] = {'\\', 'u', '0', '0', hex[c >> 4], hex[c & 15]};
            zap_yaml_write(out, escape, sizeof escape);
        } else {
            if (c == '"' || c == '\\') zap_yaml_putc(out, '\\');
            zap_yaml_putc(out, (char)c);
        }
    }
    zap_yaml_putc(out, '"');
}

static int zap_yaml_equal(const unsigned char *p, size_t len, const char *literal) {
    return strlen(literal) == len && memcmp(p, literal, len) == 0;
}

/* Core schema permits exactly these three case variants. */
static int zap_yaml_cases(const unsigned char *p, size_t n,
                          const char *lower, const char *title, const char *upper) {
    return zap_yaml_equal(p, n, lower) || zap_yaml_equal(p, n, title) ||
           zap_yaml_equal(p, n, upper);
}

static int zap_yaml_digit(unsigned char c) {
    return c >= '0' && c <= '9';
}

static int zap_yaml_nondecimal(const unsigned char *p, size_t n) {
    if (n < 3 || p[0] != '0' || (p[1] != 'x' && p[1] != 'o')) return 0;
    for (size_t i = 2; i < n; i++) {
        unsigned char c = p[i];
        if (c >= '0' && c <= (p[1] == 'o' ? '7' : '9')) continue;
        if (p[1] == 'x' && ((c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) continue;
        return 0;
    }
    return 1;
}

static int zap_yaml_decimal(const unsigned char *p, size_t n) {
    size_t i = 0;
    if (i < n && (p[i] == '+' || p[i] == '-')) i++;
    size_t start = i;
    while (i < n && zap_yaml_digit(p[i])) i++;
    size_t digits = i - start;
    if (i < n && p[i] == '.') {
        size_t fraction = ++i;
        while (i < n && zap_yaml_digit(p[i])) i++;
        digits += i - fraction;
    }
    if (!digits) return 0;
    if (i < n && (p[i] == 'e' || p[i] == 'E')) {
        i++;
        if (i < n && (p[i] == '+' || p[i] == '-')) i++;
        size_t exponent = i;
        while (i < n && zap_yaml_digit(p[i])) i++;
        if (i == exponent) return 0;
    }
    return i == n;
}

static void zap_yaml_scalar(ZapYamlBuffer *out, const yaml_event_t *ev, int is_key) {
    const unsigned char *p = ev->data.scalar.value;
    size_t n = ev->data.scalar.length;
    if (is_key || ev->data.scalar.style != YAML_PLAIN_SCALAR_STYLE) {
        zap_yaml_json_string(out, p, n);
    } else if (!n || zap_yaml_equal(p, n, "~") || zap_yaml_cases(p, n, "null", "Null", "NULL")) {
        zap_yaml_puts(out, "null");
    } else if (zap_yaml_cases(p, n, "true", "True", "TRUE")) {
        zap_yaml_puts(out, "true");
    } else if (zap_yaml_cases(p, n, "false", "False", "FALSE")) {
        zap_yaml_puts(out, "false");
    } else if (zap_yaml_cases(p, n, ".nan", ".NaN", ".NAN")) {
        zap_yaml_puts(out, "NaN");
    } else {
        size_t sign = p[0] == '+' || p[0] == '-';
        if (zap_yaml_cases(p + sign, n - sign, ".inf", ".Inf", ".INF")) {
            zap_yaml_puts(out, p[0] == '-' ? "-Infinity" : "Infinity");
        } else if (zap_yaml_nondecimal(p, n) || zap_yaml_decimal(p, n)) {
            if (p[0] == '+') {
                p++;
                n--;
            }
            zap_yaml_write(out, (const char *)p, n);
        } else {
            zap_yaml_json_string(out, p, n);
        }
    }
}

typedef struct {
    const char *problem;
    yaml_mark_t mark;
} ZapYamlProblem;

/* Reader faults use a raw byte offset, whereas parser/scanner marks already
 * contain line and character columns. Reconstruct the mark only on failure. */
static yaml_mark_t zap_yaml_reader_mark(const unsigned char *s, size_t n, size_t offset,
                                        yaml_encoding_t encoding) {
    yaml_mark_t mark = {0};
    size_t i = 0;
    if (n >= 3 && memcmp(s, "\xef\xbb\xbf", 3) == 0) i = 3;
    if (encoding == YAML_UTF16LE_ENCODING || encoding == YAML_UTF16BE_ENCODING) i = 2;
    int after_cr = 0;
    while (i < n && i < offset) {
        unsigned cp;
        size_t width = 1;
        if (encoding == YAML_UTF16LE_ENCODING || encoding == YAML_UTF16BE_ENCODING) {
            if (n - i < 2) break;
            cp = encoding == YAML_UTF16LE_ENCODING
                ? (unsigned)s[i] | ((unsigned)s[i + 1] << 8)
                : ((unsigned)s[i] << 8) | (unsigned)s[i + 1];
            width = cp >= 0xd800 && cp < 0xdc00 ? 4 : 2;
        } else {
            int bytes = zap_utf8_width(s[i]);
            if (bytes <= 0 || (size_t)bytes > n - i) break;
            width = (size_t)bytes;
            cp = (unsigned)zap_utf8_decode(s, (int64_t)i, bytes);
        }
        if (width > offset - i) break;
        if (cp == '\r' || cp == '\n' || cp == 0x85 || cp == 0x2028 || cp == 0x2029) {
            if (cp != '\n' || !after_cr) mark.line++;
            mark.column = 0;
        } else {
            mark.column++;
        }
        after_cr = cp == '\r';
        mark.index++;
        i += width;
    }
    return mark;
}

typedef struct {
    unsigned char mapping;
    unsigned char need_value;
    unsigned char seen;
} ZapYamlFrame;

static const char *zap_yaml_node(ZapYamlBuffer *out, const yaml_event_t *ev,
                                 ZapYamlFrame *frames, size_t *depth) {
    int key = 0;
    if (*depth) {
        ZapYamlFrame *parent = &frames[*depth - 1];
        key = parent->mapping && !parent->need_value;
        if (key && ev->type != YAML_SCALAR_EVENT) return "mapping keys must be scalar";
        if (parent->need_value) {
            zap_yaml_putc(out, ':');
        } else if (parent->seen) {
            zap_yaml_putc(out, ',');
        }
        parent->seen = 1;
        parent->need_value = (unsigned char)key;
    }
    switch (ev->type) {
    case YAML_ALIAS_EVENT:
        return "aliases are unsupported";
    case YAML_SCALAR_EVENT:
        if (ev->data.scalar.anchor) return "anchors are unsupported";
        if (ev->data.scalar.tag) return "explicit tags are unsupported";
        if (key && ev->data.scalar.style == YAML_PLAIN_SCALAR_STYLE) {
            if (!ev->data.scalar.length) return "empty plain mapping keys are unsupported";
            if (zap_yaml_equal(ev->data.scalar.value, ev->data.scalar.length, "<<"))
                return "merge keys are unsupported";
        }
        zap_yaml_scalar(out, ev, key);
        return NULL;
    case YAML_SEQUENCE_START_EVENT:
    case YAML_MAPPING_START_EVENT: {
        int mapping = ev->type == YAML_MAPPING_START_EVENT;
        if (*depth == ZAP_YAML_MAX_DEPTH) return "nesting exceeds 128 containers";
        if (mapping ? ev->data.mapping_start.anchor : ev->data.sequence_start.anchor)
            return "anchors are unsupported";
        if (mapping ? ev->data.mapping_start.tag : ev->data.sequence_start.tag)
            return "explicit tags are unsupported";
        zap_yaml_putc(out, mapping ? '{' : '[');
        frames[(*depth)++] = (ZapYamlFrame){(unsigned char)mapping, 0, 0};
        return NULL;
    }
    default:
        return "expected a YAML node";
    }
}

static ZapYamlProblem zap_yaml_parse(const unsigned char *data, size_t len, int all,
                                    ZapYamlBuffer *out) {
    yaml_parser_t parser;
    ZapYamlProblem error = {0};
    if (!yaml_parser_initialize(&parser)) {
        error.problem = "out of memory";
        return error;
    }
    yaml_parser_set_input_string(&parser, data, len);
    ZapYamlFrame frames[ZAP_YAML_MAX_DEPTH];
    size_t depth = 0;
    int seen_document = 0;
    if (all) zap_yaml_putc(out, '[');
    for (;;) {
        yaml_event_t event;
        if (!yaml_parser_parse(&parser, &event)) {
            error.problem = parser.problem ? parser.problem : "could not parse YAML";
            if (parser.error == YAML_READER_ERROR) {
                error.mark = zap_yaml_reader_mark(data, len, parser.problem_offset, parser.encoding);
            } else {
                error.mark = parser.problem_mark;
                if (parser.eof) {
                    /* libyaml may append an implicit line break internally.
                     * An EOF error belongs at the end of the original source. */
                    yaml_mark_t eof = zap_yaml_reader_mark(data, len, len, parser.encoding);
                    if (error.mark.line > eof.line ||
                        (error.mark.line == eof.line && error.mark.column > eof.column)) {
                        error.mark = eof;
                    }
                }
            }
            break;
        }
        int finished = event.type == YAML_STREAM_END_EVENT;
        error.mark = event.start_mark;
        switch (event.type) {
        case YAML_STREAM_START_EVENT:
        case YAML_STREAM_END_EVENT:
        case YAML_DOCUMENT_END_EVENT:
            break;
        case YAML_DOCUMENT_START_EVENT: {
            const yaml_version_directive_t *version = event.data.document_start.version_directive;
            if (seen_document && !all) {
                error.problem = "expected one YAML document; use load_all for a stream";
            } else if (version && (version->major != 1 || version->minor != 2)) {
                error.problem = "only the YAML 1.2 version directive is supported";
            } else if (event.data.document_start.tag_directives.start !=
                       event.data.document_start.tag_directives.end) {
                error.problem = "tag directives are unsupported";
            } else if (seen_document) {
                zap_yaml_putc(out, ',');
            }
            seen_document = 1;
            break;
        }
        case YAML_SEQUENCE_END_EVENT:
        case YAML_MAPPING_END_EVENT:
            depth--;
            zap_yaml_putc(out, event.type == YAML_SEQUENCE_END_EVENT ? ']' : '}');
            break;
        default:
            error.problem = zap_yaml_node(out, &event, frames, &depth);
            break;
        }
        yaml_event_delete(&event);
        if (out->failed) error.problem = "out of memory";
        if (finished || error.problem) break;
    }
    yaml_parser_delete(&parser);
    if (!error.problem) {
        if (all) zap_yaml_putc(out, ']');
        else if (!seen_document) zap_yaml_puts(out, "null");
        if (out->failed) error.problem = "out of memory";
    }
    return error;
}

typedef struct {
    void *problem;
    int64_t line, column;
} ZapYamlError;

static const int32_t zap_yaml_error_offsets[] = {(int32_t)offsetof(ZapYamlError, problem)};
static const ZapTypeDesc zap_desc_yaml_error = {
    (int64_t)sizeof(ZapYamlError), ZAP_TD_PRECISE, 1, zap_yaml_error_offsets, 0, "YAMLError"
};

void *zap_yaml_error_new(void *problem, int64_t line, int64_t column) {
    void *message = problem;
    if (line > 0 && column > 0) {
        const ZapStr *text = (const ZapStr *)problem;
        char suffix[80];
        size_t n = (size_t)snprintf(suffix, sizeof suffix, " (line %lld, column %lld)",
                                    (long long)line, (long long)column);
        char *display = (char *)zap_buf(text->len + (int64_t)n);
        memcpy(display, text->data, (size_t)text->len);
        memcpy(display + text->len, suffix, n);
        message = zap_str_new(display, text->len + (int64_t)n);
    }
    void *exc = zap_exception_new(ZAP_EXC_YAML_ERROR, message);
    ZapYamlError *payload = (ZapYamlError *)zap_obj(&zap_desc_yaml_error);
    payload->problem = problem;
    payload->line = line;
    payload->column = column;
    zap_exception_set_payload(exc, payload);
    return exc;
}

void *zap_yaml_error_problem(void *exc) {
    return ((ZapYamlError *)zap_exception_payload(exc))->problem;
}
int64_t zap_yaml_error_line(void *exc) { return ((ZapYamlError *)zap_exception_payload(exc))->line; }
int64_t zap_yaml_error_column(void *exc) { return ((ZapYamlError *)zap_exception_payload(exc))->column; }

void *zap_yaml_lex(void *input, int64_t all) {
    const ZapStr *s = (const ZapStr *)input;
    const unsigned char *data = (const unsigned char *)s->data;
    /* JSON-escaped surrogate pairs and raw JSON line-separator characters
     * retain JSON's meaning. The fallback handles YAML's larger grammar. */
    int64_t start = s->len >= 3 && memcmp(data, "\xef\xbb\xbf", 3) == 0 ? 3 : 0;
    if (start < s->len && (data[start] == '{' || data[start] == '[' || data[start] == '"' ||
                           zap_json_is_ws((char)data[start]))) {
        ZapJsonCheck check = {data, s->len, start, NULL};
        if (zap_json_check_value(&check, 0)) {
            zap_json_check_ws(&check);
            if (check.pos == s->len && zap_json_utf8_bad(data, start, s->len) < 0) {
                if (!all) return zap_json_cursor(input, start, s->len, 0, 0);
                ZapYamlBuffer array = {0};
                zap_yaml_putc(&array, '[');
                zap_yaml_write(&array, s->data + start, (size_t)(s->len - start));
                zap_yaml_putc(&array, ']');
                if (array.failed) {
                    free(array.data);
                    const char *msg = "out of memory";
                    zap_raise(zap_yaml_error_new(zap_str_new(msg, (int64_t)strlen(msg)), 1, 1));
                    return NULL;
                }
                int64_t length = (int64_t)array.len;
                void *text = zap_str_new(array.data, length);
                free(array.data);
                return zap_json_cursor(text, 0, length, 0, 0);
            }
        }
    }
    ZapYamlBuffer out = {0};
    ZapYamlProblem error = zap_yaml_parse(data, (size_t)s->len, all != 0, &out);
    if (error.problem) {
        free(out.data);
        void *message = zap_str_new(error.problem, (int64_t)strlen(error.problem));
        zap_raise(zap_yaml_error_new(message, (int64_t)error.mark.line + 1,
                                     (int64_t)error.mark.column + 1));
        return NULL;
    }
    void *text = zap_str_new(out.data, (int64_t)out.len);
    free(out.data);
    return zap_json_cursor(text, 0, (int64_t)out.len, 0, 1);
}

/* YAML double-quoted escapes use scalar code points, including \U for astral
 * characters. JSON's surrogate-pair escapes are not YAML double-quote escapes. */
void *zap_yaml_quote(void *sp, int64_t unicode, int64_t width, int64_t column, int64_t pad) {
    const ZapStr *s = (const ZapStr *)sp;
    const unsigned char *data = (const unsigned char *)s->data;
    if (zap_json_utf8_bad(data, 0, s->len) >= 0) {
        const char message[] = "yaml.dump: invalid UTF-8 string";
        zap_raise(zap_yaml_error_new(zap_str_new(message, sizeof message - 1), 0, 0));
        return NULL;
    }
    ZapYamlBuffer out = {0};
    zap_yaml_putc(&out, '"');
    column++;
    for (int64_t i = 0; i < s->len;) {
        int bytes = zap_utf8_width(data[i]);
        unsigned cp = (unsigned)zap_utf8_decode(data, i, bytes);
        char escape[12];
        const char *token = s->data + i;
        int chars = 1;
        i += bytes;
        if (cp == '"' || cp == '\\' || cp == '\t' || cp == '\r' || cp == '\n') {
            escape[0] = '\\';
            escape[1] = cp == '\t' ? 't' : cp == '\r' ? 'r' : cp == '\n' ? 'n' : (char)cp;
            token = escape;
            bytes = chars = 2;
        } else if (cp < 0x20 || (cp >= 0x7f && cp < 0xa0) ||
                   cp == 0x2028 || cp == 0x2029 || cp == 0xfeff ||
                   cp == 0xfffe || cp == 0xffff || (!unicode && cp >= 0x80)) {
            const char *fmt = cp < 0x100 ? "\\x%02X" : cp < 0x10000 ? "\\u%04X" : "\\U%08X";
            bytes = chars = snprintf(escape, sizeof escape, fmt, cp);
            token = escape;
        }
        /* Use escaped line continuations, which discard the added line break
         * and indentation. A space at the join has to be escaped as data. */
        if (width > 0 && column > pad && column + chars + 1 > width) {
            zap_yaml_puts(&out, "\\\n");
            for (int64_t j = 0; j < pad; j++) zap_yaml_putc(&out, ' ');
            column = pad;
            if (cp == ' ') {
                token = "\\x20";
                bytes = chars = 4;
            }
        }
        zap_yaml_write(&out, token, (size_t)bytes);
        column += chars;
    }
    zap_yaml_putc(&out, '"');
    if (out.failed) {
        free(out.data);
        zap_oom("yaml dump string");
    }
    void *text = zap_str_new(out.data, (int64_t)out.len);
    free(out.data);
    return text;
}

/* Prefix every non-empty line of `s` with `pad` — the indentation step for the
 * `@derive(Yaml)` block encoder when it nests a child struct's `to_yaml`. */
void *zap_yaml_indent(void *sp, void *padp) {
    const ZapStr *s = (const ZapStr *)sp;
    const ZapStr *pad = (const ZapStr *)padp;
    int64_t n = s->len;
    const char *d = s->data;
    /* worst case: a `pad` before every byte, plus a leading pad. */
    int64_t cap = n + (n + 1) * pad->len + 1;
    char *out = (char *)zap_buf(cap > 0 ? cap : 1);
    int64_t o = 0;
    int at_line_start = 1;
    for (int64_t i = 0; i < n; i++) {
        if (at_line_start && d[i] != '\n' && pad->len > 0) {
            memcpy(out + o, pad->data, (size_t)pad->len);
            o += pad->len;
        }
        out[o++] = d[i];
        at_line_start = (d[i] == '\n');
    }
    return zap_str_new(out, o);
}

