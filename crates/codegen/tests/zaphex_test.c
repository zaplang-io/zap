/* Exercise the real hex runtime fragment with a minimal allocation and
 * exception harness. The Zap golden also exercises the compiler ABI and GC. */
#include <assert.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int64_t len;
    char data[];
} ZapStr;

typedef struct {
    int64_t len;
    int64_t cap;
    char *data;
} ZapByteArray;

static ZapStr *strings[128];
static size_t string_count;
static ZapByteArray arrays[32];
static size_t array_count;
static jmp_buf thrown;
static int64_t exception_type;
static char exception_message[128];
enum { ZAP_EXC_EXCEPTION, ZAP_EXC_VALUE_ERROR, ZAP_EXC_OVERFLOW_ERROR, ZAP_EXC_NULL_REFERENCE_ERROR };

static ZapStr *zap_str_alloc(int64_t len) {
    assert(string_count < sizeof(strings) / sizeof(strings[0]));
    ZapStr *s = malloc(sizeof(ZapStr) + (size_t)len);
    assert(s);
    s->len = len;
    strings[string_count++] = s;
    return s;
}

static void *zap_str_new(const char *data, int64_t len) {
    ZapStr *s = zap_str_alloc(len);
    memcpy(s->data, data, (size_t)len);
    return s;
}

#define STR(s) zap_str_new((s), (int64_t)(sizeof(s) - 1))

static int zap_utf8_width(unsigned char c) {
    if (c < 0x80) return 1;
    if (c < 0xe0) return 2;
    if (c < 0xf0) return 3;
    return 4;
}

static void zap_panic_typed(int64_t type, void *value) {
    const ZapStr *s = value;
    assert(s->len < (int64_t)sizeof(exception_message));
    exception_type = type;
    memcpy(exception_message, s->data, (size_t)s->len);
    exception_message[s->len] = '\0';
    longjmp(thrown, 1);
}

static _Noreturn void zap_bytes_raise(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    abort();
}

static void *zap_bytearray_new(void) {
    assert(array_count < sizeof(arrays) / sizeof(arrays[0]));
    return &arrays[array_count++];
}

static void zap_bytearray_reserve(ZapByteArray *a, int64_t capacity) {
    if (capacity > a->cap) {
        a->data = realloc(a->data, (size_t)capacity);
        assert(a->data);
        a->cap = capacity;
    }
}

#include "../src/runtime/hex.inc.c"

static void expect_string(const ZapStr *result, const char *expected, size_t len) {
    assert(result->len == (int64_t)len);
    assert(memcmp(result->data, expected, len) == 0);
}

#define EXPECT(result, expected) expect_string((result), (expected), sizeof(expected) - 1)

static void test_encoding(void) {
    ZapStr *data = STR("\xf0\xf1\xf2\xf3\xf4\xf5");
    ZapStr *sep = STR(":");
    EXPECT(zap_hex_encode(data, 0, -1, 0, NULL, 0, 1), "f0f1f2f3f4f5");
    EXPECT(zap_hex_encode(data, 0, -1, 0, sep, 2, 1), "f0:f1:f2:f3:f4:f5");
    EXPECT(zap_hex_encode(data, 0, -1, 0, sep, 2, 4), "f0f1:f2f3f4f5");
    EXPECT(zap_hex_encode(data, 0, -1, 0, sep, 2, -4), "f0f1f2f3:f4f5");
    EXPECT(zap_hex_encode(data, 0, -1, 0, sep, 2, INT64_MIN), "f0f1f2f3f4f5");
    EXPECT(zap_hex_encode(data, 0, -1, 0, sep, 2, INT64_MAX), "f0f1f2f3f4f5");
    EXPECT(zap_hex_encode(data, 0, -1, 0, sep, 2, 0), "f0f1f2f3f4f5");
    EXPECT(zap_hex_encode(data, 2, 3, 0, sep, 2, 2), "f2:f3f4");
    EXPECT(zap_hex_encode(data, 6, 0, 0, sep, 2, 1), "");
    EXPECT(zap_hex_encode(data, 0, 2, 0, STR("\0"), 1, -1), "f0\0f1");
    ZapByteArray array = {data->len, data->len, data->data};
    EXPECT(zap_hex_encode(&array, 0, -1, 1, sep, 2, 2), "f0f1:f2f3:f4f5");
    /* A windowed bytearray honors `off`/`len` like the immutable-bytes path. */
    EXPECT(zap_hex_encode(&array, 2, 3, 1, sep, 2, 2), "f2:f3f4");
    ZapByteArray empty = {0, 0, NULL};
    EXPECT(zap_hex_encode(&empty, 0, -1, 1, sep, 2, 2), "");
}

