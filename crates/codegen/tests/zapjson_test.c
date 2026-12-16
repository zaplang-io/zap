/* zapjson_test.c — standalone unit test for the `json` runtime tokenizer
 * (zaplang-io/zap#1806). Compiles `runtime/json.inc.c` in isolation (plain `cc`,
 * no LLVM, so it runs on the laptop CI that cannot build the Immix codegen)
 * under ASan+UBSan, and nails down the number-token behaviour the #1806 DOM fix
 * depends on:
 *   - an INTEGER literal of ANY magnitude classifies as an INT token (never the
 *     silent widen-to-FLOAT of D-0059) — int64 min/max, one beyond each side,
 *     uint64 max, and arbitrary-precision values;
 *   - `zap_json_lex_num` recovers the EXACT literal text (offset-based, so the
 *     DOM builder can feed `bigint(text)` / `Decimal(text)`);
 *   - a fraction/exponent literal classifies as FLOAT, and its raw text is
 *     recoverable for the exact-Decimal path;
 *   - `zap_json_lex_new` rejects non-RFC-8259 input (NaN / Infinity / a leading
 *     zero) via a catchable panic.
 * A `zap_panic` stub records the raise and longjmps, so a reject is caught.
 * Exits 0 on success, non-zero on any failure.
 *
 *   cc crates/codegen/tests/zapjson_test.c -o t && ./t
 */
#include <errno.h>
#include <math.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* This harness stubs GC allocation (`zap_obj` / `zap_buf` / `zap_str_new`) with
 * malloc/calloc and never runs a collector, so the lexer objects and token
 * strings it allocates stay reachable only until exit — not leaks in the real
 * GC-managed runtime, but LeakSanitizer (on by default alongside ASan on Linux;
 * absent on macOS) would report them. Turn leak detection off so this stays a
 * tokenizer-correctness + out-of-bounds/UB gate; ASan's bounds/UB checks (the
 * reason for the harness) remain on. `__asan_default_options` is the weak hook
 * ASan reads at startup. */
const char *__asan_default_options(void) { return "detect_leaks=0"; }

/* --- the runtime shapes / symbols the fragment relies on (match zaprt.c) ----
 * The json fragment reads only `ZapStr::{len,data}`, so a minimal {len, data[]}
 * layout is faithful for this TU. */
typedef struct {
    int64_t len;
    char data[];
} ZapStr;

typedef struct {
    int64_t size;
    int32_t td_kind;
    int32_t nptrs;
    const int32_t *offsets;
    int32_t extra;
    const char *name;
} ZapTypeDesc;
enum { ZAP_TD_PRECISE = 1 };

/* Minimal dict/list shapes: the fragment's `dumps` helpers (`zap_dict_keys` /
 * `zap_json_join`) are compiled in this TU but never called by these tests; the
 * fields/symbols below are only what those definitions reference so the unit
 * links. */
typedef struct {
    int64_t cap;
} ZapDict;
typedef struct {
    int64_t len;
} ZapList;

void *zap_str_new(const char *data, int64_t len) {
    ZapStr *z = (ZapStr *)malloc(sizeof(ZapStr) + (size_t)len + 1);
    if (!z) abort();
    z->len = len;
    if (len > 0) memcpy(z->data, data, (size_t)len);
    z->data[len] = 0;
    return z;
}
void *zap_buf(int64_t n) { return calloc(1, (size_t)(n > 0 ? n : 1)); }
void *zap_obj(const ZapTypeDesc *d) { return calloc(1, (size_t)d->size); }

/* A raise is caught by the active try-frame; otherwise it aborts. */
static jmp_buf jx_jmp;
static int jx_in_try = 0;
static int jx_raised = 0;
void zap_panic(void *exc) {
    (void)exc;
    jx_raised = 1;
    if (jx_in_try) longjmp(jx_jmp, 1);
    fprintf(stderr, "FATAL: uncaught zap_panic\n");
    abort();
}
static int64_t panic_type = -1;
static char panic_text[256];
void zap_panic_typed(int64_t type_id, void *message) {
    const ZapStr *text = (const ZapStr *)message;
    panic_type = type_id;
    snprintf(panic_text, sizeof panic_text, "%.*s", (int)text->len, text->data);
    zap_panic(message);
}

