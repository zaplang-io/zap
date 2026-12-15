# Pure-Zap statistics surface (#1824 epic finish: #1827 / #1828 / #1829 / #1830).
# The `statistics` seam binds the public names below (NormalDist, LinearRegression,
# kde, kde_random) and dispatches Fraction/Decimal inputs and the weighted /
# grouped / ranked APIs to the `__stats_*` helpers here. Numerics port CPython
# 3.13.3 Lib/statistics.py; transcendental results are compared with math.isclose
# in the goldens because libm differs across platforms. See
# decisions/stdlib/1824-statistics-parity.md.

# Wichura AS 241 inverse normal CDF (CPython _normal_dist_inv_cdf).
def __stats_norm_inv_cdf(float64 p, float64 mu, float64 sigma) -> float64:
    float64 q = p - 0.5
    if math.fabs(q) <= 0.425:
        float64 r = 0.180625 - q * q
        float64 num = (((((((2.5090809287301226727e+3 * r + 3.3430575583588128105e+4) * r + 6.7265770927008700853e+4) * r + 4.5921953931549871457e+4) * r + 1.3731693765509461125e+4) * r + 1.9715909503065514427e+3) * r + 1.3314166789178437745e+2) * r + 3.3871328727963666080e+0) * q
        float64 den = ((((((5.2264952788528545610e+3 * r + 2.8729085735721942674e+4) * r + 3.9307895800092710610e+4) * r + 2.1213794301586595867e+4) * r + 5.3941960214247511077e+3) * r + 6.8718700749205790830e+2) * r + 4.2313330701600911252e+1) * r + 1.0
        return mu + num / den * sigma
    float64 r = p
    if q > 0.0:
        r = 1.0 - p
    r = math.sqrt(-math.log(r))
    float64 num = 0.0
    float64 den = 0.0
    if r <= 5.0:
        r = r - 1.6
        num = ((((((7.7454501427834140764e-4 * r + 2.2723844989269184583e-2) * r + 2.4178072517745061177e-1) * r + 1.2704582524523683826e+0) * r + 3.6478483247632046050e+0) * r + 5.7694972214606914055e+0) * r + 4.6303378461565452959e+0) * r + 1.4234371107496835773e+0
        den = ((((((1.0507500716444168432e-9 * r + 5.4759380849953449460e-4) * r + 1.5198666563616457197e-2) * r + 1.4810397642748007459e-1) * r + 6.8976733498510000455e-1) * r + 1.6763848301838038494e+0) * r + 2.0531916266377588219e+0) * r + 1.0
    else:
        r = r - 5.0
        num = ((((((2.0103343992922881327e-7 * r + 2.7115555687434875782e-5) * r + 1.2426609473880784386e-3) * r + 2.6532189526576123093e-2) * r + 2.9656057182850489123e-1) * r + 1.7848265399172913358e+0) * r + 5.4637849111641143699e+0) * r + 6.6579046435011037772e+0
        den = ((((((2.0442631033899397856e-15 * r + 1.4215117583164458887e-7) * r + 1.8463183175100546818e-5) * r + 7.8686913114561325910e-4) * r + 1.4875361290850614852e-2) * r + 1.3692988092273580531e-1) * r + 5.9983220655588793769e-1) * r + 1.0
    float64 x = num / den
    if q < 0.0:
        x = -x
    return mu + x * sigma

