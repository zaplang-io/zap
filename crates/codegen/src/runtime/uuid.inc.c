/* ===========================================================================
 * uuid.inc.c — the `uuid` stdlib module runtime (ticket #975, D-0232/D-0233;
 * Python-parity epic #1958: #1953/#1954/#1955/#1956/#1957).
 *
 * RFC 4122 / RFC 9562 UUIDs (v1/v3/v4/v5/v6/v7/v8, parse, nil, max, the
 * Appendix C namespace constants, the full CPython constructor/accessor/
 * generator surface) plus NanoID (ai/nanoid semantics). A UUID value is 16 raw
 * bytes returned as a `bytes` ZapStr; the Zap-level `Uuid` prelude struct
 * (crates/syntax/src/parser.rs PRELUDE_SRC) wraps those bytes and the accessors
 * below format / inspect them.
 *
 * This fragment is textually `#include`d by zaprt.c AFTER crypto.inc.c, so it
 * reuses that file's primitives directly rather than duplicating them:
 *   - entropy      : zap_crypto_fill_random()  (the OS CSPRNG: getentropy /
 *                    /dev/urandom / BCryptGenRandom)
 *   - MD5 / SHA-1  : zap_hash_ctx_{init,update,final}() with ZAP_CRY_MD5 /
 *                    ZAP_CRY_SHA1 (used by uuid3 / uuid5)
 *   - bigint       : zap_big_make() + the ZapBigInt {sign,n,limb[]} layout
 *                    (defined earlier in zaprt.c) for the 128-bit `int` accessor
 *                    and the `uuid.from_int` constructor.
 * Core runtime helpers (ZapStr, zap_str_alloc/new, zap_panic_typed, the
 * ZAP_EXC_* codes, pthread_mutex_t) come from earlier in the single translation
 * unit. <time.h> and <pthread.h> are included at the top of zaprt.c.
 * =========================================================================== */

/* Set the RFC 4122 version nibble (high nibble of byte 6) and the variant bits
 * (top two bits of byte 8 = 10b), in place, on a 16-byte buffer. */
static void zap_uuid_stamp(uint8_t *b, int version) {
    b[6] = (uint8_t)((b[6] & 0x0f) | ((version & 0x0f) << 4));
    b[8] = (uint8_t)((b[8] & 0x3f) | 0x80);
}

/* Raise a catchable ValueError with a fixed message. */
static void zap_uuid_raise(const char *m) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
}

/* Memory-safety guard (#1953): every accessor that reads the 16-byte
 * representation first confirms the backing `bytes` is exactly 16 long. A valid
 * `Uuid` always satisfies this — construction is validated (@validate on the
 * prelude `raw` field) and `raw` is read-only — so this never fires in a
 * well-formed program; it exists so the accessor can never read past the
 * allocation even if reached with a short value (the issue's ASan case). */
static const uint8_t *zap_uuid_raw16(void *raw) {
    ZapStr *r = (ZapStr *)raw;
    if (r->len != 16)
        zap_uuid_raise("uuid: value is not a 16-byte UUID");
    return (const uint8_t *)r->data;
}

/* Wall-clock milliseconds since the Unix epoch (for uuid7). */
static int64_t zap_uuid_unix_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000LL + (int64_t)ts.tv_nsec / 1000000LL;
}

/* 100-ns ticks since the Gregorian epoch (1582-10-15 00:00 UTC), for uuid1/6.
 * Offset from the Unix epoch is 0x01B21DD213814000 (122192928000000000). */
static uint64_t zap_uuid_greg_ticks(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (uint64_t)ts.tv_sec * 10000000ULL +
           (uint64_t)ts.tv_nsec / 100ULL + 0x01B21DD213814000ULL;
}

/* ---- process-global generator state (#1957) ----
 * A single mutex serializes the monotonic-counter / last-timestamp updates for
 * the time-based generators so their values stay strictly increasing across
 * coroutines and OS threads. `g_uuid_node` is drawn once per process — no
 * hardware MAC is ever read (D-0232) — with the multicast/local bit set, which
 * is exactly what getnode() returns. */
static pthread_mutex_t g_uuid_mu = PTHREAD_MUTEX_INITIALIZER;
static int g_uuid_node_set = 0;
static uint64_t g_uuid_node = 0; /* 48-bit */
static int g_uuid_v1_has = 0;
static uint64_t g_uuid_v1_last = 0; /* last 60-bit gregorian ticks, v1 */
static int g_uuid_v6_has = 0;
static uint64_t g_uuid_v6_last = 0; /* last 60-bit gregorian ticks, v6 */
static int g_uuid_v7_has = 0;
static uint64_t g_uuid_v7_last_ms = 0;
static uint64_t g_uuid_v7_counter = 0; /* 42-bit monotonic counter */

/* getnode(): a stable 48-bit node drawn once per process (never a real MAC —
 * D-0232), with the multicast/local bit set so it is clearly a software node.
 * Returns the same value on every call within the process. */
