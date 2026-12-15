/* Scalar descriptive statistics over materialized iterable data.
 * Numeric lists carry an is_float flag for int64 / binary64 words.
 * Selection uses the runtime's sort-kind tags and keeps the original words.
 * Invalid statistical inputs raise StatisticsError, a subtype of ValueError. */
/* Raise a catchable statistics domain error with a fixed message. */
static void zap_stats_err(const char *m) {
    zap_panic_typed(ZAP_EXC_STATISTICS_ERROR, zap_str_new(m, (int64_t)strlen(m)));
}

/* The exact finite result can round outside the binary64 range. */
static double zap_stats_checked_result(double result) {
    if (isinf(result)) {
        const char *message = "statistics: result does not fit in float64";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_str_new(message, (int64_t)strlen(message)));
    }
    return result;
}

/* Read the i-th element word of `l` as a double (int64 word, or f64 bits). */
static double zap_stats_at(ZapList *l, int64_t i, int64_t is_float) {
    return is_float ? zap_f64_from_bits(l->data[i]) : (double)l->data[i];
}

/* Materialize the list into a freshly malloc'd `double[len]` (caller frees).
 * An empty list yields a 1-slot buffer so the pointer is never NULL. OOM
 * raises a catchable RuntimeError. */
static double *zap_stats_copy(ZapList *l, int64_t is_float, int64_t *n_out) {
    int64_t n = l->len;
    size_t slots = (size_t)(n > 0 ? n : 1);
    double *buf = (double *)malloc(slots * sizeof(double));
    if (buf == NULL) {
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                        zap_str_new("statistics: out of memory", 25));
    }
    for (int64_t i = 0; i < n; i++) {
        buf[i] = zap_stats_at(l, i, is_float);
    }
    *n_out = n;
    return buf;
}

/* Widen a numeric list (int64 words or f64 bits) into a fresh list[float64],
 * so the pure-Zap #1828 helpers (median_grouped, weighted means, ranked
 * correlation) and the Fraction/Decimal float conversions receive one uniform
 * element type regardless of the input's int-vs-float flag. */
void *zap_stats_f64_list(void *lp, int64_t is_float) {
    ZapList *l = (ZapList *)lp;
    void *out = zap_list_new();
    for (int64_t i = 0; i < l->len; i++) {
        zap_list_push_f64(out, zap_stats_at(l, i, is_float));
    }
    return out;
}

/* Shewchuk exact summation over a double buffer (same algorithm as
 * `zap_math_fsum`): the result is the correctly-rounded sum. Used by `fmean`
 * so it rounds the sum before dividing (unlike `mean`). The
 * final reduction sums the non-overlapping partials from the top with the
 * half-even correction, so (like `math.fsum`, #1772) the result is correctly
 * rounded, not merely a smallest-first re-sum. A non-finite summand yields the
 * corresponding special total (inf / nan); unlike `math.fsum`, `fmean` does not
 * raise, so the special total is returned as-is. */
static double zap_stats_fsum(const double *a, int64_t n) {
    double stackbuf[64];
    double *partials = stackbuf;
    int cap = 64;
    int np = 0;
    int on_heap = 0;
    double special_sum = 0.0;
    int have_special = 0;
    for (int64_t idx = 0; idx < n; idx++) {
        double x = a[idx];
        int i = 0;
        for (int j = 0; j < np; j++) {
            double y = partials[j];
            if (fabs(x) < fabs(y)) {
                double t = x;
                x = y;
                y = t;
            }
            double hi = x + y;
            double lo = y - (hi - x);
            if (lo != 0.0) {
                partials[i++] = lo;
            }
            x = hi;
        }
        np = i;
        if (x != 0.0) {
            if (!isfinite(x)) {
                special_sum += x; /* inf / -inf / nan (incl. intermediate overflow) */
                have_special = 1;
                np = 0;
                continue;
            }
            if (np + 1 > cap) {
                int ncap = cap * 2;
                double *nb = (double *)malloc((size_t)ncap * sizeof(double));
                if (nb == NULL) {
                    if (on_heap) {
                        free(partials);
                    }
                    zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                                    zap_str_new("statistics: out of memory", 25));
                }
                memcpy(nb, partials, (size_t)np * sizeof(double));
                if (on_heap) {
                    free(partials);
                }
                partials = nb;
                cap = ncap;
                on_heap = 1;
            }
            partials[np++] = x;
        }
    }
    if (have_special) {
        if (on_heap) {
            free(partials);
        }
        return special_sum;
    }
    double hi = 0.0, lo = 0.0;
    if (np > 0) {
        hi = partials[--np];
        while (np > 0) {
            double x = hi;
            double y = partials[--np];
            hi = x + y;
            double yr = hi - x;
            lo = y - yr;
            if (lo != 0.0) {
                break;
            }
        }
        if (np > 0 && ((lo < 0.0 && partials[np - 1] < 0.0) ||
                       (lo > 0.0 && partials[np - 1] > 0.0))) {
            double y = lo * 2.0;
            double x = hi + y;
            double yr = x - hi;
            if (y == yr) {
                hi = x;
            }
        }
    }
    if (on_heap) {
        free(partials);
    }
    return hi;
}

