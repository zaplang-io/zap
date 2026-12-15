/* Exact arithmetic and formatting for the Decimal prelude. The upstream
 * engine uses the portable ANSI 64-bit backend, including on Win64. */
#define CONFIG_64 1
#define ANSI 1
#if defined(__SIZEOF_INT128__)
#define HAVE_UINT128_T 1
#endif
#include "../mpdecimal/basearith.c"
#include "../mpdecimal/context.c"
#include "../mpdecimal/constants.c"
#include "../mpdecimal/convolute.c"
#include "../mpdecimal/crt.c"
#include "../mpdecimal/mpdecimal.c"
#include "../mpdecimal/mpsignal.c"
#include "../mpdecimal/difradix2.c"
#include "../mpdecimal/fnt.c"
#include "../mpdecimal/fourstep.c"
#include "../mpdecimal/io.c"
#include "../mpdecimal/mpalloc.c"
#include "../mpdecimal/numbertheory.c"
#include "../mpdecimal/sixstep.c"
#include "../mpdecimal/transpose.c"

/* Match the default Decimal exceptions. Underflow rounds to a subnormal
 * value or signed zero, so it must not prevent the result from escaping. */
static const uint32_t zap_decimal_errors = MPD_Errors | MPD_Overflow;
static const mpd_ssize_t zap_decimal_format_limit = 10000;

/* Temporary storage owned by libmpdec is released before a typed unwind. */
static char *zap_decimal_text(const ZapStr *s) {
    char *copy = (char *)malloc((size_t)s->len + 1);
    if (!copy) return NULL;
    memcpy(copy, s->data, (size_t)s->len);
    copy[s->len] = '\0';
    return copy;
}

static mpd_t *zap_decimal_read(const ZapStr *value, uint32_t *status) {
    char *text = zap_decimal_text(value);
    if (!text) {
        *status |= MPD_Malloc_error;
        return NULL;
    }
    mpd_t *input = mpd_qnew();
    if (input) {
        mpd_qset_string_exact(input, text, status);
    } else {
        *status |= MPD_Malloc_error;
    }
    free(text);
    return input;
}

static void zap_decimal_raise(uint32_t status, const char *message) {
    int type = ZAP_EXC_VALUE_ERROR;
    if (status & MPD_Malloc_error) type = ZAP_EXC_MEMORY_ERROR;
    else if (status & MPD_Division_by_zero) type = ZAP_EXC_ZERO_DIVISION_ERROR;
    else if (status & MPD_Overflow) type = ZAP_EXC_OVERFLOW_ERROR;
    zap_panic_typed(type, zap_str_new(message, (int64_t)strlen(message)));
}

void *zap_decimal_format(void *value, void *spec) {
    uint32_t status = 0;
    char *format = zap_decimal_text((const ZapStr *)spec);
    mpd_spec_t parsed;
    if (!format || !mpd_parse_fmt_str(&parsed, format, 1) ||
        parsed.min_width > zap_decimal_format_limit || parsed.prec > zap_decimal_format_limit) {
        status = format ? MPD_Invalid_operation : MPD_Malloc_error;
        free(format);
        zap_decimal_raise(status, "decimal: invalid or oversized format specification");
        return NULL;
    }
    free(format);
    mpd_t *input = zap_decimal_read((const ZapStr *)value, &status);
    char *output = NULL;
    if (input && !status) {
        mpd_context_t ctx;
        mpd_defaultcontext(&ctx);
        ctx.round = MPD_ROUND_HALF_EVEN;
        int fixed = parsed.type == 'f' || parsed.type == 'F' || parsed.type == '%';
        mpd_ssize_t fixed_exp = input->exp + (parsed.type == '%' ? 2 : 0);
        /* An explicit fractional precision bounds the small-value expansion.
         * Include percent's two-place shift when checking the fixed scale. */
        if (fixed && !mpd_isspecial(input) &&
            (fixed_exp > zap_decimal_format_limit ||
             (parsed.prec < 0 && fixed_exp < -zap_decimal_format_limit))) {
            status = MPD_Invalid_operation;
        } else {
            output = mpd_qformat_spec(input, &parsed, &ctx, &status);
        }
    }
    if (input) mpd_del(input);
    if (!output) {
        zap_decimal_raise(status, "decimal: could not format value within the decimal limits");
        return NULL;
    }
    void *result = zap_str_new(output, (int64_t)strlen(output));
    mpd_free(output);
    return result;
}

