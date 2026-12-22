/* zap runtime fragment: json.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * json — JSON tokenizer cursor (ticket #100 / #131, D-0059)
 *
 * A pull lexer over an in-memory str/bytes source. The high-level tree build
 * (json.loads) and serialization (json.dumps) live in Zap prelude functions
 * (see PRELUDE_SRC) that drive this cursor through the internal `json._lex_*`
 * seam primitives — so JSON<->JsonValue construction stays in compiler-emitted
 * code and this C never needs to know the JsonValue struct layout.
 *
 * The cursor is a GC-traced object (#1799): it holds the source ZapStr* in a
 * precisely-traced pointer slot (`src`), so the collector both keeps the source
 * reachable for the cursor's whole lifetime AND rewrites the slot if a moving
 * collection relocates the string. Every lex step re-reads the byte buffer from
 * `src` (never caching a raw interior pointer across a call), and the current
 * STR token is recorded as a byte OFFSET into the source rather than a raw
 * pointer — so no interior pointer into a movable object is ever retained across
 * a safepoint. (The earlier design stored raw `data`/`sdata` pointers in a
 * pointer-free `zap_buf` leaf; under the precise moving Immix collector that
 * cursor could read freed or relocated bytes, and the source could be reclaimed
 * out from under a live scanner — see #1799.)
 * ======================================================================== */
#include <errno.h>
#include <stddef.h> /* offsetof */

enum {
    ZAP_JTOK_END = 0,
    ZAP_JTOK_NULL = 1,
    ZAP_JTOK_TRUE = 2,
    ZAP_JTOK_FALSE = 3,
    ZAP_JTOK_INT = 4,
    ZAP_JTOK_FLOAT = 5,
    ZAP_JTOK_STR = 6,
    ZAP_JTOK_LBRACE = 7,
    ZAP_JTOK_RBRACE = 8,
    ZAP_JTOK_LBRACKET = 9,
    ZAP_JTOK_RBRACKET = 10,
    ZAP_JTOK_COLON = 11,
    ZAP_JTOK_COMMA = 12,
    ZAP_JTOK_ERR = -1
};

typedef struct {
    void *src;         /* source ZapStr* — a precisely-traced slot (offset 0, see
                        * zap_desc_jsonlex): keeps the source reachable and is
                        * rewritten by a moving collection. MUST stay first. */
    int64_t pos;
    int64_t end;       /* exclusive limit of the validated document or prefix */
    int64_t end_chars; /* `end` as a character offset (json.raw_decode) */
    int64_t kind;      /* current token kind (ZAP_JTOK_*) */
    int64_t ival;      /* ZAP_JTOK_INT value */
    int64_t soff;      /* ZAP_JTOK_STR: offset of raw content (inside the quotes)
                        * from the source bytes — NOT a raw pointer, so it stays
                        * valid if the source string is relocated (#1799) */
    int64_t slen;      /* ZAP_JTOK_STR: raw content length */
    int64_t has_esc;   /* ZAP_JTOK_STR: content contains backslash escapes */
    int64_t noff;      /* ZAP_JTOK_INT/FLOAT: offset of the raw number token text
                        * from the source bytes (a byte OFFSET, never a raw
                        * pointer — #1799), so the exact literal can be recovered
                        * for an arbitrary-precision integer or an exact Decimal
                        * (#1806) without the i64/double round-trip losing it. */
    int yaml_numbers; /* private normalized YAML cursor only */
    int64_t nlen;      /* ZAP_JTOK_INT/FLOAT: raw number token length */
} ZapJsonLex;

/* The cursor is a PRECISE GC object with exactly one pointer field, `src`
 * (offset 0). ZAP_TD_PRECISE marks the header in place (the cursor is never
 * moved, so a JsonScanner handle held by user code stays stable), while the
 * tracer forwards the `src` slot — keeping the source ZapStr alive and
 * relocating the slot whenever a moving collection moves the string (#1799). */
static const int32_t zap_json_lex_ptr_offsets[] = {(int32_t)offsetof(ZapJsonLex, src)};
static const ZapTypeDesc zap_desc_jsonlex = {(int64_t)sizeof(ZapJsonLex), ZAP_TD_PRECISE, 1,
                                             zap_json_lex_ptr_offsets, 0, "JsonScanner"};

/* Open a cursor over a str/bytes source (a ZapStr*). */
/* Validate a complete RFC 8259 document before exposing a cursor. The prelude
 * builder relies on these grammar invariants; rejecting here also prevents its
 * truncated-array EOF loop. No allocation or GC safepoint during validation.
 * Duplicate object names retain the existing last-value-wins DOM policy. */
typedef struct {
    const unsigned char *data;
    int64_t len;
    int64_t pos;
    const char *msg;
} ZapJsonCheck;

static int zap_json_invalid(ZapJsonCheck *s, const char *message, int64_t pos) {
    s->msg = message;
    s->pos = pos;
    return 0;
}

static void zap_json_check_ws(ZapJsonCheck *s) {
    while (s->pos < s->len) {
        unsigned char c = s->data[s->pos];
        if (c != ' ' && c != '\t' && c != '\n' && c != '\r') break;
        s->pos++;
    }
}

