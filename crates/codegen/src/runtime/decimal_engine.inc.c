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
        parsed.min_width > 10000 || parsed.prec > 10000) {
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
        if ((parsed.type == 'f' || parsed.type == 'F' || parsed.type == '%') &&
            !mpd_isspecial(input) && input->exp > 10000) {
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
