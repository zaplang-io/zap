/* Exercise the real `uuid` runtime fragment (`runtime/uuid.inc.c`) with a
 * minimal allocation / exception / crypto harness, under ASan+UBSan. This is the
 * memory-safety gate for the Python-parity epic #1958 — above all #1953: every
 * accessor that reads the 16 raw bytes MUST first confirm the backing `bytes` is
 * exactly 16 long, so a short (or over-long) value RAISES rather than reading
 * past its allocation. The negative cases below pass short/long `ZapStr`s whose
 * ASan red zone sits immediately after `len` bytes: without the `zap_uuid_raw16`
 * guard the 16-byte reads would be a heap-buffer-overflow that ASan traps; with
 * it, each call longjmps out of the stubbed `zap_panic_typed`.
 *
 * It needs only a C compiler (no LLVM), so it runs on any CI host, including the
 * laptop CI that cannot build the precise-Immix codegen (local Docker is
 * banned). The harness holds the assertions; the Rust wrapper builds it, runs
 * it, and fails if it exits non-zero. */

/* POSIX feature-test macros, set BEFORE any system header: the fragment's time
 * paths use clock_gettime(CLOCK_REALTIME) (uuid1/6/7), which glibc's <time.h>
 * hides under a strict `-std=c11` (it defines __STRICT_ANSI__). The real build's
 * top-level TU (zaprt) sets an equivalent feature level before it #includes this
 * fragment; this harness plays that role for the standalone build.
 * _POSIX_C_SOURCE>=199309L is what exposes the realtime clock. */
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 200809L
#endif
#ifndef _DEFAULT_SOURCE
#define _DEFAULT_SOURCE 1
#endif

#include <assert.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <pthread.h>
#include <time.h>

/* Leaks are expected: the stubbed allocators never free (same choice as the
 * other C harnesses), so switch LSan off on Linux while ASan/UBSan stay on. */
const char *__asan_default_options(void) { return "detect_leaks=0"; }

/* ---- the slice of the core runtime ABI that uuid.inc.c depends on ---- */

typedef struct {
    int64_t len;
    char data[];
} ZapStr;

typedef struct {
    int32_t sign;
    uint32_t n;
    uint32_t limb[];
} ZapBigInt;

enum {
    ZAP_EXC_EXCEPTION = 0,
    ZAP_EXC_VALUE_ERROR = 3,
};
#define ZAP_CRY_SHA1 2
#define ZAP_CRY_MD5 3

static jmp_buf g_thrown;
static int g_raised;
static int64_t g_exc_type;
static char g_exc_msg[256];

static ZapStr *zap_str_alloc(int64_t len) {
    /* Size the allocation to EXACTLY `len` payload bytes so ASan's red zone
     * begins right after them — a 16-byte read on a short value is then an
     * out-of-bounds access ASan would trap if the guard were missing. */
    ZapStr *s = (ZapStr *)malloc(sizeof(ZapStr) + (size_t)(len < 0 ? 0 : len));
    assert(s);
    s->len = len;
    return s;
}

static void *zap_str_new(const char *data, int64_t len) {
    ZapStr *s = zap_str_alloc(len);
    if (len > 0)
        memcpy(s->data, data, (size_t)len);
    return s;
}

void zap_panic_typed(int64_t type, void *value) {
    const ZapStr *s = (const ZapStr *)value;
    g_raised = 1;
    g_exc_type = type;
    size_t n = (size_t)(s->len < (int64_t)sizeof(g_exc_msg) - 1 ? s->len
                                                                : (int64_t)sizeof(g_exc_msg) - 1);
    memcpy(g_exc_msg, s->data, n);
    g_exc_msg[n] = '\0';
    longjmp(g_thrown, 1);
}