/* qsort comparator over doubles (ascending). NaN is ordered as equal to
 * everything, matching the "garbage in, garbage out" contract Python keeps for
 * NaN-containing data. */
static int zap_stats_dcmp(const void *pa, const void *pb) {
    double a = *(const double *)pa;
    double b = *(const double *)pb;
    if (a < b) {
        return -1;
    }
    if (a > b) {
        return 1;
    }
    return 0;
}

/* `statistics_exact.inc.c` (the exact-arithmetic bignum helpers) is `#include`d
 * ahead of this fragment by `zaprt.c`, and by the standalone C test harness. */

typedef struct {
    ZapStatsInt sum;
    ZapStatsInt squares;
    double special;
} ZapStatsMoments;

static ZapStatsMoments zap_stats_moments(const ZapList *l, int64_t is_float, int squares) {
    ZapStatsMoments moments = {0};
    for (int64_t i = 0; i < l->len; i++) {
        int64_t word = l->data[i];
        if (is_float) {
            double value = zap_f64_from_bits(word);
            if (!isfinite(value)) {
                moments.special += value;
                continue;
            }
        }
        ZapStatsInt term = is_float ? zap_stats_real_word(word) : zap_stats_integer_word(word);
        zap_stats_add(&moments.sum, &term);
        if (squares) {
            ZapStatsInt square = zap_stats_mul(&term, &term);
            zap_stats_add(&moments.squares, &square);
        }
    }
    return moments;
}

/* --- means ---------------------------------------------------------------- */

double zap_stats_mean(void *lp, int64_t is_float) {
    ZapList *l = lp;
    if (l->len == 0) {
        zap_stats_err("statistics.mean(): no data points");
    }
    ZapStatsMoments moments = zap_stats_moments(l, is_float, 0);
    if (!isfinite(moments.special)) {
        return moments.special;
    }
    ZapStatsInt count = zap_stats_uint((uint64_t)l->len);
    return zap_stats_round(&moments.sum, &count, -ZAP_STATS_UNIT, 0);
}

/* fmean(xs): float mean via Shewchuk-exact summation (exactly-rounded sum). */
double zap_stats_fmean(void *lp, int64_t is_float) {
    ZapList *l = (ZapList *)lp;
    if (l->len < 1) {
        zap_stats_err("statistics.fmean(): no data points");
    }
    int64_t n;
    double *buf = zap_stats_copy(l, is_float, &n);
    double s = zap_stats_fsum(buf, n);
    free(buf);
    return s / (double)n;
}

/* geometric_mean: exp(mean(log(x))) for strictly positive finite data.
 * Inspect the whole input so a negative value always raises. */
