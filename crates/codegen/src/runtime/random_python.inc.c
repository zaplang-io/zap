/* Python-style random draws over xoshiro256**. Included before the NumPy
 * runtime, which also uses zap_os_entropy_u64. */
/* --- random: xoshiro256** -------------------------------------------------- */
typedef struct {
    uint64_t words[4];
    int seeded;
    int system;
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

static _Noreturn void zap_rng_error(int64_t code, const char *message) {
    zap_panic_typed(code, zap_str_new(message, (int64_t)strlen(message)));
    abort(); /* zap_panic_typed unwinds */
}

static int zap_rng_is_system(void *handle) {
    return handle && ((const ZapPyRng *)handle)->system;
}

void *zap_random_new(int64_t system) {
    ZapPyRng *rng = zap_buf(sizeof(*rng));
    *rng = (ZapPyRng){.system = system != 0};
    return rng;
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
    if (zap_rng_is_system(handle)) {
        return;
    }
    zap_np_lock(&zap_rng_mu);
    zap_rng_seed_locked(zap_rng_resolve(handle), n);
    zap_np_unlock(&zap_rng_mu);
}

void zap_random_seed(void *handle, int64_t n) {
    uint64_t magnitude = n < 0 ? UINT64_C(0) - (uint64_t)n : (uint64_t)n;
    zap_random_seed_u64(handle, magnitude);
}

void zap_random_seed_entropy(void *handle) {
    if (zap_rng_is_system(handle)) {
        return;
    }
    zap_random_seed_u64(handle, zap_os_entropy_u64());
}

static uint64_t zap_rng_hash_byte(uint64_t hash, uint8_t byte) {
    return (hash ^ byte) * UINT64_C(1099511628211);
}

void zap_random_seed_bigint(void *handle, void *value) {
    if (zap_rng_is_system(handle)) {
        return;
    }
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
    if (zap_rng_is_system(handle)) {
        return;
    }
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
    if (zap_rng_is_system(handle)) {
        return;
    }
    const ZapStr *bytes = value;
    uint64_t hash = UINT64_C(14695981039346656037);
    for (int64_t i = 0; i < bytes->len; i++) {
        hash = zap_rng_hash_byte(hash, (uint8_t)bytes->data[i]);
    }
    zap_random_seed_u64(handle, hash);
}

void *zap_random_getstate(void *handle) {
    if (zap_rng_is_system(handle)) {
        zap_rng_error(ZAP_EXC_RUNTIME_ERROR, "SystemRandom does not expose state");
    }
    ZapPyRng *rng = zap_rng_resolve(handle);
    ZapPyRng *snapshot = zap_buf(sizeof(*snapshot));
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked(rng);
    *snapshot = *rng;
    zap_np_unlock(&zap_rng_mu);
    return snapshot;
}

void zap_random_setstate(void *handle, void *state) {
    if (zap_rng_is_system(handle)) {
        zap_rng_error(ZAP_EXC_RUNTIME_ERROR, "SystemRandom does not expose state");
    }
    zap_np_lock(&zap_rng_mu);
    *zap_rng_resolve(handle) = *(const ZapPyRng *)state;
    zap_np_unlock(&zap_rng_mu);
}

/* Recover the signed value from its modulo-2^64 representation portably. */
static int64_t zap_rng_signed(uint64_t bits) {
    if (bits <= (uint64_t)INT64_MAX) {
        return (int64_t)bits;
    }
    return INT64_MIN + (int64_t)(bits - (UINT64_C(1) << 63));
}

static uint64_t zap_rng_system_below(uint64_t n) {
    uint64_t limit = n ? (UINT64_C(0) - n) % n : 0;
    uint64_t word;
    do {
        zap_crypto_fill_random((uint8_t *)&word, sizeof word);
    } while (word < limit);
    return n ? word % n : word;
}

/* n == 0 denotes the entire uint64_t domain. */
static uint64_t zap_rng_below(void *handle, uint64_t n) {
    if (zap_rng_is_system(handle)) {
        return zap_rng_system_below(n);
    }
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

/* Opposite-sign finite endpoints can have an infinite difference. In that
 * case the two products are finite and their sum lies between the endpoints. */
static double zap_rng_interpolate(double a, double b, double width, double fraction) {
    if (isinf(width) && isfinite(a) && isfinite(b)) {
        return a * (1.0 - fraction) + b * fraction;
    }
    return a + width * fraction;
}

double zap_random_uniform(void *handle, double a, double b) {
    return zap_rng_interpolate(a, b, b - a, zap_random_f64(handle));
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
    if (zap_rng_is_system(handle)) {
        // Keep each request representable by the Windows ULONG byte count.
        for (int64_t offset = 0; offset < n;) {
            size_t chunk = n - offset > 65536 ? 65536 : (size_t)(n - offset);
            zap_crypto_fill_random(data + offset, chunk);
            offset += (int64_t)chunk;
        }
        return result;
    }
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
    if (len < 0) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random sequence length must be nonnegative");
    }
    if (len == 0) {
        zap_rng_error(ZAP_EXC_INDEX_ERROR, "random.choice from an empty sequence");
    }
    return (int64_t)zap_rng_below(handle, (uint64_t)len);
}

static void zap_rng_swap(ZapList *list, int64_t i, uint64_t j) {
    int64_t tmp = list->data[i];
    list->data[i] = list->data[(int64_t)j];
    list->data[(int64_t)j] = tmp;
}

/* Fisher-Yates in place. Swapping pointer words preserves their GC identity. */
void zap_random_shuffle(void *handle, void *l) {
    ZapList *list = l;
    if (zap_rng_is_system(handle)) {
        /* This path has no generator state. Callers synchronize writes to a
         * shared list as they do for other in-place list operations. */
        for (int64_t i = list->len - 1; i > 0; i--) {
            uint64_t j = zap_rng_system_below((uint64_t)i + 1);
            zap_rng_swap(list, i, j);
        }
        return;
    }
    ZapPyRng *rng = zap_rng_resolve(handle);
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked(rng);
    for (int64_t i = list->len - 1; i > 0; i--) {
        uint64_t j = zap_rng_bounded_locked(rng, (uint64_t)i + 1);
        zap_rng_swap(list, i, j);
    }
    zap_np_unlock(&zap_rng_mu);
}

static void zap_rng_check_sample_capacity(int64_t k) {
    /* The result buffer grows by doubling, so allow room for its capacity. */
    if (k > INT64_MAX / (2 * (int64_t)sizeof(int64_t)) ||
        (k > 0 && (uint64_t)k > SIZE_MAX / (2 * sizeof(int64_t)))) {
        zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random sample size is too large");
    }
}

/* Rejection against a set of sampled indices gives a uniformly ordered
 * sample. For k <= len/3 each next draw succeeds with probability >= 2/3,
 * and the set needs O(k) space even for a huge range population. */
static void *zap_rng_sample_sparse(void *handle, int64_t len, int64_t k) {
    void *out = zap_list_new();
    if (k == 0) {
        return out;
    }
    void *seen = zap_set_new();
    for (int64_t draw = 0; draw < k; draw++) {
        int64_t i;
        do {
            i = (int64_t)zap_rng_below(handle, (uint64_t)len);
        } while (zap_set_contains_i64(seen, i));
        zap_set_add_i64(seen, i);
        zap_list_push_i64(out, i);
    }
    return out;
}

/* A Fenwick tree represents remaining copies of each population member.
 * Space is proportional to population length, even with very large counts. */
void *zap_random_sample_indices(void *handle, int64_t len, int64_t k, void *counts_arg) {
    const ZapList *counts = counts_arg;
    if (len < 0) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random sequence length must be nonnegative");
    }
    if (counts && counts->len != len) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.sample counts must match the population");
    }
    if (k < 0 || (!counts && k > len)) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.sample size is outside the population");
    }
    if (!counts && k <= len / 3) {
        zap_rng_check_sample_capacity(k);
        return zap_rng_sample_sparse(handle, len, k);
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
    zap_rng_check_sample_capacity(k);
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
    if (len < 0) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random sequence length must be nonnegative");
    }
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
                /* Check integer ordering before conversion: adjacent int64
                 * weights can collapse to the same double above 2^53. */
                if (word < 0 || (cumulative && i > 0 && word < weights->data[i - 1])) {
                    zap_rng_error(ZAP_EXC_VALUE_ERROR,
                                  "random.choices cumulative weights must be nondecreasing and nonnegative");
                }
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
    zap_rng_check_sample_capacity(k);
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