static ZapBigInt *zap_big_make(int sign, const uint32_t *limbs, uint32_t n) {
    while (n && limbs[n - 1] == 0)
        n--;
    ZapBigInt *v = (ZapBigInt *)malloc(sizeof(ZapBigInt) + (size_t)n * sizeof(uint32_t));
    assert(v);
    v->sign = n ? sign : 0;
    v->n = n;
    if (n)
        memcpy(v->limb, limbs, (size_t)n * sizeof(uint32_t));
    return v;
}

static ZapBigInt *big_from_u128_bytes(const uint8_t b[16]) {
    uint32_t limbs[4];
    for (int w = 0; w < 4; w++) {
        int base = (3 - w) * 4;
        limbs[w] = ((uint32_t)b[base] << 24) | ((uint32_t)b[base + 1] << 16) |
                   ((uint32_t)b[base + 2] << 8) | (uint32_t)b[base + 3];
    }
    return zap_big_make(1, limbs, 4);
}

/* A deterministic, non-cryptographic entropy stub: the uuid3/5 hash vectors are
 * not asserted here (the Zap golden covers the real digests), so a fixed stream
 * is enough to drive v1/v4/v6/v7/v8 and getnode through their code paths. */
static void zap_crypto_fill_random(uint8_t *buf, size_t n) {
    static uint8_t ctr = 0;
    for (size_t i = 0; i < n; i++)
        buf[i] = ctr++;
}

/* A tiny deterministic "hash" stub standing in for MD5 / SHA-1: it only needs to
 * fill >=16 bytes so uuid3/5 return a well-formed value. */
typedef struct {
    int algo;
    uint32_t acc;
} zap_hash_ctx;

static void zap_hash_ctx_init(zap_hash_ctx *c, int algo) {
    c->algo = algo;
    c->acc = (uint32_t)(algo * 2654435761u + 0x9e3779b9u);
}
static void zap_hash_ctx_update(zap_hash_ctx *c, const uint8_t *d, size_t n) {
    for (size_t i = 0; i < n; i++)
        c->acc = c->acc * 31u + d[i];
}
static void zap_hash_ctx_final(const zap_hash_ctx *c, uint8_t *out) {
    uint32_t x = c->acc;
    for (int i = 0; i < 64; i++) {
        x = x * 1103515245u + 12345u;
        out[i] = (uint8_t)(x >> 24);
    }
}

/* `zap_uuid_nanoid` (#2156) reads whole UTF-8 characters from the alphabet and
 * may bail on allocation overflow. In the real build both helpers precede this
 * fragment in zaprt.c (`zap_utf8_width` is array.inc.c's static UTF-8 lead-byte
 * width; `zap_oom` aborts); stub them here so the fragment links standalone.
 * `zap_utf8_width` mirrors the real definition exactly. */
static int zap_utf8_width(unsigned char c) {
    if (c < 0x80) {
        return 1;
    }
    if ((c >> 5) == 0x6) {
        return 2;
    }
    if ((c >> 4) == 0xE) {
        return 3;
    }
    if ((c >> 3) == 0x1E) {
        return 4;
    }
    return 1;
}
__attribute__((noreturn)) static void zap_oom(const char *detail) {
    (void)detail;
    abort();
}

/* The real fragment under test. */
#include "../src/runtime/uuid.inc.c"

/* ---- assertion helpers ---- */

static int g_checks;
static int g_fails;

#define CHECK(cond, msg)                                                        \
    do {                                                                        \
        g_checks++;                                                             \
        if (!(cond)) {                                                          \
            g_fails++;                                                          \
            fprintf(stderr, "FAIL: %s (%s:%d)\n", (msg), __FILE__, __LINE__);   \
        }                                                                       \
    } while (0)

static ZapStr *mk(const uint8_t *b, int64_t len) {
    return (ZapStr *)zap_str_new((const char *)b, len);
}

static const uint8_t DNS[16] = {0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1,
                                0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8};

/* Run `thunk(arg)` under setjmp; return 1 if it raised (longjmp), 0 otherwise. */
typedef void (*accessor_fn)(void *);
static int raised_calling(accessor_fn fn, void *arg) {
    g_raised = 0;
    if (setjmp(g_thrown) == 0) {
        fn(arg);
        return 0;
    }
    return g_raised;
}

