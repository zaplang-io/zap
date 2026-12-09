/* --- FFT (#929), vendored PocketFFT backend (crates/codegen/src/zapfft.cpp) --
 * The public `zap_fft_*` entry points are ALWAYS compiled (so a program that
 * imports `fft` links), but the PocketFFT-backed transforms need the C++ backend
 * object, linked only for such a program (`BackendUse::fft` ->
 * `-DZAP_HAVE_FFT` + the C++ `zapfft.o` + the C++ stdlib). A build without the
 * gate raises a catchable ValueError (never reached in practice — reaching `fft`
 * sets the gate). `norm` is 0 = backward (default), 1 = ortho, 2 = forward. All
 * transforms output `complex` arrays (rfft's half spectrum, irfft a real array);
 * `fftfreq`/`rfftfreq` are pure arithmetic and need no backend. */
static _Noreturn void zap_fft_err(const char *m) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    abort();
}
/* Computed strings reach this parser. Keep its names and codes aligned with
 * sema's check_norm and IR lowering's norm_code for literal strings. */
int64_t zap_fft_norm(void *mode) {
    const ZapStr *s = (const ZapStr *)mode;
    if (s->len == 8 && memcmp(s->data, "backward", 8) == 0)
        return 0;
    if (s->len == 5 && memcmp(s->data, "ortho", 5) == 0)
        return 1;
    if (s->len == 7 && memcmp(s->data, "forward", 7) == 0)
        return 2;
    zap_fft_err("fft: norm must be backward, ortho, or forward");
}

static void zap_fft_check_length(int64_t n, size_t elem_size) {
    if (n < 1)
        zap_fft_err("fft: transform length must be positive");
    if ((uint64_t)n > (uint64_t)INT64_MAX / elem_size ||
        (uint64_t)n > SIZE_MAX / elem_size)
        zap_fft_err("fft: array size is too large");
}

/* Keep these mode words in sync with the lowering facet. */
typedef enum {
    ZAP_FFT_FORWARD,
    ZAP_FFT_INVERSE,
    ZAP_FFT_REAL_FORWARD,
    ZAP_FFT_REAL_INVERSE,
    ZAP_FFT_HERMITIAN_FORWARD,
    ZAP_FFT_HERMITIAN_INVERSE,
} ZapFftKind;

static int64_t zap_fft_axis(int64_t axis, int64_t ndim) {
    if (axis < 0)
        axis += ndim;
    if (axis < 0 || axis >= ndim)
        zap_fft_err("fft: axis is out of range");
    return axis;
}

/* Check the positive-dimension product as well as the actual element count:
 * even an empty batch needs representable row-major strides. */
static int64_t zap_fft_count(const int64_t *dims, int64_t ndim, size_t elem_size) {
    uint64_t count = 1;
    int empty = 0;
    for (int64_t i = 0; i < ndim; ++i) {
        if (dims[i] == 0) {
            empty = 1;
            continue;
        }
        if (dims[i] < 0 || (uint64_t)dims[i] > (uint64_t)INT64_MAX / count / elem_size ||
            (uint64_t)dims[i] > SIZE_MAX / count / elem_size)
            zap_fft_err("fft: array size is too large");
        count *= (uint64_t)dims[i];
    }
    return empty ? 0 : (int64_t)count;
}

static ZapArray *zap_fft_array(const int64_t *dims, int64_t ndim, int64_t dtype) {
    int64_t count = zap_fft_count(dims, ndim, zap_array_elem_size(dtype));
    ZapArray *result = zap_array_new_nd(dtype, ndim, count);
    for (int64_t i = 0; i < ndim; ++i)
        zap_array_set_dim(result, i, dims[i]);
    return result;
}

#if defined(ZAP_HAVE_FFT)
extern int zapfft_c2c(const double *in, double *out, const size_t *shape,
                      size_t ndim, const size_t *axes, size_t naxes, int forward,
                      double fct);
extern int zapfft_r2c(const double *in, double *out, const size_t *shape,
                      size_t ndim, size_t axis, int forward, double fct);
