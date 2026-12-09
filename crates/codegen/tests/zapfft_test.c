/* Exercise the production FFT runtime fragment with the real PocketFFT backend. */
#include <assert.h>
#include <math.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

enum { DTYPE_F64, DTYPE_COMPLEX, DTYPE_I64, ZAP_EXC_VALUE_ERROR = 3 };
typedef struct {
    int64_t dtype, ndim, *dims, *strides;
    void *data;
    int64_t off;
} ZapArray;
typedef struct {
    int64_t len, cap, *data;
    uint8_t elem_ptr;
} ZapList;
typedef struct {
    int64_t len;
    char data[];
} ZapStr;

static jmp_buf thrown;
static int64_t exception;
/* This fixed cap is deliberate. Each case releases all tracked allocations
 * in reset_heap. Larger cases can reset between independent checks. */
static void *allocations[512];
static size_t allocated;

static void *zap_buf(int64_t size) {
    assert(size >= 0 && allocated < sizeof allocations / sizeof *allocations);
    /* Poison new memory: FFT padding must explicitly initialize its own lanes. */
    void *p = malloc(size ? (size_t)size : 1);
    assert(p);
    memset(p, 0xa5, (size_t)size);
    allocations[allocated++] = p;
    return p;
}

static void reset_heap(void) {
    while (allocated)
        free(allocations[--allocated]);
}

static void *zap_str_new(const char *data, int64_t len) {
    ZapStr *s = zap_buf(sizeof *s + (size_t)len);
    s->len = len;
    memcpy(s->data, data, (size_t)len);
    return s;
}

static _Noreturn void zap_panic_typed(int64_t kind, void *message) {
    assert(message);
    exception = kind;
    longjmp(thrown, 1);
}

static size_t zap_array_elem_size(int64_t dtype) {
    return dtype == DTYPE_COMPLEX ? 2 * sizeof(double) : sizeof(double);
}

static int64_t zap_array_count_of(const ZapArray *a) {
    int64_t count = 1;
    for (int64_t i = 0; i < a->ndim; ++i)
        count *= a->dims[i];
    return count;
}

static void *zap_array_new_nd(int64_t dtype, int64_t ndim, int64_t count) {
    ZapArray *a = zap_buf(sizeof *a);
    *a = (ZapArray){dtype, ndim, zap_buf(ndim * sizeof(int64_t)), NULL,
                    zap_buf(count * (int64_t)zap_array_elem_size(dtype)), 0};
    return a;
}

static void zap_array_set_dim(void *a, int64_t axis, int64_t size) {
    ((ZapArray *)a)->dims[axis] = size;
}

static void *zap_array_new(int64_t dtype, int64_t count) {
    ZapArray *a = zap_array_new_nd(dtype, 1, count);
    zap_array_set_dim(a, 0, count);
    return a;
}

static void *zap_array_contig(void *a) {
    assert(!((ZapArray *)a)->strides);
    return a;
}

static void zap_cx_load(const ZapArray *a, int64_t i, double *re, double *im) {
    i += a->off;
    const double *data = a->data;
    if (a->dtype == DTYPE_COMPLEX) {
        *re = data[2 * i];
        *im = data[2 * i + 1];
    } else {
        *re = a->dtype == DTYPE_I64 ? (double)((const int64_t *)a->data)[i] : data[i];
        *im = 0;
    }
}

static void arr_store_f(ZapArray *a, int64_t i, double value) {
    ((double *)a->data)[i] = value;
}

#include "../src/runtime/fft.inc.c"

#define EXPECT_VALUE_ERROR(call) do {            \
    if (setjmp(thrown) == 0) {                   \
        (void)(call);                            \
        abort();                                \
    }                                           \
    assert(exception == ZAP_EXC_VALUE_ERROR);    \
} while (0)

static void assert_lanes(const ZapArray *a, int64_t dtype, const double *want,
                         int64_t count) {
    const double *data = a->data;
    assert(a->dtype == dtype);
    assert(zap_array_count_of(a) * (dtype == DTYPE_COMPLEX ? 2 : 1) == count);
    for (int64_t i = 0; i < count; ++i)
        assert(fabs(data[i] - want[i]) < 1e-12);
}