int64_t zap_uuid_getnode(void) {
    pthread_mutex_lock(&g_uuid_mu);
    if (!g_uuid_node_set) {
        uint8_t r[6];
        zap_crypto_fill_random(r, 6);
        uint64_t node = 0;
        for (int i = 0; i < 6; i++)
            node = (node << 8) | r[i];
        node |= 0x010000000000ULL; /* multicast/local bit */
        g_uuid_node = node & 0xffffffffffffULL;
        g_uuid_node_set = 1;
    }
    uint64_t n = g_uuid_node;
    pthread_mutex_unlock(&g_uuid_mu);
    return (int64_t)n;
}

/* ---- generators (each returns a 16-byte `bytes` ZapStr) ---- */

void *zap_uuid_v4(void) {
    ZapStr *s = zap_str_alloc(16);
    zap_crypto_fill_random((uint8_t *)s->data, 16);
    zap_uuid_stamp((uint8_t *)s->data, 4);
    return s;
}

/* uuid7 (RFC 9562 §5.7), monotonic within a process (#1957). Layout: 48-bit
 * unix-ms timestamp, then a 42-bit dedicated counter occupying the most
 * significant random bits (12 bits of rand_a + the top 30 bits of rand_b) so a
 * counter increment strictly dominates the 32 trailing random bits; the low 32
 * bits of rand_b are fresh entropy. Within one millisecond the counter is bumped
 * (never re-randomized), and a clock that does not advance or steps backward
 * freezes the timestamp, so successive values strictly increase. */
void *zap_uuid_v7(void) {
    uint64_t ums = (uint64_t)zap_uuid_unix_ms();
    uint64_t counter;
    pthread_mutex_lock(&g_uuid_mu);
    if (!g_uuid_v7_has || ums > g_uuid_v7_last_ms) {
        uint8_t r[6];
        zap_crypto_fill_random(r, 6);
        counter = 0;
        for (int i = 0; i < 6; i++)
            counter = (counter << 8) | r[i];
        counter &= 0x1FFFFFFFFFFULL; /* 41-bit seed: headroom in the 42-bit field */
    } else {
        ums = g_uuid_v7_last_ms; /* freeze on equal-or-backward clock */
        counter = g_uuid_v7_counter + 1;
        if (counter > 0x3FFFFFFFFFFULL) { /* 42-bit overflow: advance the ms */
            ums = g_uuid_v7_last_ms + 1;
            uint8_t r[6];
            zap_crypto_fill_random(r, 6);
            counter = 0;
            for (int i = 0; i < 6; i++)
                counter = (counter << 8) | r[i];
            counter &= 0x1FFFFFFFFFFULL;
        }
    }
    g_uuid_v7_has = 1;
    g_uuid_v7_last_ms = ums;
    g_uuid_v7_counter = counter;
    pthread_mutex_unlock(&g_uuid_mu);

    ZapStr *s = zap_str_alloc(16);
    uint8_t *b = (uint8_t *)s->data;
    b[0] = (uint8_t)(ums >> 40);
    b[1] = (uint8_t)(ums >> 32);
    b[2] = (uint8_t)(ums >> 24);
    b[3] = (uint8_t)(ums >> 16);
    b[4] = (uint8_t)(ums >> 8);
    b[5] = (uint8_t)(ums);
    uint16_t rand_a = (uint16_t)((counter >> 30) & 0x0fff);
    b[6] = (uint8_t)((rand_a >> 8) & 0x0f);
    b[7] = (uint8_t)(rand_a & 0xff);
    uint32_t counter_low30 = (uint32_t)(counter & 0x3fffffffUL);
    uint8_t rr[4];
    zap_crypto_fill_random(rr, 4);
    uint32_t tail = ((uint32_t)rr[0] << 24) | ((uint32_t)rr[1] << 16) |
                    ((uint32_t)rr[2] << 8) | (uint32_t)rr[3];
    uint64_t low = ((uint64_t)counter_low30 << 32) | (uint64_t)tail; /* 62 bits */
    b[8] = (uint8_t)((low >> 56) & 0x3f);
    b[9] = (uint8_t)(low >> 48);
    b[10] = (uint8_t)(low >> 40);
    b[11] = (uint8_t)(low >> 32);
    b[12] = (uint8_t)(low >> 24);
    b[13] = (uint8_t)(low >> 16);
    b[14] = (uint8_t)(low >> 8);
    b[15] = (uint8_t)(low);
    zap_uuid_stamp(b, 7);
    return s;
}

/* uuid1 (RFC 4122 §4.2): 60-bit Gregorian timestamp, 14-bit clock sequence,
 * 48-bit node. `node_arg`/`clock_seq_arg` are the explicit values or -1 when
 * omitted; an omitted node uses the stable per-process getnode() (random, no
 * MAC), an omitted clock sequence is random. A process-global last-timestamp
 * guard makes `time` increase even when the clock does not advance (#1957). */