extern int zapfft_c2r(const double *in, double *out, const size_t *shape,
                      size_t ndim, size_t axis, int forward, double fct);

static double zap_fft_norm_fct(double length, int inverse, int64_t norm) {
    if (norm == 1)
        return 1.0 / sqrt(length);
    if (norm == 2)
        return inverse ? 1.0 : 1.0 / length;
    return inverse ? 1.0 / length : 1.0;
}

static int64_t zap_fft_default_real_length(int64_t bins) {
    if (bins < 2 || bins - 1 > INT64_MAX / 2)
        zap_fft_err("fft: invalid default inverse-real length");
    return 2 * (bins - 1);
}

/* The backend consumes a contiguous array with exactly the requested input
 * length. Preserve the original input (even when it is already contiguous). */
static const double *zap_fft_input(const ZapArray *a, int64_t axis,
                                   int64_t length, int64_t dtype, int64_t *dims) {
    int64_t available = a->dims[axis];
    int lanes = dtype == DTYPE_COMPLEX ? 2 : 1;
    if (available == length && a->dtype == dtype)
        return (const double *)a->data + lanes * a->off;

    dims[axis] = length;
    ZapArray *promoted = zap_fft_array(dims, a->ndim, dtype);
    int64_t count = zap_array_count_of(promoted);
    double *out = promoted->data;
    if (!count)
        return out;
    int64_t inner = 1;
    for (int64_t k = axis + 1; k < a->ndim; ++k)
        inner *= dims[k];
    int64_t copied = available < length ? available : length;
    int64_t input_row = available * inner;
    int64_t output_row = length * inner;
    for (int64_t start = 0, source = 0; start < count;
         start += output_row, source += input_row) {
        int64_t i = 0;
        for (; i < copied * inner; ++i) {
            double re, im;
            zap_cx_load(a, source + i, &re, &im);
            out[lanes * (start + i)] = re;
            if (lanes == 2)
                out[2 * (start + i) + 1] = im;
        }
        if (i < output_row)
            memset(out + lanes * (start + i), 0,
                   (size_t)(output_row - i) * (size_t)lanes * sizeof(double));
    }
    return out;
}

static ZapArray *zap_fft_along(ZapArray *a, int64_t n, int64_t axis,
                               int64_t norm, ZapFftKind kind, int owns_input) {
    const int r2c = kind == ZAP_FFT_REAL_FORWARD || kind == ZAP_FFT_HERMITIAN_INVERSE;
    const int c2r = kind == ZAP_FFT_REAL_INVERSE || kind == ZAP_FFT_HERMITIAN_FORWARD;
    const int inverse = kind == ZAP_FFT_INVERSE || kind == ZAP_FFT_REAL_INVERSE ||
                        kind == ZAP_FFT_HERMITIAN_INVERSE;
    const int64_t input_size = c2r ? n / 2 + 1 : n;
    const int64_t output_size = r2c ? n / 2 + 1 : n;
    const int64_t input_dtype = r2c ? DTYPE_F64 : DTYPE_COMPLEX;
    const int64_t output_dtype = c2r ? DTYPE_F64 : DTYPE_COMPLEX;

    zap_fft_check_length(n, 1);
    int64_t ndim = a->ndim;
    int64_t *dims = zap_buf((size_t)ndim * sizeof(*dims));
    memcpy(dims, a->dims, (size_t)ndim * sizeof(*dims));
    dims[axis] = output_size;
    int inplace = owns_input && !r2c && !c2r && n == a->dims[axis];
    ZapArray *result = inplace ? a : zap_fft_array(dims, ndim, output_dtype);
    if (!zap_array_count_of(result))
        return result; /* Only non-transformed batch dimensions are empty. */

    size_t *shape = zap_buf((size_t)ndim * sizeof(*shape));
    for (int64_t i = 0; i < ndim; ++i)
        shape[i] = (size_t)dims[i];
    shape[axis] = (size_t)n; /* PocketFFT's real shape for r2c and c2r. */
    const double *input = zap_fft_input(a, axis, input_size, input_dtype, dims);
    double scale = zap_fft_norm_fct((double)n, inverse, norm);
    size_t ax = (size_t)axis;
    int failed;
    if (r2c)
        failed = zapfft_r2c(input, result->data, shape, (size_t)ndim, ax, !inverse, scale);
    else if (c2r)
        failed = zapfft_c2r(input, result->data, shape, (size_t)ndim, ax, !inverse, scale);
    else
        failed = zapfft_c2c(input, result->data, shape, (size_t)ndim, &ax, 1, !inverse, scale);
    if (failed)
        zap_fft_err("fft: PocketFFT transform failed");
    return result;
}
#endif