/* Strict UTF-8 check with the runtime's contract (bytes.inc.c): returns 0 and
 * sets *bad to the start of the first ill-formed sequence. */
int zap_utf8_valid(const unsigned char *d, int64_t n, int64_t *bad) {
    int64_t i = 0;
    while (i < n) {
        unsigned char c = d[i];
        int w = c < 0x80 ? 1 : (c >= 0xc2 && c <= 0xdf) ? 2
            : (c >= 0xe0 && c <= 0xef) ? 3 : (c >= 0xf0 && c <= 0xf4) ? 4 : 0;
        if (w == 0 || i + w > n) break;
        unsigned char lo = c == 0xe0 ? 0xa0 : c == 0xf0 ? 0x90 : 0x80;
        unsigned char hi = c == 0xed ? 0x9f : c == 0xf4 ? 0x8f : 0xbf;
        int ok = 1;
        for (int k = 1; k < w && ok; k++) {
            unsigned char cc = d[i + k];
            ok = k == 1 ? (cc >= lo && cc <= hi) : (cc & 0xc0) == 0x80;
        }
        if (!ok) break;
        i += w;
    }
    if (i == n) return 1;
    if (bad) *bad = i;
    return 0;
}
int zap_utf8_encode(int32_t cp, char *out) {
    (void)cp;
    (void)out;
    return 0;
}

/* dumps-helper link stubs (never called here). */
uint8_t *zap_d_tags(void *d) {
    (void)d;
    return NULL;
}
int64_t *zap_d_keys(void *d) {
    (void)d;
    return NULL;
}
void *zap_list_new(void) { return NULL; }
void zap_list_push_ptr(void *l, void *v) {
    (void)l;
    (void)v;
}
void *zap_list_get_ptr(void *l, int64_t i) {
    (void)l;
    (void)i;
    return NULL;
}

_Noreturn static void zap_oom(const char *detail) {
    fprintf(stderr, "out of memory: %s\n", detail);
    abort();
}

enum { ZAP_EXC_VALUE_ERROR = 3, ZAP_EXC_UNICODE_DECODE_ERROR = 51, ZAP_EXC_JSON_DECODE_ERROR = 58 };
typedef struct {
    int64_t type_id;
    void *message;
    void *payload;
} TestException;

static TestException *caught;
void *zap_exception_new(int64_t type_id, void *message) {
    TestException *e = calloc(1, sizeof *e);
    e->type_id = type_id;
    e->message = message;
    return e;
}
void zap_exception_set_payload(void *exc, void *payload) {
    ((TestException *)exc)->payload = payload;
}
void *zap_exception_payload(void *exc) { return ((TestException *)exc)->payload; }
void zap_raise(void *exc) {
    caught = exc;
    zap_panic(exc);
}
static void *zap_utf8_decode_replace(const unsigned char *data, int64_t n) {
    return zap_str_new((const char *)data, n);
}

static int zap_utf8_width(unsigned char c) {
    if (c < 0x80) return 1;
    if (c < 0xe0) return 2;
    if (c < 0xf0) return 3;
    return 4;
}
static int32_t zap_utf8_decode(const unsigned char *d, int64_t off, int w) {
    int32_t cp = d[off] & (0x7f >> w);
    for (int j = 1; j < w; j++) cp = (cp << 6) | (d[off + j] & 0x3f);
    return cp;
}

#include "../src/runtime/json.inc.c"

/* --- token kinds (mirror the enum in the fragment) --- */
enum { TOK_INT = 4, TOK_FLOAT = 5 };

static int failures = 0;
#define CHECK(cond, msg)                                                        \
    do {                                                                        \
        if (!(cond)) {                                                          \
            printf("FAIL: %s\n", (msg));                                        \
            failures++;                                                         \
        }                                                                       \
    } while (0)

/* Lex the first token of `doc`. Returns 1 if the document validated (cursor
 * opened), 0 if it was rejected. On success writes the token kind, the raw
 * number text, and the fast-path i64 value. */
