#include <assert.h>
#include <inttypes.h>
#include <limits.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <zlib.h>

typedef struct {
    int64_t len;
    char *data;
} ZapStr;

typedef struct {
    int64_t size;
    int kind;
    int fields;
    void *layout;
    int elements;
    void *trace;
} ZapTypeDesc;

enum { ZAP_TD_ATOMIC, ZAP_EXC_ZLIB_ERROR, ZAP_EXC_MEMORY_ERROR,
       ZAP_EXC_GZIP_BAD_FILE, ZAP_EXC_EOF_ERROR, ZAP_EXC_OVERFLOW_ERROR, ZAP_EXC_VALUE_ERROR };
static ZapStr *strings[256];
static size_t string_count;
static jmp_buf thrown;
static int64_t exc_type;
static const char *exc_message;

static ZapStr *zap_str_alloc(int64_t len) {
    assert(string_count < sizeof strings / sizeof strings[0]);
    ZapStr *s = malloc(sizeof *s + (size_t)len + 1);
    assert(s);
    s->len = len;
    s->data = (char *)(s + 1);
    s->data[len] = '\0';
    strings[string_count++] = s;
    return s;
}

static ZapStr *zap_str_new(const char *data, int64_t len) {
    ZapStr *s = zap_str_alloc(len);
    memcpy(s->data, data, (size_t)len);
    return s;
}

static _Noreturn void zap_panic_typed(int64_t type, void *value) {
    exc_type = type;
    exc_message = ((ZapStr *)value)->data;
    longjmp(thrown, 1);
}

static void *zap_obj(const ZapTypeDesc *desc) {
    return malloc((size_t)desc->size);
}

static void zap_gc_register_finalizer(void *obj, void (*f)(void *, void *), void *cd) {
    (void)obj;
    (void)f;
    (void)cd;
}

/* Feed several complete chunks with a tiny payload. Seven is intentionally
 * shorter than the gzip header and trailer and does not divide the test size. */
#define ZAP_Z_INPUT_CHUNK 7
#include "../src/runtime/zlib.inc.c"

#define EXPECT_ERROR(call, type, message) do { \
    if (setjmp(thrown) == 0) { (void)(call); assert(!"expected an exception"); } \
    assert(exc_type == (type)); \
    assert(strstr(exc_message, (message)) != NULL); \
} while (0)

static ZapStr *compress_gzip(ZapStr *payload, int64_t level) {
    return zap_gzip_compress(payload, level, 0, 0);
}

static void same_bytes(const ZapStr *actual, const ZapStr *expected) {
    assert(actual->len == expected->len);
    assert(memcmp(actual->data, expected->data, (size_t)actual->len) == 0);
}

static void test_chunks(void) {
    ZapStr *payload = zap_str_alloc(131087);
    uint32_t state = 1;
    for (int64_t i = 0; i < payload->len; i++) {
        state = state * UINT32_C(1664525) + UINT32_C(1013904223);
        payload->data[i] = (char)(state >> 24);
    }
    ZapStr *gzip = compress_gzip(payload, 0);
    ZapStr *zlib = zap_zlib_compress(payload, 0, 15);
    assert(gzip->len > 131072);
    assert(zlib->len > 131072);
    same_bytes(zap_gzip_decompress(gzip), payload);
    same_bytes(zap_zlib_decompress(zlib, 15, 1), payload);
    assert(zap_zlib_crc32(payload, 33) ==
           (uint32_t)crc32(33, (const Bytef *)payload->data, (uInt)payload->len));
    assert(zap_zlib_adler32(payload, 91) ==
           (uint32_t)adler32(91, (const Bytef *)payload->data, (uInt)payload->len));
    ZapStr *empty = zap_str_alloc(0);
    assert(zap_zlib_crc32(empty, 42) == 42);
    assert(zap_zlib_adler32(empty, 42) == 42);
    same_bytes(zap_gzip_decompress(compress_gzip(empty, -1)), empty);
}

static void test_levels(void) {
    ZapStr *input = zap_str_new("x", 1);
    EXPECT_ERROR(compress_gzip(input, INT64_C(4294967297)),
                 ZAP_EXC_ZLIB_ERROR, "4294967297");
    EXPECT_ERROR(zap_zlib_compress(input, INT64_C(-4294967297), 15),
                 ZAP_EXC_ZLIB_ERROR, "-4294967297");
    EXPECT_ERROR(compress_gzip(input, 10), ZAP_EXC_ZLIB_ERROR, "10");
    EXPECT_ERROR(zap_zlib_compress(input, -2, 15), ZAP_EXC_ZLIB_ERROR, "-2");
    same_bytes(zap_gzip_decompress(compress_gzip(input, 9)), input);
}

static void test_members(void) {
    ZapStr *ab = compress_gzip(zap_str_new("ab", 2), 6);
    ZapStr *empty = compress_gzip(zap_str_new("", 0), 6);
    ZapStr *cd = compress_gzip(zap_str_new("cd", 2), 6);
    ZapStr *many = zap_str_alloc(empty->len * 4 + ab->len + cd->len + 12);
    memset(many->data, 0, (size_t)many->len);
    char *out = many->data;
    const ZapStr *members[] = {empty, ab, empty, empty, cd, empty};
    for (size_t i = 0; i < sizeof members / sizeof members[0]; i++) {
        memcpy(out, members[i]->data, (size_t)members[i]->len);
        out += members[i]->len + 2;
    }
    same_bytes(zap_gzip_decompress(many), zap_str_new("abcd", 4));
    same_bytes(zap_gzip_decompress(zap_str_new("", 0)), zap_str_new("", 0));
    many->data[many->len - 1] = 'x';
    EXPECT_ERROR(zap_gzip_decompress(many), ZAP_EXC_GZIP_BAD_FILE, "Not a gzipped file");
    ZapStr *z = zap_zlib_compress(zap_str_new("z", 1), 6, 15);
    ZapStr *trailing = zap_str_alloc(z->len + cd->len);
    memcpy(trailing->data, z->data, (size_t)z->len);
    memcpy(trailing->data + z->len, cd->data, (size_t)cd->len);
    same_bytes(zap_zlib_decompress(trailing, 15, 0), zap_str_new("z", 1));
}

static void test_errors(void) {
    ZapStr *blob = compress_gzip(zap_str_new("abc", 3), 0);
    ZapStr *truncated = zap_str_new(blob->data, blob->len - 1);
    EXPECT_ERROR(zap_gzip_decompress(truncated), ZAP_EXC_EOF_ERROR, "end-of-stream");
    blob->data[2] = 7;
    EXPECT_ERROR(zap_gzip_decompress(blob), ZAP_EXC_GZIP_BAD_FILE, "compression method");
    blob->data[2] = 8;
    blob->data[10] = 7; /* reserved DEFLATE BTYPE */
    EXPECT_ERROR(zap_gzip_decompress(blob), ZAP_EXC_ZLIB_ERROR, "invalid block type");
    blob->data[10] = 1;
    blob->data[blob->len - 8] ^= 1;
    EXPECT_ERROR(zap_gzip_decompress(blob), ZAP_EXC_GZIP_BAD_FILE, "CRC check failed");
    blob->data[blob->len - 8] ^= 1;
    blob->data[blob->len - 4] ^= 1;
    EXPECT_ERROR(zap_gzip_decompress(blob), ZAP_EXC_GZIP_BAD_FILE, "Incorrect length");
}

int main(void) {
    test_chunks();
    test_levels();
    test_members();
    test_errors();
    for (size_t i = 0; i < string_count; i++) free(strings[i]);
    return 0;
}
