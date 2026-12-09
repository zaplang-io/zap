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
    int64_t len;
    char data[];
} ZapStr;

static jmp_buf thrown;
static int64_t exception;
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

static void test_irfft_lengths(void) {
    double bins[] = {1, 0, 1, 0, 1, 0};
    int64_t size[] = {3};
    ZapArray input = {DTYPE_COMPLEX, 1, size, NULL, bins, 0};
    const double cropped[] = {1, 0, 0};
    const double original[] = {1, 0, 0, 0};
    const double odd[] = {1.0, 0.0, 0.0, 0.0, 0.0};
    const double padded[] = {0.625, 0.30177669529663687, -0.125, -0.05177669529663687,
                             0.125, -0.05177669529663687, -0.125, 0.30177669529663687};
    assert_lanes(zap_fft_irfft(&input, 3, 1, 0), DTYPE_F64, cropped, 3);
    assert_lanes(zap_fft_irfft(&input, 0, 0, 0), DTYPE_F64, original, 4);
    assert_lanes(zap_fft_irfft(&input, 5, 1, 0), DTYPE_F64, odd, 5);
    assert_lanes(zap_fft_irfft(&input, 8, 1, 0), DTYPE_F64, padded, 8);

    EXPECT_VALUE_ERROR(zap_fft_irfft(&input, 0, 1, 0));
    EXPECT_VALUE_ERROR(zap_fft_irfft(&input, -1, 1, 0));
    size[0] = 1;
    EXPECT_VALUE_ERROR(zap_fft_irfft(&input, 0, 0, 0));
    size[0] = 0;
    EXPECT_VALUE_ERROR(zap_fft_irfft(&input, 0, 0, 0));
    reset_heap();
}

static void test_invalid_sizes(void) {
    int64_t sizes[] = {2, 0};
    ZapArray input = {DTYPE_F64, 2, sizes, NULL, NULL, 0};
    EXPECT_VALUE_ERROR(zap_fft_fft(&input, 0));
    EXPECT_VALUE_ERROR(zap_fft_ifft(&input, 0));
    EXPECT_VALUE_ERROR(zap_fft_fft2(&input, 0));
    EXPECT_VALUE_ERROR(zap_fft_ifft2(&input, 0));
    EXPECT_VALUE_ERROR(zap_fft_fftn(&input, 0));
    EXPECT_VALUE_ERROR(zap_fft_ifftn(&input, 0));
    input.ndim = 1;
    sizes[0] = 0;
    EXPECT_VALUE_ERROR(zap_fft_rfft(&input, 0));

    EXPECT_VALUE_ERROR(zap_fft_fftfreq(4, 0.0));
    EXPECT_VALUE_ERROR(zap_fft_rfftfreq(4, -0.0));
    EXPECT_VALUE_ERROR(zap_fft_fftfreq(0, 1.0));
    EXPECT_VALUE_ERROR(zap_fft_rfftfreq(-1, 1.0));
    EXPECT_VALUE_ERROR(zap_fft_fftfreq(INT64_MAX, 1.0));
    assert_lanes(zap_fft_fftfreq(3, -0.5), DTYPE_F64,
                 (double[]){0.0, -2.0 / 3.0, 2.0 / 3.0}, 3);
    reset_heap();
}

int main(void) {
    test_irfft_lengths();
    test_invalid_sizes();
    return 0;
}