double zap_stats_geometric_mean(void *lp, int64_t is_float) {
    ZapList *l = lp;
    int64_t n = l->len;
    if (n == 0) {
        zap_stats_err("statistics.geometric_mean(): no data points");
    }
    double sum = 0.0;
    double correction = 0.0;
    int have_zero = 0, have_nan = 0, have_inf = 0;
    for (int64_t i = 0; i < n; i++) {
        double x = zap_stats_at(l, i, is_float);
        if (x < 0.0) {
            zap_stats_err("statistics.geometric_mean(): data must be nonnegative");
        }
        if (x == 0.0 || !isfinite(x)) {
            have_zero |= x == 0.0;
            have_nan |= isnan(x);
            have_inf |= isinf(x);
            continue;
        }
        double term = log(x);
        double next = sum + term;
        correction += fabs(sum) >= fabs(term) ? (sum - next) + term : (term - next) + sum;
        sum = next;
    }
    if (have_nan || (have_inf && have_zero)) {
        return NAN;
    }
    if (have_zero || have_inf) {
        return have_zero ? 0.0 : INFINITY;
    }
    return exp((sum + correction) / (double)n);
}

/* harmonic_mean: n / sum(1/x). A zero produces zero after validation. */
double zap_stats_harmonic_mean(void *lp, int64_t is_float) {
    ZapList *l = lp;
    int64_t n = l->len;
    if (n == 0) {
        zap_stats_err("statistics.harmonic_mean(): no data points");
    }
    if (n == 1) {
        double value = zap_stats_at(l, 0, is_float);
        if (value < 0.0) {
            zap_stats_err("statistics.harmonic_mean(): data must be nonnegative");
        }
        return value;
    }
    ZapStatsInt sum = {0};
    int have_zero = 0, have_nan = 0, have_overflow = 0;
    for (int64_t i = 0; i < n; i++) {
        double x = zap_stats_at(l, i, is_float);
        if (x < 0.0) {
            zap_stats_err("statistics.harmonic_mean(): data must be nonnegative");
        }
        have_zero |= x == 0.0;
        have_nan |= isnan(x);
        if (x == 0.0 || !isfinite(x) || have_overflow) {
            continue;
        }
        double reciprocal;
        if (is_float) {
            reciprocal = 1.0 / x;
        } else {
            ZapStatsInt one = zap_stats_uint(1);
            ZapStatsInt value = zap_stats_uint((uint64_t)l->data[i]);
            reciprocal = zap_stats_round(&one, &value, 0, 0);
        }
        if (!isfinite(reciprocal)) {
            have_overflow = 1;
            continue;
        }
        ZapStatsInt term = zap_stats_real_word(zap_f64_bits(reciprocal));
        zap_stats_add(&sum, &term);
    }
    if (have_zero) {
        return 0.0;
    }
    if (have_nan) {
        return NAN;
    }
    if (have_overflow) {
        return 0.0;
    }
    if (!sum.len) {
        zap_stats_err("statistics.harmonic_mean(): reciprocal sum must be positive");
    }
    ZapStatsInt count = zap_stats_uint((uint64_t)n);
    return zap_stats_checked_result(zap_stats_round(&count, &sum, ZAP_STATS_UNIT, 0));
}

/* --- order statistics ----------------------------------------------------- */

/* median(xs): middle value (odd n), or the mean of the two middles (even n). */
double zap_stats_median(void *lp, int64_t is_float) {
    ZapList *l = (ZapList *)lp;
    if (l->len < 1) {
        zap_stats_err("statistics.median(): no data points");
    }
    int64_t n;
    double *buf = zap_stats_copy(l, is_float, &n);
    qsort(buf, (size_t)n, sizeof(double), zap_stats_dcmp);
    double r;
    if (n % 2 == 1) {
        r = buf[n / 2];
    } else {
        r = (buf[n / 2 - 1] + buf[n / 2]) / 2.0;
    }
    free(buf);
    return r;
}

/* Find the original index of the selected middle element. Using the same
 * stable sort as sorted() preserves ties without mutating the input. */
static int64_t zap_stats_middle_index(ZapList *l, int64_t kind, int64_t middle) {
    int64_t n = l->len;
    if (n == 1) {
        return 0;
    }
    int64_t *indices = malloc((size_t)n * sizeof(*indices));
    int64_t *scratch = malloc((size_t)n * sizeof(*scratch));
    if (!indices || !scratch) {
        free(indices);
        free(scratch);
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                        zap_str_new("statistics: out of memory", 25));
    }
    for (int64_t i = 0; i < n; i++) {
        indices[i] = i;
    }
    zap_sort_indices(indices, scratch, n, l->data, kind, 0);
    int64_t index = indices[middle];
    free(scratch);
    free(indices);
    return index;
}

