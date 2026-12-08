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

static _Noreturn void zap_rng_error(int64_t code, const char *message) {
    zap_panic_typed(code, zap_str_new(message, (int64_t)strlen(message)));
    abort(); /* zap_panic_typed unwinds */
}

/* Recover the signed value from its modulo-2^64 representation portably. */
static int64_t zap_rng_signed(uint64_t bits) {
    if (bits <= (uint64_t)INT64_MAX) {
        return (int64_t)bits;
    }
    return INT64_MIN + (int64_t)(bits - (UINT64_C(1) << 63));
}

/* n == 0 denotes the entire uint64_t domain. */
static uint64_t zap_rng_below(void *handle, uint64_t n) {
    ZapPyRng *rng = zap_rng_resolve(handle);
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked(rng);
    uint64_t offset = n ? zap_rng_bounded_locked(rng, n) : zap_rng_next_locked(rng);
    zap_np_unlock(&zap_rng_mu);
    return offset;
}

/* A double in [0, 1): the top 53 bits scaled by 2^-53. */
double zap_random_f64(void *handle) {
    uint64_t x = zap_rng_below(handle, 0);
    return (double)(x >> 11) * (1.0 / 9007199254740992.0); /* 2^53 */
}

double zap_random_uniform(void *handle, double a, double b) {
    return a + (b - a) * zap_random_f64(handle);
}

int64_t zap_random_randint(void *handle, int64_t a, int64_t b) {
    if (b < a) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.randint(a, b) requires a <= b");
    }
    uint64_t span = (uint64_t)b - (uint64_t)a + UINT64_C(1);
    return zap_rng_signed((uint64_t)a + zap_rng_below(handle, span));
}

int64_t zap_random_randrange(void *handle, int64_t start, int64_t stop,
                             int64_t step, int64_t has_stop) {
    if (!has_stop) {
        if (step != 1) {
            zap_rng_error(ZAP_EXC_TYPE_ERROR, "random.randrange step requires a stop");
        }
        stop = start;
        start = 0;
    }
    if (step == 0) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.randrange step must not be zero");
    }
    if ((step > 0 && stop <= start) || (step < 0 && stop >= start)) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.randrange from an empty range");
    }
    uint64_t distance = step > 0 ? (uint64_t)stop - (uint64_t)start
                                 : (uint64_t)start - (uint64_t)stop;
    uint64_t stride = step > 0 ? (uint64_t)step : UINT64_C(0) - (uint64_t)step;
    uint64_t count = UINT64_C(1) + (distance - UINT64_C(1)) / stride;
    uint64_t off = zap_rng_below(handle, count) * (uint64_t)step;
    return zap_rng_signed((uint64_t)start + off);
}

void *zap_random_getrandbits(void *handle, int64_t k) {
    if (k < 0) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.getrandbits count must be nonnegative");
    }
    if (k == 0) {
        return zap_big_make(0, NULL, 0);
    }
    uint64_t n = UINT64_C(1) + ((uint64_t)k - UINT64_C(1)) / 32;
    if (n > UINT32_MAX || n > (SIZE_MAX - sizeof(ZapBigInt)) / sizeof(uint32_t)) {
        zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random.getrandbits count is too large");
    }
    uint32_t *limbs = zap_buf((int64_t)(n * sizeof(*limbs)));
    for (uint64_t i = 0; i < n; i += 2) {
        uint64_t word = zap_rng_below(handle, 0);
        int64_t remaining = k - (int64_t)(i * 32);
        if (remaining < 64) {
            word >>= 64 - remaining;
        }
        limbs[i] = (uint32_t)word;
        if (i + 1 < n) {
            limbs[i + 1] = (uint32_t)(word >> 32);
        }
    }
    return zap_big_make(1, limbs, (uint32_t)n);
}

void *zap_random_randbytes(void *handle, int64_t n) {
    if (n < 0) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.randbytes count must be nonnegative");
    }
    if (n > INT64_MAX - (int64_t)sizeof(ZapStr) ||
        (uint64_t)n > SIZE_MAX - sizeof(ZapStr)) {
        zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random.randbytes count is too large");
    }
    ZapStr *result = zap_str_alloc(n);
    uint8_t *data = (uint8_t *)result->data;
    for (int64_t i = 0; i < n;) {
        int block = n - i < 8 ? (int)(n - i) : 8;
        uint64_t word = zap_rng_below(handle, 0) >> (64 - 8 * block);
        for (int j = 0; j < block; j++) {
            data[i++] = (uint8_t)word;
            word >>= 8;
        }
    }
    return result;
}

