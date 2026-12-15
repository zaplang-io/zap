/* ===========================================================================
 * statistics — descriptive statistics over scalar lists (#980, D-0243, epic
 * #966). The ergonomic scalar-list surface Python's `statistics` provides;
 * built on plain `ZapList` iteration + libm (`sqrt`/`exp`/`log`), NOT on the
 * numeric-array reductions (#505).
 *
 * Element surface (D-0243): every function takes a `list[float64]` OR a
 * `list[int64]`. An `is_float` flag (1 = words are f64 bits, 0 = int64 words)
 * selects how each element word is read as a `double`; results are always
 * `float64` (`multimode`/`quantiles` return `list[float64]`). Empty / invalid
 * input raises `ValueError` (Python's `StatisticsError` is a `ValueError`
 * subclass; Zap's exception model is flat, so `ValueError` is the equivalent).
 * ======================================================================== */

/* Raise the StatisticsError-equivalent (ValueError) with a fixed message. */
static void zap_stats_err(const char *m) {
    zap_panic_typed(ZAP_EXC_STATISTICS_ERROR, zap_str_new(m, (int64_t)strlen(m)));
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
                        zap_str_new("statistics: out of memory", 26));
    }
    for (int64_t i = 0; i < n; i++) {
        buf[i] = zap_stats_at(l, i, is_float);
    }
    *n_out = n;
    return buf;
}

/* Neumaier (improved Kahan) compensated summation — accurate for the internal
 * mean / sum-of-squares without the full fsum partial-set machinery. */
static double zap_stats_neumaier(const double *a, int64_t n) {
    double sum = 0.0;
    double comp = 0.0; /* running compensation for lost low-order bits */
    for (int64_t i = 0; i < n; i++) {
        double x = a[i];
        double t = sum + x;
        if (fabs(sum) >= fabs(x)) {
            comp += (sum - t) + x;
        } else {
            comp += (x - t) + sum;
        }
        sum = t;
    }
    return sum + comp;
}

/* Shewchuk exact summation over a double buffer (same algorithm as
 * `zap_math_fsum`): the result is the correctly-rounded sum. Used by `fmean`
 * so it is exact where the plain `mean` (Neumaier) may differ by a ULP. The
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
                                    zap_str_new("statistics: out of memory", 26));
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

#include "statistics_exact.inc.c"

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
    double sum = 0.0;
    double correction = 0.0;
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
        double term = 1.0 / x;
        double next = sum + term;
        if (!isfinite(next)) {
            have_overflow = 1;
            continue;
        }
        correction += fabs(sum) >= fabs(term) ? (sum - next) + term : (term - next) + sum;
        sum = next;
    }
    if (have_zero) {
        return 0.0;
    }
    if (have_nan) {
        return NAN;
    }
    if (!have_overflow && sum == 0.0) {
        zap_stats_err("statistics.harmonic_mean(): reciprocal sum must be positive");
    }
    return have_overflow ? 0.0 : (double)n / (sum + correction);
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
static double zap_stats_spread(ZapList *l, int64_t is_float, int64_t has_c, double c,
                               int sample, int take_root, const char *empty) {
    int64_t n = l->len;
    if (n <= sample) {
        zap_stats_err(empty);
    }
    ZapStatsMoments moments = zap_stats_moments(l, is_float, 1);
    if (has_c && (!isfinite(c) || !isfinite(moments.special))) {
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
    if (has_c) {
        ZapStatsInt centre = zap_stats_real_word(zap_f64_bits(c));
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
    double result = zap_stats_round(&numerator, &denominator, -2 * ZAP_STATS_UNIT, take_root);
    if (isinf(result)) {
        const char *message = "statistics: result does not fit in float64";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_str_new(message, (int64_t)strlen(message)));
    }
    return result;
}

double zap_stats_variance(void *lp, int64_t is_float, int64_t has_xbar, double xbar) {
    return zap_stats_spread(lp, is_float, has_xbar, xbar, 1, 0,
                           "statistics.variance(): at least two data points required");
}

double zap_stats_pvariance(void *lp, int64_t is_float, int64_t has_mu, double mu) {
    return zap_stats_spread(lp, is_float, has_mu, mu, 0, 0,
                           "statistics.pvariance(): no data points");
}

double zap_stats_stdev(void *lp, int64_t is_float, int64_t has_xbar, double xbar) {
    return zap_stats_spread(lp, is_float, has_xbar, xbar, 1, 1,
                           "statistics.stdev(): at least two data points required");
}

double zap_stats_pstdev(void *lp, int64_t is_float, int64_t has_mu, double mu) {
    return zap_stats_spread(lp, is_float, has_mu, mu, 0, 1,
                           "statistics.pstdev(): no data points");
}

/* --- quantiles ------------------------------------------------------------ */