/* Python-style scalar distributions. Every uniform variate comes from the
 * same source as random(), so snapshots reproduce transformed draws as well. */
static const double zap_random_pi = 3.14159265358979323846264338327950288;
static const double zap_random_tau = 6.28318530717958647692528676655900577;

static double zap_rng_exponential(void *handle) {
    return -log1p(-zap_random_f64(handle));
}

static double zap_rng_normal(void *handle) {
    double angle = zap_random_tau * zap_random_f64(handle);
    double radius = sqrt(2.0 * zap_rng_exponential(handle));
    return radius * cos(angle);
}

double zap_random_triangular(void *handle, double low, double high, double mode, int64_t explicit_mode) {
    double u = zap_random_f64(handle);
    if (low == high) {
        return low;
    }
    double width = high - low;
    double split = 0.5;
    if (explicit_mode) {
        if (isinf(width) && isfinite(low) && isfinite(high)) {
            /* Scale before subtraction so both differences stay finite even
             * when the mode lies at the far endpoint. */
            split = (0.5 * mode - 0.5 * low) / (0.5 * high - 0.5 * low);
        } else {
            split = (mode - low) / width;
        }
    }
    if (u > split) {
        return zap_rng_interpolate(high, low, -width, sqrt((1.0 - u) * (1.0 - split)));
    }
    return zap_rng_interpolate(low, high, width, sqrt(u * split));
}