static void expect_bad_separator(ZapStr *sep, int kind, const char *message) {
    if (setjmp(thrown) == 0) {
        zap_hex_encode(STR(""), 0, -1, 0, sep, kind, 0);
        abort();
    }
    assert(exception_type == ZAP_EXC_VALUE_ERROR);
    assert(strcmp(exception_message, message) == 0);
}

static void expect_strict_failure(ZapStr *data, const char *message) {
    if (setjmp(thrown) == 0) {
        zap_hex_decode(data, 0, -1, 0);
        abort();
    }
    assert(exception_type == ZAP_EXC_VALUE_ERROR);
    assert(strcmp(exception_message, message) == 0);
}

static void test_decoding(void) {
    char values[256];
    for (size_t i = 0; i < sizeof(values); i++) {
        values[i] = (char)i;
    }
    ZapByteArray array = {sizeof(values), sizeof(values), values};
    ZapStr *encoded = zap_hex_encode(&array, 0, -1, 1, NULL, 0, 1);
    assert(encoded->len == 512);
    expect_string(zap_hex_decode(encoded, 0, -1, 0), values, sizeof(values));
    EXPECT(zap_hex_decode(STR("!aB0F?"), 1, 4, 0), "\xab\x0f");
    char digits[] = "f0Ff";
    ZapByteArray mutable = {4, 4, digits};
    EXPECT(zap_hex_decode(&mutable, 0, -1, 1), "\xf0\xff");
    ZapByteArray empty = {0, 0, NULL};
    EXPECT(zap_hex_decode(&empty, 0, -1, 1), "");
    expect_strict_failure(STR("a"), "hex.decode: odd-length hex string");
    expect_strict_failure(STR(" 00 "), "hex.decode: invalid hex digit");
    expect_strict_failure(STR("x0"), "hex.decode: invalid hex digit");
    expect_strict_failure(STR("0x"), "hex.decode: invalid hex digit");
    expect_strict_failure(STR("00\0f"), "hex.decode: invalid hex digit");
}

static void expect_fromhex_failure(ZapStr *data, int mutable, const char *position) {
    if (setjmp(thrown) == 0) {
        zap_bytes_fromhex(data, mutable);
        abort();
    }
    assert(exception_type == ZAP_EXC_VALUE_ERROR);
    const char *prefix = "non-hexadecimal number found in fromhex() arg at position ";
    assert(strncmp(exception_message, prefix, strlen(prefix)) == 0);
    assert(strcmp(exception_message + strlen(prefix), position) == 0);
}

static void test_fromhex(void) {
    EXPECT(zap_bytes_fromhex(STR(""), 0), "");
    EXPECT(zap_bytes_fromhex(STR(" \t\n\r\v\f"), 0), "");
    EXPECT(zap_bytes_fromhex(STR(" \t00\naBff\r\v\f"), 0), "\0\xab\xff");
    const ZapByteArray *array = zap_bytes_fromhex(STR(" \t00\naBff\r\v\f"), 1);
    assert(array->len == 3);
    assert(memcmp(array->data, "\0\xab\xff", 3) == 0);
    const ZapByteArray *empty = zap_bytes_fromhex(STR(""), 1);
    assert(empty->len == 0);

    for (int mutable = 0; mutable <= 1; mutable++) {
        expect_fromhex_failure(STR("x0"), mutable, "0");
        expect_fromhex_failure(STR("0x"), mutable, "1");
        expect_fromhex_failure(STR("0 0"), mutable, "1");
        expect_fromhex_failure(STR("00 a"), mutable, "4");
        expect_fromhex_failure(STR("00\0f"), mutable, "2");
        expect_fromhex_failure(STR(" 00 \xc2\xa0"), mutable, "4");
        expect_fromhex_failure(STR("00\x1c" "01"), mutable, "2");
    }
}

int main(void) {
    test_encoding();
    expect_bad_separator(STR(""), 2, "sep must be length 1.");
    expect_bad_separator(STR("--"), 2, "sep must be length 1.");
    expect_bad_separator(STR("\xc3\xa9"), 2, "sep must be ASCII.");
    expect_bad_separator(STR("\xff"), 1, "sep must be ASCII.");
    expect_bad_separator(STR("\xc3\xa9"), 1, "sep must be length 1.");
    test_decoding();
    test_fromhex();
    for (size_t i = 0; i < string_count; i++) {
        free(strings[i]);
    }
    for (size_t i = 0; i < array_count; i++) {
        free(arrays[i].data);
    }
    return 0;
}