void *zap_uuid_v1(int64_t node_arg, int64_t clock_seq_arg) {
    if (node_arg >= 0 && (uint64_t)node_arg > 0xffffffffffffULL)
        zap_uuid_raise("uuid.uuid1: node out of range (0 <= node < 2**48)");
    if (clock_seq_arg >= 0 && (uint64_t)clock_seq_arg > 0x3fffULL)
        zap_uuid_raise("uuid.uuid1: clock_seq out of range (0 <= clock_seq < 2**14)");
    pthread_mutex_lock(&g_uuid_mu);
    uint64_t ticks = zap_uuid_greg_ticks();
    if (g_uuid_v1_has && ticks <= g_uuid_v1_last)
        ticks = g_uuid_v1_last + 1;
    g_uuid_v1_has = 1;
    g_uuid_v1_last = ticks;
    pthread_mutex_unlock(&g_uuid_mu);

    uint64_t clock_seq;
    if (clock_seq_arg < 0) {
        uint8_t c[2];
        zap_crypto_fill_random(c, 2);
        clock_seq = (((uint64_t)c[0] << 8) | c[1]) & 0x3fff;
    } else {
        clock_seq = (uint64_t)clock_seq_arg & 0x3fff;
    }
    uint64_t node = node_arg < 0 ? (uint64_t)zap_uuid_getnode()
                                 : ((uint64_t)node_arg & 0xffffffffffffULL);

    ZapStr *s = zap_str_alloc(16);
    uint8_t *b = (uint8_t *)s->data;
    uint32_t time_low = (uint32_t)(ticks & 0xffffffffULL);
    uint16_t time_mid = (uint16_t)((ticks >> 32) & 0xffffULL);
    uint16_t time_hi = (uint16_t)((ticks >> 48) & 0x0fffULL);
    b[0] = (uint8_t)(time_low >> 24);
    b[1] = (uint8_t)(time_low >> 16);
    b[2] = (uint8_t)(time_low >> 8);
    b[3] = (uint8_t)(time_low);
    b[4] = (uint8_t)(time_mid >> 8);
    b[5] = (uint8_t)(time_mid);
    b[6] = (uint8_t)(time_hi >> 8);
    b[7] = (uint8_t)(time_hi);
    b[8] = (uint8_t)((clock_seq >> 8) & 0x3f);
    b[9] = (uint8_t)(clock_seq & 0xff);
    b[10] = (uint8_t)(node >> 40);
    b[11] = (uint8_t)(node >> 32);
    b[12] = (uint8_t)(node >> 24);
    b[13] = (uint8_t)(node >> 16);
    b[14] = (uint8_t)(node >> 8);
    b[15] = (uint8_t)(node);
    zap_uuid_stamp(b, 1);
    return s;
}

/* uuid6 (RFC 9562 §5.6): uuid1 with the 60-bit timestamp reordered so values
 * sort by time. Same node / clock-seq / last-timestamp handling as uuid1. */
void *zap_uuid_v6(int64_t node_arg, int64_t clock_seq_arg) {
    if (node_arg >= 0 && (uint64_t)node_arg > 0xffffffffffffULL)
        zap_uuid_raise("uuid.uuid6: node out of range (0 <= node < 2**48)");
    if (clock_seq_arg >= 0 && (uint64_t)clock_seq_arg > 0x3fffULL)
        zap_uuid_raise("uuid.uuid6: clock_seq out of range (0 <= clock_seq < 2**14)");
    pthread_mutex_lock(&g_uuid_mu);
    uint64_t ticks = zap_uuid_greg_ticks();
    if (g_uuid_v6_has && ticks <= g_uuid_v6_last)
        ticks = g_uuid_v6_last + 1;
    g_uuid_v6_has = 1;
    g_uuid_v6_last = ticks;
    pthread_mutex_unlock(&g_uuid_mu);

    uint64_t clock_seq;
    if (clock_seq_arg < 0) {
        uint8_t c[2];
        zap_crypto_fill_random(c, 2);
        clock_seq = (((uint64_t)c[0] << 8) | c[1]) & 0x3fff;
    } else {
        clock_seq = (uint64_t)clock_seq_arg & 0x3fff;
    }
    uint64_t node = node_arg < 0 ? (uint64_t)zap_uuid_getnode()
                                 : ((uint64_t)node_arg & 0xffffffffffffULL);

    ZapStr *s = zap_str_alloc(16);
    uint8_t *b = (uint8_t *)s->data;
    uint64_t time_hi_and_mid = (ticks >> 12) & 0xffffffffffffULL; /* top 48 bits */
    uint16_t time_low12 = (uint16_t)(ticks & 0x0fffULL);
    b[0] = (uint8_t)(time_hi_and_mid >> 40);
    b[1] = (uint8_t)(time_hi_and_mid >> 32);
    b[2] = (uint8_t)(time_hi_and_mid >> 24);
    b[3] = (uint8_t)(time_hi_and_mid >> 16);
    b[4] = (uint8_t)(time_hi_and_mid >> 8);
    b[5] = (uint8_t)(time_hi_and_mid);
    b[6] = (uint8_t)((time_low12 >> 8) & 0x0f);
    b[7] = (uint8_t)(time_low12 & 0xff);
    b[8] = (uint8_t)((clock_seq >> 8) & 0x3f);
    b[9] = (uint8_t)(clock_seq & 0xff);
    b[10] = (uint8_t)(node >> 40);
    b[11] = (uint8_t)(node >> 32);
    b[12] = (uint8_t)(node >> 24);
    b[13] = (uint8_t)(node >> 16);
    b[14] = (uint8_t)(node >> 8);
    b[15] = (uint8_t)(node);
    zap_uuid_stamp(b, 6);
    return s;
}