int64_t zap_stats_median_low(void *lp, int64_t kind) {
    ZapList *l = lp;
    if (l->len == 0) {
        zap_stats_err("statistics.median_low(): no data points");
    }
    return zap_stats_middle_index(l, kind, (l->len - 1) / 2);
}

int64_t zap_stats_median_high(void *lp, int64_t kind) {
    ZapList *l = lp;
    if (l->len == 0) {
        zap_stats_err("statistics.median_high(): no data points");
    }
    return zap_stats_middle_index(l, kind, l->len / 2);
}

/* Count at the first occurrence index, using an open-addressed index of
 * previously seen values. Keeping the counts in input order preserves ties
 * independently of the hash table's layout. Each NaN occurrence is distinct. */
static int64_t *zap_stats_counts(ZapList *l, int64_t kind, int64_t *maximum) {
    size_t n = (size_t)l->len;
    size_t capacity = 1;
    while (capacity / 2 < n && capacity <= SIZE_MAX / 2) {
        capacity *= 2;
    }
    if (capacity / 2 < n || capacity > SIZE_MAX / sizeof(size_t)) {
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                        zap_str_new("statistics: out of memory", 25));
    }
    size_t *indices = calloc(capacity, sizeof(*indices));
    int64_t *counts = calloc(n, sizeof(*counts));
    if (!indices || !counts) {
        free(indices);
        free(counts);
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                        zap_str_new("statistics: out of memory", 25));
    }
    *maximum = 0;
    for (size_t i = 0; i < n; i++) {
        int64_t word = l->data[i];
        double real = kind == ZAP_SORT_F64 ? zap_f64_from_bits(word) : 0.0;
        size_t first = i;
        if (!isnan(real)) {
            /* Equal zeros hash to the same slot, but the original sign is
             * retained in the output by using the first occurrence. */
            int64_t key = kind == ZAP_SORT_F64 && real == 0.0 ? 0 : word;
            uint64_t hash = kind == ZAP_SORT_STR
                ? zap_hash_str((const ZapStr *)(intptr_t)word) : zap_hash_i64(key);
            size_t slot = (size_t)hash & (capacity - 1);
            while (indices[slot]) {
                int64_t previous = l->data[indices[slot] - 1];
                int equal = kind == ZAP_SORT_F64
                    ? zap_f64_from_bits(previous) == real
                    : zap_sort_cmp(previous, word, kind) == 0;
                if (equal) {
                    break;
                }
                slot = (slot + 1) & (capacity - 1);
            }
            if (!indices[slot]) {
                indices[slot] = i + 1;
            }
            first = indices[slot] - 1;
        }
        if (++counts[first] > *maximum) {
            *maximum = counts[first];
        }
    }
    free(indices);
    return counts;
}

int64_t zap_stats_mode(void *lp, int64_t kind) {
    ZapList *l = (ZapList *)lp;
    if (l->len < 1) {
        zap_stats_err("statistics.mode(): no data points");
    }
    int64_t maximum;
    int64_t *counts = zap_stats_counts(l, kind, &maximum);
    int64_t first = 0;
    while (counts[first] != maximum) {
        first++;
    }
    free(counts);
    return first;
}

void *zap_stats_multimode(void *lp, int64_t kind) {
    ZapList *l = (ZapList *)lp;
    void *out = zap_list_new();
    if (l->len == 0) {
        return out;
    }
    int64_t maximum;
    int64_t *counts = zap_stats_counts(l, kind, &maximum);
    for (int64_t i = 0; i < l->len; i++) {
        if (counts[i] == maximum) {
            if (kind == ZAP_SORT_STR) {
                zap_list_push_ptr(out, (void *)(intptr_t)l->data[i]);
            } else {
                zap_list_push_i64(out, l->data[i]);
            }
        }
    }
    free(counts);
    return out;
}

/* --- spread --------------------------------------------------------------- */

