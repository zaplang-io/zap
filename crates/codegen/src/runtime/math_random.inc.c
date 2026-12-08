/* zap runtime fragment: math_random.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * stdlib: math + random (ticket #98, D-0056)
 * ---------------------------------------------------------------------------
 * `math` — thin libm wrappers (unconditionally compiled for both collectors).
 * `random` — a seedable xoshiro256** generator with SplitMix64 seed expansion,
 * autoseeded from OS entropy (getentropy / arc4random) on first use. A single
 * mutex guards the global state so concurrent coroutines never observe torn
 * state; like CPython's module-level generator, the state itself is shared.
 * ========================================================================== */

/* --- math: libm wrappers --------------------------------------------------- */
/* Domain / range errors (#1773, amends D-0234). Since catchable errors shipped
 * (#1566), the scalar `math.*` functions raise like CPython instead of yielding
 * NaN/inf: a domain violation raises a catchable `ValueError` ("math domain
 * error"); a result that overflows the IEEE double range raises a catchable
 * `ArithmeticError` ("math range error"). CPython's `OverflowError` is a
 * subclass of `ArithmeticError`; Zap has no distinct `OverflowError`, so the
 * range error reuses `ArithmeticError`, the type the integer-math group already
 * raises. A *quiet NaN argument propagates* (never raises), matching CPython
 * (`sqrt(nan)` is `nan`). The guards are explicit and errno-free: libm's errno
 * convention for poles vs. overflow is not portable, and the standalone
 * ASan/UBSan harness (`crates/codegen/tests/zapmath_test.c`) must be
 * deterministic. The #505 element-wise *array* forms keep IEEE results — they
 * lower through `ArrayUnaryOp`, a separate kernel path, where per-element
 * raising is neither practical nor consistent with array math. */
__attribute__((noreturn)) static void zap_math_domain(void) {
    static const char m[] = "math domain error";
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, sizeof(m) - 1));
    abort(); /* unreachable: zap_panic_typed unwinds */
}
__attribute__((noreturn)) static void zap_math_range(void) {
    static const char m[] = "math range error";
    zap_panic_typed(ZAP_EXC_ARITHMETIC_ERROR, zap_str_new(m, sizeof(m) - 1));
    abort(); /* unreachable */
}

double zap_math_sqrt(double x) {
    if (x != x) return x; /* NaN propagates */
    if (x < 0.0) zap_math_domain();
    return sqrt(x);
}
double zap_math_exp(double x) {
    double r = exp(x);
    if (isinf(r) && isfinite(x)) zap_math_range();
    return r;
}
/* log / log2 / log10 share the domain rule: x > 0 (x <= 0 is a domain error —
 * log(0) is a pole, which CPython reports as a ValueError, not an overflow). */
static double zap_math_log_dom(double x, double r) {
    if (x != x) return x;
    if (x <= 0.0) zap_math_domain();
    return r;
}
double zap_math_log(double x) { return zap_math_log_dom(x, log(x)); }
double zap_math_log2(double x) { return zap_math_log_dom(x, log2(x)); }
double zap_math_log10(double x) { return zap_math_log_dom(x, log10(x)); }
/* math.log(x, base) = log(x) / log(base) (#1775). CPython: x > 0 and base > 0
 * (else ValueError); base == 1 divides by zero -> ZeroDivisionError. */
double zap_math_log_base(double x, double base) {
    if (x != x) return x;
    if (base != base) return base;
    if (x <= 0.0 || base <= 0.0) zap_math_domain();
    double lb = log(base);
    if (lb == 0.0) { /* base == 1.0 */
        static const char m[] = "float division by zero";
        zap_panic_typed(ZAP_EXC_ZERO_DIVISION_ERROR, zap_str_new(m, sizeof(m) - 1));
    }
    return log(x) / lb;
}
double zap_math_sin(double x) {
    if (isinf(x)) zap_math_domain(); /* sin(nan)=nan propagates; sin(+/-inf) is a domain error */
    return sin(x);
}
double zap_math_cos(double x) {
    if (isinf(x)) zap_math_domain();
    return cos(x);
}
double zap_math_tan(double x) {
    if (isinf(x)) zap_math_domain();
    return tan(x);
}
double zap_math_asin(double x) {
    if (x != x) return x;
    if (x < -1.0 || x > 1.0) zap_math_domain();
    return asin(x);
}
double zap_math_acos(double x) {
    if (x != x) return x;
    if (x < -1.0 || x > 1.0) zap_math_domain();
    return acos(x);
}
double zap_math_atan(double x) { return atan(x); } /* total on the reals */
double zap_math_floor(double x) { return floor(x); }
double zap_math_ceil(double x) { return ceil(x); }
double zap_math_round(double x) { return round(x); } /* half away from zero */
double zap_math_trunc(double x) { return trunc(x); }
double zap_math_fabs(double x) { return fabs(x); }