static int zap_json_hex4(const unsigned char *d, int64_t n, unsigned *out) {
    if (n < 4) return 0;
    unsigned v = 0;
    for (int k = 0; k < 4; k++) {
        unsigned c = d[k];
        unsigned x;
        if (c >= '0' && c <= '9') x = c - '0';
        else if (c >= 'a' && c <= 'f') x = c - 'a' + 10;
        else if (c >= 'A' && c <= 'F') x = c - 'A' + 10;
        else return 0;
        v = (v << 4) | x;
    }
    *out = v;
    return 1;
}

static int zap_json_check_string(ZapJsonCheck *s) {
    if (s->pos >= s->len || s->data[s->pos] != '"') {
        return zap_json_invalid(s, "Expecting property name enclosed in double quotes", s->pos);
    }
    int64_t start = s->pos++;
    while (s->pos < s->len) {
        unsigned c = s->data[s->pos++];
        if (c == '"') return 1;
        if (c < 0x20) return zap_json_invalid(s, "Invalid control character at", s->pos - 1);
        if (c != '\\') continue;
        int64_t escape = s->pos - 1;
        if (s->pos == s->len) return zap_json_invalid(s, "Unterminated string starting at", start);
        c = s->data[s->pos++];
        if (c == '"' || c == '\\' || c == '/' || c == 'b' || c == 'f' ||
            c == 'n' || c == 'r' || c == 't') continue;
        if (c != 'u') return zap_json_invalid(s, "Invalid \\escape", escape);
        unsigned cp;
        if (!zap_json_hex4(s->data + s->pos, s->len - s->pos, &cp)) {
            /* CPython points at the 'u'. */
            return zap_json_invalid(s, "Invalid \\uXXXX escape", escape + 1);
        }
        s->pos += 4;
        if (cp >= 0xDC00 && cp <= 0xDFFF) {
            return zap_json_invalid(s, "Invalid Unicode surrogate", escape);
        }
        if (cp >= 0xD800 && cp <= 0xDBFF) {
            unsigned low;
            if (s->len - s->pos >= 2 && s->data[s->pos] == '\\' &&
                s->data[s->pos + 1] == 'u' &&
                !zap_json_hex4(s->data + s->pos + 2, s->len - s->pos - 2, &low)) {
                return zap_json_invalid(s, "Invalid \\uXXXX escape", s->pos + 1);
            }
            if (s->len - s->pos < 6 || s->data[s->pos] != '\\' ||
                s->data[s->pos + 1] != 'u' ||
                !zap_json_hex4(s->data + s->pos + 2, s->len - s->pos - 2, &low) ||
                low < 0xDC00 || low > 0xDFFF) {
                return zap_json_invalid(s, "Invalid Unicode surrogate", escape);
            }
            s->pos += 6;
        }
    }
    return zap_json_invalid(s, "Unterminated string starting at", start);
}

static int zap_json_check_value(ZapJsonCheck *s, int depth) {
    zap_json_check_ws(s);
    if (s->pos == s->len) return zap_json_invalid(s, "Expecting value", s->pos);
    unsigned c = s->data[s->pos];
    if (c == '"') return zap_json_check_string(s);
    if (c == '{' || c == '[') {
        if (depth == 128) return zap_json_invalid(s, "JSON nesting exceeds 128", s->pos);
        int object = c == '{';
        unsigned close = object ? '}' : ']';
        s->pos++;
        zap_json_check_ws(s);
        if (s->pos < s->len && s->data[s->pos] == close) {
            s->pos++;
            return 1;
        }
        for (;;) {
            if (object) {
                if (!zap_json_check_string(s)) return 0;
                zap_json_check_ws(s);
                if (s->pos == s->len || s->data[s->pos] != ':') {
                    return zap_json_invalid(s, "Expecting ':' delimiter", s->pos);
                }
                s->pos++;
            }
            if (!zap_json_check_value(s, depth + 1)) return 0;
            zap_json_check_ws(s);
            if (s->pos < s->len && s->data[s->pos] == close) {
                s->pos++;
                return 1;
            }
            if (s->pos == s->len || s->data[s->pos] != ',') {
                return zap_json_invalid(s, "Expecting ',' delimiter", s->pos);
            }
            int64_t comma = s->pos++;
            zap_json_check_ws(s);
            /* No empty slot or trailing comma: next iteration requires value/key.
             * CPython 3.13 names a trailing comma and points at it. */
            if (s->pos < s->len && s->data[s->pos] == close) {
                return zap_json_invalid(s, object
                    ? "Illegal trailing comma before end of object"
                    : "Illegal trailing comma before end of array", comma);
            }
        }
    }
    const char *literal = NULL;
    int64_t length = 0;
    if (c == 'n') { literal = "null"; length = 4; }
    if (c == 't') { literal = "true"; length = 4; }
    if (c == 'f') { literal = "false"; length = 5; }
    if (literal) {
        if (s->len - s->pos < length ||
            memcmp(s->data + s->pos, literal, (size_t)length) != 0) {
            return zap_json_invalid(s, "Expecting value", s->pos);
        }
        s->pos += length;
        return 1;
    }
    /* number = -? (0 | [1-9][0-9]*) (.[0-9]+)? ([eE][+-]?[0-9]+)? */
    /* A number that is not followed by its fraction or exponent digits ends
     * before the '.' or 'e', as CPython's number pattern does: the caller then
     * reports the following text ("Extra data", "Expecting ',' delimiter"). */
    int64_t number = s->pos;
    if (c == '-') s->pos++;
    if (s->pos == s->len) return zap_json_invalid(s, "Expecting value", number);
    c = s->data[s->pos];
    if (c == '0') s->pos++;
    else {
        if (c < '1' || c > '9') return zap_json_invalid(s, "Expecting value", number);
        do { s->pos++; }
        while (s->pos < s->len && s->data[s->pos] >= '0' && s->data[s->pos] <= '9');
    }
    if (s->pos + 1 < s->len && s->data[s->pos] == '.' &&
        s->data[s->pos + 1] >= '0' && s->data[s->pos + 1] <= '9') {
        s->pos++;
        while (s->pos < s->len && s->data[s->pos] >= '0' && s->data[s->pos] <= '9') s->pos++;
    }
    if (s->pos < s->len && (s->data[s->pos] == 'e' || s->data[s->pos] == 'E')) {
        int64_t digits = s->pos + 1;
        if (digits < s->len && (s->data[digits] == '+' || s->data[digits] == '-')) digits++;
        if (digits < s->len && s->data[digits] >= '0' && s->data[digits] <= '9') {
            s->pos = digits;
            while (s->pos < s->len && s->data[s->pos] >= '0' && s->data[s->pos] <= '9') s->pos++;
        }
    }
    return 1;
}