static void test_computed_norm(void) {
    assert(zap_fft_norm(zap_str_new("backward", 8)) == 0);
    assert(zap_fft_norm(zap_str_new("ortho", 5)) == 1);
    assert(zap_fft_norm(zap_str_new("forward", 7)) == 2);
    EXPECT_VALUE_ERROR(zap_fft_norm(zap_str_new("default", 7)));
    reset_heap();
}

static void test_irfft_lengths(void) {
    double bins[] = {1, 0, 1, 0, 1, 0};
    int64_t size[] = {3};
    ZapArray input = {DTYPE_COMPLEX, 1, size, NULL, bins, 0};
    const double cropped[] = {1, 0, 0};
    const double original[] = {1, 0, 0, 0};
    const double odd[] = {1.0, 0.0, 0.0, 0.0, 0.0};
    const double padded[] = {0.625, 0.30177669529663687, -0.125, -0.05177669529663687,
                             0.125, -0.05177669529663687, -0.125, 0.30177669529663687};
    assert_lanes(zap_fft_1d(&input, 3, 1, -1, 0, ZAP_FFT_REAL_INVERSE), DTYPE_F64, cropped, 3);
    assert_lanes(zap_fft_1d(&input, 0, 0, -1, 0, ZAP_FFT_REAL_INVERSE), DTYPE_F64, original, 4);
    assert_lanes(zap_fft_1d(&input, 5, 1, -1, 0, ZAP_FFT_REAL_INVERSE), DTYPE_F64, odd, 5);
    assert_lanes(zap_fft_1d(&input, 8, 1, -1, 0, ZAP_FFT_REAL_INVERSE), DTYPE_F64, padded, 8);

    EXPECT_VALUE_ERROR(zap_fft_1d(&input, 0, 1, -1, 0, ZAP_FFT_REAL_INVERSE));
    EXPECT_VALUE_ERROR(zap_fft_1d(&input, -1, 1, -1, 0, ZAP_FFT_REAL_INVERSE));
    size[0] = 1;
    EXPECT_VALUE_ERROR(zap_fft_1d(&input, 0, 0, -1, 0, ZAP_FFT_REAL_INVERSE));
    size[0] = 0;
    EXPECT_VALUE_ERROR(zap_fft_1d(&input, 0, 0, -1, 0, ZAP_FFT_REAL_INVERSE));
    reset_heap();
}

static void test_invalid_sizes(void) {
    int64_t sizes[] = {2, 0};
    ZapArray input = {DTYPE_F64, 2, sizes, NULL, NULL, 0};
    EXPECT_VALUE_ERROR(zap_fft_1d(&input, 0, 0, -1, 0, ZAP_FFT_FORWARD));
    EXPECT_VALUE_ERROR(zap_fft_1d(&input, 0, 0, -1, 0, ZAP_FFT_INVERSE));
    EXPECT_VALUE_ERROR(zap_fft_nd(&input, NULL, NULL, 1, 0, ZAP_FFT_FORWARD));
    EXPECT_VALUE_ERROR(zap_fft_nd(&input, NULL, NULL, 1, 0, ZAP_FFT_INVERSE));
    EXPECT_VALUE_ERROR(zap_fft_nd(&input, NULL, NULL, 0, 0, ZAP_FFT_FORWARD));
    EXPECT_VALUE_ERROR(zap_fft_nd(&input, NULL, NULL, 0, 0, ZAP_FFT_INVERSE));
    input.ndim = 1;
    sizes[0] = 0;
    EXPECT_VALUE_ERROR(zap_fft_1d(&input, 0, 0, -1, 0, ZAP_FFT_REAL_FORWARD));

    EXPECT_VALUE_ERROR(zap_fft_fftfreq(4, 0.0));
    EXPECT_VALUE_ERROR(zap_fft_rfftfreq(4, -0.0));
    EXPECT_VALUE_ERROR(zap_fft_fftfreq(0, 1.0));
    EXPECT_VALUE_ERROR(zap_fft_rfftfreq(-1, 1.0));
    EXPECT_VALUE_ERROR(zap_fft_fftfreq(INT64_MAX, 1.0));
    assert_lanes(zap_fft_fftfreq(3, -0.5), DTYPE_F64,
                 (double[]){0.0, -2.0 / 3.0, 2.0 / 3.0}, 3);
    reset_heap();
}

