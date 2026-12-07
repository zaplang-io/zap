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

static void expect_rfc4648_failure(const ZapStr *s, int width, int hex,
                                   const ZapStr *map01) {
    if (setjmp(thrown) == 0) {
        if (width == 4) {
            zap_base64_b16decode((void *)s, 0);
        } else {
            zap_base64_b32decode((void *)s, 0, (void *)map01, hex);
        }
        abort();
    }
}

static void test_rfc4648(void) {
    const ZapStr inputs[] = {
        *STR(""), *STR("f"), *STR("fo"), *STR("foo"), *STR("foob"), *STR("fooba"), *STR("foobar"),
    };
    const ZapStr b16[] = {
        *STR(""), *STR("66"), *STR("666F"), *STR("666F6F"), *STR("666F6F62"),
        *STR("666F6F6261"), *STR("666F6F626172"),
    };
    const ZapStr b32[] = {
        *STR(""), *STR("MY======"), *STR("MZXQ===="), *STR("MZXW6==="),
        *STR("MZXW6YQ="), *STR("MZXW6YTB"), *STR("MZXW6YTBOI======"),
    };
    const ZapStr b32hex[] = {
        *STR(""), *STR("CO======"), *STR("CPNG===="), *STR("CPNMU==="),
        *STR("CPNMUOG="), *STR("CPNMUOJ1"), *STR("CPNMUOJ1E8======"),
    };
    for (size_t i = 0; i < sizeof(inputs) / sizeof(inputs[0]); i++) {
        ZapStr input = inputs[i];
        ZapStr *encoded = zap_base64_b16encode(&input);
        expect_string(encoded, &b16[i]);
        expect_string(zap_base64_b16decode(encoded, 0), &input);
        for (int hex = 0; hex <= 1; hex++) {
            encoded = zap_base64_b32encode(&input, hex);
            expect_string(encoded, hex ? &b32hex[i] : &b32[i]);
            expect_string(zap_base64_b32decode(encoded, 0, NULL, hex), &input);
        }
    }

    char all_bytes[256];
    for (size_t i = 0; i < sizeof(all_bytes); i++) {
        all_bytes[i] = (char)i;
    }
    ZapStr input = {sizeof(all_bytes), all_bytes};
    expect_string(zap_base64_b16decode(zap_base64_b16encode(&input), 0), &input);
    for (int hex = 0; hex <= 1; hex++) {
        for (int remainder = 0; remainder < 5; remainder++) {
            input.len = 250 + remainder;
            expect_string(zap_base64_b32decode(zap_base64_b32encode(&input, hex),
                                              0, NULL, hex), &input);
        }
        input.len = sizeof(all_bytes);
        expect_string(zap_base64_b32decode(zap_base64_b32encode(&input, hex),
                                          0, NULL, hex), &input);
    }

    EXPECT(zap_base64_b16decode(STR("666f"), 1), "fo");
    EXPECT(zap_base64_b32decode(STR("mzxw6==="), 1, NULL, 0), "foo");
    EXPECT(zap_base64_b32decode(STR("cpnmu==="), 1, NULL, 1), "foo");
    EXPECT(zap_base64_b32decode(STR("M1======"), 0, STR("L"), 0), "b");
    EXPECT(zap_base64_b32decode(STR("M1======"), 1, STR("i"), 0), "b");
    EXPECT(zap_base64_b32decode(STR("M0======"), 0, STR("L"), 0), "c");
    EXPECT(zap_base64_b32decode(STR("00======"), 0, NULL, 1), "\0");
    expect_rfc4648_failure(STR("666f"), 4, 0, NULL);
    expect_rfc4648_failure(STR("666"), 4, 0, NULL);
    expect_rfc4648_failure(STR("66gF"), 4, 0, NULL);
    expect_rfc4648_failure(STR("66\0F"), 4, 0, NULL);
    expect_rfc4648_failure(STR("mzxw6==="), 5, 0, NULL);
    expect_rfc4648_failure(STR("cpnmu==="), 5, 1, NULL);
    expect_rfc4648_failure(STR("M0======"), 5, 0, NULL);
    expect_rfc4648_failure(STR("M1======"), 5, 0, NULL);
    expect_rfc4648_failure(STR("M1======"), 5, 0, STR(""));
    expect_rfc4648_failure(STR("M1======"), 5, 0, STR("IL"));
    expect_rfc4648_failure(STR("M1======"), 5, 0, STR("?"));
    const ZapStr malformed[] = {
        *STR("MZXW6"), *STR("MZXW====="), *STR("MZX====="), *STR("MZXW6Y=="),
        *STR("M======="), *STR("========"), *STR("M=XT6==="), *STR("MZ?==="),
        *STR("MZ?W6==="), *STR("MZ\0W6==="), *STR("MZXW6===\n"),
    };
    for (size_t i = 0; i < sizeof(malformed) / sizeof(malformed[0]); i++) {
        expect_rfc4648_failure(&malformed[i], 5, 0, NULL);
        expect_rfc4648_failure(&malformed[i], 5, 1, NULL);
    }
}