static int lex_first(const char *doc, int64_t *kind, char *numtext, size_t cap,
                     int64_t *ival) {
    if (setjmp(jx_jmp)) {
        jx_in_try = 0;
        return 0;
    }
    jx_raised = 0;
    jx_in_try = 1;
    void *h = zap_json_lex_new(zap_str_new(doc, (int64_t)strlen(doc)));
    jx_in_try = 0;
    *kind = zap_json_lex_next(h);
    numtext[0] = 0;
    if (*kind == TOK_INT || *kind == TOK_FLOAT) {
        ZapStr *t = (ZapStr *)zap_json_lex_num(h);
        size_t n = (size_t)t->len < cap - 1 ? (size_t)t->len : cap - 1;
        memcpy(numtext, t->data, n);
        numtext[n] = 0;
    }
    *ival = zap_json_lex_int(h);
    return 1;
}

/* An integer literal must be an INT token (never widened) whose raw text is
 * recovered exactly — the heart of the #1806 fix. */
static void expect_int(const char *doc) {
    int64_t kind = 0, ival = 0;
    char num[128];
    char msg[256];
    int ok = lex_first(doc, &kind, num, sizeof num, &ival);
    snprintf(msg, sizeof msg, "integer %s should validate", doc);
    CHECK(ok, msg);
    snprintf(msg, sizeof msg, "integer %s should be an INT token (kind=%lld)", doc,
             (long long)kind);
    CHECK(kind == TOK_INT, msg);
    snprintf(msg, sizeof msg, "integer %s raw text should round-trip (got \"%s\")",
             doc, num);
    CHECK(strcmp(num, doc) == 0, msg);
}

static void expect_float(const char *doc) {
    int64_t kind = 0, ival = 0;
    char num[128];
    char msg[256];
    int ok = lex_first(doc, &kind, num, sizeof num, &ival);
    snprintf(msg, sizeof msg, "fraction %s should validate", doc);
    CHECK(ok, msg);
    snprintf(msg, sizeof msg, "fraction %s should be a FLOAT token (kind=%lld)",
             doc, (long long)kind);
    CHECK(kind == TOK_FLOAT, msg);
    snprintf(msg, sizeof msg, "fraction %s raw text should round-trip (got \"%s\")",
             doc, num);
    CHECK(strcmp(num, doc) == 0, msg);
}

/* The fraction is tiny without its exponent. Put the exponent across the
 * former stack-buffer boundary, then repeat with a much larger mantissa. */
static void check_long_float(size_t len, int negative, int nested) {
    char doc[4096];
    size_t pos = 0;
    if (nested) doc[pos++] = '[';
    const size_t start = pos;
    if (negative) doc[pos++] = '-';
    doc[pos++] = '0';
    doc[pos++] = '.';
    const char *tail = len > 1000 ? "1e2994" : "1e99";
    const size_t tail_len = strlen(tail);
    const size_t zeros = len - (pos - start) - tail_len;
    memset(doc + pos, '0', zeros);
    pos += zeros;
    memcpy(doc + pos, tail, tail_len);
    pos += tail_len;
    if (nested) doc[pos++] = ']';
    doc[pos] = 0;

    void *h = zap_json_lex_new(zap_str_new(doc, (int64_t)pos));
    if (nested) CHECK(zap_json_lex_next(h) == ZAP_JTOK_LBRACKET, "nested float start");
    CHECK(zap_json_lex_next(h) == ZAP_JTOK_FLOAT, "long float token");
    const double got = zap_json_lex_float(h);
    char literal[4096];
    memcpy(literal, doc + start, len);
    literal[len] = 0;
    const double expected = strtod(literal, NULL);
    CHECK(got == expected && !!signbit(got) == !!signbit(expected), "whole long float converted");
    ZapStr *raw = zap_json_lex_num(h);
    CHECK(raw->len == (int64_t)len && memcmp(raw->data, literal, len) == 0, "long float exact text");
    if (nested) CHECK(zap_json_lex_next(h) == ZAP_JTOK_RBRACKET, "nested float end");
    CHECK(zap_json_lex_next(h) == ZAP_JTOK_END, "end of long float input");
}