typedef struct {
    void *msg;
    void *doc;
    int64_t pos;
    int64_t lineno;
    int64_t colno;
} ZapJsonError;

static const int32_t zap_json_error_offsets[] = {
    (int32_t)offsetof(ZapJsonError, msg), (int32_t)offsetof(ZapJsonError, doc)
};
static const ZapTypeDesc zap_desc_json_error = {
    (int64_t)sizeof(ZapJsonError), ZAP_TD_PRECISE, 2,
    zap_json_error_offsets, 0, "JSONDecodeError"
};

static int zap_json_char_start(unsigned char c) { return (c & 0xc0) != 0x80; }

void *zap_json_error_new(void *msg, void *doc, int64_t pos) {
    ZapStr *text = (ZapStr *)doc;
    int64_t line = 1, col = 1;
    for (int64_t i = 0, count = 0; i < text->len && count < pos; i++) {
        unsigned char c = (unsigned char)text->data[i];
        if (!zap_json_char_start(c)) continue;
        count++;
        if (c == '\n') {
            line++;
            col = 1;
        } else {
            col++;
        }
    }
    ZapStr *message = (ZapStr *)msg;
    char suffix[128];
    int len = snprintf(suffix, sizeof suffix, ": line %lld column %lld (char %lld)",
                       (long long)line, (long long)col, (long long)pos);
    int64_t total = message->len + len;
    char *display = (char *)zap_buf(total);
    memcpy(display, message->data, (size_t)message->len);
    memcpy(display + message->len, suffix, (size_t)len);
    void *exc = zap_exception_new(ZAP_EXC_JSON_DECODE_ERROR, zap_str_new(display, total));
    ZapJsonError *payload = (ZapJsonError *)zap_obj(&zap_desc_json_error);
    payload->msg = msg;
    payload->doc = doc;
    payload->pos = pos;
    payload->lineno = line;
    payload->colno = col;
    zap_exception_set_payload(exc, payload);
    return exc;
}

void *zap_json_error_msg(void *exc) { return ((ZapJsonError *)zap_exception_payload(exc))->msg; }
void *zap_json_error_doc(void *exc) { return ((ZapJsonError *)zap_exception_payload(exc))->doc; }
int64_t zap_json_error_pos(void *exc) { return ((ZapJsonError *)zap_exception_payload(exc))->pos; }
int64_t zap_json_error_lineno(void *exc) { return ((ZapJsonError *)zap_exception_payload(exc))->lineno; }
int64_t zap_json_error_colno(void *exc) { return ((ZapJsonError *)zap_exception_payload(exc))->colno; }

/* Characters in data[from, to): every byte that is not a UTF-8 continuation
 * byte starts one. Eight bytes at a time; a continuation byte has its top two
 * bits equal to 10. */
static int64_t zap_json_count_chars(const unsigned char *data, int64_t from, int64_t to) {
    int64_t count = 0;
    int64_t i = from;
    for (; i + 8 <= to; i += 8) {
        uint64_t w;
        memcpy(&w, data + i, sizeof w);
        uint64_t cont = w & ~(w << 1) & 0x8080808080808080ULL;
        count += 8 - __builtin_popcountll(cont);
    }
    for (; i < to; i++) count += zap_json_char_start(data[i]);
    return count;
}

static int64_t zap_json_char_pos(const unsigned char *data, int64_t offset) {
    return zap_json_count_chars(data, 0, offset);
}