/* quantiles(xs, n, method): the n-1 cut points dividing the sorted data into n
 * equal groups. `method` is "exclusive" (default) or "inclusive" (CPython's two
 * methods). Needs >= 2 points and n >= 1; an unknown method raises. Returns a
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

/* --- relationships (two lists) -------------------------------------------- */

/* Shared setup for covariance/correlation/linear_regression: validate equal,
 * >= 2 lengths and materialize both lists. Caller frees *bx and *by. */
static int64_t zap_stats_pair(ZapList *x, int64_t fx, ZapList *y, int64_t fy,
                              const char *who, double **bx, double **by) {
    if (x->len != y->len) {
        if (strcmp(who, "covariance") == 0) {
            zap_stats_err("statistics.covariance(): both inputs must be the same length");
        } else if (strcmp(who, "correlation") == 0) {
            zap_stats_err("statistics.correlation(): both inputs must be the same length");
        } else {
            zap_stats_err("statistics.linear_regression(): both inputs must be the same length");
        }
    }
    if (x->len < 2) {
        if (strcmp(who, "covariance") == 0) {
            zap_stats_err("statistics.covariance(): at least two data points required");
        } else if (strcmp(who, "correlation") == 0) {
            zap_stats_err("statistics.correlation(): at least two data points required");
        } else {
            zap_stats_err("statistics.linear_regression(): at least two data points required");
        }
    }
    int64_t n;
    *bx = zap_stats_copy(x, fx, &n);
    int64_t n2;
    *by = zap_stats_copy(y, fy, &n2);
    return n;
}

/* covariance(xs, ys): sample covariance, sum((xi-xbar)(yi-ybar)) / (n-1). */
double zap_stats_covariance(void *xp, int64_t fx, void *yp, int64_t fy) {
    ZapList *x = (ZapList *)xp;
    ZapList *y = (ZapList *)yp;
    double *bx;
    double *by;
    int64_t n = zap_stats_pair(x, fx, y, fy, "covariance", &bx, &by);
    double xbar = zap_stats_neumaier(bx, n) / (double)n;
    double ybar = zap_stats_neumaier(by, n) / (double)n;
    double *prod = (double *)malloc((size_t)n * sizeof(double));
    if (prod == NULL) {
        free(bx);
        free(by);
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                        zap_str_new("statistics: out of memory", 26));
    }
    for (int64_t i = 0; i < n; i++) {
        prod[i] = (bx[i] - xbar) * (by[i] - ybar);
    }
    double sxy = zap_stats_neumaier(prod, n);
    free(bx);
    free(by);
    free(prod);
    return sxy / (double)(n - 1);
}

/* Pearson's coefficient is invariant under positive rescaling of either
 * input. Powers of two avoid changing normal significands. */
static void zap_stats_normalize(double *values, int64_t n) {
    double largest = 0.0;
    for (int64_t i = 0; i < n; i++) {
        if (!isfinite(values[i])) {
            return;
        }
        largest = fmax(largest, fabs(values[i]));
    }
    if (largest == 0.0) {
        return;
    }
    int exponent;
    frexp(largest, &exponent);
    for (int64_t i = 0; i < n; i++) {
        values[i] = scalbn(values[i], -exponent);
    }
}

/* correlation(xs, ys): Pearson's correlation coefficient in [-1, 1]. A constant
 * input (zero variance) raises, as in Python. */
