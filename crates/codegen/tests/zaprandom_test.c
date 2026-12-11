/* Test the Python-style runtime with the production fragment and a small
 * arena and exception harness. The LLVM goldens exercise the real GC/ABI. */
#define _DEFAULT_SOURCE
#include <assert.h>
#include <float.h>
#include <math.h>
#include <pthread.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

typedef struct { int64_t len; char data[]; } ZapStr;
typedef struct { int32_t sign; uint32_t n; uint32_t limb[]; } ZapBigInt;
typedef struct { int64_t len; int64_t *data; int64_t cap; } ZapList;

enum { ZAP_EXC_VALUE_ERROR = 3, ZAP_EXC_TYPE_ERROR = 4, ZAP_EXC_INDEX_ERROR = 6, ZAP_EXC_ZERO_DIVISION_ERROR = 9, ZAP_EXC_RUNTIME_ERROR = 10, ZAP_EXC_OS_ERROR = 19, ZAP_EXC_OVERFLOW_ERROR = 25 };
static jmp_buf caught;
static int64_t exception;
static void *allocations[1024];
static size_t allocation_count;

static void *zap_buf(size_t size) {
    assert(allocation_count < sizeof allocations / sizeof *allocations);
    void *ptr = calloc(1, size);
    assert(ptr);
    allocations[allocation_count++] = ptr;
    return ptr;
}

static ZapStr *zap_str_alloc(int64_t len) {
    ZapStr *s = zap_buf(sizeof(*s) + (size_t)len);
    s->len = len;
    return s;
}

static void *zap_str_new(const char *data, int64_t len) {
    ZapStr *s = zap_str_alloc(len);
    memcpy(s->data, data, (size_t)len);
    return s;
}

static _Noreturn void zap_panic_typed(int64_t code, void *message) {
    assert(message);
    exception = code;
    longjmp(caught, 1);
}

static ZapBigInt *zap_big_make(int sign, const uint32_t *limb, uint32_t n) {
    while (n && limb[n - 1] == 0) n--;
    ZapBigInt *b = zap_buf(sizeof(*b) + n * sizeof(*limb));
    b->sign = n ? sign : 0;
    b->n = n;
    if (n) memcpy(b->limb, limb, n * sizeof(*limb));
    return b;
}

static void *zap_bigint_from_f64(double n) {
    /* This test double only needs the 2^64 integral-float seed. */
    assert(n == 0x1p64);
    const uint32_t limb[] = {0, 0, 1};
    return zap_big_make(1, limb, 3);
}

static _Thread_local int rng_lock_calls;
static void zap_np_lock(pthread_mutex_t *mu) {
    rng_lock_calls++;
    pthread_mutex_lock(mu);
}
static void zap_np_unlock(pthread_mutex_t *mu) { pthread_mutex_unlock(mu); }

static void *zap_list_new(void) {
    return zap_buf(sizeof(ZapList));
}

static void zap_list_push_i64(void *value, int64_t element) {
    ZapList *list = value;
    if (list->len == list->cap) {
        int64_t capacity = list->cap ? 2 * list->cap : 4;
        int64_t *data = zap_buf((size_t)capacity * sizeof(*data));
        if (list->len) memcpy(data, list->data, (size_t)list->len * sizeof(*data));
        list->data = data;
        list->cap = capacity;
    }
    list->data[list->len++] = element;
}

/* Small linear set for the isolated test. The production runtime uses a
 * hash set and the test also exercises population sizes beyond RAM capacity. */
static void *zap_set_new(void) { return zap_list_new(); }
static void zap_set_add_i64(void *set, int64_t value) { zap_list_push_i64(set, value); }
static int64_t zap_set_contains_i64(void *set, int64_t value) {
    ZapList *seen = set;
    for (int64_t i = 0; i < seen->len; i++) {
        if (seen->data[i] == value) return 1;
    }
    return 0;
}

static int entropy_fails;
static int entropy_calls;
static void zap_crypto_fill_random(uint8_t *data, size_t len) {
    entropy_calls++;
    if (entropy_fails) {
        zap_panic_typed(ZAP_EXC_OS_ERROR, zap_str_new("entropy failure", 15));
    }
    memset(data, 0x7b, len);
}

#include "../src/runtime/random_python.inc.c"