/* The byte offset of character `chars`, or -1 past the end. */
static int64_t zap_json_byte_offset(const unsigned char *data, int64_t len, int64_t chars) {
    int64_t i = 0;
    int64_t seen = 0;
    while (i + 8 <= len) {
        uint64_t w;
        memcpy(&w, data + i, sizeof w);
        uint64_t cont = w & ~(w << 1) & 0x8080808080808080ULL;
        int64_t starts = 8 - __builtin_popcountll(cont);
        if (seen + starts > chars) break;
        seen += starts;
        i += 8;
    }
    for (; i < len; i++) {
        if (zap_json_char_start(data[i])) {
            if (seen == chars) return i;
            seen++;
        }
    }
    return seen == chars ? len : -1;
}

/* The byte offset where the first ill-formed UTF-8 sequence in data[from, to)
 * starts, or -1. Strict like zap_utf8_valid (no overlongs, surrogates or code
 * points above U+10FFFF), but it always reports the sequence's first byte:
 * zap_utf8_valid reports the offending continuation byte instead, which is not
 * the position CPython's decoder names. */
static int64_t zap_json_utf8_bad(const unsigned char *data, int64_t from, int64_t to) {
    int64_t i = from;
    while (i < to) {
        unsigned char c = data[i];
        if (c < 0x80) {
            i++;
            continue;
        }
        int width = (c >= 0xc2 && c <= 0xdf) ? 2 : (c >= 0xe0 && c <= 0xef) ? 3
            : (c >= 0xf0 && c <= 0xf4) ? 4 : 0;
        if (width == 0 || i + width > to) return i;
        unsigned char lo = c == 0xe0 ? 0xa0 : c == 0xf0 ? 0x90 : 0x80;
        unsigned char hi = c == 0xed ? 0x9f : c == 0xf4 ? 0x8f : 0xbf;
        if (data[i + 1] < lo || data[i + 1] > hi) return i;
        for (int k = 2; k < width; k++) {
            if ((data[i + k] & 0xc0) != 0x80) return i;
        }
        i += width;
    }
    return -1;
}

/* CPython's UnicodeDecodeError text for the invalid UTF-8 sequence that
 * starts at byte `bad`: a byte that cannot start a sequence, a sequence cut
 * off by the end of the input, or a byte that cannot continue it. Like
 * CPython, a message covering more than one byte names the byte range of the
 * valid start of the sequence instead of one byte value. */
static void zap_json_raise_utf8(const unsigned char *data, int64_t len, int64_t bad) {
    unsigned char c = data[bad];
    int width = (c >= 0xc2 && c <= 0xdf) ? 2 : (c >= 0xe0 && c <= 0xef) ? 3
        : (c >= 0xf0 && c <= 0xf4) ? 4 : 0;
    const char *reason = "invalid start byte";
    int64_t end = bad + 1;
    if (width > 0) {
        unsigned char lo = c == 0xe0 ? 0xa0 : c == 0xf0 ? 0x90 : 0x80;
        unsigned char hi = c == 0xed ? 0x9f : c == 0xf4 ? 0x8f : 0xbf;
        if (end < len && data[end] >= lo && data[end] <= hi) {
            end++;
            while (end < len && end < bad + width && (data[end] & 0xc0) == 0x80) end++;
        }
        reason = end == len && end < bad + width ? "unexpected end of data"
            : "invalid continuation byte";
    }
    char message[128];
    int n = end - bad > 1
        ? snprintf(message, sizeof message,
                   "'utf-8' codec can't decode bytes in position %lld-%lld: %s",
                   (long long)bad, (long long)(end - 1), reason)
        : snprintf(message, sizeof message,
                   "'utf-8' codec can't decode byte 0x%02x in position %lld: %s",
                   c, (long long)bad, reason);
    zap_panic_typed(ZAP_EXC_UNICODE_DECODE_ERROR, zap_str_new(message, n));
}

static void zap_json_raise_error(void *src, const ZapJsonCheck *s) {
    int64_t pos = zap_json_char_pos(s->data, s->pos);
    void *msg = zap_str_new(s->msg, (int64_t)strlen(s->msg));
    zap_raise(zap_json_error_new(msg, src, pos));
}

static int zap_json_is_ws(char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r';
}

void *zap_json_byte_input(void *src) {
    const ZapStr *z = (const ZapStr *)src;
    return z->len >= 3 && memcmp(z->data, "\xef\xbb\xbf", 3) == 0
        ? zap_str_new(z->data + 3, z->len - 3) : src;
}

/* YAML's event adapter also produces a validated internal token stream. */
static void *zap_json_cursor(void *s, int64_t start, int64_t end, int64_t end_chars,
                             int yaml_numbers) {
    /* zap_obj (unlike the old zap_buf leaf) gives the cursor a traced `src`
     * slot. No safepoint runs inside this C call, so `s` is still the valid
     * source pointer after the allocation; store it, and the collector takes
     * over keeping it live / relocating it from here on. */
    ZapJsonLex *lx = (ZapJsonLex *)zap_obj(&zap_desc_jsonlex);
    lx->src = s;
    lx->pos = start;
    lx->end = end;
    lx->end_chars = end_chars;
    lx->kind = ZAP_JTOK_END;
    lx->ival = 0;
    lx->soff = 0;
    lx->slen = 0;
    lx->has_esc = 0;
    lx->noff = 0;
    lx->nlen = 0;
    lx->yaml_numbers = yaml_numbers;
    return lx;
}