/* Exact squared deviations in units of 2^-2148. With an inferred centre
 * the numerator is n*sum(x*x) - sum(x)^2 and the divisor includes n.
 * With an explicit centre it is sum(x*x) - 2*c*sum(x) + n*c*c. */
enum { ZAP_STATS_NO_CENTRE, ZAP_STATS_FLOAT_CENTRE,
       ZAP_STATS_SIGNED_CENTRE, ZAP_STATS_UNSIGNED_CENTRE };

static double zap_stats_spread(ZapList *l, int64_t is_float, int64_t centre_kind,
                               double real_centre, uint64_t centre_word,
                               int sample, int take_root, const char *empty) {
    int64_t n = l->len;
    if (n <= sample) {
        zap_stats_err(empty);
    }
    ZapStatsMoments moments = zap_stats_moments(l, is_float, 1);
    if (centre_kind && (!isfinite(real_centre) || !isfinite(moments.special))) {
        double c = real_centre;
        if (centre_kind == ZAP_STATS_SIGNED_CENTRE) {
            c = (double)(int64_t)centre_word;
        } else if (centre_kind == ZAP_STATS_UNSIGNED_CENTRE) {
            c = (double)centre_word;
        }
        double total = 0.0;
        for (int64_t i = 0; i < n; i++) {
            double d = zap_stats_at(l, i, is_float) - c;
            total += d * d;
        }
        return take_root ? sqrt(total) : total;
    }
    if (!isfinite(moments.special)) {
        return take_root ? fabs(moments.special) : moments.special;
    }
    ZapStatsInt count = zap_stats_uint((uint64_t)n);
    ZapStatsInt denominator = zap_stats_uint((uint64_t)(n - sample));
    ZapStatsInt numerator = moments.squares;
    if (centre_kind) {
        ZapStatsInt centre;
        if (centre_kind == ZAP_STATS_SIGNED_CENTRE) {
            centre = zap_stats_integer_word((int64_t)centre_word);
        } else if (centre_kind == ZAP_STATS_UNSIGNED_CENTRE) {
            ZapStatsInt value = zap_stats_uint(centre_word);
            centre = zap_stats_shift(&value, ZAP_STATS_UNIT);
        } else {
            centre = zap_stats_real_word(zap_f64_bits(real_centre));
        }
        ZapStatsInt cross = zap_stats_mul(&centre, &moments.sum);
        cross.sign = -cross.sign;
        zap_stats_add(&numerator, &cross);
        zap_stats_add(&numerator, &cross);
        ZapStatsInt square = zap_stats_mul(&centre, &centre);
        ZapStatsInt offset = zap_stats_mul(&count, &square);
        zap_stats_add(&numerator, &offset);
    } else {
        numerator = zap_stats_mul(&count, &moments.squares);
        ZapStatsInt square = zap_stats_mul(&moments.sum, &moments.sum);
        square.sign = -square.sign;
        zap_stats_add(&numerator, &square);
        denominator = zap_stats_mul(&count, &denominator);
    }
    return zap_stats_checked_result(
        zap_stats_round(&numerator, &denominator, -2 * ZAP_STATS_UNIT, take_root));
}

double zap_stats_variance(void *lp, int64_t is_float, int64_t centre_kind, double xbar,
                            uint64_t centre_word) {
    return zap_stats_spread(lp, is_float, centre_kind, xbar, centre_word, 1, 0,
                           "statistics.variance(): at least two data points required");
}

double zap_stats_pvariance(void *lp, int64_t is_float, int64_t centre_kind, double mu,
                            uint64_t centre_word) {
    return zap_stats_spread(lp, is_float, centre_kind, mu, centre_word, 0, 0,
                           "statistics.pvariance(): no data points");
}

double zap_stats_stdev(void *lp, int64_t is_float, int64_t centre_kind, double xbar,
                            uint64_t centre_word) {
    return zap_stats_spread(lp, is_float, centre_kind, xbar, centre_word, 1, 1,
                           "statistics.stdev(): at least two data points required");
}