# statistics.NormalDist (#1829): mu/sigma value object. Read-only mean / median /
# mode / stdev / variance are zero-arg methods exposed as bare attributes by the
# seam's property registry.
struct NormalDist:
    float64 mu
    float64 sigma

    def from_samples(list[float64] data) -> NormalDist:
        return __stats_normaldist(statistics.fmean(data), statistics.stdev(data))

    def mean(self) -> float64:
        return self.mu

    def median(self) -> float64:
        return self.mu

    def mode(self) -> float64:
        return self.mu

    def stdev(self) -> float64:
        return self.sigma

    def variance(self) -> float64:
        return self.sigma * self.sigma

    def pdf(self, float64 x) -> float64:
        float64 variance = self.sigma * self.sigma
        if variance == 0.0:
            raise StatisticsError("pdf() not defined when sigma is zero")
        float64 diff = x - self.mu
        return math.exp(diff * diff / (-2.0 * variance)) / math.sqrt(math.tau * variance)

    def cdf(self, float64 x) -> float64:
        if self.sigma == 0.0:
            raise StatisticsError("cdf() not defined when sigma is zero")
        return 0.5 * (1.0 + math.erf((x - self.mu) / (self.sigma * math.sqrt(2.0))))

    def inv_cdf(self, float64 p) -> float64:
        if p <= 0.0 or p >= 1.0:
            raise StatisticsError("p must be in the range 0.0 < p < 1.0")
        return __stats_norm_inv_cdf(p, self.mu, self.sigma)

    def quantiles(self, int64 n) -> list[float64]:
        if n < 1:
            raise StatisticsError("n must be at least 1")
        list[float64] out = []
        int64 i = 1
        while i < n:
            out.append(self.inv_cdf(float64(i) / float64(n)))
            i = i + 1
        return out

    def zscore(self, float64 x) -> float64:
        if self.sigma == 0.0:
            raise StatisticsError("zscore() not defined when sigma is zero")
        return (x - self.mu) / self.sigma

    def overlap(self, NormalDist other) -> float64:
        NormalDist lo = self
        NormalDist hi = other
        if other.sigma < self.sigma or other.sigma == self.sigma and other.mu < self.mu:
            lo = other
            hi = self
        float64 lv = lo.sigma * lo.sigma
        float64 hv = hi.sigma * hi.sigma
        if lv == 0.0 or hv == 0.0:
            raise StatisticsError("overlap() not defined when sigma is zero")
        float64 dv = hv - lv
        float64 dm = math.fabs(hi.mu - lo.mu)
        if dv == 0.0:
            return 1.0 - math.erf(dm / (2.0 * lo.sigma * math.sqrt(2.0)))
        float64 a = lo.mu * hv - hi.mu * lv
        float64 b = lo.sigma * hi.sigma * math.sqrt(dm * dm + dv * math.log(hv / lv))
        float64 x1 = (a + b) / dv
        float64 x2 = (a - b) / dv
        return 1.0 - (math.fabs(hi.cdf(x1) - lo.cdf(x1)) + math.fabs(hi.cdf(x2) - lo.cdf(x2)))

    def samples(self, int64 n, Optional[int64] seed = None) -> list[float64]:
        list[float64] out = []
        if seed.is_some():
            auto rng = random.Random(seed.unwrap())
            int64 i = 0
            while i < n:
                out.append(__stats_norm_inv_cdf(rng.random(), self.mu, self.sigma))
                i = i + 1
            return out
        int64 j = 0
        while j < n:
            out.append(__stats_norm_inv_cdf(random.random(), self.mu, self.sigma))
            j = j + 1
        return out

    def __add__(self, NormalDist other) -> NormalDist:
        return __stats_normaldist(
            self.mu + other.mu,
            math.hypot(self.sigma, other.sigma),
        )

    def __add__(self, float64 k) -> NormalDist:
        return __stats_normaldist(self.mu + k, self.sigma)

    def __sub__(self, NormalDist other) -> NormalDist:
        return __stats_normaldist(
            self.mu - other.mu,
            math.hypot(self.sigma, other.sigma),
        )

    def __sub__(self, float64 k) -> NormalDist:
        return __stats_normaldist(self.mu - k, self.sigma)

    def __mul__(self, float64 k) -> NormalDist:
        return __stats_normaldist(self.mu * k, self.sigma * math.fabs(k))

    def __truediv__(self, float64 k) -> NormalDist:
        return __stats_normaldist(self.mu / k, self.sigma / math.fabs(k))

    def __pos__(self) -> NormalDist:
        return __stats_normaldist(self.mu, self.sigma)

    def __neg__(self) -> NormalDist:
        return __stats_normaldist(-self.mu, self.sigma)

    def __radd__(self, float64 k) -> NormalDist:
        return __stats_normaldist(self.mu + k, self.sigma)

    def __rsub__(self, float64 k) -> NormalDist:
        return __stats_normaldist(k - self.mu, self.sigma)

    def __rmul__(self, float64 k) -> NormalDist:
        return __stats_normaldist(self.mu * k, self.sigma * math.fabs(k))

    def __eq__(self, NormalDist other) -> bool:
        return self.mu == other.mu and self.sigma == other.sigma

    def __hash__(self) -> int64:
        return self.__str__().__hash__()

    def __str__(self) -> str:
        return "NormalDist(mu=" + str(self.mu) + ", sigma=" + str(self.sigma) + ")"

    def __repr__(self) -> str:
        return self.__str__()