typedef void (*ZapDecimalUnary)(mpd_t *, const mpd_t *, const mpd_context_t *, uint32_t *);

static void zap_decimal_transcendental(ZapDecimalUnary fn, mpd_t *result,
                                      const mpd_t *value, const mpd_context_t *ctx,
                                      uint32_t *status) {
    if (ctx->round == MPD_ROUND_HALF_EVEN) {
        fn(result, value, ctx, status);
        return;
    }
    mpd_t *upper = mpd_qnew();
    if (!upper) {
        *status |= MPD_Malloc_error;
        return;
    }
    mpd_context_t work = *ctx;
    work.round = MPD_ROUND_HALF_EVEN;
    /* The engine gives a properly rounded half-even result. The two adjacent
     * values enclose the exact answer. Accept a directed rounding only when
     * both ends round to the same value at the requested precision. */
    for (int guard = 16; guard <= 8192; guard *= 2) {
        uint32_t step = 0;
        work.prec = ctx->prec + guard;
        fn(result, value, &work, &step);
        if ((step & zap_decimal_errors) || mpd_isspecial(result) || !(step & MPD_Inexact)) {
            *status |= step;
            if (!(*status & zap_decimal_errors)) mpd_qfinalize(result, ctx, status);
            mpd_del(upper);
            return;
        }
        if ((step & MPD_Underflow) && mpd_iszero(result)) {
            /* The exact value is nonzero and smaller than one work unit.
             * Use a work unit with its sign so directed rounding can choose
             * the smallest target subnormal instead of rounding exact zero. */
            if (mpd_isnegative(result)) mpd_qnext_minus(result, result, &work, &step);
            else mpd_qnext_plus(result, result, &work, &step);
            mpd_qfinalize(result, ctx, &step);
            *status |= step;
            mpd_del(upper);
            return;
        }
        mpd_qnext_plus(upper, result, &work, &step);
        mpd_qnext_minus(result, result, &work, &step);
        mpd_qfinalize(upper, ctx, &step);
        mpd_qfinalize(result, ctx, &step);
        if ((step & zap_decimal_errors) || mpd_qcmp(result, upper, &step) == 0) {
            *status |= step;
            mpd_del(upper);
            return;
        }
    }
    mpd_del(upper);
    *status |= MPD_Invalid_operation;
}

static int zap_decimal_rounding(const ZapStr *mode) {
    static const struct { const char *name; int tag; } modes[] = {
        {"ROUND_HALF_EVEN", MPD_ROUND_HALF_EVEN}, {"ROUND_HALF_UP", MPD_ROUND_HALF_UP},
        {"ROUND_HALF_DOWN", MPD_ROUND_HALF_DOWN}, {"ROUND_DOWN", MPD_ROUND_DOWN},
        {"ROUND_UP", MPD_ROUND_UP}, {"ROUND_FLOOR", MPD_ROUND_FLOOR},
        {"ROUND_CEILING", MPD_ROUND_CEILING}, {"ROUND_05UP", MPD_ROUND_05UP},
    };
    for (size_t i = 0; i < sizeof(modes) / sizeof(*modes); ++i) {
        size_t len = strlen(modes[i].name);
        if ((uint64_t)mode->len == len && !memcmp(mode->data, modes[i].name, len))
            return modes[i].tag;
    }
    return -1;
}

typedef void (*ZapDecimalBinary)(mpd_t *, const mpd_t *, const mpd_t *,
                                 const mpd_context_t *, uint32_t *);