double zap_stats_pstdev(void *lp, int64_t is_float, int64_t centre_kind, double mu,
                            uint64_t centre_word) {
    return zap_stats_spread(lp, is_float, centre_kind, mu, centre_word, 0, 1,
                           "statistics.pstdev(): no data points");
}

/* --- quantiles ------------------------------------------------------------ */

/* quantiles(xs, n, method): the n-1 cut points dividing the sorted data into n
 * equal groups. `method` is "exclusive" (default) or "inclusive" (CPython's two
 * methods). Needs >= 1 point and n >= 1; an unknown method raises. Returns a
 * `list[float64]` of length n-1 (empty when n == 1). */
void *zap_stats_quantiles(void *lp, int64_t is_float, int64_t nq, void *method_sp) {
    ZapList *l = (ZapList *)lp;
    int64_t ld = l->len;
    if (nq < 1) {
        zap_stats_err("statistics.quantiles(): n must be at least 1");
    }
    if (ld == 0) {
        zap_stats_err("statistics.quantiles(): must have at least one data point");
    }
    ZapStr *ms = (ZapStr *)method_sp;
    int inclusive;
    if (ms->len == 9 && memcmp(ms->data, "exclusive", 9) == 0) {
        inclusive = 0;
    } else if (ms->len == 9 && memcmp(ms->data, "inclusive", 9) == 0) {
        inclusive = 1;
    } else {
        zap_stats_err("statistics.quantiles(): method must be 'exclusive' or 'inclusive'");
        return NULL; /* unreachable */
    }
    void *out = zap_list_new();
    if (ld == 1) {
        double value = zap_stats_at(l, 0, is_float);
        for (int64_t i = 1; i < nq; i++) {
            zap_list_push_f64(out, value);
        }
        return out;
    }
    int64_t n;
    double *data = zap_stats_copy(l, is_float, &n);
    qsort(data, (size_t)n, sizeof(double), zap_stats_dcmp);
    if (inclusive) {
        int64_t m = ld - 1;
        for (int64_t i = 1; i < nq; i++) {
            int64_t j = (i * m) / nq;
            int64_t delta = (i * m) - j * nq;
            double interp =
                (data[j] * (double)(nq - delta) + data[j + 1] * (double)delta) / (double)nq;
            zap_list_push_f64(out, interp);
        }
    } else {
        int64_t m = ld + 1;
        for (int64_t i = 1; i < nq; i++) {
            int64_t j = (i * m) / nq;
            if (j < 1) {
                j = 1;
            } else if (j > ld - 1) {
                j = ld - 1;
            }
            int64_t delta = (i * m) - j * nq;
            double interp =
                (data[j - 1] * (double)(nq - delta) + data[j] * (double)delta) / (double)nq;
            zap_list_push_f64(out, interp);
        }
    }
    free(data);
    return out;
}

/* --- relationships -------------------------------------------------------- */

typedef struct {
    ZapStatsInt xx, yy, xy;
    ZapStatsInt sx, sy;
    double xbar, ybar;
    int exact_centre, nonfinite;
} ZapStatsPair;

static void zap_stats_check_pair(const ZapList *x, const ZapList *y,
                                 const char *mismatch, const char *too_short) {
    if (x->len != y->len) {
        zap_stats_err(mismatch);
    }
    if (x->len < 2) {
        zap_stats_err(too_short);
    }
}

/* For ordinary binary64 samples use CPython's rounded fsum centre and
 * rounded deviations, then round each dot product once. For integer input
 * or extreme-scale floats use exact raw moments, so distinct integers
 * stay distinct and neither squaring nor centring loses a finite result. */
