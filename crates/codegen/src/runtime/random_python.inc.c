/* Python-style random draws over xoshiro256**. Included before the NumPy
 * runtime, which also uses zap_os_entropy_u64. */
/* --- random: xoshiro256** -------------------------------------------------- */
typedef struct {
    uint64_t words[4];
    int seeded;
} ZapPyRng;

static ZapPyRng zap_rng_global;
static pthread_mutex_t zap_rng_mu = PTHREAD_MUTEX_INITIALIZER;

/* SplitMix64: expands a single 64-bit seed into the four xoshiro words. */
static uint64_t zap_splitmix64(uint64_t *x) {
    uint64_t z = (*x += 0x9e3779b97f4a7c15ULL);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

/* One 64-bit word of OS entropy (never all-zero). */
static uint64_t zap_os_entropy_u64(void) {
    uint64_t s = 0;
#if defined(__APPLE__)
    arc4random_buf(&s, sizeof s);
#elif defined(__linux__)
    if (getentropy(&s, sizeof s) != 0) {
        s = (uint64_t)time(NULL) ^ ((uint64_t)clock() << 21);
    }
#elif defined(ZAP_PLATFORM_WINDOWS)
    if (BCryptGenRandom(NULL, (PUCHAR)&s, (ULONG)sizeof s,
                        BCRYPT_USE_SYSTEM_PREFERRED_RNG) != 0) {
        s = (uint64_t)time(NULL) ^ ((uint64_t)clock() << 21);
    }
#else
    s = (uint64_t)time(NULL) ^ ((uint64_t)clock() << 21);
#endif
    if (s == 0) {
        s = 0x9e3779b97f4a7c15ULL;
    }
    return s;
}

static ZapPyRng *zap_rng_resolve(void *handle) {
    return handle ? (ZapPyRng *)handle : &zap_rng_global;
}

/* Reseed from a 64-bit value. Caller holds zap_rng_mu. */
static void zap_rng_seed_locked(ZapPyRng *rng, uint64_t seed) {
    for (int i = 0; i < 4; i++) {
        rng->words[i] = zap_splitmix64(&seed);
    }
    rng->seeded = 1;
}

/* Autoseed from OS entropy on first use. Caller holds zap_rng_mu. */
static void zap_rng_ensure_locked(ZapPyRng *rng) {
    if (!rng->seeded) {
        zap_rng_seed_locked(rng, zap_os_entropy_u64());
    }
}

static inline uint64_t zap_rotl(uint64_t x, int k) {
    return (x << k) | (x >> (64 - k));
}

/* xoshiro256** step. Caller holds `zap_rng_mu` and has ensured seeding. */
static uint64_t zap_rng_next_locked(ZapPyRng *rng) {
    uint64_t *s = rng->words;
    const uint64_t result = zap_rotl(s[1] * 5, 7) * 9;
    const uint64_t t = s[1] << 17;
    s[2] ^= s[0];
    s[3] ^= s[1];
    s[1] ^= s[2];
    s[0] ^= s[3];
    s[2] ^= t;
    s[3] = zap_rotl(s[3], 45);
    return result;
}

/* Unbiased integer in [0, n) via rejection (n >= 1). Caller holds the lock. */
static uint64_t zap_rng_bounded_locked(ZapPyRng *rng, uint64_t n) {
    uint64_t threshold = (0ULL - n) % n;
    uint64_t r;
    do {
        r = zap_rng_next_locked(rng);
    } while (r < threshold);
    return r % n;
}

void zap_random_seed_u64(void *handle, uint64_t n) {
    zap_np_lock(&zap_rng_mu);
    zap_rng_seed_locked(zap_rng_resolve(handle), n);
    zap_np_unlock(&zap_rng_mu);
}

void zap_random_seed(void *handle, int64_t n) {
    uint64_t magnitude = n < 0 ? UINT64_C(0) - (uint64_t)n : (uint64_t)n;
    zap_random_seed_u64(handle, magnitude);
}

void zap_random_seed_entropy(void *handle) {
    zap_random_seed_u64(handle, zap_os_entropy_u64());
}

static uint64_t zap_rng_hash_byte(uint64_t hash, uint8_t byte) {
    return (hash ^ byte) * UINT64_C(1099511628211);
}

void zap_random_seed_bigint(void *handle, void *value) {
    const ZapBigInt *big = value;
    if (big->n <= 2) {
        uint64_t magnitude = big->n ? big->limb[0] : 0;
        if (big->n == 2) {
            magnitude |= (uint64_t)big->limb[1] << 32;
        }
        zap_random_seed_u64(handle, magnitude);
        return;
    }
    uint64_t hash = UINT64_C(14695981039346656037);
    for (uint32_t i = 0; i < big->n; i++) {
        for (unsigned shift = 0; shift < 32; shift += 8) {
            hash = zap_rng_hash_byte(hash, (uint8_t)(big->limb[i] >> shift));
        }
    }
    zap_random_seed_u64(handle, hash);
}

void zap_random_seed_f64(void *handle, double n) {
    if (isfinite(n) && trunc(n) == n) {
        double magnitude = fabs(n);
        if (magnitude < 0x1p64) {
            zap_random_seed_u64(handle, (uint64_t)magnitude);
        } else {
            zap_random_seed_bigint(handle, zap_bigint_from_f64(magnitude));
        }
        return;
    }
    uint64_t bits;
    memcpy(&bits, &n, sizeof bits);
    zap_random_seed_u64(handle, bits);
}

void zap_random_seed_buffer(void *handle, void *value) {
    const ZapStr *bytes = value;
    uint64_t hash = UINT64_C(14695981039346656037);
    for (int64_t i = 0; i < bytes->len; i++) {
        hash = zap_rng_hash_byte(hash, (uint8_t)bytes->data[i]);
    }
    zap_random_seed_u64(handle, hash);
}

void *zap_random_getstate(void *handle) {
    ZapPyRng *rng = zap_rng_resolve(handle);
    ZapPyRng *snapshot = zap_buf(sizeof(*snapshot));
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked(rng);
    *snapshot = *rng;
    zap_np_unlock(&zap_rng_mu);
    return snapshot;
}

void zap_random_setstate(void *handle, void *state) {
    zap_np_lock(&zap_rng_mu);
    *zap_rng_resolve(handle) = *(const ZapPyRng *)state;
    zap_np_unlock(&zap_rng_mu);
}

/* A double in [0, 1): the top 53 bits scaled by 2^-53. */
double zap_random_f64(void *handle) {
    ZapPyRng *rng = zap_rng_resolve(handle);
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked(rng);
    uint64_t x = zap_rng_next_locked(rng);
    zap_np_unlock(&zap_rng_mu);
    return (double)(x >> 11) * (1.0 / 9007199254740992.0); /* 2^53 */
}

double zap_random_uniform(void *handle, double a, double b) {
    return a + (b - a) * zap_random_f64(handle);
}

int64_t zap_random_randint(void *handle, int64_t a, int64_t b) {
    ZapPyRng *rng = zap_rng_resolve(handle);
    if (b < a) {
        const char *m = "random.randint(a, b) requires a <= b";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    uint64_t span = (uint64_t)b - (uint64_t)a + 1ULL; /* inclusive, wrap-safe */
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked(rng);
    uint64_t off = (span == 0ULL) /* a..b spans the full int64 width */
                       ? zap_rng_next_locked(rng)
                       : zap_rng_bounded_locked(rng, span);
    zap_np_unlock(&zap_rng_mu);
    uint64_t bits = (uint64_t)a + off;
    if (bits <= (uint64_t)INT64_MAX) {
        return (int64_t)bits;
    }
    return INT64_MIN + (int64_t)(bits - (UINT64_C(1) << 63));
}

/* A random valid index into a non-empty list (backs `random.choice`). */
int64_t zap_random_list_index(void *handle, void *l) {
    ZapPyRng *rng = zap_rng_resolve(handle);
    ZapList *list = (ZapList *)l;
    if (list->len <= 0) {
        const char *m = "random.choice from an empty sequence";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked(rng);
    uint64_t idx = zap_rng_bounded_locked(rng, (uint64_t)list->len);
    zap_np_unlock(&zap_rng_mu);
    return (int64_t)idx;
}

/* Fisher-Yates in place over the element words (works for any element kind;
 * pointer words keep their GC identity, only their positions change). */
void zap_random_shuffle(void *handle, void *l) {
    ZapPyRng *rng = zap_rng_resolve(handle);
    ZapList *list = (ZapList *)l;
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked(rng);
    for (int64_t i = list->len - 1; i > 0; i--) {
        uint64_t j = zap_rng_bounded_locked(rng, (uint64_t)(i + 1));
        int64_t tmp = list->data[i];
        list->data[i] = list->data[(int64_t)j];
        list->data[(int64_t)j] = tmp;
    }
    zap_np_unlock(&zap_rng_mu);
}