static void zap_decimal_dispatch(const char *op, mpd_t *result, const mpd_t *a,
                                 const mpd_t *b, const mpd_t *c, const mpd_context_t *ctx,
                                 uint32_t *status) {
    static const struct { const char *name; ZapDecimalUnary fn; } transcendental[] = {
        {"sqrt", mpd_qsqrt}, {"exp", mpd_qexp}, {"ln", mpd_qln}, {"log10", mpd_qlog10},
    };
    static const struct { const char *name; ZapDecimalBinary fn; } binary[] = {
        {"scaleb", mpd_qscaleb},
        {"add", mpd_qadd}, {"subtract", mpd_qsub}, {"multiply", mpd_qmul},
        {"divide", mpd_qdiv}, {"divide_int", mpd_qdivint}, {"remainder", mpd_qrem},
        {"remainder_near", mpd_qrem_near}, {"power", mpd_qpow}, {"quantize", mpd_qquantize},
        {"min", mpd_qmin}, {"max", mpd_qmax}, {"min_mag", mpd_qmin_mag}, {"max_mag", mpd_qmax_mag},

    };
    for (size_t i = 0; i < sizeof(transcendental) / sizeof(*transcendental); ++i) {
        if (!strcmp(op, transcendental[i].name)) {
            zap_decimal_transcendental(transcendental[i].fn, result, a, ctx, status);
            return;
        }
    }
    for (size_t i = 0; b && i < sizeof(binary) / sizeof(*binary); ++i) {
        if (!strcmp(op, binary[i].name)) {
            binary[i].fn(result, a, b, ctx, status);
            return;
        }
    }
    if (!strcmp(op, "logb")) mpd_qlogb(result, a, ctx, status);
    else if (!strcmp(op, "plus")) mpd_qplus(result, a, ctx, status);
    else if (!strcmp(op, "minus")) mpd_qminus(result, a, ctx, status);
    else if (!strcmp(op, "abs")) mpd_qabs(result, a, ctx, status);
    else if (!strcmp(op, "normalize")) mpd_qreduce(result, a, ctx, status);
    else if (!strcmp(op, "integral")) mpd_qround_to_int(result, a, ctx, status);
    else if (b && !strcmp(op, "compare")) mpd_qcompare(result, a, b, ctx, status);
    else if (b && !strcmp(op, "compare_total")) mpd_compare_total(result, a, b);

    else if (b && c && !strcmp(op, "fma")) mpd_qfma(result, a, b, c, ctx, status);
    else *status |= MPD_Invalid_operation;
}

void *zap_decimal_eval(void *operation, void *first, void *second, void *third,
                       int64_t precision, void *rounding) {
    const int mode = zap_decimal_rounding(rounding);
    if (precision < 1 || precision > 10000 || mode < 0) {
        zap_decimal_raise(0, "decimal: invalid precision or rounding mode");
        return NULL;
    }
    uint32_t status = 0;
    char *op = zap_decimal_text(operation);
    mpd_t *a = zap_decimal_read(first, &status);
    mpd_t *b = ((ZapStr *)second)->len ? zap_decimal_read(second, &status) : NULL;
    mpd_t *c = ((ZapStr *)third)->len ? zap_decimal_read(third, &status) : NULL;
    mpd_t *result = mpd_qnew();
    char *output = NULL;
    if (!op || !result) status |= MPD_Malloc_error;
    if (!status) {
        mpd_context_t ctx;
        mpd_defaultcontext(&ctx);
        ctx.prec = precision;
        ctx.emax = 1000000000;
        ctx.emin = -1000000000;
        ctx.round = mode;
        ctx.allcr = 1;
        if (b && mpd_isinfinite(b) && !mpd_isspecial(a) && !strcmp(op, "divide")) {
            /* Python's default preferred exponent for a finite value over
             * Infinity is Etiny. Keep that scale for this special operation. */
            ctx.emin = -999999;
        }
        zap_decimal_dispatch(op, result, a, b, c, &ctx, &status);
        if (!(status & zap_decimal_errors)) output = mpd_to_sci(result, 1);
    }
    free(op);
    if (a) mpd_del(a);
    if (b) mpd_del(b);
    if (c) mpd_del(c);
    if (result) mpd_del(result);
    if (!output) {
        zap_decimal_raise(status ? status : MPD_Malloc_error, "decimal: invalid mathematical result");
        return NULL;
    }
    void *text = zap_str_new(output, (int64_t)strlen(output));
    mpd_free(output);
    return text;
}
