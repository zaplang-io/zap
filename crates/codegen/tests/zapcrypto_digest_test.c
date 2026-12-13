/* Exercise the real portable digest runtime with a minimal allocation and
 * exception harness. The Zap golden also exercises the compiler ABI and GC. */
#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE 1
#define ZAP_PLATFORM_POSIX 1
#define ZAP_O_BINARY 0

#include <assert.h>
#include <errno.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef struct {
    int64_t len;
    char data[];
} ZapStr;

typedef struct {
    int64_t len;
} ZapList;

enum {
    ZAP_EXC_VALUE_ERROR,
    ZAP_EXC_TYPE_ERROR,
    ZAP_EXC_MEMORY_ERROR,
    ZAP_EXC_OS_ERROR,
    /* Added for the #1948 secrets entry points compiled in crypto.inc.c
     * (choice_index raises IndexError; randbits raises OverflowError). */
    ZAP_EXC_INDEX_ERROR,
    ZAP_EXC_OVERFLOW_ERROR,
};
static void *allocations[512];
static size_t allocation_count;
static jmp_buf raised;
static int64_t exception;

static void *zap_buf(int64_t n) {
    assert(allocation_count < sizeof(allocations) / sizeof(allocations[0]));
    void *p = malloc((size_t)n);
    assert(p);
    allocations[allocation_count++] = p;
    return p;
}

static ZapStr *zap_str_alloc(int64_t len) {
    ZapStr *s = zap_buf((int64_t)sizeof(ZapStr) + len);
    s->len = len;
    return s;
}

static void *zap_str_new(const char *data, int64_t len) {
    ZapStr *s = zap_str_alloc(len);
    memcpy(s->data, data, (size_t)len);
    return s;
}

static void *zap_str_adopt(char *data, int64_t len) {
    return zap_str_new(data, len);
}

static _Noreturn void zap_panic_typed(int64_t type, void *value) {
    (void)value;
    exception = type;
    longjmp(raised, 1);
}

static const char *zap_sys_cstr(const ZapStr *s, const char *op) {
    (void)op;
    char *path = zap_buf(s->len + 1);
    memcpy(path, s->data, (size_t)s->len);
    path[s->len] = 0;
    return path;
}

static _Noreturn void zap_sys_fail_path(const char *op, int error, const char *path) {
    (void)op;
    (void)error;
    (void)path;
    zap_panic_typed(ZAP_EXC_OS_ERROR, NULL);
}

/* The #1948 secrets bigint entry points (randbits / randbelow) compiled into
 * crypto.inc.c reference the arbitrary-precision integer runtime from zaprt.c.
 * This isolation harness only exercises the self-contained digest core, so
 * these are minimal stubs that let the fragment compile and link; the bigint
 * entry points themselves are covered by the goldens. */
typedef struct {
    int32_t sign;
    uint32_t n;
    uint32_t limb[];
} ZapBigInt;

static void *zap_big_make(int sign, const uint32_t *limbs, uint32_t n) {
    while (n && limbs[n - 1] == 0) {
        n--;
    }
    ZapBigInt *v = zap_buf((int64_t)(sizeof(ZapBigInt) + (size_t)n * sizeof(uint32_t)));
    v->sign = n ? (sign < 0 ? -1 : 1) : 0;
    v->n = n;
    if (n) {
        memcpy(v->limb, limbs, (size_t)n * sizeof(uint32_t));
    }
    return v;
}

static int64_t zap_bigint_cmp(void *ap, void *bp) {
    (void)ap;
    (void)bp;
    return 0;
}

#include "../src/runtime/crypto.inc.c"

#define TEXT(s) zap_str_new((s), (int64_t)(sizeof(s) - 1))

static void equal(const ZapStr *a, const ZapStr *b) {
    assert(a->len == b->len);
    assert(memcmp(a->data, b->data, (size_t)a->len) == 0);
}