/* A random valid index into a non-empty sequence (backs random.choice). */
int64_t zap_random_index(void *handle, int64_t len) {
    if (len <= 0) {
        zap_rng_error(ZAP_EXC_INDEX_ERROR, "random.choice from an empty sequence");
    }
    return (int64_t)zap_rng_below(handle, (uint64_t)len);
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


/* A Fenwick tree represents remaining copies of each population member.
 * Space is proportional to population length, even with very large counts. */
void *zap_random_sample_indices(void *handle, int64_t len, int64_t k, void *counts_arg) {
    const ZapList *counts = counts_arg;
    if (counts && counts->len != len) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.sample counts must match the population");
    }
    if (k < 0 || (!counts && k > len)) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.sample size is outside the population");
    }
    if ((uint64_t)len >= SIZE_MAX / sizeof(uint64_t) ||
        len >= INT64_MAX / (int64_t)sizeof(uint64_t)) {
        zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random.sample population is too large");
    }
    size_t n = (size_t)len;
    uint64_t *tree = zap_buf((int64_t)((n + 1) * sizeof(*tree)));
    memset(tree, 0, (n + 1) * sizeof(*tree));
    uint64_t total = 0;
    for (size_t i = 1; i <= n; i++) {
        int64_t count = counts ? counts->data[i - 1] : 1;
        if (count < 0) {
            zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.sample counts must be nonnegative");
        }
        if ((uint64_t)count > (uint64_t)INT64_MAX - total) {
            zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random.sample total count is too large");
        }
        total += (uint64_t)count;
        tree[i] += (uint64_t)count;
        size_t parent = i + (i & (0 - i));
        if (parent <= n) {
            tree[parent] += tree[i];
        }
    }
    if ((uint64_t)k > total || (counts && total == 0)) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.sample size is outside the population");
    }
    void *out = zap_list_new();
    size_t top = 1;
    while (top <= n / 2) {
        top *= 2;
    }
    for (int64_t draw = 0; draw < k; draw++) {
        uint64_t pick = zap_rng_below(handle, total--);
        size_t i = 0;
        for (size_t bit = top; bit; bit >>= 1) {
            size_t probe = i + bit;
            if (probe <= n && tree[probe] <= pick) {
                i = probe;
                pick -= tree[probe];
            }
        }
        zap_list_push_i64(out, (int64_t)i);
        for (size_t j = i + 1; j <= n; j += j & (0 - j)) {
            tree[j]--;
        }
    }
    return out;
}

void *zap_random_choices_indices(void *handle, int64_t len, int64_t k, void *weights_arg,
                                int64_t cumulative, int64_t float_weights) {
    const ZapList *weights = weights_arg;
    double total = 0.0;
    double *prefix = NULL;
    if (weights) {
        if (weights->len != len) {
            zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.choices weights must match the population");
        }
        if (len == 0) {
            zap_rng_error(ZAP_EXC_INDEX_ERROR, "random.choices from an empty population");
        }
        if ((uint64_t)len > SIZE_MAX / sizeof(*prefix) ||
            len > INT64_MAX / (int64_t)sizeof(*prefix)) {
            zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random.choices population is too large");
        }
        prefix = zap_buf(len * (int64_t)sizeof(*prefix));
        for (int64_t i = 0; i < len; i++) {
            int64_t word = weights->data[i];
            double weight;
            if (float_weights) {
                memcpy(&weight, &word, sizeof weight);
            } else {
                weight = (double)word;
            }
            if (!isfinite(weight) || weight < (cumulative ? total : 0.0)) {
                zap_rng_error(ZAP_EXC_VALUE_ERROR,
                              "random.choices weights must be finite and nonnegative");
            }
            total = cumulative ? weight : total + weight;
            prefix[i] = total;
        }
        if (!isfinite(total) || total <= 0.0) {
            zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.choices total weight must be positive and finite");
        }
    } else if (k > 0 && len == 0) {
        zap_rng_error(ZAP_EXC_INDEX_ERROR, "random.choices from an empty population");
    }
    if (k > INT64_MAX / (2 * (int64_t)sizeof(int64_t)) ||
        (k > 0 && (uint64_t)k > SIZE_MAX / (2 * sizeof(int64_t)))) {
        zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random.choices size is too large");
    }
    void *out = zap_list_new();
    for (int64_t draw = 0; draw < k; draw++) {
        if (!prefix) {
            zap_list_push_i64(out, (int64_t)zap_rng_below(handle, (uint64_t)len));
            continue;
        }
        double pick = zap_random_f64(handle) * total;
        if (pick >= total) {
            pick = nextafter(total, 0.0);
        }
        int64_t lo = 0;
        int64_t hi = len - 1;
        while (lo < hi) {
            int64_t mid = lo + (hi - lo) / 2;
            if (prefix[mid] <= pick) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        zap_list_push_i64(out, lo);
    }
    return out;
}