/* uuid8 (RFC 9562 §5.8): a custom layout from a 48-bit `a`, a 12-bit `b` and a
 * 62-bit `c`; -1 selects fresh entropy for that part. Each value is masked to
 * its field width (CPython semantics), then version 8 + variant are stamped. */
void *zap_uuid_v8(int64_t a_arg, int64_t b_arg, int64_t c_arg) {
    uint64_t a, bb, c;
    if (a_arg < 0) {
        uint8_t r[6];
        zap_crypto_fill_random(r, 6);
        a = 0;
        for (int i = 0; i < 6; i++)
            a = (a << 8) | r[i];
    } else {
        a = (uint64_t)a_arg;
    }
    a &= 0xffffffffffffULL;
    if (b_arg < 0) {
        uint8_t r[2];
        zap_crypto_fill_random(r, 2);
        bb = ((uint64_t)r[0] << 8) | r[1];
    } else {
        bb = (uint64_t)b_arg;
    }
    bb &= 0x0fffULL;
    if (c_arg < 0) {
        uint8_t r[8];
        zap_crypto_fill_random(r, 8);
        c = 0;
        for (int i = 0; i < 8; i++)
            c = (c << 8) | r[i];
    } else {
        c = (uint64_t)c_arg;
    }
    c &= 0x3fffffffffffffffULL; /* 62 bits */

    ZapStr *s = zap_str_alloc(16);
    uint8_t *b = (uint8_t *)s->data;
    b[0] = (uint8_t)(a >> 40);
    b[1] = (uint8_t)(a >> 32);
    b[2] = (uint8_t)(a >> 24);
    b[3] = (uint8_t)(a >> 16);
    b[4] = (uint8_t)(a >> 8);
    b[5] = (uint8_t)(a);
    b[6] = (uint8_t)((bb >> 8) & 0x0f);
    b[7] = (uint8_t)(bb & 0xff);
    b[8] = (uint8_t)((c >> 56) & 0x3f);
    b[9] = (uint8_t)(c >> 48);
    b[10] = (uint8_t)(c >> 40);
    b[11] = (uint8_t)(c >> 32);
    b[12] = (uint8_t)(c >> 24);
    b[13] = (uint8_t)(c >> 16);
    b[14] = (uint8_t)(c >> 8);
    b[15] = (uint8_t)(c);
    zap_uuid_stamp(b, 8);
    return s;
}

/* Namespaced v3 (MD5) / v5 (SHA-1): hash(namespace-bytes || name), take the
 * leading 16 bytes, stamp the version + variant (RFC 4122 §4.3). */
static void *zap_uuid_namespaced(int algo, int version, void *ns_raw, void *name) {
    ZapStr *ns = (ZapStr *)ns_raw;
    ZapStr *nm = (ZapStr *)name;
    zap_hash_ctx c;
    zap_hash_ctx_init(&c, algo);
    zap_hash_ctx_update(&c, (const uint8_t *)ns->data, (size_t)ns->len);
    zap_hash_ctx_update(&c, (const uint8_t *)nm->data, (size_t)nm->len);
    uint8_t digest[64];
    zap_hash_ctx_final(&c, digest);
    ZapStr *s = zap_str_alloc(16);
    memcpy(s->data, digest, 16);
    zap_uuid_stamp((uint8_t *)s->data, version);
    return s;
}

void *zap_uuid_v3(void *ns_raw, void *name) {
    return zap_uuid_namespaced(ZAP_CRY_MD5, 3, ns_raw, name);
}

void *zap_uuid_v5(void *ns_raw, void *name) {
    return zap_uuid_namespaced(ZAP_CRY_SHA1, 5, ns_raw, name);
}

void *zap_uuid_nil(void) {
    ZapStr *s = zap_str_alloc(16);
    memset(s->data, 0x00, 16);
    return s;
}

void *zap_uuid_max(void) {
    ZapStr *s = zap_str_alloc(16);
    memset(s->data, 0xff, 16);
    return s;
}

/* The RFC 4122 Appendix C namespace UUIDs, returned as live 16-byte values so
 * `uuid.uuid3(uuid.NAMESPACE_DNS, name)` works out of the box. */
static void *zap_uuid_const16(const uint8_t src[16]) {
    ZapStr *s = zap_str_alloc(16);
    memcpy(s->data, src, 16);
    return s;
}
void *zap_uuid_ns_dns(void) {
    static const uint8_t v[16] = {0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1,
                                  0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8};
    return zap_uuid_const16(v);
}
void *zap_uuid_ns_url(void) {
    static const uint8_t v[16] = {0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1,
                                  0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8};
    return zap_uuid_const16(v);
}
void *zap_uuid_ns_oid(void) {
    static const uint8_t v[16] = {0x6b, 0xa7, 0xb8, 0x12, 0x9d, 0xad, 0x11, 0xd1,
                                  0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8};
    return zap_uuid_const16(v);
}
void *zap_uuid_ns_x500(void) {
    static const uint8_t v[16] = {0x6b, 0xa7, 0xb8, 0x14, 0x9d, 0xad, 0x11, 0xd1,
                                  0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8};
    return zap_uuid_const16(v);
}