void *zap_fft_1d(void *ap, int64_t n, int64_t has_n, int64_t axis,
                 int64_t norm, int64_t kind) {
#if defined(ZAP_HAVE_FFT)
    ZapArray *a = zap_array_contig(ap);
    axis = zap_fft_axis(axis, a->ndim);
    if (!has_n) {
        n = a->dims[axis];
        if (kind == ZAP_FFT_REAL_INVERSE || kind == ZAP_FFT_HERMITIAN_FORWARD)
            n = zap_fft_default_real_length(n);
    }
    return zap_fft_along(a, n, axis, norm, (ZapFftKind)kind, 0);
#else
    (void)ap;
    (void)n;
    (void)has_n;
    (void)axis;
    (void)norm;
    (void)kind;
    zap_fft_err("fft requires the FFT backend (this build has none)");
#endif
}

void *zap_fft_nd(void *ap, const ZapList *sizes, const ZapList *axes,
                 int64_t default_two, int64_t norm, int64_t kind) {
#if defined(ZAP_HAVE_FFT)
    ZapArray *a = zap_array_contig(ap);
    int64_t steps = axes ? axes->len : default_two ? 2 : sizes ? sizes->len : a->ndim;
    int real = kind == ZAP_FFT_REAL_FORWARD || kind == ZAP_FFT_REAL_INVERSE;
    if (real && !steps)
        zap_fft_err("fft: a real N-D transform requires an axis");
    if (sizes && sizes->len != steps)
        zap_fft_err("fft: s and axes must have the same length");
    if (!axes && steps > a->ndim)
        zap_fft_err("fft: axis is out of range");

    /* Snapshot lengths from the original input. In particular, repeated axes
     * must still use their original lengths for a missing s or s[i] == -1. */
    zap_fft_check_length(steps ? steps : 1, sizeof(int64_t));
    int64_t *resolved_axes = zap_buf((size_t)steps * sizeof(int64_t));
    int64_t *lengths = zap_buf((size_t)steps * sizeof(int64_t));
    for (int64_t i = 0; i < steps; ++i) {
        int64_t axis = zap_fft_axis(axes ? axes->data[i] : a->ndim - steps + i, a->ndim);
        int64_t n = sizes && sizes->data[i] != -1 ? sizes->data[i] : a->dims[axis];
        if (!sizes && kind == ZAP_FFT_REAL_INVERSE && i == steps - 1)
            n = zap_fft_default_real_length(n);
        zap_fft_check_length(n, 1);
        resolved_axes[i] = axis;
        lengths[i] = n;
    }
    if (!steps) {
        /* The Zap complex transform family has a fixed complex result dtype. */
        if (a->dtype == DTYPE_COMPLEX)
            return a;
        ZapArray *result = zap_fft_array(a->dims, a->ndim, DTYPE_COMPLEX);
        double *data = result->data;
        for (int64_t i = 0, count = zap_array_count_of(result); i < count; ++i)
            zap_cx_load(a, i, &data[2 * i], &data[2 * i + 1]);
        return result;
    }
    if (real) {
        /* NumPy treats the last listed axis as the real axis, even when
         * repeated axes make the order observable. */
        int64_t last = steps - 1;
        if (kind == ZAP_FFT_REAL_FORWARD)
            a = zap_fft_along(a, lengths[last], resolved_axes[last], norm,
                              ZAP_FFT_REAL_FORWARD, 0);
        ZapFftKind complex_kind = kind == ZAP_FFT_REAL_FORWARD ? ZAP_FFT_FORWARD : ZAP_FFT_INVERSE;
        for (int64_t i = 0; i < last; ++i)
            a = zap_fft_along(a, lengths[i], resolved_axes[i], norm, complex_kind,
                              i > 0 || kind == ZAP_FFT_REAL_FORWARD);
        if (kind == ZAP_FFT_REAL_INVERSE)
            a = zap_fft_along(a, lengths[last], resolved_axes[last], norm,
                              ZAP_FFT_REAL_INVERSE, 0);
        return a;
    }
    for (int64_t i = steps; i-- > 0;)
        a = zap_fft_along(a, lengths[i], resolved_axes[i], norm, (ZapFftKind)kind, i < steps - 1);
    return a;
#else
    (void)ap;
    (void)sizes;
    (void)axes;
    (void)default_two;
    (void)norm;
    (void)kind;
    zap_fft_err("fft requires the FFT backend (this build has none)");
#endif
}