static ZapList ints(int64_t *data, int64_t len) {
    return (ZapList){len, len, data, 0};
}

static void test_axes_and_shapes(void) {
    double values[] = {1, 2, 3, 4, 5, 6};
    int64_t shape[] = {2, 3};
    ZapArray input = {DTYPE_F64, 2, shape, NULL, values, 0};
    const double column_spectrum[] = {5, 0, 7, 0, 9, 0, -3, 0, -3, 0, -3, 0};
    ZapArray *columns = zap_fft_1d(&input, 0, 0, -2, 0, ZAP_FFT_FORWARD);
    assert_lanes(columns, DTYPE_COMPLEX, column_spectrum, 12);
    assert(columns->dims[0] == 2 && columns->dims[1] == 3);

    ZapArray *half = zap_fft_1d(&input, 3, 1, 0, 2, ZAP_FFT_REAL_FORWARD);
    const double root = sqrt(3.0);
    const double half_want[] = {
        5.0/3, 0, 7.0/3, 0, 3, 0, -1.0/3, -2*root/3, -1.0/6, -5*root/6, 0, -root,
    };
    assert_lanes(half, DTYPE_COMPLEX, half_want, 12);
    ZapArray *inverse = zap_fft_1d(half, 3, 1, 0, 2, ZAP_FFT_REAL_INVERSE);
    const double padded[] = {1, 2, 3, 4, 5, 6, 0, 0, 0};
    assert_lanes(inverse, DTYPE_F64, padded, 9);

    ZapList s = ints((int64_t[]){4, 2}, 2);
    ZapList axes = ints((int64_t[]){1, 0}, 2);
    ZapArray *selected = zap_fft_nd(&input, &s, &axes, 0, 0, ZAP_FFT_FORWARD);
    assert(selected->dims[0] == 2 && selected->dims[1] == 4);
    assert(((double *)selected->data)[0] == 21);
    ZapList repeated = ints((int64_t[]){1, -1}, 2);
    ZapList repeat_lengths = ints((int64_t[]){2, 4}, 2);
    ZapArray *twice = zap_fft_nd(&input, &repeat_lengths, &repeated, 0, 0, ZAP_FFT_FORWARD);
    assert_lanes(twice, DTYPE_COMPLEX, (double[]){4,-2,8,2,13,-5,17,5}, 8);

    ZapList no_axes = ints(NULL, 0);
    ZapArray *unchanged = zap_fft_nd(&input, NULL, &no_axes, 0, 0, ZAP_FFT_FORWARD);
    assert(unchanged->dims[0] == 2 && unchanged->dims[1] == 3);
    assert_lanes(unchanged, DTYPE_COMPLEX, (double[]){1,0,2,0,3,0,4,0,5,0,6,0}, 12);

    ZapList trailing = ints((int64_t[]){4}, 1);
    ZapArray *last = zap_fft_nd(&input, &trailing, NULL, 0, 0, ZAP_FFT_FORWARD);
    assert(last->dims[0] == 2 && last->dims[1] == 4);
    ZapList full_length = ints((int64_t[]){-1}, 1);
    ZapArray *full = zap_fft_nd(&input, &full_length, NULL, 0, 0, ZAP_FFT_FORWARD);
    assert(full->dims[0] == 2 && full->dims[1] == 3);

    EXPECT_VALUE_ERROR(zap_fft_1d(&input, 0, 0, INT64_MIN, 0, ZAP_FFT_FORWARD));
    EXPECT_VALUE_ERROR(zap_fft_1d(&input, 0, 0, 2, 0, ZAP_FFT_REAL_FORWARD));
    EXPECT_VALUE_ERROR(zap_fft_1d(&input, INT64_MAX, 1, 1, 0, ZAP_FFT_REAL_INVERSE));
    EXPECT_VALUE_ERROR(zap_fft_nd(&input, &trailing, &axes, 0, 0, ZAP_FFT_FORWARD));
    EXPECT_VALUE_ERROR(zap_fft_nd(&input, &trailing, NULL, 1, 0, ZAP_FFT_FORWARD));
    reset_heap();
}