/* ---- accessors over the 16 raw bytes ---- */

static const char ZAP_UUID_HEX[16] = {'0', '1', '2', '3', '4', '5', '6', '7',
                                      '8', '9', 'a', 'b', 'c', 'd', 'e', 'f'};

/* Canonical 8-4-4-4-12 lowercase hyphenated form. */
void *zap_uuid_format(void *raw) {
    const uint8_t *b = zap_uuid_raw16(raw);
    ZapStr *out = zap_str_alloc(36);
    char *o = out->data;
    static const int groups[5] = {4, 2, 2, 2, 6}; /* bytes per group */
    size_t bi = 0, oi = 0;
    for (int g = 0; g < 5; g++) {
        if (g != 0)
            o[oi++] = '-';
        for (int k = 0; k < groups[g]; k++) {
            uint8_t x = b[bi++];
            o[oi++] = ZAP_UUID_HEX[x >> 4];
            o[oi++] = ZAP_UUID_HEX[x & 0x0f];
        }
    }
    return out;
}

/* 32 lowercase hex chars, no hyphens. */
void *zap_uuid_hex(void *raw) {
    const uint8_t *b = zap_uuid_raw16(raw);
    ZapStr *out = zap_str_alloc(32);
    for (int i = 0; i < 16; i++) {
        out->data[2 * i] = ZAP_UUID_HEX[b[i] >> 4];
        out->data[2 * i + 1] = ZAP_UUID_HEX[b[i] & 0x0f];
    }
    return out;
}

/* "urn:uuid:" + canonical. */
void *zap_uuid_urn(void *raw) {
    ZapStr *canon = (ZapStr *)zap_uuid_format(raw);
    ZapStr *out = zap_str_alloc(9 + 36);
    memcpy(out->data, "urn:uuid:", 9);
    memcpy(out->data + 9, canon->data, 36);
    return out;
}

/* Little-endian bytes (CPython `bytes_le`): the first three fields byte-swapped,
 * the rest unchanged. */
void *zap_uuid_bytes_le(void *raw) {
    const uint8_t *b = zap_uuid_raw16(raw);
    ZapStr *out = zap_str_alloc(16);
    uint8_t *o = (uint8_t *)out->data;
    o[0] = b[3];
    o[1] = b[2];
    o[2] = b[1];
    o[3] = b[0];
    o[4] = b[5];
    o[5] = b[4];
    o[6] = b[7];
    o[7] = b[6];
    for (int i = 8; i < 16; i++)
        o[i] = b[i];
    return out;
}

int64_t zap_uuid_version(void *raw) {
    const uint8_t *b = zap_uuid_raw16(raw);
    return (int64_t)((b[6] >> 4) & 0x0f);
}

/* 0 = NCS (0xx), 1 = RFC 4122 (10x), 2 = Microsoft (110), 3 = future (111). */
int64_t zap_uuid_variant(void *raw) {
    const uint8_t *b = zap_uuid_raw16(raw);
    uint8_t v = b[8];
    if ((v & 0x80) == 0x00)
        return 0;
    if ((v & 0xc0) == 0x80)
        return 1;
    if ((v & 0xe0) == 0xc0)
        return 2;
    return 3;
}

/* One integer field selected by `sel`, every value fitting in a signed 64-bit:
 *   0 time_low (u32)   1 time_mid (u16)   2 time_hi_version (u16)
 *   3 clock_seq_hi_variant (u8)   4 clock_seq_low (u8)   5 node (u48)
 *   6 clock_seq (14-bit)          7 time (version-dependent 60/48-bit)
 * `time` mirrors CPython: the reordered 60-bit value for a v6 RFC UUID, the
 * 48-bit unix-ms value for a v7 RFC UUID, and the plain 60-bit layout otherwise
 * (a non-RFC variant always takes the plain layout, as its `version` is None). */