static void *zap_json_open(void *s, int prefix, int64_t idx) {
    ZapStr *z = (ZapStr *)s;
    ZapJsonCheck check = { (const unsigned char *)z->data, z->len, 0, NULL };
    int64_t bad;
    int64_t start = 0;
    if (prefix) {
        /* raw_decode reads only the document at `idx`: validate and count just
         * that span, so a loop over many documents in one string does not
         * rescan the whole string on every call. */
        if (idx < 0) {
            const char *msg = "json.raw_decode: idx must be non-negative";
            zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
        }
        start = zap_json_byte_offset(check.data, check.len, idx);
        if (start < 0) zap_raise(zap_json_error_new(zap_str_new("Expecting value", 15), s, idx));
        check.pos = start;
        if (start < check.len && zap_json_is_ws(z->data[start])) {
            zap_json_invalid(&check, "Expecting value", start);
            zap_json_raise_error(s, &check);
        }
        int ok = zap_json_check_value(&check, 0);
        int64_t stop = ok ? check.pos : check.len;
        bad = zap_json_utf8_bad(check.data, start, stop);
        if (bad >= 0) zap_json_raise_utf8(check.data, check.len, bad);
        if (!ok) zap_json_raise_error(s, &check);
    } else {
        bad = zap_json_utf8_bad(check.data, 0, check.len);
        if (bad >= 0) zap_json_raise_utf8(check.data, check.len, bad);
        if (check.len >= 3 && memcmp(check.data, "\xef\xbb\xbf", 3) == 0) {
            zap_json_invalid(&check, "Unexpected UTF-8 BOM (decode using utf-8-sig)", 0);
            zap_json_raise_error(s, &check);
        }
        if (!zap_json_check_value(&check, 0)) zap_json_raise_error(s, &check);
        zap_json_check_ws(&check);
        if (check.pos != check.len) {
            zap_json_invalid(&check, "Extra data", check.pos);
            zap_json_raise_error(s, &check);
        }
    }
    int64_t chars = prefix ? idx + zap_json_count_chars(check.data, start, check.pos) : 0;
    return zap_json_cursor(s, start, check.pos, chars, 0);
}

void *zap_json_lex_new(void *s) { return zap_json_open(s, 0, 0); }

void *zap_json_lex_prefix(void *s, int64_t idx) { return zap_json_open(s, 1, idx); }

int64_t zap_json_lex_end(void *h) { return ((const ZapJsonLex *)h)->end_chars; }