static void test_randint_bounds(void) {
    zap_random_seed(NULL, 42);
    assert(zap_random_randint(NULL, INT64_MIN, INT64_MIN) == INT64_MIN);
    assert(zap_random_randint(NULL, INT64_MAX, INT64_MAX) == INT64_MAX);
    for (int i = 0; i < 100; i++) {
        assert(zap_random_randint(NULL, INT64_MIN, INT64_MAX - 1) < INT64_MAX);
        assert(zap_random_randint(NULL, -1, INT64_MAX) >= -1);
    }
    zap_random_seed(NULL, 42);
    assert(zap_random_randint(NULL, INT64_MIN, INT64_MAX) == -7676373272452217066LL);
    if (setjmp(caught) == 0) {
        zap_random_randint(NULL, 1, -1);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
}

static void test_seed_and_snapshot(void) {
    zap_random_seed(NULL, 12);
    void *saved = zap_random_getstate(NULL);
    double x = zap_random_f64(NULL);
    int64_t y = zap_random_randint(NULL, 1, 20);
    for (int i = 0; i < 3; i++) {
        zap_random_setstate(NULL, saved);
        assert(zap_random_f64(NULL) == x);
        assert(zap_random_randint(NULL, 1, 20) == y);
    }
    zap_random_seed(NULL, -12);
    assert(zap_random_f64(NULL) == x);
    zap_random_seed_f64(NULL, 12.0);
    assert(zap_random_f64(NULL) == x);

    zap_random_seed(NULL, INT64_MIN);
    x = zap_random_f64(NULL);
    zap_random_seed_u64(NULL, UINT64_C(1) << 63);
    assert(zap_random_f64(NULL) == x);

    const uint32_t limbs[] = {0, 0, 1};
    zap_random_seed_bigint(NULL, zap_big_make(-1, limbs, 3));
    x = zap_random_f64(NULL);
    zap_random_seed_f64(NULL, 0x1p64);
    assert(zap_random_f64(NULL) == x);

    void *text = zap_str_new("a\0b", 3);
    zap_random_seed_buffer(NULL, text);
    x = zap_random_f64(NULL);
    zap_random_seed_buffer(NULL, zap_str_new("a\0b", 3));
    assert(zap_random_f64(NULL) == x);
    zap_random_seed_buffer(NULL, zap_str_new("a\0c", 3));
    assert(zap_random_f64(NULL) != x);
    zap_random_seed_entropy(NULL);
    assert(zap_random_f64(NULL) < 1.0);
}

static void test_integer_draws(void) {
    for (int i = 0; i < 25; i++) {
        int64_t positive = zap_random_randrange(NULL, 3, 12, 2, 1);
        int64_t negative = zap_random_randrange(NULL, 12, -5, -3, 1);
        int64_t extreme = zap_random_randrange(NULL, INT64_MAX, INT64_MIN, INT64_MIN, 1);
        assert(positive >= 3 && positive < 12 && positive % 2 == 1);
        assert(negative > -5 && negative <= 12 && negative % 3 == 0);
        assert(extreme == INT64_MAX || extreme == -1);
        assert(zap_random_randrange(NULL, INT64_MIN, INT64_MAX, 1, 1) < INT64_MAX);
    }
    if (setjmp(caught) == 0) {
        zap_random_randrange(NULL, 1, 8, -1, 1);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
    if (setjmp(caught) == 0) {
        zap_random_randrange(NULL, 1, 8, 0, 1);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
    if (setjmp(caught) == 0) {
        zap_random_randrange(NULL, 1, 0, -1, 0);
        abort();
    }
    assert(exception == ZAP_EXC_TYPE_ERROR);

    zap_random_seed(NULL, 40);
    assert(((ZapBigInt *)zap_random_getrandbits(NULL, 0))->n == 0);
    assert(((ZapStr *)zap_random_randbytes(NULL, 0))->len == 0);
    double fresh = zap_random_f64(NULL);
    zap_random_seed(NULL, 40);
    assert(zap_random_f64(NULL) == fresh);
    const int sizes[] = {1, 31, 32, 33, 63, 64, 65, 130};
    for (size_t i = 0; i < sizeof sizes / sizeof *sizes; i++) {
        int n = sizes[i];
        ZapBigInt *bits = zap_random_getrandbits(NULL, n);
        assert(bits->n <= (uint32_t)(n + 31) / 32);
        if (n % 32 && bits->n == (uint32_t)(n + 31) / 32) {
            assert((bits->limb[bits->n - 1] >> (n % 32)) == 0);
        }
    }
    zap_random_seed(NULL, 13);
    ZapBigInt *bits = zap_random_getrandbits(NULL, 96);
    zap_random_seed(NULL, 13);
    ZapStr *buf = zap_random_randbytes(NULL, 12);
    assert(buf->len == 12);
    assert(bits->n == 3);
    for (int i = 0; i < 12; i++) {
        assert((uint8_t)buf->data[i] == (uint8_t)(bits->limb[i / 4] >> ((i % 4) * 8)));
    }
    if (setjmp(caught) == 0) {
        zap_random_getrandbits(NULL, INT64_MAX);
        abort();
    }
    assert(exception == ZAP_EXC_OVERFLOW_ERROR);
    if (setjmp(caught) == 0) {
        zap_random_randbytes(NULL, INT64_MAX);
        abort();
    }
    assert(exception == ZAP_EXC_OVERFLOW_ERROR);
}

static void test_sequence_index(void) {
    assert(zap_random_index(NULL, 1) == 0);
    for (int i = 0; i < 20; i++) {
        int64_t index = zap_random_index(NULL, 3);
        assert(index >= 0 && index < 3);
    }
    if (setjmp(caught) == 0) {
        zap_random_index(NULL, 0);
        abort();
    }
    assert(exception == ZAP_EXC_INDEX_ERROR);
}

static void test_sampling(void) {
    ZapList *sparse = zap_random_sample_indices(NULL, INT64_MAX, 8, NULL);
    assert(sparse->len == 8);
    for (int i = 0; i < 8; i++) {
        assert(sparse->data[i] >= 0 && sparse->data[i] < INT64_MAX);
        for (int j = 0; j < i; j++) assert(sparse->data[i] != sparse->data[j]);
    }
    assert(((ZapList *)zap_random_sample_indices(NULL, 0, 0, NULL))->len == 0);
    if (setjmp(caught) == 0) {
        zap_random_choices_indices(NULL, -1, 1, NULL, 0, 0);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
    int64_t copies[] = {2, 0, 3};
    ZapList counts = {.len = 3, .data = copies};
    ZapList *sample = zap_random_sample_indices(NULL, 3, 5, &counts);
    assert(sample->len == 5);
    int first = 0;
    for (int i = 0; i < 5; i++) {
        assert(sample->data[i] == 0 || sample->data[i] == 2);
        first += sample->data[i] == 0;
    }
    assert(first == 2);
    sample = zap_random_sample_indices(NULL, 3, 3, NULL);
    assert(sample->len == 3);
    assert(sample->data[0] != sample->data[1] && sample->data[1] != sample->data[2]);
    assert(sample->data[0] != sample->data[2]);
    int64_t weights_data[] = {0, 5, 0};
    ZapList weights = {.len = 3, .data = weights_data};
    ZapList *choices = zap_random_choices_indices(NULL, 3, 25, &weights, 0, 0);
    assert(choices->len == 25);
    for (int i = 0; i < 25; i++) assert(choices->data[i] == 1);
    weights_data[2] = 5;
    choices = zap_random_choices_indices(NULL, 3, 5, &weights, 1, 0);
    for (int i = 0; i < 5; i++) assert(choices->data[i] == 1);
    int64_t adjacent[] = {INT64_C(9007199254740993), INT64_C(9007199254740992)};
    ZapList cumulative = {.len = 2, .data = adjacent};
    if (setjmp(caught) == 0) {
        zap_random_choices_indices(NULL, 2, 1, &cumulative, 1, 0);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);

    adjacent[0] = adjacent[1];
    choices = zap_random_choices_indices(NULL, 2, 3, &cumulative, 1, 0);
    assert(choices->len == 3);
    for (int i = 0; i < 3; i++) assert(choices->data[i] == 0);
    adjacent[1]++;
    choices = zap_random_choices_indices(NULL, 2, 3, &cumulative, 1, 0);
    assert(choices->len == 3);

    assert(((ZapList *)zap_random_choices_indices(NULL, 0, -1, NULL, 0, 0))->len == 0);
    if (setjmp(caught) == 0) {
        zap_random_sample_indices(NULL, 3, 6, &counts);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
    copies[0] = INT64_MAX;
    if (setjmp(caught) == 0) {
        zap_random_sample_indices(NULL, 3, 0, &counts);
        abort();
    }
    assert(exception == ZAP_EXC_OVERFLOW_ERROR);
    double inf = INFINITY;
    memcpy(&weights_data[1], &inf, sizeof inf);
    if (setjmp(caught) == 0) {
        zap_random_choices_indices(NULL, 3, 1, &weights, 0, 1);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
}

static void test_distributions(void) {
    zap_random_seed(NULL, 123);
    double normal = 0.0, normal_sq = 0.0, expo = 0.0, gamma = 0.0, beta = 0.0;
    double binomial = 0.0, sparse = 0.0, circular = 0.0;
    enum { draws = 16000 };
    for (int i = 0; i < draws; i++) {
        double x = zap_random_normalvariate(NULL, 0.0, 1.0);
        double y = zap_random_vonmisesvariate(NULL, 1.0, 2.0);
        double t = zap_random_triangular(NULL, 3.0, -1.0, 0.0, 1);
        assert(t >= -1.0 && t <= 3.0);
        assert(y >= 0.0 && y < zap_random_tau);
        normal += x;
        normal_sq += x * x;
        expo += zap_random_expovariate(NULL, 2.0);
        gamma += zap_random_gammavariate(NULL, 1.5, 2.0);
        beta += zap_random_betavariate(NULL, 0.5, 2.0);
        binomial += (double)zap_random_binomialvariate(NULL, 1000, 0.3);
        sparse += (double)zap_random_binomialvariate(NULL, 10000, 0.0001);
        circular += cos(y - 1.0);
    }
    assert(fabs(normal / draws) < 0.04);
    assert(fabs(normal_sq / draws - 1.0) < 0.06);
    assert(fabs(expo / draws - 0.5) < 0.03);
    assert(fabs(gamma / draws - 3.0) < 0.08);
    assert(fabs(beta / draws - 0.2) < 0.02);
    assert(fabs(binomial / draws - 300.0) < 0.8);
    assert(fabs(sparse / draws - 1.0) < 0.05);
    assert(circular / draws > 0.65 && circular / draws < 0.75);
    assert(zap_random_binomialvariate(NULL, INT64_MAX, 1.0) == INT64_MAX);
    assert(zap_random_binomialvariate(NULL, INT64_MAX, 0.0) == 0);
    int64_t wide = zap_random_binomialvariate(NULL, INT64_MAX, 0.75);
    assert(wide > INT64_MAX / 2 && wide < INT64_MAX);
    assert(zap_random_vonmisesvariate(NULL, 1.0, INFINITY) == 1.0);
    if (setjmp(caught) == 0) {
        zap_random_paretovariate(NULL, -0.0);
        abort();
    }
    assert(exception == ZAP_EXC_ZERO_DIVISION_ERROR);
    if (setjmp(caught) == 0) {
        zap_random_binomialvariate(NULL, 1, NAN);
        abort();
    }
    assert(exception == ZAP_EXC_VALUE_ERROR);
}

typedef struct {
    void *rng;
    uint64_t sum;
} DrawThread;

static void *draw_thread(void *data) {
    DrawThread *thread = data;
    for (int i = 0; i < 1000; i++) thread->sum += zap_rng_below(thread->rng, 0);
    return NULL;
}

static void test_instances(void) {
    void *a = zap_random_new(0);
    void *b = zap_random_new(0);
    zap_random_seed(a, 47);
    zap_random_seed(b, 47);
    zap_random_seed(NULL, 9);
    assert(zap_random_f64(a) == zap_random_f64(b));
    assert(zap_random_randint(a, 0, 300) == zap_random_randint(b, 0, 300));
    assert(zap_random_f64(NULL) != zap_random_f64(a));

    void *saved = zap_random_getstate(b);
    zap_random_setstate(a, saved);
    DrawThread expected = {b, 0};
    draw_thread(&expected);
    draw_thread(&expected);
    DrawThread first = {a, 0}, second = {a, 0};
    pthread_t t1, t2;
    assert(pthread_create(&t1, NULL, draw_thread, &first) == 0);
    assert(pthread_create(&t2, NULL, draw_thread, &second) == 0);
    assert(pthread_join(t1, NULL) == 0);
    assert(pthread_join(t2, NULL) == 0);
    assert(first.sum + second.sum == expected.sum);
    assert(zap_random_f64(a) == zap_random_f64(b));

    void *system = zap_random_new(1);
    zap_random_seed(system, 90);
    zap_random_seed_entropy(system);
    assert(entropy_calls == 0);
    ZapStr *bytes = zap_random_randbytes(system, 65537);
    assert(entropy_calls == 2);
    assert(bytes->len == 65537 && bytes->data[65536] == 0x7b);
    assert(zap_random_f64(system) >= 0.0 && entropy_calls == 3);
    if (setjmp(caught) == 0) {
        zap_random_getstate(system);
        abort();
    }
    assert(exception == ZAP_EXC_RUNTIME_ERROR);
    if (setjmp(caught) == 0) {
        zap_random_setstate(system, saved);
        abort();
    }
    assert(exception == ZAP_EXC_RUNTIME_ERROR);
    int64_t values[] = {1, 2, 3, 4};
    ZapList list = {.len = 4, .data = values};
    int before_locks = rng_lock_calls;
    zap_random_shuffle(system, &list);
    assert(rng_lock_calls == before_locks);
    int mask = 0;
    for (int i = 0; i < 4; i++) {
        assert(values[i] >= 1 && values[i] <= 4);
        mask |= 1 << (int)values[i];
    }
    assert(mask == 30);
    entropy_fails = 1;
    if (setjmp(caught) == 0) {
        zap_random_randint(system, 1, 8);
        abort();
    }
    assert(exception == ZAP_EXC_OS_ERROR);
    assert(zap_random_randint(a, 2, 2) == 2);
}

/* FMA contraction can change the rounding of normal-width interpolation. */
static void assert_within_one_ulp(double actual, double expected) {
    assert(actual >= nextafter(expected, -INFINITY) &&
           actual <= nextafter(expected, INFINITY));
}

static void test_wide_interpolation(void) {
    double low = -DBL_MAX, high = DBL_MAX;
    const double modes[] = {low, low * 0.75, 0, high * 0.75, high};
    zap_random_seed(NULL, 53);
    for (int i = 0; i < 128; i++) {
        double forward = zap_random_uniform(NULL, low, high);
        double reverse = zap_random_uniform(NULL, high, low);
        double centered = zap_random_triangular(NULL, low, high, 0.0, 0);
        assert(isfinite(forward) && forward >= low && forward <= high);
        assert(isfinite(reverse) && reverse >= low && reverse <= high);
        assert(isfinite(centered) && centered >= low && centered <= high);
        for (size_t j = 0; j < sizeof modes / sizeof *modes; j++) {
            double ascending = zap_random_triangular(NULL, low, high, modes[j], 1);
            double descending = zap_random_triangular(NULL, high, low, modes[j], 1);
            assert(isfinite(ascending) && ascending >= low && ascending <= high);
            assert(isfinite(descending) && descending >= low && descending <= high);
        }
    }

    zap_random_seed(NULL, 42);
    double u = zap_random_f64(NULL);
    zap_random_seed(NULL, 42);
    assert_within_one_ulp(zap_random_uniform(NULL, 1.0, 4.0), 1.0 + 3.0 * u);
    zap_random_seed(NULL, 42);
    double expected = u > 0.25 ? 4.0 - 4.0 * sqrt((1.0 - u) * 0.75)
                               : 4.0 * sqrt(u * 0.25);
    assert_within_one_ulp(zap_random_triangular(NULL, 0.0, 4.0, 1.0, 1), expected);
}

static void test_weibull_overflow(void) {
    void *system = zap_random_new(1);
    /* The fixed CSPRNG double has x in (0, 1). A tiny negative shape
     * overflows while a tiny positive shape underflows. */
    if (setjmp(caught) == 0) {
        zap_random_weibullvariate(system, 1.0, -1e-6);
        abort();
    }
    assert(exception == ZAP_EXC_OVERFLOW_ERROR);
    assert(zap_random_weibullvariate(system, 1.0, 1e-6) == 0.0);
    assert(zap_random_weibullvariate(system, 2.0, INFINITY) == 2.0);
    assert(isnan(zap_random_weibullvariate(system, 1.0, NAN)));
    assert(isinf(zap_random_weibullvariate(system, INFINITY, 1.0)));
}

int main(void) {
    test_randint_bounds();
    test_seed_and_snapshot();
    test_integer_draws();
    test_sequence_index();
    test_sampling();
    test_distributions();
    test_wide_interpolation();
    test_weibull_overflow();
    entropy_calls = 0;
    test_instances();
    for (size_t i = 0; i < allocation_count; i++) free(allocations[i]);
    return 0;
}