static void expect_reject(const char *doc) {
    int64_t kind = 0, ival = 0;
    char num[128];
    char msg[256];
    int ok = lex_first(doc, &kind, num, sizeof num, &ival);
    snprintf(msg, sizeof msg, "%s should be rejected by the validator", doc);
    CHECK(!ok, msg);
}

static void expect_utf8_error(const char *doc, const char *msg) {
    int64_t kind = 0, ival = 0;
    char num[32];
    caught = NULL;
    panic_type = -1;
    panic_text[0] = 0;
    CHECK(!lex_first(doc, &kind, num, sizeof num, &ival), "invalid UTF-8 rejected");
    CHECK(panic_type == ZAP_EXC_UNICODE_DECODE_ERROR, "UnicodeDecodeError raised");
    CHECK(strcmp(panic_text, msg) == 0, "UnicodeDecodeError message");
}

static void expect_error(const char *doc, const char *msg, int64_t pos,
                         int64_t line, int64_t col) {
    int64_t kind = 0, ival = 0;
    char num[32];
    caught = NULL;
    CHECK(!lex_first(doc, &kind, num, sizeof num, &ival), "invalid JSON rejected");
    CHECK(caught && caught->type_id == ZAP_EXC_JSON_DECODE_ERROR, "typed decode error");
    if (!caught) return;
    CHECK(strcmp(((ZapStr *)zap_json_error_msg(caught))->data, msg) == 0, "error message");
    CHECK(strcmp(((ZapStr *)zap_json_error_doc(caught))->data, doc) == 0, "error document");
    if (zap_json_error_pos(caught) != pos) {
        fprintf(stderr, "  %s: offset %lld, expected %lld\n", doc,
                (long long)zap_json_error_pos(caught), (long long)pos);
    }
    CHECK(zap_json_error_pos(caught) == pos, "error character offset");
    CHECK(zap_json_error_lineno(caught) == line, "error line");
    CHECK(zap_json_error_colno(caught) == col, "error column");
}

