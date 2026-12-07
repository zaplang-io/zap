/* Test the actual runtime with a minimal allocator and exception boundary. */
#include <assert.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int64_t len;
    const char *data;
} ZapStr;

static void *allocations[4096];
static size_t allocation_count;
static jmp_buf thrown;

static void *zap_buf(int64_t size) {
    assert(size > 0);
    assert(allocation_count < sizeof(allocations) / sizeof(allocations[0]));
    void *result = malloc((size_t)size);
    assert(result);
    allocations[allocation_count++] = result;
    return result;
}

static ZapStr *zap_str_adopt(char *data, int64_t len) {
    ZapStr *s = zap_buf(sizeof(*s));
    *s = (ZapStr){len, data};
    return s;
}

static _Noreturn void zap_bytes_raise(const char *message) {
    assert(strncmp(message, "base64:", 7) == 0);
    longjmp(thrown, 1);
}

#include "../src/runtime/base64.inc.c"

#define STR(s) (&(ZapStr){sizeof(s) - 1, (s)})
#define EXPECT(result, expected) expect_string((result), STR(expected))

static void expect_string(const ZapStr *result, const ZapStr *expected) {
    assert(result->len == expected->len);
    assert(memcmp(result->data, expected->data, (size_t)expected->len) == 0);
}

static void expect_legacy_failure(const ZapStr *s, int64_t urlsafe) {
    if (setjmp(thrown) == 0) {
        zap_base64_decode((void *)s, urlsafe);
        abort();
    }
}

static void test_legacy_base64(void) {
    EXPECT(zap_base64_encode(STR("\xfb\xff"), 0, 1), "+/8=");
    EXPECT(zap_base64_encode(STR("\xfb\xff"), 1, 1), "-_8=");
    EXPECT(zap_base64_encode(STR("\xfb\xff"), 1, 0), "-_8");
    for (int urlsafe = 0; urlsafe <= 1; urlsafe++) {
        EXPECT(zap_base64_decode(STR(""), urlsafe), "");
        EXPECT(zap_base64_decode(STR(" \t\r\n"), urlsafe), "");
        EXPECT(zap_base64_decode(STR("Zg"), urlsafe), "f");
        EXPECT(zap_base64_decode(STR("Zg=="), urlsafe), "f");
        EXPECT(zap_base64_decode(STR("Zm8="), urlsafe), "fo");
        EXPECT(zap_base64_decode(STR("Zm9v\r\nYmFy"), urlsafe), "foobar");
        EXPECT(zap_base64_decode(STR("Zm9v\nYmFy"), urlsafe), "foobar");
        EXPECT(zap_base64_decode(STR("Zg=\n= \r\t"), urlsafe), "f");

        const ZapStr invalid[] = {
            *STR("Z"), *STR("Zm9vY"), *STR("A==="), *STR("Zg="), *STR("=Zm9v"),
            *STR("Zm=9v"), *STR("Zg==!!!!"), *STR("Zg==Zm9v"), *STR("Zg==="),
            *STR("Zm9v="), *STR("="), *STR("Zm9v\0"), *STR("Zm8=="),
        };
        for (size_t i = 0; i < sizeof(invalid) / sizeof(invalid[0]); i++) {
            expect_legacy_failure(&invalid[i], urlsafe);
        }
    }
}

static void expect_python_failure(const ZapStr *s, const ZapStr *altchars,
                                  int validate, int is_text) {
    if (setjmp(thrown) == 0) {
        zap_base64_b64decode((void *)s, (void *)altchars, validate, is_text);
        abort();
    }
}