static void check_algorithms(void) {
    const struct {
        const char *name;
        int64_t digest_size;
        int64_t block_size;
        void *(*oneshot)(void *);
    } cases[] = {
        {"md5", 16, 64, zap_crypto_md5},
        {"sha1", 20, 64, zap_crypto_sha1},
        {"sha224", 28, 64, zap_crypto_sha224},
        {"sha256", 32, 64, zap_crypto_sha256},
        {"sha384", 48, 128, zap_crypto_sha384},
        {"sha512", 64, 128, zap_crypto_sha512},
    };
    for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); ++i) {
        void *name = zap_str_new(cases[i].name, (int64_t)strlen(cases[i].name));
        void *h = zap_crypto_new_named(name);
        void *empty = TEXT("");
        void *abc = TEXT("abc");
        equal(zap_crypto_hash_name(h), name);
        assert(zap_crypto_hash_digest_size(h) == cases[i].digest_size);
        assert(zap_crypto_hash_block_size(h) == cases[i].block_size);
        equal(zap_crypto_hexdigest(h), cases[i].oneshot(empty));
        zap_crypto_update(h, abc);
        equal(zap_crypto_hexdigest(h), cases[i].oneshot(abc));
        assert(((ZapStr *)zap_crypto_digest(h))->len == cases[i].digest_size);
    }
}

static void check_copy(void) {
    void *h = zap_crypto_new_named(TEXT("SHA256"));
    equal(zap_crypto_hash_name(h), TEXT("sha256"));
    assert(zap_crypto_hash_digest_size(h) == 32);
    assert(zap_crypto_hash_block_size(h) == 64);
    zap_crypto_update(h, TEXT("ab"));
    void *copy = zap_crypto_hash_copy(h);
    zap_crypto_update(h, TEXT("c"));
    equal(zap_crypto_hexdigest(copy), zap_crypto_sha256(TEXT("ab")));
    zap_crypto_update(copy, TEXT("d"));
    equal(zap_crypto_hexdigest(h), TEXT("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    equal(zap_crypto_hexdigest(copy), zap_crypto_sha256(TEXT("abd")));
}

static void check_context_families(void) {
    void *hash = zap_crypto_new_named(TEXT("md5"));
    void *hmac = zap_crypto_hmac_new(TEXT("sha256"), TEXT("key"));
    if (setjmp(raised) == 0) {
        (void)zap_crypto_context_payload(hash, sizeof(zap_hmac_ctx), ZAP_CRYPTO_HMAC_TAG);
        assert(!"accepted an incompatible digest family");
    }
    assert(exception == ZAP_EXC_TYPE_ERROR);
    if (setjmp(raised) == 0) {
        (void)zap_crypto_context_payload(hmac, sizeof(ZapHashHandle), ZAP_CRYPTO_HASH_TAG);
        assert(!"accepted an incompatible digest family");
    }
    assert(exception == ZAP_EXC_TYPE_ERROR);
    if (setjmp(raised) == 0) {
        (void)zap_crypto_new_named(TEXT("sha256\0"));
        assert(!"accepted an unknown digest name");
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
}

static void check_files(void) {
    char filename[] = "/tmp/zap-digest-test.XXXXXX";
    int fd = mkstemp(filename);
    assert(fd >= 0);
    void *path = zap_str_new(filename, (int64_t)strlen(filename));
    void *name = TEXT("SHA512");
    equal(zap_crypto_hexdigest(zap_crypto_file_digest(path, name)), zap_crypto_sha512(TEXT("")));

    uint8_t data[16385];
    for (size_t i = 0; i < sizeof(data); ++i) {
        data[i] = (uint8_t)i;
    }
    for (size_t len = sizeof(data) - 2; len <= sizeof(data); ++len) {
        assert(ftruncate(fd, 0) == 0);
        assert(lseek(fd, 0, SEEK_SET) == 0);
        for (size_t off = 0; off < len;) {
            ssize_t count = write(fd, data + off, len - off);
            assert(count > 0);
            off += (size_t)count;
        }
        void *h = zap_crypto_file_digest(path, name);
        equal(zap_crypto_hexdigest(h), zap_crypto_sha512(zap_str_new((const char *)data, (int64_t)len)));
        assert(zap_crypto_hash_block_size(h) == 128);
    }
    assert(close(fd) == 0 && unlink(filename) == 0);
    if (setjmp(raised) == 0) {
        (void)zap_crypto_file_digest(path, name);
        assert(!"accepted a missing path");
    }
    assert(exception == ZAP_EXC_OS_ERROR);
}

int main(void) {
    check_algorithms();
    check_copy();
    check_context_families();
    check_files();
    for (size_t i = 0; i < allocation_count; ++i) {
        free(allocations[i]);
    }
    return 0;
}
