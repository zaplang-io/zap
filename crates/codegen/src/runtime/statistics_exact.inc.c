/* Finite binary64 values are integers in units of 2^-1074. The largest
 * significand in those units takes 2098 bits. With at most INT64_MAX samples,
 * the three-factor regression intercept and rounding intermediates take
 * fewer than 6490 bits.
 * Base-2^32 limbs keep rounding independent of long double and __int128. */
enum { ZAP_STATS_LIMBS = 208, ZAP_STATS_UNIT = 1074 };
typedef struct {
    uint32_t word[ZAP_STATS_LIMBS];
    unsigned len;
    int sign;
} ZapStatsInt;

static ZapStatsInt zap_stats_uint(uint64_t x) {
    ZapStatsInt value = {{(uint32_t)x, (uint32_t)(x >> 32)}, 0, 0};
    value.len = value.word[1] ? 2 : value.word[0] ? 1 : 0;
    value.sign = value.len != 0;
    return value;
}

static void zap_stats_trim(ZapStatsInt *value) {
    while (value->len && !value->word[value->len - 1]) {
        value->len--;
    }
    if (!value->len) {
        value->sign = 0;
    }
}

static ZapStatsInt zap_stats_shift(const ZapStatsInt *value, unsigned bits) {
    ZapStatsInt shifted = {0};
    if (!value->len) {
        return shifted;
    }
    unsigned offset = bits / 32;
    unsigned rest = bits % 32;
    uint64_t carry = 0;
    for (unsigned i = 0; i < value->len; i++) {
        uint64_t word = ((uint64_t)value->word[i] << rest) | carry;
        shifted.word[offset + i] = (uint32_t)word;
        carry = word >> 32;
    }
    shifted.len = offset + value->len;
    if (carry) {
        shifted.word[shifted.len++] = (uint32_t)carry;
    }
    shifted.sign = value->sign;
    return shifted;
}

static ZapStatsInt zap_stats_integer_word(int64_t x) {
    ZapStatsInt mantissa = zap_stats_uint(x < 0 ? 0 - (uint64_t)x : (uint64_t)x);
    if (x < 0) {
        mantissa.sign = -1;
    }
    return zap_stats_shift(&mantissa, ZAP_STATS_UNIT);
}

/* Caller separates NaNs and infinities before decoding. */
static ZapStatsInt zap_stats_real_word(int64_t word) {
    uint64_t bits = (uint64_t)word;
    uint64_t fraction = bits & ((UINT64_C(1) << 52) - 1);
    unsigned exponent = (unsigned)((bits >> 52) & 2047);
    if (exponent) {
        fraction |= UINT64_C(1) << 52;
    }
    ZapStatsInt mantissa = zap_stats_uint(fraction);
    if (fraction && word < 0) {
        mantissa.sign = -1;
    }
    return zap_stats_shift(&mantissa, exponent ? exponent - 1 : 0);
}

static int zap_stats_cmp_abs(const ZapStatsInt *a, const ZapStatsInt *b) {
    if (a->len != b->len) {
        return a->len < b->len ? -1 : 1;
    }
    for (unsigned i = a->len; i > 0; i--) {
        if (a->word[i - 1] != b->word[i - 1]) {
            return a->word[i - 1] < b->word[i - 1] ? -1 : 1;
        }
    }
    return 0;
}

static void zap_stats_add(ZapStatsInt *sum, const ZapStatsInt *term) {
    if (!term->sign) {
        return;
    }
    if (!sum->sign) {
        *sum = *term;
        return;
    }
    if (sum->sign == term->sign) {
        uint64_t carry = 0;
        unsigned len = sum->len > term->len ? sum->len : term->len;
        for (unsigned i = 0; i < len; i++) {
            uint64_t a = i < sum->len ? sum->word[i] : 0;
            uint64_t b = i < term->len ? term->word[i] : 0;
            uint64_t word = a + b + carry;
            sum->word[i] = (uint32_t)word;
            carry = word >> 32;
        }
        sum->len = len;
        if (carry) {
            sum->word[sum->len++] = (uint32_t)carry;
        }
        return;
    }
    int compare = zap_stats_cmp_abs(sum, term);
    const ZapStatsInt *large = compare >= 0 ? sum : term;
    const ZapStatsInt *small = compare >= 0 ? term : sum;
    ZapStatsInt difference = {0};
    difference.sign = large->sign;
    difference.len = large->len;
    uint64_t borrow = 0;
    for (unsigned i = 0; i < difference.len; i++) {
        uint64_t a = large->word[i];
        uint64_t b = (i < small->len ? small->word[i] : UINT64_C(0)) + borrow;
        difference.word[i] = (uint32_t)(a - b);
        borrow = a < b;
    }
    zap_stats_trim(&difference);
    *sum = difference;
}