/* --- Python built-in round() (#1381) ---------------------------------------
 * Distinct from math.round above: the built-in uses banker's rounding
 * (ties-to-even) via `rint` under the default FE_TONEAREST mode, and the
 * no-ndigits form returns an integer. These are the helpers the `round`
 * built-in lowers to (declared with the scalar numeric helpers in lib.rs). */
int64_t zap_round_i64(double x) {
    double r = rint(x); /* ties to even */
    /* int64 range is [-2^63, 2^63); 2^63 == 9223372036854775808.0 as a double.
     * NaN and +/-inf fail both bounds and raise. */
    if (!(r >= -9223372036854775808.0 && r < 9223372036854775808.0)) {
        static const char m[] =
            "round() result has no int64 value (NaN, infinity, or out of range)";
        zap_panic_typed(ZAP_EXC_ARITHMETIC_ERROR, zap_str_new(m, sizeof(m) - 1));
    }
    return (int64_t)r;
}
double zap_round_nd(double x, int64_t n) {
    if (x != x) return x;   /* NaN passes through */
    if (x == 0.0) return x; /* preserve signed zero */
    if (n >= 0) {
        if (n > 323) return x; /* beyond double precision: already exact */
        double p = pow(10.0, (double)n);
        double scaled = x * p;
        /* Overflow to infinity, or a magnitude so large it has no fractional
         * part, means the value is already integral at this scale. */
        if (scaled != scaled || scaled + 1.0 == scaled || scaled - 1.0 == scaled) {
            return x;
        }
        return rint(scaled) / p;
    }
    /* Negative ndigits: DIVIDE by the integer 10^(-n) and multiply back, rather
     * than multiply by the inexact fraction 10^n — so a clean power-of-ten
     * result (e.g. round(12345.0, -2) == 12300.0) is exact for |n| <= 22, where
     * 10^(-n) is representable exactly in f64. */
    if (n < -308) return x < 0 ? -0.0 : 0.0; /* rounds to zero */
    double p = pow(10.0, (double)(-n));       /* integer-valued */
    double scaled = x / p;
    return rint(scaled) * p;
}
int64_t zap_iround_nd(int64_t x, int64_t n) {
    if (n >= 0) return x; /* an integer has no digits past the point */
    int64_t k = -n;
    if (k >= 19) {
        /* 10^19 > INT64_MAX, so |x| (< 10^19) rounds to 0 — except |x| >=
         * 5*10^18 at k==19 would round to +/-10^19, which overflows int64. */
        if (k == 19 &&
            (x >= 5000000000000000000LL || x <= -5000000000000000000LL)) {
            static const char m[] = "round() result has no int64 value (out of range)";
            zap_panic_typed(ZAP_EXC_ARITHMETIC_ERROR, zap_str_new(m, sizeof(m) - 1));
        }
        return 0;
    }
    int64_t p = 1;
    for (int64_t i = 0; i < k; i++) p *= 10;
    int64_t q = x / p;       /* truncated toward zero */
    int64_t rem = x - q * p; /* sign of x, |rem| < p */
    int64_t ar = rem < 0 ? -rem : rem;
    int64_t half = p / 2; /* p is a power of ten >= 10, so even */
    if (ar > half || (ar == half && (q & 1))) {
        q += (x < 0) ? -1 : 1; /* half-to-even: step away when q is odd */
    }
    if (q > INT64_MAX / p || q < INT64_MIN / p) {
        static const char m[] = "round() result has no int64 value (out of range)";
        zap_panic_typed(ZAP_EXC_ARITHMETIC_ERROR, zap_str_new(m, sizeof(m) - 1));
    }
    return q * p;
}
double zap_math_atan2(double y, double x) { return atan2(y, x); }
double zap_math_hypot(double a, double b) { return hypot(a, b); } /* libm hypot is scaled: no spurious overflow */
/* fmod(x, y): x finite and y != 0 (CPython raises ValueError for fmod(inf, y)
 * and fmod(x, 0); a NaN operand propagates). */
double zap_math_fmod(double x, double y) {
    if (x != x || y != y) return fmod(x, y); /* NaN propagates */
    if (isinf(x) || y == 0.0) zap_math_domain();
    return fmod(x, y);
}
/* math.pow(x, y): CPython `math.pow` — unlike the `**` operator (`zap_powf`,
 * IEEE), it raises. A NaN result from non-NaN inputs (a negative base to a
 * non-integral exponent) is a domain error; a pole (`pow(0, negative)` = inf)
 * is also a domain error; a finite-input overflow to inf is a range error. */
double zap_math_pow(double x, double y) {
    double r = pow(x, y);
    if (r != r && x == x && y == y) zap_math_domain();
    if (isinf(r) && isfinite(x) && isfinite(y)) {
        if (x == 0.0) zap_math_domain(); /* pow(0, negative): pole */
        zap_math_range();                /* genuine overflow, e.g. pow(10, 400) */
    }
    return r;
}
/* math.fma(x, y, z): the explicit fused multiply-add (#946, D-0196) — one
 * rounding of x*y + z. C99 `fma` is correctly rounded and uses the hardware FMA
 * where the target has it, so the result is bit-identical across platforms and
 * independent of the implicit-contraction `--fp` policy. An invalid operation
 * (e.g. `fma(inf, 0, 1)` -> NaN from non-NaN inputs) is a domain error; a
 * finite-input overflow is a range error (CPython `math.fma`, 3.13+). */