static ZapStatsPair zap_stats_pair_moments(ZapList *x, int64_t fx,
                                         ZapList *y, int64_t fy, int proportional) {
    ZapStatsPair pair = {0};
    pair.exact_centre = !fx || !fy;
    int constant_x = 1, constant_y = 1;
    for (int64_t i = 0; i < x->len; i++) {
        double a = zap_stats_at(x, i, fx);
        double b = zap_stats_at(y, i, fy);
        constant_x &= a == zap_stats_at(x, 0, fx);
        constant_y &= b == zap_stats_at(y, 0, fy);
        if (!isfinite(a) || !isfinite(b)) {
            pair.nonfinite = 1;
            return pair;
        }
        if (fabs(a) > 0x1p450 || fabs(b) > 0x1p450 ||
            (a != 0.0 && fabs(a) < 0x1p-450) || (b != 0.0 && fabs(b) < 0x1p-450)) {
            pair.exact_centre = 1;
        }
    }

    if (!proportional && (constant_x || constant_y)) {
        pair.exact_centre = 1;
    }
    ZapStatsInt count = zap_stats_uint((uint64_t)x->len);
    if (!proportional && !pair.exact_centre) {
        int64_t n;
        double *bx = zap_stats_copy(x, fx, &n);
        pair.xbar = zap_stats_fsum(bx, n) / (double)n;
        free(bx);
        double *by = zap_stats_copy(y, fy, &n);
        pair.ybar = zap_stats_fsum(by, n) / (double)n;
        free(by);
    }
    for (int64_t i = 0; i < x->len; i++) {
        ZapStatsInt a, b;
        if (pair.exact_centre) {
            a = fx ? zap_stats_real_word(x->data[i]) : zap_stats_integer_word(x->data[i]);
            b = fy ? zap_stats_real_word(y->data[i]) : zap_stats_integer_word(y->data[i]);
            if (!proportional) {
                zap_stats_add(&pair.sx, &a);
                zap_stats_add(&pair.sy, &b);
            }
        } else {
            a = zap_stats_real_word(zap_f64_bits(zap_stats_at(x, i, fx) - pair.xbar));
            b = zap_stats_real_word(zap_f64_bits(zap_stats_at(y, i, fy) - pair.ybar));
        }
        ZapStatsInt xx = zap_stats_mul(&a, &a);
        ZapStatsInt yy = zap_stats_mul(&b, &b);
        ZapStatsInt xy = zap_stats_mul(&a, &b);
        zap_stats_add(&pair.xx, &xx);
        zap_stats_add(&pair.yy, &yy);
        zap_stats_add(&pair.xy, &xy);
    }
    if (pair.exact_centre && !proportional) {
        ZapStatsInt *sums[] = {&pair.xx, &pair.yy, &pair.xy};
        const ZapStatsInt *left[] = {&pair.sx, &pair.sy, &pair.sx};
        const ZapStatsInt *right[] = {&pair.sx, &pair.sy, &pair.sy};
        for (unsigned i = 0; i < 3; i++) {
            *sums[i] = zap_stats_mul(&count, sums[i]);
            ZapStatsInt offset = zap_stats_mul(left[i], right[i]);
            offset.sign = -offset.sign;
            zap_stats_add(sums[i], &offset);
        }
    }
    return pair;
}

double zap_stats_covariance(void *xp, int64_t fx, void *yp, int64_t fy) {
    ZapList *x = xp;
    ZapList *y = yp;
    zap_stats_check_pair(x, y, "statistics.covariance(): both inputs must be the same length",
                         "statistics.covariance(): at least two data points required");
    ZapStatsPair pair = zap_stats_pair_moments(x, fx, y, fy, 0);
    if (pair.nonfinite) {
        return NAN;
    }
    ZapStatsInt divisor = zap_stats_uint((uint64_t)(x->len - 1));
    if (pair.exact_centre) {
        ZapStatsInt count = zap_stats_uint((uint64_t)x->len);
        divisor = zap_stats_mul(&divisor, &count);
        return zap_stats_round(&pair.xy, &divisor, -2 * ZAP_STATS_UNIT, 0);
    }
    ZapStatsInt one = zap_stats_uint(1);
    return zap_stats_round(&pair.xy, &one, -2 * ZAP_STATS_UNIT, 0) / (double)(x->len - 1);
}

/* Correct the square root's residual without rounding the product twice.
 * Power-of-two scaling also keeps the product in range on all hosts. */
static double zap_stats_sqrtprod(double a, double b) {
    int ax, bx;
    double am = frexp(a, &ax);
    double bm = frexp(b, &bx);
    int exponent = ax + bx;
    if (exponent % 2 != 0) {
        am *= 2.0;
        exponent--;
    }
    double root = sqrt(am * bm);
    double error = fma(am, bm, -(root * root)) - fma(root, root, -(root * root));
    return scalbn(root + error / (2.0 * root), exponent / 2);
}