def __stats_normaldist(float64 mu, float64 sigma) -> NormalDist:
    if sigma < 0.0:
        raise StatisticsError("sigma must be non-negative")
    return NormalDist(mu=mu, sigma=sigma)

# statistics.linear_regression (#1828) named result: unpackable AND .slope/.intercept.
value struct LinearRegression:
    float64 slope
    float64 intercept

def __stats_linear_regression(float64 slope, float64 intercept) -> LinearRegression:
    return LinearRegression(slope=slope, intercept=intercept)

# ===== KDE (#1830). Kernel ids: 0 normal/gauss, 1 logistic, 2 sigmoid,
# 3 rectangular/uniform, 4 triangular, 5 parabolic/epanechnikov,
# 6 quartic/biweight, 7 triweight, 8 cosine. Bounded kernels (3..8) have
# support 1.0; their K is 0 and W is clamped to 0/1 outside [-1, 1], which
# reproduces CPython's sorted-window sum with `start=i`. =====

def __stats_kde_kernel_id(str name) -> int64:
    if name == "normal" or name == "gauss":
        return 0
    if name == "logistic":
        return 1
    if name == "sigmoid":
        return 2
    if name == "rectangular" or name == "uniform":
        return 3
    if name == "triangular":
        return 4
    if name == "parabolic" or name == "epanechnikov":
        return 5
    if name == "quartic" or name == "biweight":
        return 6
    if name == "triweight":
        return 7
    if name == "cosine":
        return 8
    raise StatisticsError("Unknown kernel name: " + repr(name))

def __stats_kde_k(int64 kid, float64 t) -> float64:
    if kid == 0:
        return math.exp(-0.5 * t * t) / math.sqrt(2.0 * math.pi)
    if kid == 1:
        return 0.5 / (1.0 + math.cosh(t))
    if kid == 2:
        return 1.0 / math.pi / math.cosh(t)
    if math.fabs(t) > 1.0:
        return 0.0
    float64 u = 1.0 - t * t
    if kid == 3:
        return 0.5
    if kid == 4:
        return 1.0 - math.fabs(t)
    if kid == 5:
        return 0.75 * u
    if kid == 6:
        return 15.0 / 16.0 * u * u
    if kid == 7:
        return 35.0 / 32.0 * u * u * u
    return math.pi / 4.0 * math.cos(math.pi / 2.0 * t)

def __stats_kde_w(int64 kid, float64 t) -> float64:
    if kid == 0:
        return 0.5 * (1.0 + math.erf(t / math.sqrt(2.0)))
    if kid == 1:
        return 1.0 - 1.0 / (math.exp(t) + 1.0)
    if kid == 2:
        return 2.0 / math.pi * math.atan(math.exp(t))
    if t <= -1.0:
        return 0.0
    if t >= 1.0:
        return 1.0
    if kid == 3:
        return 0.5 * t + 0.5
    if kid == 4:
        float64 s = -0.5
        if t < 0.0:
            s = 0.5
        return t * t * s + t + 0.5
    if kid == 5:
        return -0.25 * t * t * t + 0.75 * t + 0.5
    if kid == 6:
        return 3.0 / 16.0 * t * t * t * t * t - 0.625 * t * t * t + 15.0 / 16.0 * t + 0.5
    if kid == 7:
        float64 t3 = t * t * t
        float64 t5 = t3 * t * t
        float64 t7 = t5 * t * t
        return 35.0 / 32.0 * (-(1.0 / 7.0) * t7 + 0.6 * t5 - t3 + t) + 0.5
    return 0.5 * math.sin(math.pi / 2.0 * t) + 0.5