double zap_math_fma(double x, double y, double z) {
    double r = fma(x, y, z);
    if (r != r && x == x && y == y && z == z) zap_math_domain();
    if (isinf(r) && isfinite(x) && isfinite(y) && isfinite(z)) zap_math_range();
    return r;
}
int64_t zap_math_isnan(double x) { return isnan(x) ? 1 : 0; }
int64_t zap_math_isinf(double x) { return isinf(x) ? 1 : 0; }

/* --- math: #973 everyday scalar additions ---------------------------------
 * Hyperbolics / accurate variants / special functions are thin libm wrappers;
 * like the elementary set above, a domain error yields NaN/inf (libm) rather
 * than raising — consistent with `sqrt(-1.0)` etc. The integer-math group and
 * the list reductions *do* raise catchable errors (routed via `throwing_call`
 * in lowering): a ValueError for a domain violation, an ArithmeticError for a
 * result that overflows the 64-bit integer range. (ticket #973, D-0234.) */

/* Angles. Multiply by the exact 180/pi (and its reciprocal) rather than call
 * out to libm, so `degrees(radians(x))` round-trips and `degrees(pi)` is 180. */
double zap_math_degrees(double x) { return x * (180.0 / 3.14159265358979323846); }
double zap_math_radians(double x) { return x * (3.14159265358979323846 / 180.0); }

/* Hyperbolic. sinh/cosh overflow to inf on a large finite argument (range
 * error); tanh/asinh are total. acosh domain is x >= 1; atanh domain is
 * -1 < x < 1 (the endpoints are poles -> domain error). */
double zap_math_sinh(double x) {
    double r = sinh(x);
    if (isinf(r) && isfinite(x)) zap_math_range();
    return r;
}
double zap_math_cosh(double x) {
    double r = cosh(x);
    if (isinf(r) && isfinite(x)) zap_math_range();
    return r;
}
double zap_math_tanh(double x) { return tanh(x); }
double zap_math_asinh(double x) { return asinh(x); }
double zap_math_acosh(double x) {
    if (x != x) return x;
    if (x < 1.0) zap_math_domain();
    return acosh(x);
}
double zap_math_atanh(double x) {
    if (x != x) return x;
    if (x <= -1.0 || x >= 1.0) zap_math_domain(); /* |x| == 1 is a pole */
    return atanh(x);
}

/* Accurate variants (small-argument-stable exp/log, base-2 exp, cube root).
 * expm1/exp2 overflow to inf (range error); log1p domain is x > -1 (x <= -1 is
 * a domain error; x == -1 is a pole). cbrt is total. */
double zap_math_expm1(double x) {
    double r = expm1(x);
    if (isinf(r) && isfinite(x)) zap_math_range();
    return r;
}
double zap_math_log1p(double x) {
    if (x != x) return x;
    if (x <= -1.0) zap_math_domain();
    return log1p(x);
}
double zap_math_exp2(double x) {
    double r = exp2(x);
    if (isinf(r) && isfinite(x)) zap_math_range();
    return r;
}
double zap_math_cbrt(double x) { return cbrt(x); }

/* Special functions (#973): true gamma, ln|gamma|, error function + complement.
 * libm's `lgamma` returns ln of the absolute value of gamma (the `signgam`
 * global holds the sign, which `math.lgamma` does not expose, matching CPython).
 * gamma has poles at 0 and the negative integers (NaN -> domain error) and
 * overflows for a large positive argument (range error). lgamma's poles are the
 * same (it returns +inf there -> domain error); a huge finite argument overflows
 * (range error). */
double zap_math_gamma(double x) {
    if (x != x) return x;
    double r = tgamma(x);
    if (r != r) zap_math_domain(); /* negative integer / gamma(-inf): NaN */
    if (isinf(r)) {
        /* tgamma returns +/-inf both at a pole (0, where it is a domain error)
         * and on genuine overflow (gamma(172), a range error). */
        if (x <= 0.0 && x == floor(x)) zap_math_domain(); /* pole at 0 */
        if (isfinite(x)) zap_math_range();                /* gamma(172) overflow */
        /* else x == +inf: gamma(inf) == inf, no raise */
    }
    return r;
}
double zap_math_lgamma(double x) {
    if (x != x) return x;
    double r = lgamma(x);
    if (isinf(r)) {
        if (x <= 0.0 && x == floor(x)) zap_math_domain(); /* pole at 0 / negative integer */
        if (isfinite(x)) zap_math_range();                /* lgamma(1e308) overflow */
    }
    return r;
}
double zap_math_erf(double x) { return erf(x); }
double zap_math_erfc(double x) { return erfc(x); }

