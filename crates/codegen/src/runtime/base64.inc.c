/* Base-N codecs. Included by zaprt.c after bytes.inc.c for zap_bytes_raise. */
static const char ZAP_B64_STD[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static const char ZAP_B64_URL[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/* encode(data, urlsafe, pad) -> str. `urlsafe` picks the `-_` alphabet; `pad`
 * adds the `=` padding to a multiple of 4 chars. */
static void *zap_b64_encode(const ZapStr *b, const char *alpha, int pad) {
    const unsigned char *d = (const unsigned char *)b->data;
    int64_t n = b->len;
    int64_t groups = (n + 2) / 3;
    char *out = (char *)zap_buf(groups * 4 + 1);
    int64_t o = 0;
    int64_t i = 0;
    while (i + 3 <= n) {
        uint32_t v =
            ((uint32_t)d[i] << 16) | ((uint32_t)d[i + 1] << 8) | (uint32_t)d[i + 2];
        out[o++] = alpha[(v >> 18) & 0x3F];
        out[o++] = alpha[(v >> 12) & 0x3F];
        out[o++] = alpha[(v >> 6) & 0x3F];
        out[o++] = alpha[v & 0x3F];
        i += 3;
    }
    int64_t rem = n - i;
    if (rem == 1) {
        uint32_t v = (uint32_t)d[i] << 16;
        out[o++] = alpha[(v >> 18) & 0x3F];
        out[o++] = alpha[(v >> 12) & 0x3F];
        if (pad) {
            out[o++] = '=';
            out[o++] = '=';
        }
    } else if (rem == 2) {
        uint32_t v = ((uint32_t)d[i] << 16) | ((uint32_t)d[i + 1] << 8);
        out[o++] = alpha[(v >> 18) & 0x3F];
        out[o++] = alpha[(v >> 12) & 0x3F];
        out[o++] = alpha[(v >> 6) & 0x3F];
        if (pad) {
            out[o++] = '=';
        }
    }
    return zap_str_adopt(out, o);
}

void *zap_base64_encode(void *bp, int64_t urlsafe, int64_t pad) {
    return zap_b64_encode(bp, urlsafe ? ZAP_B64_URL : ZAP_B64_STD, pad != 0);
}

static void zap_b64_check_altchars(const ZapStr *altchars) {
    if (altchars && altchars->len != 2) {
        zap_bytes_raise("base64: altchars must contain exactly two bytes");
    }
}

void *zap_base64_b64encode(void *bp, void *alt) {
    const ZapStr *altchars = alt;
    zap_b64_check_altchars(altchars);
    char alphabet[sizeof(ZAP_B64_STD)];
    memcpy(alphabet, ZAP_B64_STD, sizeof(alphabet));
    if (altchars) {
        alphabet[62] = altchars->data[0];
        alphabet[63] = altchars->data[1];
    }
    return zap_b64_encode(bp, alphabet, 1);
}

/* Encoded text must be ASCII. A bytes input may contain arbitrary octets,
 * whose handling depends on the decoder and its options. */
static void zap_base64_check_ascii(const ZapStr *s, int64_t is_text) {
    if (is_text) {
        for (int64_t i = 0; i < s->len; i++) {
            if ((unsigned char)s->data[i] >= 128) {
                zap_bytes_raise("base64: encoded text must be ASCII");
            }
        }
    }
}

/* The 6-bit value of a standard Base64 character, or -1. */
static int zap_b64_val(unsigned char c) {
    if (c >= 'A' && c <= 'Z') {
        return c - 'A';
    }
    if (c >= 'a' && c <= 'z') {
        return c - 'a' + 26;
    }
    if (c >= '0' && c <= '9') {
        return c - '0' + 52;
    }
    if (c == '+') {
        return 62;
    }
    if (c == '/') {
        return 63;
    }
    return -1;
}

enum ZapB64DecodeMode {
    ZAP_B64_LEGACY,    /* padding optional; ignore only space, tab, CR and LF */
    ZAP_B64_DISCARD,   /* CPython default; skip junk and stop at terminal padding */
    ZAP_B64_VALIDATE,  /* require padding where needed and reject junk */
};

static void *zap_b64_decode(const ZapStr *s, enum ZapB64DecodeMode mode,
                            const unsigned char *altchars) {
    char *out = zap_buf(s->len / 4 * 3 + 3);
    int64_t outlen = 0;
    uint32_t acc = 0;
    int digits = 0;
    int padding = 0;
    for (int64_t i = 0; i < s->len; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (altchars) {
            /* Like bytes.translate, a repeated key takes its last mapping. */
            if (c == altchars[1]) {
                c = '/';
            } else if (c == altchars[0]) {
                c = '+';
            }
        }
        if (c == '=') {
            if (digits < 2) {
                if (mode != ZAP_B64_DISCARD) {
                    zap_bytes_raise("base64: incorrect padding");
                }
                continue;
            }
            if (++padding == 4 - digits && mode != ZAP_B64_LEGACY) {
                if (mode == ZAP_B64_VALIDATE && i + 1 != s->len) {
                    zap_bytes_raise("base64: data after padding");
                }
                return zap_str_adopt(out, outlen);
            }
            if (padding > 4 - digits) {
                zap_bytes_raise("base64: incorrect padding");
            }
            continue;
        }
        int v = zap_b64_val(c);
        if (v < 0) {
            if (mode == ZAP_B64_DISCARD ||
                (mode == ZAP_B64_LEGACY &&
                 (c == '\n' || c == '\r' || c == ' ' || c == '\t'))) {
                continue;
            }
            zap_bytes_raise("base64: invalid character");
        }
        if (padding && mode != ZAP_B64_DISCARD) {
            zap_bytes_raise("base64: data after padding");
        }
        padding = 0;
        acc = (acc << 6) | (uint32_t)v;
        if (digits != 0) {
            out[outlen++] = (char)((acc >> (6 - digits * 2)) & 0xff);
        }
        digits = (digits + 1) % 4;
    }
    if (digits == 1 ||
        (mode == ZAP_B64_LEGACY ? (padding && padding != 4 - digits) : digits != 0)) {
        zap_bytes_raise("base64: incorrect padding");
    }
    return zap_str_adopt(out, outlen);
}

void *zap_base64_decode(void *sp, int64_t urlsafe) {
    return zap_b64_decode(sp, ZAP_B64_LEGACY, urlsafe ? (const unsigned char *)"-_" : NULL);
}

void *zap_base64_b64decode(void *sp, void *alt, int64_t validate, int64_t is_text) {
    const ZapStr *altchars = alt;
    zap_b64_check_altchars(altchars);
    zap_base64_check_ascii(sp, is_text);
    return zap_b64_decode(sp, validate ? ZAP_B64_VALIDATE : ZAP_B64_DISCARD,
                          altchars ? (const unsigned char *)altchars->data : NULL);
}