/* Advance to and classify the next token; returns (and stores) its kind. */
int64_t zap_json_lex_next(void *h) {
    ZapJsonLex *lx = (ZapJsonLex *)h;
    /* Re-read the byte buffer from the traced source each call: a moving
     * collection between calls may have relocated the string, updating lx->src
     * (never a stale raw pointer cached in the cursor) — #1799. */
    ZapStr *z = (ZapStr *)lx->src;
    const char *d = z->data;
    int64_t n = lx->end;
    int64_t i = lx->pos;
    while (i < n && zap_json_is_ws(d[i])) {
        i++;
    }
    if (i >= n) {
        lx->pos = i;
        lx->kind = ZAP_JTOK_END;
        return ZAP_JTOK_END;
    }
    char c = d[i];
    switch (c) {
    case '{': lx->pos = i + 1; lx->kind = ZAP_JTOK_LBRACE; return lx->kind;
    case '}': lx->pos = i + 1; lx->kind = ZAP_JTOK_RBRACE; return lx->kind;
    case '[': lx->pos = i + 1; lx->kind = ZAP_JTOK_LBRACKET; return lx->kind;
    case ']': lx->pos = i + 1; lx->kind = ZAP_JTOK_RBRACKET; return lx->kind;
    case ':': lx->pos = i + 1; lx->kind = ZAP_JTOK_COLON; return lx->kind;
    case ',': lx->pos = i + 1; lx->kind = ZAP_JTOK_COMMA; return lx->kind;
    case '"': {
        int64_t start = i + 1;
        int64_t j = start;
        int64_t esc = 0;
        while (j < n && d[j] != '"') {
            if (d[j] == '\\') {
                esc = 1;
                j += (j + 1 < n) ? 2 : 1;
            } else {
                j++;
            }
        }
        lx->soff = start;
        lx->slen = (j <= n ? j : n) - start;
        lx->has_esc = esc;
        lx->kind = ZAP_JTOK_STR;
        lx->pos = (j < n) ? j + 1 : n; /* consume the closing quote */
        return lx->kind;
    }
    default:
        break;
    }
    if (c == 'n' && i + 4 <= n && memcmp(d + i, "null", 4) == 0) {
        lx->pos = i + 4;
        lx->kind = ZAP_JTOK_NULL;
        return lx->kind;
    }
    if (c == 't' && i + 4 <= n && memcmp(d + i, "true", 4) == 0) {
        lx->pos = i + 4;
        lx->kind = ZAP_JTOK_TRUE;
        return lx->kind;
    }
    if (c == 'f' && i + 5 <= n && memcmp(d + i, "false", 5) == 0) {
        lx->pos = i + 5;
        lx->kind = ZAP_JTOK_FALSE;
        return lx->kind;
    }
    if (lx->yaml_numbers) {
        int64_t special = c == 'N' ? 3 : c == 'I' ? 8 :
                          c == '-' && i + 1 < n && d[i + 1] == 'I' ? 9 : 0;
        if (special) {
            lx->noff = i;
            lx->nlen = special;
            lx->pos = i + special;
            lx->kind = ZAP_JTOK_FLOAT;
            return lx->kind;
        }
        if (c == '0' && i + 1 < n && (d[i + 1] == 'o' || d[i + 1] == 'x')) {
            int64_t start = i;
            i += 2;
            while (i < n && ((d[i] >= '0' && d[i] <= '9') ||
                   (d[i] >= 'A' && d[i] <= 'F') || (d[i] >= 'a' && d[i] <= 'f'))) i++;
            lx->noff = start;
            lx->nlen = i - start;
            lx->pos = i;
            lx->kind = ZAP_JTOK_INT;
            return lx->kind;
        }
    }
    if (c == '-' || (c >= '0' && c <= '9') || (lx->yaml_numbers && c == '.')) {
        int64_t start = i;
        int is_float = 0;
        if (d[i] == '-') {
            i++;
        }
        while (i < n && d[i] >= '0' && d[i] <= '9') {
            i++;
        }
        if (i < n && d[i] == '.') {
            is_float = 1;
            i++;
            while (i < n && d[i] >= '0' && d[i] <= '9') {
                i++;
            }
        }
        if (i < n && (d[i] == 'e' || d[i] == 'E')) {
            is_float = 1;
            i++;
            if (i < n && (d[i] == '+' || d[i] == '-')) {
                i++;
            }
            while (i < n && d[i] >= '0' && d[i] <= '9') {
                i++;
            }
        }
        int64_t tlen = i - start;
        /* Record the raw literal span so the DOM builder can recover the exact
         * text: an integer of ANY magnitude via `bigint(text)` and an exact
         * fraction via `Decimal(text)` (#1806). A byte offset, not a pointer, so
         * it survives a moving collection (#1799). */
        lx->noff = start;
        lx->nlen = tlen;
        if (!is_float) {
            /* The fast path is only meaningful for signed 64-bit literals.
             * For anything longer, the exact caller uses the raw span. */
            char buf[21];
            lx->ival = 0;
            if (tlen < (int64_t)sizeof buf) {
                memcpy(buf, d + start, (size_t)tlen);
                buf[tlen] = 0;
                errno = 0;
                long long v = strtoll(buf, NULL, 10);
                if (errno == 0) lx->ival = (int64_t)v;
            }
        }
        lx->kind = is_float ? ZAP_JTOK_FLOAT : ZAP_JTOK_INT;
        lx->pos = i;
        return lx->kind;
    }
    lx->pos = i + 1;
    lx->kind = ZAP_JTOK_ERR;
    return lx->kind;
}

int64_t zap_json_lex_int(void *h) { return ((ZapJsonLex *)h)->ival; }
double zap_json_lex_float(void *h) {
    ZapJsonLex *lx = (ZapJsonLex *)h;
    const char *s = ((ZapStr *)lx->src)->data + lx->noff;
    const size_t len = (size_t)lx->nlen;
    char small[80];
    char *text = small;
    if (len >= sizeof small) {
        text = (char *)malloc(len + 1);
        if (!text) zap_oom("JSON number");
    }
    memcpy(text, s, len);
    text[len] = 0;
    double result = strtod(text, NULL);
    if (text != small) free(text);
    return result;
}

/* The raw text of the current number token (#1806), resolved from the traced
 * source + recorded offset exactly like `_lex_str` (so a relocation between
 * `_lex_next` and here is seen via the updated `src`, never a dangling interior
 * pointer — #1799). The builder feeds this to `bigint(text)` for an exact
 * integer of any size, or to `Decimal(text)` for an exact fraction. The token
 * was validated by `zap_json_open`, so it is a well-formed JSON
 * number. */
void *zap_json_lex_num(void *h) {
    ZapJsonLex *lx = (ZapJsonLex *)h;
    const char *s = ((ZapStr *)lx->src)->data + lx->noff;
    return zap_str_new(s, lx->nlen);
}

/* Build a ZapStr from the current STR token, decoding escapes if present.
 * Escapes never expand: a 6-byte `\uXXXX` decodes to at most 3 UTF-8 bytes, and
 * a 12-byte surrogate pair `\uXXXX\uXXXX` decodes to a 4-byte astral scalar. So
 * the decoded length never exceeds the escaped source length, and the raw token
 * length is a safe output capacity. */