def __stats_kde_eval(
    list[float64] samples,
    float64 h,
    int64 kid,
    bool cumulative,
    int64 n,
    float64 x,
) -> float64:
    float64 s = 0.0
    for xi in samples:
        float64 t = (x - xi) / h
        if cumulative:
            s = s + __stats_kde_w(kid, t)
        else:
            s = s + __stats_kde_k(kid, t)
    if cumulative:
        return s / float64(n)
    return s / (float64(n) * h)

def __stats_kde(
    list[float64] data,
    float64 h,
    str kernel,
    bool cumulative,
) -> fn(float64) -> float64:
    int64 n = len(data)
    if n == 0:
        raise StatisticsError("Empty data sequence")
    if h <= 0.0:
        raise StatisticsError("Bandwidth h must be positive")
    int64 kid = __stats_kde_kernel_id(kernel)
    list[float64] samples = data
    if kid >= 3:
        samples = sorted(data)
    return lambda x: __stats_kde_eval(samples, h, kid, cumulative, n, x)

def __stats_kde_newton(int64 kid, float64 y) -> float64:
    float64 xx = 0.0
    float64 sign = 1.0
    float64 p = y
    if y > 0.5:
        sign = -1.0
        p = 1.0 - y
    if kid == 6:
        xx = math.pow(2.0 * p, 0.4258865685331) - 1.0
        if p >= 0.004:
            xx = xx + 0.026818732 * math.sin(7.101753784 * p + 2.73230839482953)
    else:
        xx = math.pow(2.0 * p, 0.3400218741872791) - 1.0
    xx = xx * sign
    float64 diff = __stats_kde_w(kid, xx) - y
    while math.fabs(diff) > 1e-12:
        xx = xx - diff / __stats_kde_k(kid, xx)
        diff = __stats_kde_w(kid, xx) - y
    return xx

def __stats_kde_invcdf(int64 kid, float64 p) -> float64:
    if kid == 0:
        return __stats_norm_inv_cdf(p, 0.0, 1.0)
    if kid == 1:
        return math.log(p / (1.0 - p))
    if kid == 2:
        return math.log(math.tan(p * math.pi / 2.0))
    if kid == 3:
        return 2.0 * p - 1.0
    if kid == 4:
        if p < 0.5:
            return math.sqrt(2.0 * p) - 1.0
        return 1.0 - math.sqrt(2.0 - 2.0 * p)
    if kid == 5:
        return 2.0 * math.cos((math.acos(2.0 * p - 1.0) + math.pi) / 3.0)
    if kid == 6:
        return __stats_kde_newton(6, p)
    if kid == 7:
        return __stats_kde_newton(7, p)
    return 2.0 * math.asin(2.0 * p - 1.0) / math.pi

def __stats_kde_random(
    list[float64] data,
    float64 h,
    str kernel,
    int64 seed,
    bool seeded,
) -> fn() -> float64:
    int64 n = len(data)
    if n == 0:
        raise StatisticsError("Empty data sequence")
    if h <= 0.0:
        raise StatisticsError("Bandwidth h must be positive")
    int64 kid = __stats_kde_kernel_id(kernel)
    auto rng = random.Random(seed)
    if not seeded:
        rng = random.Random(0)
    return lambda: rng.choice(data) + h * __stats_kde_invcdf(kid, rng.random())

# ===== #1828 float-domain APIs: median_grouped, weighted means, ranked corr. =====

