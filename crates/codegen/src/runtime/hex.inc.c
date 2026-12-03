/* Hex codecs (#337, #1932). Included by zaprt.c after bytes.inc.c and
 * bytearray.inc.c. Inputs are whole strings or bytearrays, or a byte range
 * over an immutable bytes object. */
static int64_t zap_hex_input_len(const void *data, int64_t len, int64_t is_bytearray) {
    if (len >= 0) {
        return len;
    }
    return is_bytearray ? ((const ZapByteArray *)data)->len : ((const ZapStr *)data)->len;
}

static const unsigned char *zap_hex_input_data(const void *data, int64_t off,
                                               int64_t is_bytearray) {
    /* `off` is honored for every buffer kind so a borrowed byte window is read
     * from its start. Today only the immutable-`bytes` path supplies a nonzero
     * `off` (a `bytesview`); the `bytearray` and whole-`bytes` callers pass 0.
     * Honoring `off` on the bytearray branch too keeps the helper correct if a
     * windowed `bytearray` is ever lowered, instead of silently dropping the
     * offset. `zap_hex_input_len` already honors an explicit window `len`.
     * A bytearray's `data` is NULL when empty (len 0), and pointer arithmetic
     * on NULL — even `NULL + 0` — is undefined, so guard the offset there; the
     * empty case reads nothing. A `ZapStr`'s `data` is an inline flexible-array
     * member, never NULL, so its branch needs no guard. */
    if (is_bytearray) {
        const char *base = ((const ZapByteArray *)data)->data;
        return (const unsigned char *)(base ? base + off : base);
    }
    return (const unsigned char *)((const ZapStr *)data)->data + off;
}

/* sep_kind: 0 = omitted, 1 = bytes, 2 = str. A text separator has one
 * code point before the ASCII check. The value zero is a valid separator. */
static unsigned char zap_hex_separator(const ZapStr *sep, int64_t sep_kind) {
    const char *message = "sep must be length 1.";
    if (sep && sep->len > 0) {
        unsigned char first = (unsigned char)sep->data[0];
        int width = sep_kind == 2 ? zap_utf8_width(first) : 1;
        if (sep->len == width) {
            if (first < 128) {
                return first;
            }
            message = "sep must be ASCII.";
        }
    }
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(message, (int64_t)strlen(message)));
    abort();
}

void *zap_hex_encode(void *data, int64_t off, int64_t len, int64_t is_bytearray,
                     void *sep, int64_t sep_kind, int64_t group) {
    static const char hex[] = "0123456789abcdef";
    unsigned char separator = sep_kind ? zap_hex_separator((const ZapStr *)sep, sep_kind) : 0;
    int64_t n = zap_hex_input_len(data, len, is_bytearray);
    /* Bound the magnitude before negating so INT64_MIN never overflows. */
    int64_t step = 0;
    if (sep_kind && group != 0 && group < n && group > -n) {
        step = group < 0 ? -group : group;
    }
    int64_t separators = step ? (n - 1) / step : 0;
    if (n > (INT64_MAX - (int64_t)sizeof(ZapStr) - separators) / 2) {
        const char *message = "hex encoding is too large";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_str_new(message, (int64_t)strlen(message)));
        abort();
    }
    ZapStr *out = zap_str_alloc(2 * n + separators);
    /* Read bytearray's separate buffer after the output allocation. */
    const unsigned char *src = zap_hex_input_data(data, off, is_bytearray);
    int64_t boundary = step;
    if (step && group > 0) {
        boundary = (n - 1) % step + 1;
    }
    int64_t o = 0;
    for (int64_t i = 0; i < n; i++) {
        if (step && i == boundary) {
            out->data[o++] = (char)separator;
            boundary += step;
        }
        out->data[o++] = hex[src[i] >> 4];
        out->data[o++] = hex[src[i] & 0xF];
    }
    return out;
}

static int zap_hex_val(unsigned char c) {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return c - 'a' + 10;
    }
    if (c >= 'A' && c <= 'F') {
        return c - 'A' + 10;
    }
    return -1;
}

/* Strict transfer decoding keeps the established errors for existing callers. */
void *zap_hex_decode(void *data, int64_t off, int64_t len, int64_t is_bytearray) {
    int64_t n = zap_hex_input_len(data, len, is_bytearray);
    if (n % 2 != 0) {
        zap_bytes_raise("hex.decode: odd-length hex string");
    }
    ZapStr *out = zap_str_alloc(n / 2);
    const unsigned char *src = zap_hex_input_data(data, off, is_bytearray);
    for (int64_t i = 0; i < out->len; i++) {
        int hi = zap_hex_val(src[i * 2]);
        int lo = zap_hex_val(src[i * 2 + 1]);
        if (hi < 0 || lo < 0) {
            zap_bytes_raise("hex.decode: invalid hex digit");
        }
        out->data[i] = (char)((hi << 4) | lo);
    }
    return out;
}

/* fromhex skips exactly the six ASCII whitespace characters, before a pair. */
static int zap_hex_whitespace(unsigned char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

static _Noreturn void zap_fromhex_invalid(int64_t pos) {
    char message[96];
    int len = snprintf(message, sizeof(message),
                       "non-hexadecimal number found in fromhex() arg at position %lld",
                       (long long)pos);
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(message, len));
    abort();
}

static int64_t zap_fromhex_write(const ZapStr *s, char *out) {
    const unsigned char *src = (const unsigned char *)s->data;
    int64_t written = 0;
    for (int64_t i = 0; i < s->len;) {
        if (zap_hex_whitespace(src[i])) {
            i++;
            continue;
        }
        int hi = zap_hex_val(src[i]);
        if (hi < 0) {
            zap_fromhex_invalid(i);
        }
        i++;
        int lo = i < s->len ? zap_hex_val(src[i]) : -1;
        if (lo < 0) {
            zap_fromhex_invalid(i);
        }
        i++;
        out[written++] = (char)((hi << 4) | lo);
    }
    return written;
}

void *zap_bytes_fromhex(void *data, int64_t as_bytearray) {
    const ZapStr *s = (const ZapStr *)data;
    if (!s) {
        const char *message = "fromhex() requires a string";
        zap_panic_typed(ZAP_EXC_NULL_REFERENCE_ERROR, zap_str_new(message, (int64_t)strlen(message)));
        abort();
    }
    int64_t capacity = s->len / 2;
    if (as_bytearray) {
        ZapByteArray *out = (ZapByteArray *)zap_bytearray_new();
        zap_bytearray_reserve(out, capacity);
        out->len = zap_fromhex_write(s, out->data);
        return out;
    }
    ZapStr *out = zap_str_alloc(capacity);
    out->len = zap_fromhex_write(s, out->data);
    return out;
}