static void expect_base85_failure(const ZapStr *s, int variant, int foldspaces,
                                  int adobe, const ZapStr *ignore, int is_text) {
    if (setjmp(thrown) == 0) {
        if (variant == 0) {
            zap_base64_a85decode((void *)s, foldspaces, adobe, (void *)ignore, is_text);
        } else {
            zap_base64_b85decode((void *)s, variant == 2);
        }
        abort();
    }
}

static void test_base85(void) {
    const char raw[] = "\0\xff\x80\x7f\1\xfe\0\x10\xf0";
    const ZapStr a85[] = {
        *STR(""), *STR("!!"), *STR("!<3"), *STR("!<7Q"), *STR("!<7S!"),
        *STR("!<7S!!<"), *STR("!<7S!!WE"), *STR("!<7S!!WE'"), *STR("!<7S!!WE'1"),
        *STR("!<7S!!WE'1n,"),
    };
    const ZapStr b85[] = {
        *STR(""), *STR("00"), *STR("0RI"), *STR("0RMm"), *STR("0RMo0"),
        *STR("0RMo00R"), *STR("0RMo00sa"), *STR("0RMo00sa6"), *STR("0RMo00sa6G"),
        *STR("0RMo00sa6G@B"),
    };
    const ZapStr z85[] = {
        *STR(""), *STR("00"), *STR("0ri"), *STR("0rmM"), *STR("0rmO0"),
        *STR("0rmO00r"), *STR("0rmO00SA"), *STR("0rmO00SA6"), *STR("0rmO00SA6g"),
        *STR("0rmO00SA6g[b"),
    };
    for (int64_t len = 0; len < (int64_t)sizeof(raw); len++) {
        ZapStr input = {len, raw};
        ZapStr *encoded = zap_base64_a85encode(&input, 0, 0, 0, 0);
        expect_string(encoded, &a85[len]);
        expect_string(zap_base64_a85decode(encoded, 0, 0, NULL, 0), &input);
        for (int z = 0; z <= 1; z++) {
            encoded = zap_base64_b85encode(&input, 0, z);
            expect_string(encoded, z ? &z85[len] : &b85[len]);
            expect_string(zap_base64_b85decode(encoded, z), &input);
        }
    }

    EXPECT(zap_base64_b85encode(STR("\x86\x4f\xd2\x6f\xb5\x59\xf7\x5b"), 0, 1),
           "HelloWorld");
    EXPECT(zap_base64_a85encode(STR("foobar"), 0, 0, 0, 0), "AoDTs@<)");
    EXPECT(zap_base64_b85encode(STR("foobar"), 0, 0), "W^Zp|VR8");
    EXPECT(zap_base64_b85encode(STR("foobar"), 0, 1), "w]zP%vr8");
    EXPECT(zap_base64_b85encode(STR("foo"), 1, 0), "W^Zo*");
    EXPECT(zap_base64_b85decode(STR("W^Zo*"), 0), "foo\0");
    ZapStr *special = STR("\0\0\0\0    \0");
    EXPECT(zap_base64_a85encode(special, 0, 0, 0, 0), "z+<VdL!!");
    EXPECT(zap_base64_a85encode(special, 1, 0, 0, 0), "zy!!");
    EXPECT(zap_base64_a85encode(special, 0, 0, 1, 0), "z+<VdLz");
    EXPECT(zap_base64_a85encode(special, 0, 0, 0, 1), "<~z+<VdL!!~>");
    EXPECT(zap_base64_a85encode(special, 0, 5, 0, 1), "<~z+<\nVdL!!\n~>");
    EXPECT(zap_base64_a85encode(special, 0, 1, 0, 1), "<~\nz+\n<V\ndL\n!!\n~>");
    EXPECT(zap_base64_a85encode(special, 0, -1, 0, 0), "z\n+\n<\nV\nd\nL\n!\n!");
    EXPECT(zap_base64_a85encode(special, 1, 5, 1, 1), "<~zyz\n~>");
    EXPECT(zap_base64_a85encode(STR(""), 0, 1, 0, 1), "<~\n~>");
    EXPECT(zap_base64_a85decode(STR("z \t\n\r\vy!!~>"), 1, 1, NULL, 1),
           "\0\0\0\0    \0");
    EXPECT(zap_base64_a85decode(STR("z\x00!!"), 0, 0, STR("\0"), 0), "\0\0\0\0\0");
    EXPECT(zap_base64_a85decode(STR("!!"), 0, 0, STR("!"), 0), "\0");
    EXPECT(zap_base64_a85decode(STR("<~~>"), 0, 1, NULL, 1), "");
    EXPECT(zap_base64_a85decode(STR("s8W-!"), 0, 0, NULL, 1), "\xff\xff\xff\xff");

    char all_bytes[256];
    for (size_t i = 0; i < sizeof(all_bytes); i++) {
        all_bytes[i] = (char)i;
    }
    ZapStr input = {sizeof(all_bytes), all_bytes};
    for (int adobe = 0; adobe <= 1; adobe++) {
        ZapStr *encoded = zap_base64_a85encode(&input, 1, 21, 0, adobe);
        expect_string(zap_base64_a85decode(encoded, 1, adobe, NULL, 0), &input);
    }
    for (int z = 0; z <= 1; z++) {
        expect_string(zap_base64_b85decode(zap_base64_b85encode(&input, 0, z), z), &input);
    }

    const ZapStr malformed[] = {
        *STR("v"), *STR("!z"), *STR("!y"), *STR("u"), *STR("uuuuu"),
        *STR("uu"), *STR("!!!!!u"), *STR("!!\f"), *STR("!!\0"),
    };
    for (size_t i = 0; i < sizeof(malformed) / sizeof(malformed[0]); i++) {
        expect_base85_failure(&malformed[i], 0, 1, 0, NULL, 0);
    }
    expect_base85_failure(STR("y"), 0, 0, 0, NULL, 1);
    expect_base85_failure(STR("!! \t"), 0, 0, 0, STR(""), 1);
    expect_base85_failure(STR("<~!!"), 0, 0, 1, NULL, 1);
    expect_base85_failure(STR("<~!!~>\n"), 0, 0, 1, NULL, 1);
    expect_base85_failure(STR("!!\xff"), 0, 0, 0, STR("\xff"), 1);
    expect_base85_failure(STR("0"), 1, 0, 0, NULL, 0);
    expect_base85_failure(STR("~~~~~"), 1, 0, 0, NULL, 0);
    expect_base85_failure(STR("W^Zp|\t"), 1, 0, 0, NULL, 0);
    expect_base85_failure(STR("0"), 2, 0, 0, NULL, 0);
    expect_base85_failure(STR("#####"), 2, 0, 0, NULL, 0);
    expect_base85_failure(STR("w]zP%~"), 2, 0, 0, NULL, 0);
}

int main(void) {
    test_legacy_base64();
    test_python_base64();
    test_python_base64_wrappers();
    test_rfc4648();
    test_base85();
    for (size_t i = 0; i < allocation_count; i++) {
        free(allocations[i]);
    }
    return 0;
}