static void test_real_nd_and_hermitian(void) {
    double values[] = {1, 2, 3, 4, 5, 6};
    int64_t shape[] = {2, 3};
    ZapArray input = {DTYPE_F64, 2, shape, NULL, values, 0};
    ZapList odd_shape = ints((int64_t[]){2, 3}, 2);
    ZapArray *half = zap_fft_nd(&input, NULL, NULL, 1, 1, ZAP_FFT_REAL_FORWARD);
    const double scale = sqrt(6.0);
    const double want[] = {21/scale,0,-3/scale,sqrt(3.0)/scale,-9/scale,0,0,0};
    assert_lanes(half, DTYPE_COMPLEX, want, 8);
    assert(half->dims[0] == 2 && half->dims[1] == 2);
    assert_lanes(zap_fft_nd(half, &odd_shape, NULL, 1, 1, ZAP_FFT_REAL_INVERSE),
                 DTYPE_F64, values, 6);
    ZapArray *even = zap_fft_nd(half, NULL, NULL, 1, 1, ZAP_FFT_REAL_INVERSE);
    assert(even->dims[0] == 2 && even->dims[1] == 2);
    ZapList empty = ints(NULL, 0);
    EXPECT_VALUE_ERROR(zap_fft_nd(&input, NULL, &empty, 0, 0, ZAP_FFT_REAL_FORWARD));
    EXPECT_VALUE_ERROR(zap_fft_nd(half, NULL, &empty, 0, 0, ZAP_FFT_REAL_INVERSE));

    double bins[] = {1, 0, 2, 3, 4, 0};
    int64_t bins_shape[] = {3};
    ZapArray hermitian = {DTYPE_COMPLEX, 1, bins_shape, NULL, bins, 0};
    ZapArray *h = zap_fft_1d(&hermitian, 0, 0, 0, 0, ZAP_FFT_HERMITIAN_FORWARD);
    assert_lanes(h, DTYPE_F64, (double[]){9,3,1,-9}, 4);
    assert_lanes(zap_fft_1d(h, 0, 0, -1, 0, ZAP_FFT_HERMITIAN_INVERSE),
                 DTYPE_COMPLEX, bins, 6);
    for (int64_t mode = 1; mode <= 2; ++mode) {
        ZapArray *odd = zap_fft_1d(&hermitian, 5, 1, -1, mode, ZAP_FFT_HERMITIAN_FORWARD);
        assert_lanes(zap_fft_1d(odd, 0, 0, -1, mode, ZAP_FFT_HERMITIAN_INVERSE),
                     DTYPE_COMPLEX, bins, 6);
    }
    EXPECT_VALUE_ERROR(zap_fft_1d(&hermitian, 0, 1, -1, 0, ZAP_FFT_HERMITIAN_FORWARD));
    reset_heap();
}

static void test_shift(void) {
    double values[] = {1, 2, 3, 4, 5, 6};
    int64_t shape[] = {2, 3};
    ZapArray input = {DTYPE_F64, 2, shape, NULL, values, 0};
    ZapArray *shifted = zap_fft_shift(&input, NULL, 0);
    assert_lanes(shifted, DTYPE_F64, (double[]){6,4,5,3,1,2}, 6);
    assert_lanes(zap_fft_shift(shifted, NULL, 1), DTYPE_F64, values, 6);
    ZapList repeat = ints((int64_t[]){1, -1}, 2);
    assert_lanes(zap_fft_shift(&input, &repeat, 0), DTYPE_F64, (double[]){2,3,1,5,6,4}, 6);
    ZapList bad = ints((int64_t[]){-3}, 1);
    EXPECT_VALUE_ERROR(zap_fft_shift(&input, &bad, 0));

    int64_t integers[] = {5, INT64_MAX, 7, 8};
    int64_t n[] = {3};
    ZapArray view = {DTYPE_I64, 1, n, NULL, integers, 1};
    ZapArray *exact = zap_fft_shift(&view, NULL, 1);
    const int64_t expected[] = {7, 8, INT64_MAX};
    assert(exact->dtype == DTYPE_I64 && exact->dims[0] == 3);
    assert(memcmp(exact->data, expected, sizeof expected) == 0);
    n[0] = 0;
    assert(((ZapArray *)zap_fft_shift(&view, NULL, 0))->dims[0] == 0);
    reset_heap();
}

int main(void) {
    test_computed_norm();
    test_irfft_lengths();
    test_invalid_sizes();
    test_axes_and_shapes();
    test_real_nd_and_hermitian();
    test_shift();
    return 0;
}