/* Thin wrappers so every accessor shares one `void(*)(void*)` signature. */
static void call_version(void *r) { (void)zap_uuid_version(r); }
static void call_variant(void *r) { (void)zap_uuid_variant(r); }
static void call_bytes_le(void *r) { (void)zap_uuid_bytes_le(r); }
static void call_int(void *r) { (void)zap_uuid_int(r); }
static void call_hex(void *r) { (void)zap_uuid_hex(r); }
static void call_urn(void *r) { (void)zap_uuid_urn(r); }
static void call_format(void *r) { (void)zap_uuid_format(r); }
static void call_field0(void *r) { (void)zap_uuid_field(r, 0); }
static void call_field5(void *r) { (void)zap_uuid_field(r, 5); }
static void call_field7(void *r) { (void)zap_uuid_field(r, 7); }

static accessor_fn ALL_ACCESSORS[] = {
    call_version, call_variant, call_bytes_le, call_int, call_hex,
    call_urn, call_format, call_field0, call_field5, call_field7,
};
static const size_t N_ACCESSORS = sizeof(ALL_ACCESSORS) / sizeof(ALL_ACCESSORS[0]);

int main(void) {
    /* ---- #1953: the memory-safety guard. A short or over-long value makes
     * EVERY raw-reading accessor raise (never read past the allocation). ASan
     * is watching the reads; the test is both "it raised" and "no overflow". */
    const int64_t bad_lens[] = {0, 1, 3, 15, 17, 32};
    uint8_t filler[32];
    for (size_t i = 0; i < sizeof(filler); i++)
        filler[i] = (uint8_t)(0xA0 + i);
    for (size_t li = 0; li < sizeof(bad_lens) / sizeof(bad_lens[0]); li++) {
        int64_t len = bad_lens[li];
        for (size_t ai = 0; ai < N_ACCESSORS; ai++) {
            ZapStr *bad = mk(filler, len);
            int raised = raised_calling(ALL_ACCESSORS[ai], bad);
            CHECK(raised, "short/long value accessor must raise ValueError");
            CHECK(g_exc_type == ZAP_EXC_VALUE_ERROR, "guard raises ValueError");
        }
    }

    /* A valid 16-byte value: NO accessor raises. */
    for (size_t ai = 0; ai < N_ACCESSORS; ai++) {
        ZapStr *ok = mk(DNS, 16);
        int raised = raised_calling(ALL_ACCESSORS[ai], ok);
        CHECK(!raised, "valid 16-byte accessor must not raise");
    }

    /* ---- #1956: accessor values over the fixed v1 DNS namespace UUID. ---- */
    ZapStr *dns = mk(DNS, 16);
    CHECK(zap_uuid_version(dns) == 1, "DNS version nibble is 1");
    CHECK(zap_uuid_variant(dns) == 1, "DNS variant is RFC 4122");
    CHECK(zap_uuid_field(dns, 0) == 1806153744LL, "DNS time_low");
    CHECK(zap_uuid_field(dns, 1) == 40365LL, "DNS time_mid");
    CHECK(zap_uuid_field(dns, 2) == 4561LL, "DNS time_hi_version");
    CHECK(zap_uuid_field(dns, 3) == 128LL, "DNS clock_seq_hi_variant");
    CHECK(zap_uuid_field(dns, 4) == 180LL, "DNS clock_seq_low");
    CHECK(zap_uuid_field(dns, 5) == 825973027016LL, "DNS node");
    CHECK(zap_uuid_field(dns, 6) == 180LL, "DNS clock_seq");
    CHECK(zap_uuid_field(dns, 7) == 131059232331511824LL, "DNS time (v1 layout)");
    ZapStr *ble = (ZapStr *)zap_uuid_bytes_le(dns);
    CHECK(ble->len == 16, "bytes_le is 16 bytes");
    static const uint8_t DNS_LE[16] = {0x10, 0xb8, 0xa7, 0x6b, 0xad, 0x9d, 0xd1, 0x11,
                                       0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8};
    CHECK(memcmp(ble->data, DNS_LE, 16) == 0, "bytes_le byte order");
    ZapBigInt *iv = (ZapBigInt *)zap_uuid_int(dns);
    /* 0x6ba7b8109dad11d180b400c04fd430c8 as big-endian 32-bit limbs. */
    CHECK(iv->sign == 1 && iv->n == 4, "int is a positive 4-limb bigint");
    CHECK(iv->limb[0] == 0x4fd430c8u && iv->limb[3] == 0x6ba7b810u, "int limb order");

    /* ---- the field-selector bounds: an out-of-range selector raises. ---- */
    g_raised = 0;
    if (setjmp(g_thrown) == 0) {
        (void)zap_uuid_field(dns, 99);
        CHECK(0, "field(99) must raise");
    } else {
        CHECK(g_raised, "field(99) raised");
    }

    /* ---- #1955: constructors validate and round-trip. ---- */
    /* from_bytes of a short value raises (never reads 16). */
    g_raised = 0;
    if (setjmp(g_thrown) == 0) {
        ZapStr *shortb = mk(filler, 3);
        (void)zap_uuid_from_bytes(shortb, -1);
        CHECK(0, "from_bytes(short) must raise");
    } else {
        CHECK(g_raised, "from_bytes(short) raised");
    }
    /* from_bytes of the 16 DNS bytes round-trips to DNS. */
    ZapStr *fb = (ZapStr *)zap_uuid_from_bytes(mk(DNS, 16), -1);
    CHECK(fb->len == 16 && memcmp(fb->data, DNS, 16) == 0, "from_bytes round-trips");
    /* from_bytes_le is the inverse of bytes_le. */
    ZapStr *fble = (ZapStr *)zap_uuid_from_bytes_le(mk(DNS_LE, 16), -1);
    CHECK(fble->len == 16 && memcmp(fble->data, DNS, 16) == 0, "from_bytes_le round-trips");
    /* from_int of the DNS integer round-trips. */
    ZapStr *fi = (ZapStr *)zap_uuid_from_int(big_from_u128_bytes(DNS), -1);
    CHECK(fi->len == 16 && memcmp(fi->data, DNS, 16) == 0, "from_int round-trips");
    /* from_int rejects a negative / too-wide value. */
    g_raised = 0;
    if (setjmp(g_thrown) == 0) {
        uint32_t five_limbs[5] = {1, 2, 3, 4, 5};
        (void)zap_uuid_from_int(zap_big_make(1, five_limbs, 5), -1);
        CHECK(0, "from_int(>=2**128) must raise");
    } else {
        CHECK(g_raised, "from_int(>=2**128) raised");
    }
    /* from_fields packs the six DNS fields back to DNS. */
    ZapStr *ff = (ZapStr *)zap_uuid_from_fields(1806153744LL, 40365LL, 4561LL,
                                                128LL, 180LL, 825973027016LL, -1);
    CHECK(ff->len == 16 && memcmp(ff->data, DNS, 16) == 0, "from_fields round-trips");

    /* ---- parse: every surface form, plus a malformed value that raises. ---- */
    const char *forms[] = {
        "6ba7b810-9dad-11d1-80b4-00c04fd430c8",
        "urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8",
        "{6ba7b810-9dad-11d1-80b4-00c04fd430c8}",
        "6ba7b8109dad11d180b400c04fd430c8",
        "6BA7B810-9DAD-11D1-80B4-00C04FD430C8",
    };
    for (size_t i = 0; i < sizeof(forms) / sizeof(forms[0]); i++) {
        ZapStr *p = (ZapStr *)zap_uuid_parse(mk((const uint8_t *)forms[i],
                                                (int64_t)strlen(forms[i])));
        CHECK(p->len == 16 && memcmp(p->data, DNS, 16) == 0, "parse surface form -> DNS");
    }
    g_raised = 0;
    if (setjmp(g_thrown) == 0) {
        const char *bad = "not-a-uuid";
        (void)zap_uuid_parse(mk((const uint8_t *)bad, (int64_t)strlen(bad)));
        CHECK(0, "parse(malformed) must raise");
    } else {
        CHECK(g_raised, "parse(malformed) raised");
    }

    /* ---- #1957: generators produce 16-byte, correctly-stamped values. ---- */
    ZapStr *u4 = (ZapStr *)zap_uuid_v4();
    CHECK(u4->len == 16 && zap_uuid_version(u4) == 4 && zap_uuid_variant(u4) == 1, "uuid4 v/var");
    ZapStr *u1 = (ZapStr *)zap_uuid_v1(825973027016LL, 180LL);
    CHECK(u1->len == 16 && zap_uuid_version(u1) == 1 && zap_uuid_variant(u1) == 1, "uuid1 v/var");
    CHECK(zap_uuid_field(u1, 5) == 825973027016LL, "uuid1 explicit node");
    CHECK(zap_uuid_field(u1, 6) == 180LL, "uuid1 explicit clock_seq");
    ZapStr *u6 = (ZapStr *)zap_uuid_v6(-1, -1);
    CHECK(u6->len == 16 && zap_uuid_version(u6) == 6 && zap_uuid_variant(u6) == 1, "uuid6 v/var");
    ZapStr *u8 = (ZapStr *)zap_uuid_v8(-1, -1, -1);
    CHECK(u8->len == 16 && zap_uuid_version(u8) == 8 && zap_uuid_variant(u8) == 1, "uuid8 v/var");
    /* uuid7 is strictly monotonic within the process. */
    ZapStr *a = (ZapStr *)zap_uuid_v7();
    ZapStr *b = (ZapStr *)zap_uuid_v7();
    CHECK(zap_uuid_version(a) == 7 && zap_uuid_variant(a) == 1, "uuid7 v/var");
    CHECK(memcmp(b->data, a->data, 16) > 0, "uuid7 is strictly increasing");
    /* getnode is stable and sets the multicast bit (never a hardware MAC). */
    int64_t n1 = zap_uuid_getnode();
    int64_t n2 = zap_uuid_getnode();
    CHECK(n1 == n2, "getnode is process-stable");
    CHECK((n1 & 0x010000000000LL) != 0, "getnode sets the multicast bit");

    /* nil / max fixed values. */
    ZapStr *nil = (ZapStr *)zap_uuid_nil();
    ZapStr *mx = (ZapStr *)zap_uuid_max();
    CHECK(nil->len == 16, "nil is 16 bytes");
    CHECK(mx->len == 16, "max is 16 bytes");
    uint8_t zero[16] = {0};
    uint8_t ones[16];
    memset(ones, 0xff, 16);
    CHECK(memcmp(nil->data, zero, 16) == 0, "nil is all zero");
    CHECK(memcmp(mx->data, ones, 16) == 0, "max is all ones");
    CHECK(zap_uuid_variant(nil) == 0, "nil variant is NCS");
    CHECK(zap_uuid_variant(mx) == 3, "max variant is future");

    /* uuid3 / uuid5 return 16-byte values stamped with the right version (the
     * digest itself is stubbed, so only shape/stamp is asserted here). */
    ZapStr *u3 = (ZapStr *)zap_uuid_v3(mk(DNS, 16), mk((const uint8_t *)"x", 1));
    ZapStr *u5 = (ZapStr *)zap_uuid_v5(mk(DNS, 16), mk((const uint8_t *)"x", 1));
    CHECK(u3->len == 16 && zap_uuid_version(u3) == 3 && zap_uuid_variant(u3) == 1, "uuid3 v/var");
    CHECK(u5->len == 16 && zap_uuid_version(u5) == 5 && zap_uuid_variant(u5) == 1, "uuid5 v/var");

    /* ---- #2156: nanoid draws whole CHARACTERS, not bytes. A single-character
     * alphabet is deterministic at every UTF-8 width, and the result is valid
     * UTF-8 of exactly `size` characters. */
    struct {
        const char *al;
        int64_t size;
        const char *want;
    } nano_det[] = {
        {"a", 5, "aaaaa"},                                   /* 1-byte */
        {"\xC3\xA9", 5, "\xC3\xA9\xC3\xA9\xC3\xA9\xC3\xA9\xC3\xA9"}, /* é*5 */
        {"\xE2\x99\xA5", 3, "\xE2\x99\xA5\xE2\x99\xA5\xE2\x99\xA5"}, /* ♥*3 */
        {"\xF0\x9F\x99\x82", 4,
         "\xF0\x9F\x99\x82\xF0\x9F\x99\x82\xF0\x9F\x99\x82\xF0\x9F\x99\x82"}, /* 🙂*4 */
    };
    for (size_t i = 0; i < sizeof(nano_det) / sizeof(nano_det[0]); i++) {
        ZapStr *r = (ZapStr *)zap_uuid_nanoid(
            mk((const uint8_t *)nano_det[i].al, (int64_t)strlen(nano_det[i].al)),
            nano_det[i].size);
        CHECK(r->len == (int64_t)strlen(nano_det[i].want) &&
                  memcmp(r->data, nano_det[i].want, (size_t)r->len) == 0,
              "nanoid single-char alphabet is deterministic + valid UTF-8");
    }
    /* size == 0 yields "" even for a multibyte alphabet. */
    {
        ZapStr *r = (ZapStr *)zap_uuid_nanoid(mk((const uint8_t *)"\xC3\xA9", 2), 0);
        CHECK(r->len == 0, "nanoid size 0 is empty");
    }
    /* The 1..256 limit counts CHARACTERS: a 256-character two-byte alphabet
     * (512 bytes) is accepted; 257 raises the catchable ValueError. */
    {
        char a256[512];
        for (int i = 0; i < 256; i++) {
            a256[2 * i] = (char)0xC3;
            a256[2 * i + 1] = (char)0xA9;
        }
        ZapStr *r = (ZapStr *)zap_uuid_nanoid(mk((const uint8_t *)a256, 512), 3);
        CHECK(r->len == 6, "nanoid 256-char (512-byte) alphabet accepted");

        char a257[514];
        memcpy(a257, a256, 512);
        a257[512] = (char)0xC3;
        a257[513] = (char)0xA9;
        g_raised = 0;
        if (setjmp(g_thrown) == 0) {
            (void)zap_uuid_nanoid(mk((const uint8_t *)a257, 514), 4);
            CHECK(0, "nanoid 257-char alphabet must raise");
        } else {
            CHECK(g_raised && g_exc_type == ZAP_EXC_VALUE_ERROR,
                  "nanoid 257-char alphabet raises ValueError");
        }
    }
    /* Empty alphabet and negative size keep raising the catchable ValueError. */
    g_raised = 0;
    if (setjmp(g_thrown) == 0) {
        (void)zap_uuid_nanoid(mk((const uint8_t *)"", 0), 4);
        CHECK(0, "nanoid empty alphabet must raise");
    } else {
        CHECK(g_raised && g_exc_type == ZAP_EXC_VALUE_ERROR,
              "nanoid empty alphabet raises ValueError");
    }
    g_raised = 0;
    if (setjmp(g_thrown) == 0) {
        (void)zap_uuid_nanoid(mk((const uint8_t *)"\xC3\xA9", 2), -1);
        CHECK(0, "nanoid negative size must raise");
    } else {
        CHECK(g_raised && g_exc_type == ZAP_EXC_VALUE_ERROR,
              "nanoid negative size raises ValueError");
    }

    if (g_fails == 0) {
        printf("zapuuid_test: all %d checks passed\n", g_checks);
        return 0;
    }
    fprintf(stderr, "zapuuid_test: %d/%d checks FAILED\n", g_fails, g_checks);
    return 1;
}