double zap_stats_correlation(void *xp, int64_t fx, void *yp, int64_t fy) {
    ZapList *x = xp;
    ZapList *y = yp;
    zap_stats_check_pair(x, y, "statistics.correlation(): both inputs must be the same length",
                         "statistics.correlation(): at least two data points required");
    ZapStatsPair pair = zap_stats_pair_moments(x, fx, y, fy, 0);
    if (pair.nonfinite) {
        return NAN;
    }
    if (!pair.xx.len || !pair.yy.len) {
        zap_stats_err("statistics.correlation(): at least one of the inputs is constant");
    }
    int x_scale = ZAP_STATS_UNIT, y_scale = ZAP_STATS_UNIT;
    if (pair.exact_centre) {
        x_scale = zap_stats_bits(&pair.xx) / 2;
        y_scale = zap_stats_bits(&pair.yy) / 2;
    }
    ZapStatsInt one = zap_stats_uint(1);
    double sxx = zap_stats_round(&pair.xx, &one, -2 * x_scale, 0);
    double syy = zap_stats_round(&pair.yy, &one, -2 * y_scale, 0);
    double sxy = zap_stats_round(&pair.xy, &one, -x_scale - y_scale, 0);
    double r = sxy / zap_stats_sqrtprod(sxx, syy);
    return r > 1.0 ? 1.0 : r < -1.0 ? -1.0 : r;
}

/* Compute the least-squares line y = slope*x + intercept. */
static void zap_stats_linreg(ZapList *x, int64_t fx, ZapList *y, int64_t fy,
                             int64_t proportional, double *slope, double *intercept) {
    zap_stats_check_pair(x, y, "statistics.linear_regression(): both inputs must be the same length",
                         "statistics.linear_regression(): at least two data points required");
    ZapStatsPair pair = zap_stats_pair_moments(x, fx, y, fy, proportional != 0);
    if (pair.nonfinite) {
        *slope = NAN;
        *intercept = proportional ? 0.0 : NAN;
        return;
    }
    if (!pair.xx.len) {
        zap_stats_err("statistics.linear_regression(): x is constant");
    }
    if (pair.exact_centre) {
        *slope = zap_stats_round(&pair.xy, &pair.xx, 0, 0);
        if (proportional) {
            *intercept = 0.0;
        } else {
            ZapStatsInt numerator = zap_stats_mul(&pair.sy, &pair.xx);
            ZapStatsInt product = zap_stats_mul(&pair.xy, &pair.sx);
            product.sign = -product.sign;
            zap_stats_add(&numerator, &product);
            ZapStatsInt count = zap_stats_uint((uint64_t)x->len);
            ZapStatsInt denominator = zap_stats_mul(&pair.xx, &count);
            *intercept = zap_stats_round(&numerator, &denominator, -ZAP_STATS_UNIT, 0);
        }
    } else {
        ZapStatsInt one = zap_stats_uint(1);
        double xy = zap_stats_round(&pair.xy, &one, -2 * ZAP_STATS_UNIT, 0);
        double xx = zap_stats_round(&pair.xx, &one, -2 * ZAP_STATS_UNIT, 0);
        *slope = xy / xx;
        /* CPython rounds both the multiplication and subtraction. */
        volatile double fitted_mean = *slope * pair.xbar;
        *intercept = proportional ? 0.0 : pair.ybar - fitted_mean;
    }
}

double zap_stats_linreg_slope(void *xp, int64_t fx, void *yp, int64_t fy,
                              int64_t proportional) {
    double slope, intercept;
    zap_stats_linreg(xp, fx, yp, fy, proportional, &slope, &intercept);
    return slope;
}

double zap_stats_linreg_intercept(void *xp, int64_t fx, void *yp, int64_t fy,
                                  int64_t proportional) {
    double slope, intercept;
    zap_stats_linreg(xp, fx, yp, fy, proportional, &slope, &intercept);
    return intercept;
}