int64_t zap_uuid_field(void *raw, int64_t sel) {
    const uint8_t *b = zap_uuid_raw16(raw);
    uint64_t time_low = ((uint64_t)b[0] << 24) | ((uint64_t)b[1] << 16) |
                        ((uint64_t)b[2] << 8) | (uint64_t)b[3];
    uint64_t time_mid = ((uint64_t)b[4] << 8) | (uint64_t)b[5];
    uint64_t time_hi_version = ((uint64_t)b[6] << 8) | (uint64_t)b[7];
    uint64_t node = ((uint64_t)b[10] << 40) | ((uint64_t)b[11] << 32) |
                    ((uint64_t)b[12] << 24) | ((uint64_t)b[13] << 16) |
                    ((uint64_t)b[14] << 8) | (uint64_t)b[15];
    switch (sel) {
    case 0:
        return (int64_t)time_low;
    case 1:
        return (int64_t)time_mid;
    case 2:
        return (int64_t)time_hi_version;
    case 3:
        return (int64_t)b[8];
    case 4:
        return (int64_t)b[9];
    case 5:
        return (int64_t)node;
    case 6:
        return (int64_t)((((uint64_t)b[8] & 0x3f) << 8) | (uint64_t)b[9]);
    case 7: {
        int ver = (b[6] >> 4) & 0x0f;
        int is_rfc = (b[8] & 0xc0) == 0x80;
        if (is_rfc && ver == 6)
            return (int64_t)((time_low << 28) | (time_mid << 12) |
                             (time_hi_version & 0x0fff));
        if (is_rfc && ver == 7)
            return (int64_t)(((uint64_t)b[0] << 40) | ((uint64_t)b[1] << 32) |
                             ((uint64_t)b[2] << 24) | ((uint64_t)b[3] << 16) |
                             ((uint64_t)b[4] << 8) | (uint64_t)b[5]);
        return (int64_t)(((time_hi_version & 0x0fff) << 48) | (time_mid << 32) |
                         time_low);
    }
    default:
        zap_uuid_raise("uuid: invalid field selector");
        return 0;
    }
}

/* The full 128-bit value as a non-negative bigint (CPython `int`). */
void *zap_uuid_int(void *raw) {
    const uint8_t *b = zap_uuid_raw16(raw);
    uint32_t limbs[4];
    for (int w = 0; w < 4; w++) {
        /* limb[0] is the least-significant 32 bits = the last four bytes. */
        const uint8_t *g = b + (3 - w) * 4;
        limbs[w] = ((uint32_t)g[0] << 24) | ((uint32_t)g[1] << 16) |
                   ((uint32_t)g[2] << 8) | (uint32_t)g[3];
    }
    return zap_big_make(1, limbs, 4);
}

/* ---- constructors (#1955) ---- */

/* Validate / apply an explicit `version` override. `version < 0` means "no
 * override": the 16 bytes are stored verbatim (CPython `UUID(hex)` /
 * `UUID(bytes=...)` with no version). Otherwise the version must be 1..8 and the
 * version nibble + variant bits are stamped. */
static void zap_uuid_apply_version(uint8_t *b, int64_t version) {
    if (version < 0)
        return;
    if (version < 1 || version > 8)
        zap_uuid_raise("uuid: version must be between 1 and 8");
    zap_uuid_stamp(b, (int)version);
}

/* Parse the two hex digits at p[0..1]; -1 on a non-hex digit. */
static int zap_uuid_hexval(char c) {
    if (c >= '0' && c <= '9')
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    if (c >= 'A' && c <= 'F')
        return c - 'A' + 10;
    return -1;
}

static void zap_uuid_parse_fail(void) {
    zap_uuid_raise("uuid: badly formed hexadecimal UUID string");
}

/* Fill `out[16]` from a hex string, CPython leniency (#1955): every occurrence
 * of the lowercase substrings "urn:" and "uuid:" is removed, any surrounding
 * '{'/'}' characters are stripped, every '-' is removed, and the result must be
 * exactly 32 hex digits. (Uppercase "URN:"/"UUID:" are NOT removed — matching
 * CPython's case-sensitive replace — so such a string is rejected.) */
static void zap_uuid_parse_into(ZapStr *s, uint8_t out[16]) {
    const char *src = s->data;
    size_t n = (size_t)s->len;
    /* Work in a bounded scratch buffer: remove "urn:" / "uuid:" substrings. */
    size_t cap = n + 1;
    char *buf = (char *)malloc(cap);
    if (!buf)
        abort();
    size_t m = 0;
    for (size_t i = 0; i < n;) {
        if (i + 4 <= n && src[i] == 'u' && src[i + 1] == 'r' && src[i + 2] == 'n' &&
            src[i + 3] == ':') {
            i += 4;
            continue;
        }
        if (i + 5 <= n && src[i] == 'u' && src[i + 1] == 'u' && src[i + 2] == 'i' &&
            src[i + 3] == 'd' && src[i + 4] == ':') {
            i += 5;
            continue;
        }
        buf[m++] = src[i++];
    }
    /* strip leading/trailing '{' and '}' characters. */
    size_t lo = 0, hi = m;
    while (lo < hi && (buf[lo] == '{' || buf[lo] == '}'))
        lo++;
    while (hi > lo && (buf[hi - 1] == '{' || buf[hi - 1] == '}'))
        hi--;
    /* remove every '-', collect hex digits. */
    int hi_nib = -1;
    size_t bi = 0;
    for (size_t i = lo; i < hi; i++) {
        char c = buf[i];
        if (c == '-')
            continue;
        int v = zap_uuid_hexval(c);
        if (v < 0 || bi >= 16) {
            free(buf);
            zap_uuid_parse_fail();
        }
        if (hi_nib < 0) {
            hi_nib = v;
        } else {
            out[bi++] = (uint8_t)((hi_nib << 4) | v);
            hi_nib = -1;
        }
    }
    free(buf);
    if (bi != 16 || hi_nib >= 0)
        zap_uuid_parse_fail();
}