/* Roll the selected axes by half their length. Work in element coordinates
 * and copy raw bytes so every dtype (including integer and complex) is exact. */
void *zap_fft_shift(void *ap, const ZapList *axes, int64_t inverse) {
    ZapArray *a = zap_array_contig(ap);
    int64_t ndim = a->ndim;
    int64_t *offsets = zap_buf((size_t)ndim * sizeof(*offsets));
    memset(offsets, 0, (size_t)ndim * sizeof(*offsets));
    for (int64_t i = 0, n = axes ? axes->len : ndim; i < n; ++i) {
        int64_t axis = axes ? zap_fft_axis(axes->data[i], ndim) : i;
        int64_t size = a->dims[axis];
        int64_t half = size / 2;
        int64_t shift = inverse && half ? size - half : half;
        int64_t room = size - offsets[axis];
        offsets[axis] = shift < room ? offsets[axis] + shift : shift - room;
    }

    ZapArray *result = zap_fft_array(a->dims, ndim, a->dtype);
    int64_t count = zap_array_count_of(result);
    if (!count)
        return result;
    size_t elem = zap_array_elem_size(a->dtype);
    const char *input = (const char *)a->data + (size_t)a->off * elem;
    char *out = result->data;
    for (int64_t dst = 0; dst < count; ++dst) {
        int64_t position = dst;
        int64_t stride = 1;
        int64_t src = 0;
        for (int64_t k = ndim; k-- > 0;) {
            int64_t size = a->dims[k];
            int64_t coord = position % size;
            int64_t offset = offsets[k];
            coord = coord >= offset ? coord - offset : size - (offset - coord);
            src += coord * stride;
            stride *= size;
            position /= size;
        }
        memcpy(out + (size_t)dst * elem, input + (size_t)src * elem, elem);
    }
    return result;
}

/* Sample frequencies — pure arithmetic, no backend. fftfreq: n bins, the
 * non-negative then negative half; rfftfreq: n/2+1 non-negative bins. */
void *zap_fft_fftfreq(int64_t n, double d) {
    zap_fft_check_length(n, sizeof(double));
    if (d == 0.0)
        zap_fft_err("fftfreq: spacing must be nonzero");
    ZapArray *res = (ZapArray *)zap_array_new(DTYPE_F64, n);
    double val = 1.0 / ((double)n * d);
    for (int64_t i = 0; i < n; i++) {
        int64_t f = (i < n / 2 + n % 2) ? i : i - n;
        arr_store_f(res, i, (double)f * val);
    }
    return res;
}
void *zap_fft_rfftfreq(int64_t n, double d) {
    if (n <= 0)
        zap_fft_err("rfftfreq: n must be positive");
    if (d == 0.0)
        zap_fft_err("rfftfreq: spacing must be nonzero");
    int64_t m = n / 2 + 1;
    zap_fft_check_length(m, sizeof(double));
    ZapArray *res = (ZapArray *)zap_array_new(DTYPE_F64, m);
    double val = 1.0 / ((double)n * d);
    for (int64_t i = 0; i < m; i++)
        arr_store_f(res, i, (double)i * val);
    return res;
}