static void test_python_base64(void) {
    ZapStr *alt = STR("!@");
    EXPECT(zap_base64_b64encode(STR("\xfb\xff"), alt), "!@8=");
    EXPECT(zap_base64_b64encode(STR("\xfb\xff"), STR("\0\xff")), "\0\xff" "8=");
    EXPECT(zap_base64_b64decode(STR("!@8="), alt, 1, 1), "\xfb\xff");
    EXPECT(zap_base64_b64decode(STR("+/8="), alt, 1, 1), "\xfb\xff");
    EXPECT(zap_base64_b64decode(STR("\0\xff" "8="), STR("\0\xff"), 1, 0), "\xfb\xff");
    EXPECT(zap_base64_b64decode(STR("Zm9v!"), NULL, 0, 1), "foo");
    EXPECT(zap_base64_b64decode(STR("Zm9v\fYmFy"), NULL, 0, 1), "foobar");
    EXPECT(zap_base64_b64decode(STR("Zm9v\xff"), NULL, 0, 0), "foo");
    EXPECT(zap_base64_b64decode(STR("=Zm=9v"), NULL, 0, 1), "foo");
    EXPECT(zap_base64_b64decode(STR("Zg=\n=Zm9v!"), NULL, 0, 1), "f");
    EXPECT(zap_base64_b64decode(STR("Zg=="), NULL, 1, 1), "f");
    EXPECT(zap_base64_b64decode(STR(""), NULL, 1, 1), "");
    expect_python_failure(STR("Zm9v\xff"), NULL, 0, 1);
    expect_python_failure(STR("Zg==\xff"), NULL, 0, 1);
    expect_python_failure(STR("Zg=="), STR(""), 0, 1);
    expect_python_failure(STR("Zg=="), STR("-"), 0, 1);
    expect_python_failure(STR("Zg=="), STR("-_!"), 0, 1);
    const ZapStr invalid_in_both[] = {
        *STR("Z"), *STR("Zm9vY"), *STR("A==="), *STR("Zg"), *STR("Zg="), *STR("-_8="),
    };
    for (size_t i = 0; i < sizeof(invalid_in_both) / sizeof(invalid_in_both[0]); i++) {
        expect_python_failure(&invalid_in_both[i], NULL, 0, 0);
        expect_python_failure(&invalid_in_both[i], NULL, 1, 0);
    }
    const ZapStr strict_only[] = {
        *STR("=Zm9v"), *STR("Zm=9v"), *STR("Zg==!!!!"), *STR("Zg==Zm9v"), *STR("Zg==="),
        *STR("Zm9v="), *STR("Zm9v\n"), *STR("Zm9v "), *STR("Zm9v\t"), *STR("Zm9v\r"),
        *STR("Zm9v\f"), *STR("Zm9v\0"),
    };
    for (size_t i = 0; i < sizeof(strict_only) / sizeof(strict_only[0]); i++) {
        expect_python_failure(&strict_only[i], NULL, 1, 0);
    }

    expect_legacy_failure(STR("-_8="), 0);
    expect_legacy_failure(STR("+_8="), 0);
    EXPECT(zap_base64_decode(STR("+_8="), 1), "\xfb\xff");
    EXPECT(zap_base64_decode(STR("+/8="), 1), "\xfb\xff");
}

#define A4 "YWFh"
#define A16 A4 A4 A4 A4
#define A64 A16 A16 A16 A16
#define MIME_LINE A64 A4 A4 A4

static void test_python_base64_wrappers(void) {
    char data[114];
    memset(data, 'a', sizeof(data));
    const int lengths[] = {0, 56, 57, 58, 114};
    const ZapStr expected[] = {
        *STR(""), *STR(A64 A4 A4 "YWE=\n"), *STR(MIME_LINE "\n"),
        *STR(MIME_LINE "\nYQ==\n"), *STR(MIME_LINE "\n" MIME_LINE "\n"),
    };
    for (size_t i = 0; i < sizeof(lengths) / sizeof(lengths[0]); i++) {
        ZapStr input = {lengths[i], data};
        ZapStr *encoded = zap_base64_encodebytes(&input);
        expect_string(encoded, &expected[i]);
        expect_string(zap_base64_b64decode(encoded, NULL, 0, 0), &input);
    }
    EXPECT(zap_base64_urlsafe_b64decode(STR("-_8="), 1), "\xfb\xff");
    EXPECT(zap_base64_urlsafe_b64decode(STR("+/8="), 1), "\xfb\xff");
    EXPECT(zap_base64_urlsafe_b64decode(STR("+_8=\0!"), 0), "\xfb\xff");
}

int main(void) {
    test_legacy_base64();
    test_python_base64();
    test_python_base64_wrappers();
    for (size_t i = 0; i < allocation_count; i++) {
        free(allocations[i]);
    }
    return 0;
}