/* Classification / sign / adjacency. */
int64_t zap_math_isfinite(double x) { return isfinite(x) ? 1 : 0; }
double zap_math_copysign(double x, double y) { return copysign(x, y); }
double zap_math_nextafter(double x, double y) { return nextafter(x, y); }
/* nextafter(x, y, steps) (#1775): the value `steps` steps after x towards y.
 * steps must be a non-negative integer (negative -> ValueError); steps == 0
 * returns x. Applies nextafter iteratively, stopping once the value is stable
 * (reached y or +/-inf), so a large `steps` past y terminates. */
double zap_math_nextafter_steps(double x, double y, int64_t steps) {
    if (steps < 0) {
        static const char m[] = "math.nextafter(): steps must be a non-negative integer";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, sizeof(m) - 1));
    }
    if (steps == 0) return x;
    double r = x;
    for (int64_t i = 0; i < steps; i++) {
        double nx = nextafter(r, y);
        r = nx;
        if (nx == y || isinf(nx) || nx != nx) break; /* stable: reached y / inf / nan */
    }
    return r;
}
double zap_math_remainder(double x, double y) {
    if (x != x || y != y) return remainder(x, y); /* NaN propagates */
    if (isinf(x) || y == 0.0) zap_math_domain();
    return remainder(x, y);
}

/* ldexp(x, e) = x * 2**e. The exponent is a Zap `int`; clamp to the C `int`
 * range so an out-of-range magnitude saturates to 0/inf on the narrowing
 * conversion instead of invoking UB. An overflow to inf from a finite non-zero
 * argument is a range error (CPython: OverflowError). */
double zap_math_ldexp(double x, int64_t e) {
    if (e > 2147483647LL) {
        e = 2147483647LL;
    } else if (e < -2147483648LL) {
        e = -2147483648LL;
    }
    double r = ldexp(x, (int)e);
    if (isinf(r) && isfinite(x) && x != 0.0) zap_math_range();
    return r;
}

/* --- math: #1775 classification / sign / adjacency additions --------------- */
/* ulp(x): the value of the least significant bit of x (CPython `math.ulp`).
 * ulp(nan)=nan, ulp(inf)=inf, ulp(0)=smallest subnormal. */
double zap_math_ulp(double x) {
    if (x != x) return x;
    x = fabs(x);
    if (isinf(x)) return x;
    if (x == 0.0) return nextafter(0.0, 1.0); /* smallest positive subnormal */
    double up = nextafter(x, INFINITY);
    if (isinf(up)) return x - nextafter(x, -INFINITY); /* x == DBL_MAX */
    return up - x;
}
/* fmax/fmin(x, y) (3.15): the larger/smaller value, ignoring a single NaN
 * (C `fmax`/`fmin` already do this; two NaNs yield NaN). */
double zap_math_fmax(double x, double y) { return fmax(x, y); }
double zap_math_fmin(double x, double y) { return fmin(x, y); }
/* isnormal/issubnormal/signbit (3.15). signbit(-0.0) is True. */
int64_t zap_math_isnormal(double x) { return isnormal(x) ? 1 : 0; }
int64_t zap_math_issubnormal(double x) { return fpclassify(x) == FP_SUBNORMAL ? 1 : 0; }
int64_t zap_math_signbit(double x) { return signbit(x) ? 1 : 0; }

/* Checked unsigned-to-signed narrowing for the integer-math group (#1771): a
 * `uint64`/`usize` argument whose value exceeds INT64_MAX cannot be represented
 * in the signed 64-bit domain these functions operate on. Reinterpreting its
 * bit pattern would read it as a negative number (the "argument must be
 * non-negative" bug); instead raise a clear ArithmeticError. */
int64_t zap_math_checked_u64_as_i64(uint64_t w) {
    if (w > (uint64_t)INT64_MAX) {
        static const char m[] =
            "math: argument too large for the signed 64-bit integer domain";
        zap_panic_typed(ZAP_EXC_ARITHMETIC_ERROR, zap_str_new(m, sizeof(m) - 1));
    }
    return (int64_t)w;
}

/* modf(x) -> (frac, int_part); frexp(x) -> (mantissa, exponent). Each component
 * is a separate wrapper so lowering can build the tuple from two scalar calls
 * (the os.path_split pattern), with no out-parameter ABI. */
double zap_math_modf_frac(double x) {
    double ip;
    return modf(x, &ip);
}
double zap_math_modf_ipart(double x) {
    double ip;
    (void)modf(x, &ip);
    return ip;
}
double zap_math_frexp_mant(double x) {
    int e;
    return frexp(x, &e);
}
int64_t zap_math_frexp_exp(double x) {
    int e;
    (void)frexp(x, &e);
    return (int64_t)e;
}

/* isclose(a, b, rel_tol, abs_tol) — CPython `math.isclose` semantics, as the
 * disjunction of three independent conditions (NOT a single folded maximum):
 *   |a-b| <= |rel_tol*b|  ||  |a-b| <= |rel_tol*a|  ||  |a-b| <= abs_tol
 * Folding the two tolerances into one `max(rel_tol*..., abs_tol)` is wrong when
 * `rel_tol` is NaN: the NaN would poison the maximum and hide a satisfiable
 * `abs_tol` (#1772). Identical values (incl. two equal infinities) are always
 * close; a lone infinity never is; a NaN operand is never close. A negative
 * tolerance raises ValueError. */