static ZapStatsInt zap_stats_mul(const ZapStatsInt *a, const ZapStatsInt *b) {
    ZapStatsInt product = {0};
    if (!a->sign || !b->sign) {
        return product;
    }
    /* Skip low zero limbs left by aligning a significand to 2^-1074. */
    unsigned a_start = 0, b_start = 0;
    while (!a->word[a_start]) {
        a_start++;
    }
    while (!b->word[b_start]) {
        b_start++;
    }
    for (unsigned i = a_start; i < a->len; i++) {
        uint64_t carry = 0;
        for (unsigned j = b_start; j < b->len; j++) {
            uint64_t word = (uint64_t)a->word[i] * b->word[j] + product.word[i + j] + carry;
            product.word[i + j] = (uint32_t)word;
            carry = word >> 32;
        }
        product.word[i + b->len] = (uint32_t)carry;
    }
    product.len = a->len + b->len;
    product.sign = a->sign * b->sign;
    zap_stats_trim(&product);
    return product;
}

static int zap_stats_bits(const ZapStatsInt *value) {
    unsigned bits = (value->len - 1) * 32;
    for (uint32_t top = value->word[value->len - 1]; top; top >>= 1) {
        bits++;
    }
    return (int)bits;
}

/* Compare |a| * 2^scale with |b|. Comparing bit lengths first bounds the
 * size of the temporary, even when the scale is very large. */
static int zap_stats_cmp_scaled(const ZapStatsInt *a, int scale, const ZapStatsInt *b) {
    if (!a->len || !b->len) {
        return zap_stats_cmp_abs(a, b);
    }
    int a_bits = zap_stats_bits(a) + scale;
    int b_bits = zap_stats_bits(b);
    if (a_bits != b_bits) {
        return a_bits < b_bits ? -1 : 1;
    }
    if (scale >= 0) {
        ZapStatsInt shifted = zap_stats_shift(a, (unsigned)scale);
        return zap_stats_cmp_abs(&shifted, b);
    }
    ZapStatsInt shifted = zap_stats_shift(b, (unsigned)-scale);
    return zap_stats_cmp_abs(a, &shifted);
}

static int zap_stats_compare_cut(const ZapStatsInt *num, const ZapStatsInt *den,
                                 int scale, uint64_t cut, int take_root) {
    ZapStatsInt factor = zap_stats_uint(cut);
    if (take_root) {
        factor = zap_stats_mul(&factor, &factor);
    }
    ZapStatsInt product = zap_stats_mul(den, &factor);
    return zap_stats_cmp_scaled(num, scale, &product);
}

/* Locate the significand on the output binade's grid, then compare the exact
 * midpoint. Subnormals use the 2^-1074 grid. The root path compares squared
 * midpoints, so it never rounds a variance before taking the square root. */
static double zap_stats_round(const ZapStatsInt *num, const ZapStatsInt *den,
                              int base, int take_root) {
    if (!num->len) {
        return 0.0;
    }
    int difference = zap_stats_bits(num) - zap_stats_bits(den);
    int exponent = base + difference - (zap_stats_cmp_scaled(num, -difference, den) < 0);
    if (take_root) {
        exponent = exponent / 2 - (exponent < 0 && exponent % 2 != 0);
    }
    if (exponent > 1023) {
        return num->sign < 0 ? -INFINITY : INFINITY;
    }
    int grid = exponent - 52;
    if (grid < -ZAP_STATS_UNIT) {
        grid = -ZAP_STATS_UNIT;
    }
    int power = take_root ? 2 : 1;
    int scale = base - grid * power;
    uint64_t lo = 0, hi = UINT64_C(1) << 53;
    while (hi - lo > 1) {
        uint64_t mid = lo + (hi - lo) / 2;
        if (zap_stats_compare_cut(num, den, scale, mid, take_root) >= 0) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    int side = zap_stats_compare_cut(num, den, scale + power, 2 * lo + 1, take_root);
    if (side > 0 || (side == 0 && (lo & 1))) {
        lo++;
    }
    double result = ldexp((double)lo, grid);
    return num->sign < 0 ? -result : result;
}