void *zap_json_lex_str(void *h) {
    ZapJsonLex *lx = (ZapJsonLex *)h;
    /* Resolve the STR token's bytes from the traced source + recorded offset, so
     * a relocation of the source between _lex_next and _lex_str is observed via
     * the updated lx->src rather than a dangling interior pointer (#1799). */
    const char *s = ((ZapStr *)lx->src)->data + lx->soff;
    int64_t n = lx->slen;
    if (!lx->has_esc) {
        return zap_str_new(s, n);
    }
    char *out = (char *)zap_buf(n > 0 ? n : 1);
    int64_t o = 0;
    for (int64_t i = 0; i < n; i++) {
        char c = s[i];
        if (c == '\\' && i + 1 < n) {
            char e = s[++i];
            switch (e) {
            case 'n': out[o++] = '\n'; break;
            case 't': out[o++] = '\t'; break;
            case 'r': out[o++] = '\r'; break;
            case 'b': out[o++] = '\b'; break;
            case 'f': out[o++] = '\f'; break;
            case '/': out[o++] = '/'; break;
            case '\\': out[o++] = '\\'; break;
            case '"': out[o++] = '"'; break;
            case 'u': {
                if (i + 4 < n) {
                    unsigned int cp = 0;
                    for (int k = 0; k < 4; k++) {
                        char hx = s[i + 1 + k];
                        cp <<= 4;
                        if (hx >= '0' && hx <= '9') {
                            cp |= (unsigned)(hx - '0');
                        } else if (hx >= 'a' && hx <= 'f') {
                            cp |= (unsigned)(hx - 'a' + 10);
                        } else if (hx >= 'A' && hx <= 'F') {
                            cp |= (unsigned)(hx - 'A' + 10);
                        }
                    }
                    i += 4;
                    if (cp >= 0xD800 && cp <= 0xDBFF && i + 6 < n) {
                        unsigned int low;
                        if (s[i + 1] == '\\' && s[i + 2] == 'u' &&
                            zap_json_hex4((const unsigned char *)s + i + 3, n - i - 3, &low) &&
                            low >= 0xDC00 && low <= 0xDFFF) {
                            cp = 0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
                            i += 6;
                        }
                    }
                    if (cp >= 0xD800 && cp <= 0xDFFF) {
                        /* A lone surrogate would encode as invalid WTF-8. The
                         * pre-validator (zap_json_open) pairs every high
                         * surrogate and rejects lone surrogates, so this is
                         * unreachable for a validated document; raise a catchable
                         * error rather than emit malformed UTF-8 if the cursor is
                         * ever reached without that guarantee. */
                        zap_panic(zap_str_new("invalid JSON surrogate escape", 29));
                    }
                    o += zap_utf8_encode((int32_t)cp, out + o);
                }
                break;
            }
            default: out[o++] = e; break;
            }
        } else {
            out[o++] = c;
        }
    }
    return zap_str_new(out, o);
}

/* --- json.dumps helpers (ticket #100 / #131) ---------------------------------
 * The serializer (`__json_dumps`) is a Zap prelude walker that emits each
 * fragment into a list[str] and joins once; these C helpers cover the pieces
 * Zap lacks a direct surface for: enumerating an object's keys, JSON string
 * escaping, and the final concatenation. Object key order is unspecified (hash
 * order), matching D-0059. */

/* Collect a dict's keys (str/ptr keys) into a fresh list, for `for k in keys`. */
void *zap_dict_keys(void *dp) {
    ZapDict *d = (ZapDict *)dp;
    void *out = zap_list_new();
    uint8_t *tags = zap_d_tags(d);
    int64_t *keys = zap_d_keys(d);
    for (int64_t i = 0; i < d->cap; i++) {
        if (tags[i] >= 2) { /* full slot */
            zap_list_push_ptr(out, (void *)(intptr_t)keys[i]);
        }
    }
    return out;
}

static int zap_json_hex_escape(char *out, unsigned value) {
    static const char hex[] = "0123456789abcdef";
    out[0] = '\\';
    out[1] = 'u';
    for (int i = 5; i >= 2; i--) {
        out[i] = hex[value & 0xf];
        value >>= 4;
    }
    return 6;
}

/* JSON-escape a string and wrap it in double quotes (RFC 8259 §7). */
void *zap_json_escape_fmt(void *sp, int64_t ascii) {
    ZapStr *s = (ZapStr *)sp;
    int64_t n = s->len;
    const char *in = s->data;
    /* worst case per byte: \u00XX (6); plus the two surrounding quotes. */
    char *out = (char *)zap_buf(n * 6 + 2);
    int64_t o = 0;
    out[o++] = '"';
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)in[i];
        switch (c) {
        case '"': out[o++] = '\\'; out[o++] = '"'; break;
        case '\\': out[o++] = '\\'; out[o++] = '\\'; break;
        case '\n': out[o++] = '\\'; out[o++] = 'n'; break;
        case '\t': out[o++] = '\\'; out[o++] = 't'; break;
        case '\r': out[o++] = '\\'; out[o++] = 'r'; break;
        case '\b': out[o++] = '\\'; out[o++] = 'b'; break;
        case '\f': out[o++] = '\\'; out[o++] = 'f'; break;
        default:
            if (c < 0x20 || (ascii && c >= 0x7f)) {
                unsigned cp = c;
                if (c >= 0x80) {
                    int w = zap_utf8_width(c);
                    if (w <= n - i) {
                        cp = (unsigned)zap_utf8_decode((const unsigned char *)in, i, w);
                        i += w - 1;
                    }
                }
                if (cp > 0xffff) {
                    cp -= 0x10000;
                    o += zap_json_hex_escape(out + o, 0xd800 + (cp >> 10));
                    cp = 0xdc00 + (cp & 0x3ff);
                }
                o += zap_json_hex_escape(out + o, cp);
            } else {
                out[o++] = (char)c;
            }
        }
    }
    out[o++] = '"';
    return zap_str_new(out, o);
}