void *zap_uuid_parse(void *str) {
    uint8_t out[16];
    zap_uuid_parse_into((ZapStr *)str, out);
    return zap_str_new((const char *)out, 16);
}

/* uuid.UUID(hex) / uuid.UUID(hex, version): parse then optionally stamp. */
void *zap_uuid_from_hex(void *str, int64_t version) {
    uint8_t out[16];
    zap_uuid_parse_into((ZapStr *)str, out);
    zap_uuid_apply_version(out, version);
    return zap_str_new((const char *)out, 16);
}

void *zap_uuid_from_bytes(void *bytes, int64_t version) {
    ZapStr *s = (ZapStr *)bytes;
    if (s->len != 16)
        zap_uuid_raise("uuid.from_bytes: bytes is not a 16-byte string");
    uint8_t out[16];
    memcpy(out, s->data, 16);
    zap_uuid_apply_version(out, version);
    return zap_str_new((const char *)out, 16);
}

void *zap_uuid_from_bytes_le(void *bytes, int64_t version) {
    ZapStr *s = (ZapStr *)bytes;
    if (s->len != 16)
        zap_uuid_raise("uuid.from_bytes_le: bytes_le is not a 16-byte string");
    const uint8_t *le = (const uint8_t *)s->data;
    uint8_t out[16];
    out[0] = le[3];
    out[1] = le[2];
    out[2] = le[1];
    out[3] = le[0];
    out[4] = le[5];
    out[5] = le[4];
    out[6] = le[7];
    out[7] = le[6];
    for (int i = 8; i < 16; i++)
        out[i] = le[i];
    zap_uuid_apply_version(out, version);
    return zap_str_new((const char *)out, 16);
}

void *zap_uuid_from_int(void *bigp, int64_t version) {
    const ZapBigInt *a = (const ZapBigInt *)bigp;
    if (a->sign < 0)
        zap_uuid_raise("uuid.from_int: int is out of range (need 0 <= int < 2**128)");
    if (a->n > 4)
        zap_uuid_raise("uuid.from_int: int is out of range (need 0 <= int < 2**128)");
    uint32_t limbs[4] = {0, 0, 0, 0};
    for (uint32_t i = 0; i < a->n; i++)
        limbs[i] = a->limb[i];
    uint8_t out[16];
    for (int w = 0; w < 4; w++) {
        uint32_t L = limbs[3 - w]; /* most-significant limb first */
        out[w * 4 + 0] = (uint8_t)(L >> 24);
        out[w * 4 + 1] = (uint8_t)(L >> 16);
        out[w * 4 + 2] = (uint8_t)(L >> 8);
        out[w * 4 + 3] = (uint8_t)(L);
    }
    zap_uuid_apply_version(out, version);
    return zap_str_new((const char *)out, 16);
}

void *zap_uuid_from_fields(int64_t time_low, int64_t time_mid, int64_t time_hi_version,
                           int64_t clock_seq_hi_variant, int64_t clock_seq_low,
                           int64_t node, int64_t version) {
    if (time_low < 0 || (uint64_t)time_low > 0xffffffffULL)
        zap_uuid_raise("uuid.from_fields: time_low out of range (0 <= x < 2**32)");
    if (time_mid < 0 || (uint64_t)time_mid > 0xffffULL)
        zap_uuid_raise("uuid.from_fields: time_mid out of range (0 <= x < 2**16)");
    if (time_hi_version < 0 || (uint64_t)time_hi_version > 0xffffULL)
        zap_uuid_raise("uuid.from_fields: time_hi_version out of range (0 <= x < 2**16)");
    if (clock_seq_hi_variant < 0 || (uint64_t)clock_seq_hi_variant > 0xffULL)
        zap_uuid_raise("uuid.from_fields: clock_seq_hi_variant out of range (0 <= x < 2**8)");
    if (clock_seq_low < 0 || (uint64_t)clock_seq_low > 0xffULL)
        zap_uuid_raise("uuid.from_fields: clock_seq_low out of range (0 <= x < 2**8)");
    if (node < 0 || (uint64_t)node > 0xffffffffffffULL)
        zap_uuid_raise("uuid.from_fields: node out of range (0 <= x < 2**48)");
    uint8_t out[16];
    out[0] = (uint8_t)((uint64_t)time_low >> 24);
    out[1] = (uint8_t)((uint64_t)time_low >> 16);
    out[2] = (uint8_t)((uint64_t)time_low >> 8);
    out[3] = (uint8_t)((uint64_t)time_low);
    out[4] = (uint8_t)((uint64_t)time_mid >> 8);
    out[5] = (uint8_t)((uint64_t)time_mid);
    out[6] = (uint8_t)((uint64_t)time_hi_version >> 8);
    out[7] = (uint8_t)((uint64_t)time_hi_version);
    out[8] = (uint8_t)(uint64_t)clock_seq_hi_variant;
    out[9] = (uint8_t)(uint64_t)clock_seq_low;
    out[10] = (uint8_t)((uint64_t)node >> 40);
    out[11] = (uint8_t)((uint64_t)node >> 32);
    out[12] = (uint8_t)((uint64_t)node >> 24);
    out[13] = (uint8_t)((uint64_t)node >> 16);
    out[14] = (uint8_t)((uint64_t)node >> 8);
    out[15] = (uint8_t)((uint64_t)node);
    zap_uuid_apply_version(out, version);
    return zap_str_new((const char *)out, 16);
}