double zap_stats_correlation(void *xp, int64_t fx, void *yp, int64_t fy) {
    ZapList *x = (ZapList *)xp;
    ZapList *y = (ZapList *)yp;
    double *bx;
    double *by;
    int64_t n = zap_stats_pair(x, fx, y, fy, "correlation", &bx, &by);
    zap_stats_normalize(bx, n);
    zap_stats_normalize(by, n);
    double xbar = zap_stats_neumaier(bx, n) / (double)n;
    double ybar = zap_stats_neumaier(by, n) / (double)n;
    double *pxy = (double *)malloc((size_t)n * sizeof(double));
    double *pxx = (double *)malloc((size_t)n * sizeof(double));
    double *pyy = (double *)malloc((size_t)n * sizeof(double));
    if (pxy == NULL || pxx == NULL || pyy == NULL) {
        free(bx);
        free(by);
        free(pxy);
        free(pxx);
        free(pyy);
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                        zap_str_new("statistics: out of memory", 26));
    }
    for (int64_t i = 0; i < n; i++) {
        double dx = bx[i] - xbar;
        double dy = by[i] - ybar;
        pxy[i] = dx * dy;
        pxx[i] = dx * dx;
        pyy[i] = dy * dy;
    }
    double sxy = zap_stats_neumaier(pxy, n);
    double sxx = zap_stats_neumaier(pxx, n);
    double syy = zap_stats_neumaier(pyy, n);
    free(bx);
    free(by);
    free(pxy);
    free(pxx);
    free(pyy);
    double denom = sqrt(sxx * syy);
    if (denom == 0.0) {
        zap_stats_err("statistics.correlation(): at least one of the inputs is constant");
    }
    double r = sxy / denom;
    if (r > 1.0) {
        r = 1.0;
    } else if (r < -1.0) {
        r = -1.0;
    }
    return r;
}

/* Compute the least-squares line y = slope*x + intercept. With `proportional`
 * the line passes through the origin (intercept 0, slope = sum(xy)/sum(xx)).
 * A vertical / constant-x fit (zero denominator) raises. */
static void zap_stats_linreg(ZapList *x, int64_t fx, ZapList *y, int64_t fy,
                             int64_t proportional, double *slope_out,
                             double *intercept_out) {
    double *bx;
    double *by;
    int64_t n = zap_stats_pair(x, fx, y, fy, "linear_regression", &bx, &by);
    double sxy;
    double sxx;
    double xbar = 0.0;
    double ybar = 0.0;
    double *pxy = (double *)malloc((size_t)n * sizeof(double));
    double *pxx = (double *)malloc((size_t)n * sizeof(double));
    if (pxy == NULL || pxx == NULL) {
        free(bx);
        free(by);
        free(pxy);
        free(pxx);
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR,
                        zap_str_new("statistics: out of memory", 26));
    }
    if (proportional) {
        for (int64_t i = 0; i < n; i++) {
            pxy[i] = bx[i] * by[i];
            pxx[i] = bx[i] * bx[i];
        }
    } else {
        xbar = zap_stats_neumaier(bx, n) / (double)n;
        ybar = zap_stats_neumaier(by, n) / (double)n;
        for (int64_t i = 0; i < n; i++) {
            double dx = bx[i] - xbar;
            pxy[i] = dx * (by[i] - ybar);
            pxx[i] = dx * dx;
        }
    }
    sxy = zap_stats_neumaier(pxy, n);
    sxx = zap_stats_neumaier(pxx, n);
    free(bx);
    free(by);
    free(pxy);
    free(pxx);
    if (sxx == 0.0) {
        zap_stats_err("statistics.linear_regression(): x is constant");
    }
    double slope = sxy / sxx;
    *slope_out = slope;
    *intercept_out = proportional ? 0.0 : (ybar - slope * xbar);
}

/* linear_regression slope / intercept — two entry points assembled into the
 * (slope, intercept) tuple in lowering (the modf/frexp build pattern). Each
 * recomputes the fit; acceptable for the scalar-list sizes this targets. */
double zap_stats_linreg_slope(void *xp, int64_t fx, void *yp, int64_t fy,
                              int64_t proportional) {
    double slope;
    double intercept;
    zap_stats_linreg((ZapList *)xp, fx, (ZapList *)yp, fy, proportional, &slope,
                     &intercept);
    return slope;
}
double zap_stats_linreg_intercept(void *xp, int64_t fx, void *yp, int64_t fy,
                                  int64_t proportional) {
    double slope;
    double intercept;
    zap_stats_linreg((ZapList *)xp, fx, (ZapList *)yp, fy, proportional, &slope,
                     &intercept);
    return intercept;
}