int main(void) {
    /* Integers of every magnitude stay INT tokens with exact text. */
    expect_int("0");
    expect_int("42");
    expect_int("-42");
    expect_int("-0");
    expect_int("9223372036854775807");   /* int64 max */
    expect_int("9223372036854775808");    /* int64 max + 1 (was FLOAT pre-#1806) */
    expect_int("-9223372036854775808");   /* int64 min */
    expect_int("-9223372036854775809");   /* int64 min - 1 */
    expect_int("18446744073709551615");   /* uint64 max */
    expect_int("123456789012345678901");  /* arbitrary precision */
    expect_int("-123456789012345678901");

    /* The fast-path i64 value is set for an in-range integer. */
    {
        int64_t kind = 0, ival = 0;
        char num[128];
        lex_first("42", &kind, num, sizeof num, &ival);
        CHECK(ival == 42, "in-range integer fast-path ival should be 42");
    }

    /* Fractions / exponents are FLOAT tokens whose raw text is recoverable for
     * the exact-Decimal path. */
    expect_float("3.14");
    expect_float("0.1");
    expect_float("-2.5");
    expect_float("1e10");
    expect_float("-2.5e-3");
    expect_float("100.00");

    const size_t long_lengths[] = {78, 79, 80, 81, 100, 3000};
    for (size_t i = 0; i < sizeof long_lengths / sizeof *long_lengths; i++) {
        for (int negative = 0; negative <= 1; negative++) {
            for (int nested = 0; nested <= 1; nested++) {
                check_long_float(long_lengths[i], negative, nested);
            }
        }
    }

    /* Non-RFC-8259 input is a catchable reject. */
    expect_reject("NaN");
    expect_reject("Infinity");
    expect_reject("-Infinity");
    expect_reject("01");
    expect_reject("1.");
    expect_reject("+1");

    expect_error("[1 2]", "Expecting ',' delimiter", 3, 1, 4);
    expect_error("[\n\"é😀\" 2]", "Expecting ',' delimiter", 7, 2, 6);
    expect_error("\"\\q\"", "Invalid \\escape", 1, 1, 2);
    expect_error("\"\\ud800\"", "Invalid Unicode surrogate", 1, 1, 2);
    expect_error("null true", "Extra data", 5, 1, 6);

    /* Messages and positions match CPython 3.13's json module. */
    expect_error("[1,]", "Illegal trailing comma before end of array", 2, 1, 3);
    expect_error("[1e5, ]", "Illegal trailing comma before end of array", 4, 1, 5);
    expect_error("{\"a\":1,}", "Illegal trailing comma before end of object", 6, 1, 7);
    expect_error("{", "Expecting property name enclosed in double quotes", 1, 1, 2);
    expect_error("{,}", "Expecting property name enclosed in double quotes", 1, 1, 2);
    expect_error("\"abc", "Unterminated string starting at", 0, 1, 1);
    expect_error("[\"a\\", "Unterminated string starting at", 1, 1, 2);
    expect_error("\"a\\qb\"", "Invalid \\escape", 2, 1, 3);
    expect_error("\"\\u12\"", "Invalid \\uXXXX escape", 2, 1, 3);
    expect_error("\"a\\uZZZZ\"", "Invalid \\uXXXX escape", 3, 1, 4);
    expect_error("\"\\ud800\\u12\"", "Invalid \\uXXXX escape", 8, 1, 9);
    expect_error("\"a\001\"", "Invalid control character at", 2, 1, 3);
    expect_error("-", "Expecting value", 0, 1, 1);
    expect_error("-a", "Expecting value", 0, 1, 1);
    expect_error("[-]", "Expecting value", 1, 1, 2);
    expect_error("1.", "Extra data", 1, 1, 2);
    expect_error("1e", "Extra data", 1, 1, 2);
    expect_error("1e+", "Extra data", 1, 1, 2);
    expect_error("1.5e-x", "Extra data", 3, 1, 4);
    expect_error("01", "Extra data", 1, 1, 2);
    expect_error("[1.]", "Expecting ',' delimiter", 2, 1, 3);
    expect_error("{\"a\":1.}", "Expecting ',' delimiter", 6, 1, 7);
    expect_error("{\"a\" 1}", "Expecting ':' delimiter", 5, 1, 6);
    expect_error("{\"a\":1 \"b\":2}", "Expecting ',' delimiter", 7, 1, 8);
    expect_error("[1,,2]", "Expecting value", 3, 1, 4);
    expect_error(" ", "Expecting value", 1, 1, 2);
    expect_error("", "Expecting value", 0, 1, 1);
    expect_error("nul", "Expecting value", 0, 1, 1);
    expect_error("{\"a\":1}x", "Extra data", 7, 1, 8);
    expect_error("\xef\xbb\xbf{}", "Unexpected UTF-8 BOM (decode using utf-8-sig)", 0, 1, 1);

    /* Invalid UTF-8 byte input raises UnicodeDecodeError with CPython's text. */
    expect_utf8_error("\"\xff\"", "'utf-8' codec can't decode byte 0xff in position 1: invalid start byte");
    expect_utf8_error("[\"\xc3\"]", "'utf-8' codec can't decode byte 0xc3 in position 2: invalid continuation byte");
    expect_utf8_error("\"\xe0\x80\x80\"", "'utf-8' codec can't decode byte 0xe0 in position 1: invalid continuation byte");
    expect_utf8_error("\"\xed\xa0\x80\"", "'utf-8' codec can't decode byte 0xed in position 1: invalid continuation byte");
    expect_utf8_error("\"\xe2\x82", "'utf-8' codec can't decode bytes in position 1-2: unexpected end of data");
    expect_utf8_error("\"\xe2\x82" "A\"", "'utf-8' codec can't decode bytes in position 1-2: invalid continuation byte");
    expect_utf8_error("\"\xe2", "'utf-8' codec can't decode byte 0xe2 in position 1: unexpected end of data");
    expect_utf8_error("\"\xf0\x9f\x98", "'utf-8' codec can't decode bytes in position 1-3: unexpected end of data");
    expect_utf8_error("\"\xf0\x9f\x98" "A\"", "'utf-8' codec can't decode bytes in position 1-3: invalid continuation byte");
    expect_utf8_error("\"\xf4\x90\x80\x80\"", "'utf-8' codec can't decode byte 0xf4 in position 1: invalid continuation byte");
    expect_utf8_error("\"\xc0\xaf\"", "'utf-8' codec can't decode byte 0xc0 in position 1: invalid start byte");

    const char *unicode = "é😀\177\001\n\"\\";
    void *source = zap_str_new(unicode, (int64_t)strlen(unicode));
    ZapStr *ascii = zap_json_escape_fmt(source, 1);
    CHECK(strcmp(ascii->data, "\"\\u00e9\\ud83d\\ude00\\u007f\\u0001\\n\\\"\\\\\"") == 0,
          "ASCII string escaping uses Unicode scalars and surrogate pairs");
    ZapStr *utf8 = zap_json_escape_fmt(source, 0);
    CHECK(strcmp(utf8->data, "\"é😀\177\\u0001\\n\\\"\\\\\"") == 0,
          "default string escaping preserves Unicode and DEL");

    const char *prefix = "é [1] [2]";
    void *h = zap_json_lex_prefix(zap_str_new(prefix, (int64_t)strlen(prefix)), 2);
    CHECK(zap_json_lex_end(h) == 5, "prefix end is measured in Unicode characters");
    CHECK(zap_json_lex_next(h) == ZAP_JTOK_LBRACKET, "prefix starts at the requested character");
    CHECK(zap_json_lex_next(h) == ZAP_JTOK_INT, "prefix integer");
    CHECK(zap_json_lex_next(h) == ZAP_JTOK_RBRACKET, "prefix array end");
    CHECK(zap_json_lex_next(h) == ZAP_JTOK_END, "trailing document ignored");
    h = zap_json_lex_prefix(zap_str_new("1. tail", 7), 0);
    CHECK(zap_json_lex_end(h) == 1 && zap_json_lex_next(h) == ZAP_JTOK_INT,
          "invalid fraction suffix is outside the numeric prefix");
    /* Character offsets past the 8-byte counting blocks, with multibyte text
     * before the start index and inside the document. */
    const char *wide = "xxxxxxxxxxxxxxxxxxxx\xc3\xa9\xf0\x9f\x98\x80 [\"\xc3\xa9\"] tail";
    h = zap_json_lex_prefix(zap_str_new(wide, (int64_t)strlen(wide)), 23);
    CHECK(zap_json_lex_end(h) == 28, "prefix end after multibyte text");
    CHECK(zap_json_lex_next(h) == ZAP_JTOK_LBRACKET, "prefix starts after multibyte text");
    caught = NULL;
    jx_in_try = 1;
    if (setjmp(jx_jmp) == 0) {
        zap_json_lex_prefix(zap_str_new("ab", 2), 5);
        CHECK(0, "a start index past the end is rejected");
    }
    jx_in_try = 0;
    CHECK(caught && zap_json_error_pos(caught) == 5, "past-the-end index is the error position");
    caught = NULL;
    jx_in_try = 1;
    if (setjmp(jx_jmp) == 0) {
        zap_json_lex_prefix(zap_str_new("[1] ", 4), 4);
        CHECK(0, "a start index at the end is rejected");
    }
    jx_in_try = 0;
    CHECK(caught && zap_json_error_pos(caught) == 4, "end index is the error position");
    ZapStr *with_bom = zap_str_new("\xef\xbb\xbf{}", 5);
    ZapStr *bom_removed = zap_json_byte_input(with_bom);
    CHECK(bom_removed->len == 2 && strcmp(bom_removed->data, "{}") == 0, "byte BOM stripped");
    CHECK(zap_json_byte_input(bom_removed) == bom_removed, "plain byte input preserved");

    if (failures == 0) {
        printf("zapjson_test: all number-token checks passed\n");
        return 0;
    }
    printf("zapjson_test: %d failure(s)\n", failures);
    return 1;
}