double zap_random_normalvariate(void *handle, double mu, double sigma) {
    return mu + sigma * zap_rng_normal(handle);
}

static double zap_rng_exp_checked(double value) {
    double result = exp(value);
    if (isinf(result) && isfinite(value)) {
        zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random distribution exceeds float64 range");
    }
    return result;
}

double zap_random_lognormvariate(void *handle, double mu, double sigma) {
    return zap_rng_exp_checked(zap_random_normalvariate(handle, mu, sigma));
}

double zap_random_expovariate(void *handle, double lambd) {
    if (lambd == 0.0) {
        zap_rng_error(ZAP_EXC_ZERO_DIVISION_ERROR, "random.expovariate rate must not be zero");
    }
    return zap_rng_exponential(handle) / lambd;
}

double zap_random_paretovariate(void *handle, double alpha) {
    if (alpha == 0.0) {
        zap_rng_error(ZAP_EXC_ZERO_DIVISION_ERROR, "random.paretovariate shape must not be zero");
    }
    return zap_rng_exp_checked(zap_rng_exponential(handle) / alpha);
}

double zap_random_weibullvariate(void *handle, double alpha, double beta) {
    if (beta == 0.0) {
        zap_rng_error(ZAP_EXC_ZERO_DIVISION_ERROR, "random.weibullvariate shape must not be zero");
    }
    double x = zap_rng_exponential(handle);
    if (x == 0.0 && beta < 0.0) {
        zap_rng_error(ZAP_EXC_ZERO_DIVISION_ERROR, "random.weibullvariate drew zero with a negative shape");
    }
    double exponent = 1.0 / beta;
    double power = pow(x, exponent);
    if (isinf(power) && isfinite(exponent)) {
        zap_rng_error(ZAP_EXC_OVERFLOW_ERROR, "random.weibullvariate power exceeds float64 range");
    }
    return alpha * power;
}

/* Marsaglia and Tsang's acceptance test for the unit-scale gamma law. Keeping
 * the sample in log space gives useful beta draws even when both gamma values
 * would underflow. Raise a shape below 1 by one, then apply the power transform. */
static double zap_rng_loggamma(void *handle, double alpha) {
    if (isinf(alpha)) {
        return INFINITY;
    }
    double boost = 0.0;
    if (alpha < 1.0) {
        boost = -zap_rng_exponential(handle) / alpha;
        alpha += 1.0;
    }
    double d = alpha - 1.0 / 3.0;
    double c = (1.0 / 3.0) / sqrt(d);
    for (;;) {
        double x = zap_rng_normal(handle);
        double shifted = c * x;
        if (shifted <= -1.0) {
            continue;
        }
        double log_v = 3.0 * log1p(shifted);
        double u = zap_random_f64(handle);
        double square = x * x;
        if (u < 1.0 - 0.0331 * square * square ||
            log(u) < 0.5 * square + d * (log_v - expm1(log_v))) {
            return log(d) + log_v + boost;
        }
    }
}