/* ---- NanoID (ai/nanoid semantics) ----
 * The default URL-safe alphabet (ai/nanoid `urlAlphabet`, 64 chars) is supplied
 * by the compiler as a string constant for the 0-arg / size-only forms (see the
 * lowering facet crates/ir/src/lower/modules/uuid.rs), so it lives in exactly
 * one place. This function only ever sees an explicit alphabet. */

/* generate(alphabet, size): `size` CHARACTERS drawn uniformly from `alphabet`
 * via masked rejection sampling over the OS CSPRNG. The alphabet CHARACTER count
 * must be in 1..256 and size must be >= 0 (0 yields "").
 *
 * The alphabet is a `str` (sema rejects a `bytes` alphabet, #2156), so it is
 * valid UTF-8. We build a per-character byte-offset table over it, select a
 * whole character per output position, and copy the character's bytes, so the
 * result is always a valid `str` of exactly `size` characters and no multibyte
 * character is ever split. For a pure-ASCII alphabet (character count == byte
 * count) the original single-object direct-write fast path is kept, so the
 * default URL-safe alphabet and every ASCII alphabet are byte-for-byte
 * unchanged, CSPRNG stream included. */
void *zap_uuid_nanoid(void *alphabet, int64_t size) {
    ZapStr *al = (ZapStr *)alphabet;
    size_t nbytes = (size_t)al->len;
    const uint8_t *chars = (const uint8_t *)al->data;
    if (size < 0) {
        const char *m = "uuid.nanoid: size must be non-negative";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    /* Character offset table: coff[c] is the byte offset of character c and
     * cwid[c] its byte width. At most 256 characters are retained; once the
     * count passes 256 the alphabet is already out of range, so stop scanning.
     * A truncated trailing sequence is clamped to the remaining bytes (a `str`
     * is well-formed, so this is defensive only). */
    uint32_t coff[256];
    uint8_t cwid[256];
    size_t nchars = 0;
    size_t maxw = 1;
    size_t i = 0;
    while (i < nbytes) {
        size_t w = (size_t)zap_utf8_width(chars[i]);
        size_t remain = nbytes - i;
        if (w > remain)
            w = remain;
        if (nchars < 256) {
            coff[nchars] = (uint32_t)i;
            cwid[nchars] = (uint8_t)w;
            if (w > maxw)
                maxw = w;
        }
        nchars++;
        i += w;
        if (nchars > 256)
            break;
    }
    if (nchars < 1 || nchars > 256) {
        const char *m = "uuid.nanoid: alphabet length must be between 1 and 256";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (size == 0)
        return zap_str_alloc(0);
    /* smallest (2^k - 1) >= nchars-1 */
    size_t k = 0;
    while (((size_t)1 << k) < nchars)
        k++;
    size_t mask = ((size_t)1 << k) - 1;
    /* step ~ ceil(1.6 * mask * size / nchars); clamp to >= 1 so nchars==1
     * terminates. */
    size_t step = (size_t)((1.6 * (double)mask * (double)size) / (double)nchars) + 1;
    if (step < 1)
        step = 1;
    uint8_t buf[256];

    if (maxw == 1) {
        /* ASCII fast path: byte count == character count, so write directly into
         * a single-object string of exactly `size` bytes (unchanged from the
         * original implementation). */
        ZapStr *out = zap_str_alloc(size);
        size_t pos = 0;
        while (pos < (size_t)size) {
            size_t want = step;
            if (want > sizeof(buf))
                want = sizeof(buf);
            zap_crypto_fill_random(buf, want);
            for (size_t j = 0; j < want && pos < (size_t)size; j++) {
                size_t idx = (size_t)buf[j] & mask;
                if (idx < nchars)
                    out->data[pos++] = (char)chars[coff[idx]];
            }
        }
        return out;
    }

    /* Multibyte alphabet: the output byte length depends on which characters are
     * drawn, so accumulate into a scratch buffer (upper-bounded by the widest
     * character) and adopt it as a `str`. All validation that can raise is done
     * above, before this allocation. */
    if ((size_t)size > SIZE_MAX / maxw)
        zap_oom(NULL);
    size_t cap = (size_t)size * maxw;
    char *data = (char *)malloc(cap);
    if (!data)
        zap_oom(NULL);
    size_t olen = 0;
    size_t pos = 0;
    while (pos < (size_t)size) {
        size_t want = step;
        if (want > sizeof(buf))
            want = sizeof(buf);
        zap_crypto_fill_random(buf, want);
        for (size_t j = 0; j < want && pos < (size_t)size; j++) {
            size_t idx = (size_t)buf[j] & mask;
            if (idx < nchars) {
                size_t w = cwid[idx];
                memcpy(data + olen, chars + coff[idx], w);
                olen += w;
                pos++;
            }
        }
    }
    void *out = zap_str_new(data, (int64_t)olen);
    free(data);
    return out;
}