void *zap_json_escape(void *sp) { return zap_json_escape_fmt(sp, 0); }

/* Python-style `repr` of a string (#274, D-0124). Single-quoted by default;
 * double-quoted only when the string contains a single quote but no double quote
 * (CPython's quote-selection rule). The active quote and backslash are escaped,
 * `\n`/`\r`/`\t` use their short forms, other C0 controls and DEL use `\xNN`, and
 * bytes >= 0x80 (UTF-8 continuation/lead bytes) pass through so printable Unicode
 * shows as itself. Used when a string appears as a struct field, container
 * element, or tuple element (where Python shows repr), NOT at the top level of
 * print()/str(). (Documented v1 simplification vs. CPython: non-printable
 * non-ASCII codepoints are not escaped — the bytes pass through.) */
void *zap_str_repr(void *sp) {
    ZapStr *s = (ZapStr *)sp;
    int64_t n = s->len;
    const char *in = s->data;
    int has_single = 0, has_double = 0;
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)in[i];
        if (c == '\'') has_single = 1;
        else if (c == '"') has_double = 1;
    }
    char q = (has_single && !has_double) ? '"' : '\'';
    /* worst case per byte: \xNN (4); plus the two surrounding quotes. */
    char *out = (char *)zap_buf(n * 4 + 2);
    int64_t o = 0;
    static const char hex[] = "0123456789abcdef";
    out[o++] = q;
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)in[i];
        if (c == (unsigned char)q || c == '\\') {
            out[o++] = '\\';
            out[o++] = (char)c;
        } else if (c == '\n') {
            out[o++] = '\\';
            out[o++] = 'n';
        } else if (c == '\r') {
            out[o++] = '\\';
            out[o++] = 'r';
        } else if (c == '\t') {
            out[o++] = '\\';
            out[o++] = 't';
        } else if (c < 0x20 || c == 0x7f) {
            out[o++] = '\\';
            out[o++] = 'x';
            out[o++] = hex[(c >> 4) & 0xF];
            out[o++] = hex[c & 0xF];
        } else {
            out[o++] = (char)c;
        }
    }
    out[o++] = q;
    return zap_str_new(out, o);
}

/* Python-style `repr` of a bytes value (#274, D-0124): the `b'…'` form. Same
 * quote-selection as a string; printable ASCII (0x20..0x7e) passes through
 * except the active quote and backslash; `\t`/`\n`/`\r` use short escapes; every
 * other byte (including all >= 0x80) uses `\xNN` — matching CPython's `bytes`
 * repr, which never passes high bytes through. `bytes` shares the `ZapStr`
 * {len,data} layout. */
void *zap_bytes_repr(void *bp) {
    ZapStr *s = (ZapStr *)bp;
    int64_t n = s->len;
    const char *in = s->data;
    int has_single = 0, has_double = 0;
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)in[i];
        if (c == '\'') has_single = 1;
        else if (c == '"') has_double = 1;
    }
    char q = (has_single && !has_double) ? '"' : '\'';
    /* worst case per byte: \xNN (4); plus the `b` prefix and two quotes. */
    char *out = (char *)zap_buf(n * 4 + 3);
    int64_t o = 0;
    static const char hex[] = "0123456789abcdef";
    out[o++] = 'b';
    out[o++] = q;
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)in[i];
        if (c == (unsigned char)q || c == '\\') {
            out[o++] = '\\';
            out[o++] = (char)c;
        } else if (c == '\t') {
            out[o++] = '\\';
            out[o++] = 't';
        } else if (c == '\n') {
            out[o++] = '\\';
            out[o++] = 'n';
        } else if (c == '\r') {
            out[o++] = '\\';
            out[o++] = 'r';
        } else if (c >= 0x20 && c <= 0x7e) {
            out[o++] = (char)c;
        } else {
            out[o++] = '\\';
            out[o++] = 'x';
            out[o++] = hex[(c >> 4) & 0xF];
            out[o++] = hex[c & 0xF];
        }
    }
    out[o++] = q;
    return zap_str_new(out, o);
}

/* Concatenate every ZapStr* element of a list into one string. */
void *zap_json_join(void *lp) {
    ZapList *l = (ZapList *)lp;
    int64_t total = 0;
    for (int64_t i = 0; i < l->len; i++) {
        ZapStr *part = (ZapStr *)zap_list_get_ptr(lp, i);
        total += part->len;
    }
    char *out = (char *)zap_buf(total > 0 ? total : 1);
    int64_t o = 0;
    for (int64_t i = 0; i < l->len; i++) {
        ZapStr *part = (ZapStr *)zap_list_get_ptr(lp, i);
        if (part->len > 0) {
            memcpy(out + o, part->data, (size_t)part->len);
            o += part->len;
        }
    }
    return zap_str_new(out, o);
}