double zap_random_gammavariate(void *handle, double alpha, double beta) {
    if (!(alpha > 0.0 && beta > 0.0)) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.gammavariate shape and scale must be positive");
    }
    if (isinf(beta)) {
        return INFINITY;
    }
    return exp(zap_rng_loggamma(handle, alpha) + log(beta));
}

static double zap_rng_beta(void *handle, double alpha, double beta) {
    double a = zap_rng_loggamma(handle, alpha);
    double b = zap_rng_loggamma(handle, beta);
    if (isinf(a) && a == b) {
        if (a > 0.0) {
            return 0.5;
        }
        /* Both tiny shapes underflowed in the log transform. To float64
         * precision the beta law is concentrated at its two endpoints. */
        double ratio = alpha >= beta ? 1.0 / (1.0 + beta / alpha)
                                     : (alpha / beta) / (1.0 + alpha / beta);
        return zap_random_f64(handle) < ratio ? 1.0 : 0.0;
    }
    return 1.0 / (1.0 + exp(b - a));
}

double zap_random_betavariate(void *handle, double alpha, double beta) {
    if (!(alpha > 0.0 && beta > 0.0)) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.betavariate shapes must be positive");
    }
    return zap_rng_beta(handle, alpha, beta);
}

double zap_random_vonmisesvariate(void *handle, double mu, double kappa) {
    if (kappa <= 1e-6) {
        return zap_random_tau * zap_random_f64(handle);
    }
    if (isnan(kappa) || !isfinite(mu)) {
        return NAN;
    }
    double angle = 0.0;
    if (!isinf(kappa)) {
        /* Fisher's circular rejection method. Compute r-1 and 1-cos(theta)
         * directly to avoid cancellation for large concentration. */
        double s = 0.5 / kappa;
        double delta = s + s * s / (hypot(1.0, s) + 1.0);
        for (;;) {
            double z = cos(zap_random_pi * zap_random_f64(handle));
            double denom = delta + (1.0 + z);
            double d = z / denom;
            double u = zap_random_f64(handle);
            if (u < 1.0 - d * d || (d > -700.0 && u <= (1.0 - d) * exp(d))) {
                angle = 2.0 * asin(sqrt(fmin(1.0, 0.5 * delta * (1.0 - z) / denom)));
                break;
            }
        }
        if (zap_random_f64(handle) < 0.5) {
            angle = -angle;
        }
    }
    double result = fmod(mu + angle, zap_random_tau);
    if (result < 0.0) {
        result += zap_random_tau;
    }
    return result == zap_random_tau ? 0.0 : result;
}

int64_t zap_random_binomialvariate(void *handle, int64_t n, double p) {
    if (n < 0 || !(p >= 0.0 && p <= 1.0)) {
        zap_rng_error(ZAP_EXC_VALUE_ERROR, "random.binomialvariate needs n >= 0 and 0 <= p <= 1");
    }
    int64_t trials = n;
    int64_t hits = 0;
    int complement = p > 0.5;
    if (complement) {
        p = 1.0 - p;
    }

    /* Split the trials around the median order statistic of n uniforms. Its
     * beta law lets us discard about half the trials at each step. Conditional
     * on the split point, the rest are still uniform in the selected interval. */
    while (n > 64 && (double)n * p >= 16.0) {
        int64_t middle = n / 2 + 1;
        double pivot = zap_rng_beta(handle, (double)middle, (double)(n - middle + 1));
        if (pivot <= p) {
            hits += middle;
            n -= middle;
            p = (p - pivot) / (1.0 - pivot);
        } else {
            n = middle - 1;
            p /= pivot;
        }
    }
    if (p >= 1.0) {
        hits += n;
    } else if (p > 0.0) {
        if (n <= 64) {
            for (int64_t i = 0; i < n; i++) {
                hits += zap_random_f64(handle) < p;
            }
        } else {
            /* Sparse successes: jump over a geometrically distributed number
             * of failures. The comparison before the cast also covers overflow. */
            double rate = -log1p(-p);
            while (n > 0) {
                double gap = floor(zap_rng_exponential(handle) / rate);
                if (gap >= (double)n) {
                    break;
                }
                n -= (int64_t)gap + 1;
                hits++;
            }
        }
    }
    return complement ? trials - hits : hits;
}