def __stats_median_grouped(list[float64] raw, float64 interval) -> float64:
    int64 n = len(raw)
    if n == 0:
        raise StatisticsError("no median for empty data")
    list[float64] data = sorted(raw)
    float64 x = data[n // 2]
    int64 i = 0
    int64 j = 0
    for v in data:
        if v < x:
            i = i + 1
        if v <= x:
            j = j + 1
    float64 lo = x - interval / 2.0
    float64 cf = float64(i)
    float64 f = float64(j - i)
    return lo + interval * (float64(n) / 2.0 - cf) / f

def __stats_fmean_weighted(list[float64] data, list[float64] weights) -> float64:
    if len(data) != len(weights):
        raise StatisticsError("data and weights must be the same length")
    float64 num = math.sumprod(data, weights)
    float64 den = math.fsum(weights)
    if den == 0.0:
        raise StatisticsError("sum of weights must be non-zero")
    return num / den

def __stats_harmonic_mean_weighted(
    list[float64] data,
    list[float64] weights,
) -> float64:
    int64 n = len(data)
    if len(weights) != n:
        raise StatisticsError("Number of weights does not match data size")
    for w in weights:
        if w < 0.0:
            raise StatisticsError("harmonic mean does not support negative values")
    for d in data:
        if d < 0.0:
            raise StatisticsError("harmonic mean does not support negative values")
    float64 sum_weights = math.fsum(weights)
    list[float64] terms = []
    int64 k = 0
    while k < n:
        float64 w = weights[k]
        if w == 0.0:
            terms.append(0.0)
        else:
            if data[k] == 0.0:
                return 0.0
            terms.append(w / data[k])
        k = k + 1
    float64 total = math.fsum(terms)
    if total <= 0.0:
        raise StatisticsError("Weighted sum must be positive")
    return sum_weights / total

def __stats_rank_centered(list[float64] data) -> list[float64]:
    int64 n = len(data)
    float64 start = float64(n - 1) / -2.0
    list[(float64, int64)] pairs = []
    int64 p = 0
    while p < n:
        pairs.append((data[p], p))
        p = p + 1
    pairs.sort()
    list[float64] result = []
    int64 q = 0
    while q < n:
        result.append(0.0)
        q = q + 1
    float64 i = start - 1.0
    int64 g = 0
    while g < n:
        int64 hgrp = g
        while hgrp < n and pairs[hgrp][0] == pairs[g][0]:
            hgrp = hgrp + 1
        int64 size = hgrp - g
        float64 rank = i + float64(size + 1) / 2.0
        int64 m = g
        while m < hgrp:
            result[pairs[m][1]] = rank
            m = m + 1
        i = i + float64(size)
        g = hgrp
    return result

def __stats_sqrtprod(float64 x, float64 y) -> float64:
    float64 hh = math.sqrt(x * y)
    if not math.isfinite(hh):
        if math.isinf(hh) and not math.isinf(x) and not math.isinf(y):
            float64 scale = math.pow(2.0, -512.0)
            return __stats_sqrtprod(scale * x, scale * y) / scale
        return hh
    if hh == 0.0:
        if x != 0.0 and y != 0.0:
            float64 scale = math.pow(2.0, 537.0)
            return __stats_sqrtprod(scale * x, scale * y) / scale
        return hh
    float64 d = math.sumprod([x, hh], [y, -hh])
    return hh + d / (2.0 * hh)

def __stats_correlation_dispatch(
    list[float64] x,
    list[float64] y,
    str method,
) -> float64:
    if method == "ranked":
        return __stats_correlation_ranked(x, y)
    if method == "linear":
        return statistics.correlation(x, y)
    raise ValueError("Unknown method: " + repr(method))

def __stats_correlation_ranked(list[float64] xr, list[float64] yr) -> float64:
    int64 n = len(xr)
    if len(yr) != n:
        raise StatisticsError(
            "correlation requires that both inputs have same number of data points",
        )
    if n < 2:
        raise StatisticsError("correlation requires at least two data points")
    list[float64] x = __stats_rank_centered(xr)
    list[float64] y = __stats_rank_centered(yr)
    float64 sxy = math.sumprod(x, y)
    float64 sxx = math.sumprod(x, x)
    float64 syy = math.sumprod(y, y)
    float64 denom = __stats_sqrtprod(sxx, syy)
    if denom == 0.0:
        raise StatisticsError("at least one of the inputs is constant")
    return sxy / denom

# ===== #1827 Fraction inputs (exact rational arithmetic). =====

def __stats_mean_frac(list[Fraction] xs) -> Fraction:
    int64 n = len(xs)
    if n == 0:
        raise StatisticsError("mean requires at least one data point")
    return sum(xs) / fractions.Fraction(n)

def __stats_median_frac(list[Fraction] raw) -> Fraction:
    int64 n = len(raw)
    if n == 0:
        raise StatisticsError("no median for empty data")
    list[Fraction] xs = sorted(raw)
    if n % 2 == 1:
        return xs[n // 2]
    return (xs[n // 2 - 1] + xs[n // 2]) / fractions.Fraction(2)

def __stats_median_low_frac(list[Fraction] raw) -> Fraction:
    int64 n = len(raw)
    if n == 0:
        raise StatisticsError("no median for empty data")
    list[Fraction] xs = sorted(raw)
    if n % 2 == 1:
        return xs[n // 2]
    return xs[n // 2 - 1]

def __stats_median_high_frac(list[Fraction] raw) -> Fraction:
    int64 n = len(raw)
    if n == 0:
        raise StatisticsError("no median for empty data")
    list[Fraction] xs = sorted(raw)
    return xs[n // 2]

def __stats_variance_frac(list[Fraction] xs, bool population) -> Fraction:
    int64 n = len(xs)
    if population:
        if n < 1:
            raise StatisticsError("pvariance requires at least one data point")
    else:
        if n < 2:
            raise StatisticsError("variance requires at least two data points")
    Fraction m = __stats_mean_frac(xs)
    Fraction acc = fractions.Fraction(0)
    for x in xs:
        Fraction d = x - m
        acc = acc + d * d
    int64 denom = n
    if not population:
        denom = n - 1
    return acc / fractions.Fraction(denom)

def __stats_stdev_frac(list[Fraction] xs, bool population) -> float64:
    Fraction v = __stats_variance_frac(xs, population)
    return math.sqrt(v.to_float())

def __stats_harmonic_mean_frac(list[Fraction] xs) -> Fraction:
    int64 n = len(xs)
    if n == 0:
        raise StatisticsError("harmonic_mean requires at least one data point")
    Fraction acc = fractions.Fraction(0)
    for x in xs:
        if x < fractions.Fraction(0):
            raise StatisticsError("harmonic mean does not support negative values")
        if x == fractions.Fraction(0):
            return fractions.Fraction(0)
        acc = acc + fractions.Fraction(1) / x
    return fractions.Fraction(n) / acc

def __stats_mode_frac(list[Fraction] xs) -> Fraction:
    int64 n = len(xs)
    if n == 0:
        raise StatisticsError("no mode for empty data")
    list[Fraction] seen = []
    list[int64] counts = []
    for x in xs:
        bool found = False
        int64 i = 0
        while i < len(seen):
            if seen[i] == x:
                counts[i] = counts[i] + 1
                found = True
            i = i + 1
        if not found:
            seen.append(x)
            counts.append(1)
    int64 best = 0
    int64 j = 1
    while j < len(seen):
        if counts[j] > counts[best]:
            best = j
        j = j + 1
    return seen[best]

def __stats_multimode_frac(list[Fraction] xs) -> list[Fraction]:
    list[Fraction] seen = []
    list[int64] counts = []
    for x in xs:
        bool found = False
        int64 i = 0
        while i < len(seen):
            if seen[i] == x:
                counts[i] = counts[i] + 1
                found = True
            i = i + 1
        if not found:
            seen.append(x)
            counts.append(1)
    int64 top = 0
    int64 j = 0
    while j < len(counts):
        if counts[j] > top:
            top = counts[j]
        j = j + 1
    list[Fraction] out = []
    int64 k = 0
    while k < len(seen):
        if counts[k] == top:
            out.append(seen[k])
        k = k + 1
    return out

def __stats_floats_frac(list[Fraction] xs) -> list[float64]:
    list[float64] out = []
    for x in xs:
        out.append(x.to_float())
    return out

# ===== #1827 Decimal inputs (active-context arithmetic). =====

def __stats_mean_dec(list[Decimal] xs) -> Decimal:
    int64 n = len(xs)
    if n == 0:
        raise StatisticsError("mean requires at least one data point")
    return sum(xs) / decimal.Decimal(n)

def __stats_median_dec(list[Decimal] raw) -> Decimal:
    int64 n = len(raw)
    if n == 0:
        raise StatisticsError("no median for empty data")
    list[Decimal] xs = sorted(raw)
    if n % 2 == 1:
        return xs[n // 2]
    return (xs[n // 2 - 1] + xs[n // 2]) / decimal.Decimal(2)

def __stats_median_low_dec(list[Decimal] raw) -> Decimal:
    int64 n = len(raw)
    if n == 0:
        raise StatisticsError("no median for empty data")
    list[Decimal] xs = sorted(raw)
    if n % 2 == 1:
        return xs[n // 2]
    return xs[n // 2 - 1]

def __stats_median_high_dec(list[Decimal] raw) -> Decimal:
    int64 n = len(raw)
    if n == 0:
        raise StatisticsError("no median for empty data")
    list[Decimal] xs = sorted(raw)
    return xs[n // 2]

def __stats_variance_dec(list[Decimal] xs, bool population) -> Decimal:
    int64 n = len(xs)
    if population:
        if n < 1:
            raise StatisticsError("pvariance requires at least one data point")
    else:
        if n < 2:
            raise StatisticsError("variance requires at least two data points")
    Decimal m = __stats_mean_dec(xs)
    Decimal acc = decimal.Decimal(0)
    for x in xs:
        Decimal d = x - m
        acc = acc + d * d
    int64 denom = n
    if not population:
        denom = n - 1
    return acc / decimal.Decimal(denom)

def __stats_stdev_dec(list[Decimal] xs, bool population) -> Decimal:
    return __stats_variance_dec(xs, population).sqrt()

def __stats_harmonic_mean_dec(list[Decimal] xs) -> Decimal:
    int64 n = len(xs)
    if n == 0:
        raise StatisticsError("harmonic_mean requires at least one data point")
    Decimal acc = decimal.Decimal(0)
    for x in xs:
        if x < decimal.Decimal(0):
            raise StatisticsError("harmonic mean does not support negative values")
        if x == decimal.Decimal(0):
            return decimal.Decimal(0)
        acc = acc + decimal.Decimal(1) / x
    return decimal.Decimal(n) / acc

def __stats_mode_dec(list[Decimal] xs) -> Decimal:
    int64 n = len(xs)
    if n == 0:
        raise StatisticsError("no mode for empty data")
    list[Decimal] seen = []
    list[int64] counts = []
    for x in xs:
        bool found = False
        int64 i = 0
        while i < len(seen):
            if seen[i] == x:
                counts[i] = counts[i] + 1
                found = True
            i = i + 1
        if not found:
            seen.append(x)
            counts.append(1)
    int64 best = 0
    int64 j = 1
    while j < len(seen):
        if counts[j] > counts[best]:
            best = j
        j = j + 1
    return seen[best]

def __stats_multimode_dec(list[Decimal] xs) -> list[Decimal]:
    list[Decimal] seen = []
    list[int64] counts = []
    for x in xs:
        bool found = False
        int64 i = 0
        while i < len(seen):
            if seen[i] == x:
                counts[i] = counts[i] + 1
                found = True
            i = i + 1
        if not found:
            seen.append(x)
            counts.append(1)
    int64 top = 0
    int64 j = 0
    while j < len(counts):
        if counts[j] > top:
            top = counts[j]
        j = j + 1
    list[Decimal] out = []
    int64 k = 0
    while k < len(seen):
        if counts[k] == top:
            out.append(seen[k])
        k = k + 1
    return out

def __stats_floats_dec(list[Decimal] xs) -> list[float64]:
    list[float64] out = []
    for x in xs:
        out.append(float(x))
    return out