int64_t zap_math_isclose(double a, double b, double rel_tol, double abs_tol) {
    if (rel_tol < 0.0 || abs_tol < 0.0) {
        const char *m = "math.isclose(): tolerances must be non-negative";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (a == b) {
        return 1; /* exact equality, including +inf==+inf and -inf==-inf */
    }
    if (isinf(a) || isinf(b)) {
        return 0; /* a != b with an infinity involved is never close */
    }
    double diff = fabs(b - a);
    return (diff <= fabs(rel_tol * b) || diff <= fabs(rel_tol * a) || diff <= abs_tol) ? 1 : 0;
}

/* Integer-math helpers. gcd over unsigned words (INT64_MIN-safe magnitudes). */
static uint64_t zap_math_abs_u64(int64_t v) {
    return (v < 0) ? (~(uint64_t)v + 1ULL) : (uint64_t)v; /* two's-complement |v| */
}
static uint64_t zap_math_gcd_u64(uint64_t a, uint64_t b) {
    while (b != 0ULL) {
        uint64_t t = a % b;
        a = b;
        b = t;
    }
    return a;
}

/* Raise the shared "result does not fit in a 64-bit integer" ArithmeticError. */
__attribute__((noreturn)) static void zap_math_int_overflow(const char *who) {
    char buf[96];
    int n = snprintf(buf, sizeof buf, "%s: result exceeds the 64-bit integer range", who);
    if (n < 0) {
        n = 0;
    }
    zap_panic_typed(ZAP_EXC_ARITHMETIC_ERROR, zap_str_new(buf, (int64_t)n));
    abort(); /* unreachable: zap_panic_typed unwinds */
}

/* gcd(a, b): greatest common divisor of the magnitudes, always >= 0 (Python
 * `math.gcd`). gcd(0, 0) == 0. The only unrepresentable result,
 * gcd(INT64_MIN, 0) == 2**63, no longer wraps to a negative INT64_MIN (#1771):
 * it raises ArithmeticError, as `lcm` already does for its overflow. gcd never
 * returns a negative number. */
int64_t zap_math_gcd(int64_t a, int64_t b) {
    uint64_t g = zap_math_gcd_u64(zap_math_abs_u64(a), zap_math_abs_u64(b));
    if (g > (uint64_t)INT64_MAX) {
        zap_math_int_overflow("math.gcd()");
    }
    return (int64_t)g;
}

/* lcm(a, b): least common multiple of the magnitudes, always >= 0. lcm with a
 * zero operand is 0 (Python). Raises ArithmeticError if the result overflows. */
int64_t zap_math_lcm(int64_t a, int64_t b) {
    if (a == 0 || b == 0) {
        return 0;
    }
    uint64_t x = zap_math_abs_u64(a);
    uint64_t y = zap_math_abs_u64(b);
    uint64_t q = x / zap_math_gcd_u64(x, y); /* x / gcd, exact */
    if (q > (uint64_t)INT64_MAX / y) {
        zap_math_int_overflow("math.lcm()");
    }
    return (int64_t)(q * y);
}

/* factorial(n): n! for n >= 0. n < 0 raises ValueError; n > 20 overflows the
 * 64-bit range (21! > INT64_MAX) and raises ArithmeticError. */
int64_t zap_math_factorial(int64_t n) {
    if (n < 0) {
        const char *m = "math.factorial(): argument must be non-negative";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (n > 20) {
        zap_math_int_overflow("math.factorial()");
    }
    int64_t r = 1;
    for (int64_t i = 2; i <= n; i++) {
        r *= i; /* exact: 20! fits */
    }
    return r;
}

/* comb(n, k): binomial coefficient "n choose k". n, k >= 0 (else ValueError);
 * k > n yields 0. Exact and overflow-checked in pure uint64: each step keeps
 * `r == C(n, i+1)` by multiplying by (n-i) and dividing by (i+1), reducing the
 * two by their gcd first so `r` never exceeds the running coefficient (hence no
 * spurious overflow when the final value fits). ArithmeticError on true
 * overflow. */
int64_t zap_math_comb(int64_t n, int64_t k) {
    if (n < 0 || k < 0) {
        const char *m = "math.comb(): n and k must be non-negative";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (k > n) {
        return 0;
    }
    if (k > n - k) {
        k = n - k; /* symmetry: C(n, k) == C(n, n-k); minimize the loop */
    }
    uint64_t r = 1ULL;
    for (int64_t i = 0; i < k; i++) {
        uint64_t a = (uint64_t)(n - i); /* n-i > 0 for i < k <= n */
        uint64_t b = (uint64_t)(i + 1);
        uint64_t g = zap_math_gcd_u64(a, b);
        a /= g;
        b /= g;
        r /= b; /* exact: with gcd(a,b)==1 and b | r*a, b divides r */
        if (a != 0ULL && r > (uint64_t)INT64_MAX / a) {
            zap_math_int_overflow("math.comb()");
        }
        r *= a; /* r == C(n, i+1) <= final result, so this never overflows u64 */
    }
    return (int64_t)r;
}

/* perm(n, k): falling factorial n*(n-1)*...*(n-k+1) = n! / (n-k)!. n, k >= 0
 * (else ValueError); k > n yields 0. Overflow-checked -> ArithmeticError. */
int64_t zap_math_perm(int64_t n, int64_t k) {
    if (n < 0 || k < 0) {
        const char *m = "math.perm(): n and k must be non-negative";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (k > n) {
        return 0;
    }
    uint64_t r = 1ULL;
    for (int64_t i = 0; i < k; i++) {
        uint64_t a = (uint64_t)(n - i);
        if (a != 0ULL && r > (uint64_t)INT64_MAX / a) {
            zap_math_int_overflow("math.perm()");
        }
        r *= a;
    }
    return (int64_t)r;
}

/* isqrt(n): floor(sqrt(n)) for n >= 0 (n < 0 raises ValueError). The double
 * seed is corrected by at most a couple of integer steps, so the result is
 * exact across the whole 64-bit range (all divisions avoid r*r overflow). */
int64_t zap_math_isqrt(int64_t n) {
    if (n < 0) {
        const char *m = "math.isqrt(): argument must be non-negative";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    uint64_t x = (uint64_t)n;
    if (x == 0ULL) {
        return 0;
    }
    uint64_t r = (uint64_t)sqrt((double)x);
    if (r == 0ULL) {
        r = 1ULL; /* guard the x/r divisions below */
    }
    while (r > x / r) {
        r--; /* r*r > x: shrink until r*r <= x (division avoids overflow) */
    }
    while ((r + 1ULL) <= x / (r + 1ULL)) {
        r++; /* (r+1)^2 <= x: grow to the true floor */
    }
    return (int64_t)r;
}

/* List reductions over a ZapList[T] (element word count = list->len). The int
 * forms wrap on overflow, matching the `*`/`+` operators on `int`; the float
 * forms read each word back as a double. */
int64_t zap_math_prod_i64(void *l) {
    ZapList *list = (ZapList *)l;
    int64_t r = 1;
    for (int64_t i = 0; i < list->len; i++) {
        r *= list->data[i]; /* two's-complement wrap, as for `int` `*` */
    }
    return r;
}
double zap_math_prod_f64(void *l) {
    ZapList *list = (ZapList *)l;
    double r = 1.0;
    for (int64_t i = 0; i < list->len; i++) {
        r *= zap_f64_from_bits(list->data[i]);
    }
    return r;
}

/* fsum(xs): Shewchuk's exact floating-point summation (CPython `math.fsum`).
 * Maintains a set of non-overlapping partial sums whose exact total equals the
 * running sum; the final reduction rounds once, with a half-even correction
 * across the top two partials so a value such as [1e16, 1, 1e-16] rounds the way
 * IEEE round-half-even requires (#1772). Special/overflow handling matches
 * CPython:
 *   - a non-finite summand (inf / -inf / nan) is tracked separately; the finite
 *     partials are reset, and the result is that special total (so [1, inf] is
 *     inf) unless +inf and -inf both occur, which is `-inf + inf` -> ValueError;
 *   - an *intermediate* overflow of the finite partials (a finite summand
 *     producing a non-finite running value, e.g. [1e308, 1e308]) -> range error
 *     (ArithmeticError).
 * Defeats the rounding error a naive left-to-right sum accumulates
 * (e.g. [0.1]*10 -> exactly 1.0). */
double zap_math_fsum(void *l) {
    ZapList *list = (ZapList *)l;
    double stackbuf[64];
    double *partials = stackbuf;
    int cap = 64;
    int np = 0;
    int on_heap = 0;
    double special_sum = 0.0; /* accumulates inf/-inf/nan summands */
    double inf_sum = 0.0;     /* accumulates the infinite summands only */
    for (int64_t idx = 0; idx < list->len; idx++) {
        double x = zap_f64_from_bits(list->data[idx]);
        double xsave = x;
        int i = 0;
        for (int j = 0; j < np; j++) {
            double y = partials[j];
            if (fabs(x) < fabs(y)) {
                double t = x;
                x = y;
                y = t;
            }
            double hi = x + y;
            double lo = y - (hi - x); /* exact round-off of x + y */
            if (lo != 0.0) {
                partials[i++] = lo;
            }
            x = hi;
        }
        np = i;
        if (x != 0.0) {
            if (!isfinite(x)) {
                /* A non-finite running value arose either from intermediate
                 * overflow of finite summands (xsave finite) or from a
                 * non-finite summand (inf/nan). */
                if (isfinite(xsave)) {
                    if (on_heap) {
                        free(partials);
                    }
                    zap_math_range(); /* intermediate overflow in fsum */
                }
                if (isinf(xsave)) {
                    inf_sum += xsave;
                }
                special_sum += xsave;
                np = 0; /* reset the finite partials */
                continue;
            }
            if (np + 1 > cap) {
                int ncap = cap * 2;
                double *nb = (double *)malloc((size_t)ncap * sizeof(double));
                if (nb == NULL) {
                    if (on_heap) {
                        free(partials);
                    }
                    const char *m = "math.fsum(): out of memory";
                    zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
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
    if (special_sum != 0.0) {
        if (on_heap) {
            free(partials);
        }
        if (isnan(inf_sum)) {
            const char *m = "-inf + inf in fsum"; /* CPython ValueError */
            zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        }
        return special_sum; /* an inf (or nan) total, as in CPython */
    }
    /* Correctly-rounded reduction of the non-overlapping partials. Sum from the
     * top (largest magnitude first), stopping as soon as the addition becomes
     * inexact, then apply the half-even correction CPython uses. */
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

/* dist(p, q): Euclidean distance sqrt(sum((p_i - q_i)**2)) over two equal-length
 * float lists. Computed with scaling so it does not spuriously overflow or
 * underflow (#1772): the squared terms are divided by the largest |difference|
 * before summation, the sum uses Neumaier compensation, and the scale is
 * restored at the end. dist([1e200],[0]) is 1e200 (not inf) and dist([1e-200],
 * [0]) is 1e-200 (not 0). A non-finite difference follows IEEE: a +/-inf
 * difference makes the distance inf (even alongside a NaN, as in CPython); a NaN
 * difference with no inf makes it nan. A length mismatch raises ValueError. */
double zap_math_dist(void *pp, void *qq) {
    ZapList *p = (ZapList *)pp;
    ZapList *q = (ZapList *)qq;
    if (p->len != q->len) {
        const char *m = "math.dist(): both points must have the same number of dimensions";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    double max = 0.0;
    int found_nan = 0, found_inf = 0;
    for (int64_t i = 0; i < p->len; i++) {
        double d = fabs(zap_f64_from_bits(p->data[i]) - zap_f64_from_bits(q->data[i]));
        if (d != d) {
            found_nan = 1;
        } else if (isinf(d)) {
            found_inf = 1;
        } else if (d > max) {
            max = d;
        }
    }
    if (found_inf) return INFINITY; /* an infinite coordinate dominates, even with a NaN */
    if (found_nan) return NAN;
    if (max == 0.0) return 0.0; /* all coordinates equal (or no coordinates) */
    /* Neumaier-compensated sum of the scaled squares (csum + comp is exact). */
    double csum = 0.0, comp = 0.0;
    for (int64_t i = 0; i < p->len; i++) {
        double d = fabs(zap_f64_from_bits(p->data[i]) - zap_f64_from_bits(q->data[i])) / max;
        double term = d * d;
        double t = csum + term;
        if (fabs(csum) >= fabs(term)) {
            comp += (csum - t) + term;
        } else {
            comp += (term - t) + csum;
        }
        csum = t;
    }
    return max * sqrt(csum + comp);
}

/* sumprod(p, q): sum of the element-wise products of two equal-length lists.
 * A length mismatch raises ValueError. The int form wraps on overflow. */
int64_t zap_math_sumprod_i64(void *pp, void *qq) {
    ZapList *p = (ZapList *)pp;
    ZapList *q = (ZapList *)qq;
    if (p->len != q->len) {
        const char *m = "math.sumprod(): the sequences must have the same length";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t s = 0;
    for (int64_t i = 0; i < p->len; i++) {
        s += p->data[i] * q->data[i]; /* two's-complement wrap */
    }
    return s;
}
/* sumprod over two float lists uses extended ("double-length") precision, like
 * CPython (#1772): each product is computed exactly as a (hi, lo) pair via an
 * FMA (hi = x*y rounded, lo = fma(x, y, -hi) is the exact rounding error), and
 * the running total is a compensated TwoSum. So sumprod([0.1]*10, [1]*10) is
 * exactly 1.0 and sumprod([1e100, 1, -1e100], [1,1,1]) is exactly 1.0 (the naive
 * double accumulation loses the 1.0 entirely). */
double zap_math_sumprod_f64(void *pp, void *qq) {
    ZapList *p = (ZapList *)pp;
    ZapList *q = (ZapList *)qq;
    if (p->len != q->len) {
        const char *m = "math.sumprod(): the sequences must have the same length";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    double hi = 0.0; /* running compensated total */
    double lo = 0.0; /* accumulated low-order bits */
    for (int64_t i = 0; i < p->len; i++) {
        double x = zap_f64_from_bits(p->data[i]);
        double y = zap_f64_from_bits(q->data[i]);
        double prod = x * y;
        double perr = fma(x, y, -prod); /* exact product error: x*y == prod + perr */
        /* Knuth TwoSum of hi + prod (robust for unordered magnitudes). */
        double s = hi + prod;
        double bb = s - hi;
        double serr = (hi - (s - bb)) + (prod - bb);
        hi = s;
        lo += serr + perr;
    }
    return hi + lo;
}
/* sumprod over two lists with mixed int / float elements (#1774): each list's
 * words are read as doubles directly (is_float != 0) or converted from signed
 * int64 (is_float == 0). Same double-length accumulation as the all-float form,
 * so e.g. sumprod([1,2,3], [0.5,0.5,0.5]) is exact. */
double zap_math_sumprod_f64x(void *pp, int64_t p_is_float, void *qq, int64_t q_is_float) {
    ZapList *p = (ZapList *)pp;
    ZapList *q = (ZapList *)qq;
    if (p->len != q->len) {
        const char *m = "math.sumprod(): the sequences must have the same length";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    double hi = 0.0, lo = 0.0;
    for (int64_t i = 0; i < p->len; i++) {
        double x = p_is_float ? zap_f64_from_bits(p->data[i]) : (double)p->data[i];
        double y = q_is_float ? zap_f64_from_bits(q->data[i]) : (double)q->data[i];
        double prod = x * y;
        double perr = fma(x, y, -prod);
        double s = hi + prod;
        double bb = s - hi;
        double serr = (hi - (s - bb)) + (prod - bb);
        hi = s;
        lo += serr + perr;
    }
    return hi + lo;
}

/* --- random: xoshiro256** -------------------------------------------------- */
static uint64_t zap_rng_s[4];
static int zap_rng_seeded = 0;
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

/* Reseed from a 64-bit value. Caller holds `zap_rng_mu`. */
static void zap_rng_seed_locked(uint64_t seed) {
    uint64_t sm = seed;
    for (int i = 0; i < 4; i++) {
        zap_rng_s[i] = zap_splitmix64(&sm);
    }
    zap_rng_seeded = 1;
}

/* Autoseed from OS entropy on first use. Caller holds `zap_rng_mu`. */
static void zap_rng_ensure_locked(void) {
    if (!zap_rng_seeded) {
        zap_rng_seed_locked(zap_os_entropy_u64());
    }
}

static inline uint64_t zap_rotl(uint64_t x, int k) {
    return (x << k) | (x >> (64 - k));
}

/* xoshiro256** step. Caller holds `zap_rng_mu` and has ensured seeding. */
static uint64_t zap_rng_next_locked(void) {
    uint64_t *s = zap_rng_s;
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
static uint64_t zap_rng_bounded_locked(uint64_t n) {
    uint64_t threshold = (0ULL - n) % n;
    uint64_t r;
    do {
        r = zap_rng_next_locked();
    } while (r < threshold);
    return r % n;
}

void zap_random_seed(int64_t n) {
    zap_np_lock(&zap_rng_mu);
    zap_rng_seed_locked((uint64_t)n);
    zap_np_unlock(&zap_rng_mu);
}

/* A double in [0, 1): the top 53 bits scaled by 2^-53. */
double zap_random_f64(void) {
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked();
    uint64_t x = zap_rng_next_locked();
    zap_np_unlock(&zap_rng_mu);
    return (double)(x >> 11) * (1.0 / 9007199254740992.0); /* 2^53 */
}

double zap_random_uniform(double a, double b) {
    return a + (b - a) * zap_random_f64();
}

int64_t zap_random_randint(int64_t a, int64_t b) {
    if (b < a) {
        const char *m = "random.randint(a, b) requires a <= b";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    uint64_t span = (uint64_t)b - (uint64_t)a + 1ULL; /* inclusive, wrap-safe */
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked();
    uint64_t off = (span == 0ULL) /* a..b spans the full int64 width */
                       ? zap_rng_next_locked()
                       : zap_rng_bounded_locked(span);
    zap_np_unlock(&zap_rng_mu);
    uint64_t bits = (uint64_t)a + off;
    if (bits <= (uint64_t)INT64_MAX) {
        return (int64_t)bits;
    }
    return INT64_MIN + (int64_t)(bits - (UINT64_C(1) << 63));
}

/* A random valid index into a non-empty list (backs `random.choice`). */
int64_t zap_random_list_index(void *l) {
    ZapList *list = (ZapList *)l;
    if (list->len <= 0) {
        const char *m = "random.choice from an empty sequence";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked();
    uint64_t idx = zap_rng_bounded_locked((uint64_t)list->len);
    zap_np_unlock(&zap_rng_mu);
    return (int64_t)idx;
}

/* Fisher-Yates in place over the element words (works for any element kind;
 * pointer words keep their GC identity, only their positions change). */
void zap_random_shuffle(void *l) {
    ZapList *list = (ZapList *)l;
    zap_np_lock(&zap_rng_mu);
    zap_rng_ensure_locked();
    for (int64_t i = list->len - 1; i > 0; i--) {
        uint64_t j = zap_rng_bounded_locked((uint64_t)(i + 1));
        int64_t tmp = list->data[i];
        list->data[i] = list->data[(int64_t)j];
        list->data[(int64_t)j] = tmp;
    }
    zap_np_unlock(&zap_rng_mu);
}

