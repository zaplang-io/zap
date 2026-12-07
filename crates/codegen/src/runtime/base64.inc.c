/* Base-N codecs. Included by zaprt.c after bytes.inc.c for zap_bytes_raise. */
static const char ZAP_B64_STD[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static const char ZAP_B64_URL[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/* encode(data, urlsafe, pad) -> str. `urlsafe` picks the `-_` alphabet; `pad`
 * adds the `=` padding to a multiple of 4 chars. */
static int64_t zap_b64_encode_into(char *out, const unsigned char *d, int64_t n,
                                   const char *alpha, int pad) {
    int64_t o = 0;
    int64_t i = 0;
    while (n - i >= 3) {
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
    return o;
}

static void *zap_b64_encode(const ZapStr *b, const char *alpha, int pad) {
    int64_t groups = b->len / 3 + (b->len % 3 != 0);
    char *out = zap_buf(groups * 4 + 1);
    int64_t outlen = zap_b64_encode_into(out, (const unsigned char *)b->data, b->len, alpha, pad);
    return zap_str_adopt(out, outlen);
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

void *zap_base64_urlsafe_b64decode(void *sp, int64_t is_text) {
    zap_base64_check_ascii(sp, is_text);
    return zap_b64_decode(sp, ZAP_B64_DISCARD, (const unsigned char *)"-_");
}

/* RFC 2045 wraps after 76 encoded bytes (57 input bytes) and terminates
 * every nonempty line, including the last. */
void *zap_base64_encodebytes(void *bp) {
    const ZapStr *b = bp;
    int64_t groups = b->len / 3 + (b->len % 3 != 0);
    int64_t lines = b->len / 57 + (b->len % 57 != 0);
    char *out = zap_buf(groups * 4 + lines + 1);
    int64_t outlen = 0;
    for (int64_t i = 0; i < b->len;) {
        int64_t remaining = b->len - i;
        int64_t count = remaining < 57 ? remaining : 57;
        outlen += zap_b64_encode_into(out + outlen, (const unsigned char *)b->data + i,
                                      count, ZAP_B64_STD, 1);
        out[outlen++] = '\n';
        i += count;
    }
    return zap_str_adopt(out, outlen);
}

static const char ZAP_B16[] = "0123456789ABCDEF";
static const char ZAP_B32[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
static const char ZAP_B32HEX[] = "0123456789ABCDEFGHIJKLMNOPQRSTUV";

/* Base16 (4-bit digits) and Base32 (5-bit digits) share the RFC 4648
 * most-significant-bit-first packing rule. */
static void *zap_base_power_encode(const ZapStr *s, const char *alphabet, int width,
                                   int group) {
    int input_group = group * width / 8;
    int64_t groups = s->len / input_group + (s->len % input_group != 0);
    char *out = zap_buf(groups * group + 1);
    int64_t outlen = 0;
    uint32_t acc = 0;
    int bits = 0;
    unsigned int mask = (1u << width) - 1;
    for (int64_t i = 0; i < s->len; i++) {
        acc = (acc << 8) | (unsigned char)s->data[i];
        bits += 8;
        while (bits >= width) {
            bits -= width;
            out[outlen++] = alphabet[(acc >> bits) & mask];
        }
    }
    if (bits != 0) {
        out[outlen++] = alphabet[(acc << (width - bits)) & mask];
        while (outlen % group) {
            out[outlen++] = '=';
        }
    }
    return zap_str_adopt(out, outlen);
}

static void *zap_base_power_decode(const ZapStr *s, const char *alphabet, int width,
                                   int64_t end, int64_t casefold, const ZapStr *map01) {
    char *out = zap_buf(end / 8 * width + end % 8 * width / 8 + 1);
    int64_t outlen = 0;
    uint32_t acc = 0;
    int bits = 0;
    for (int64_t i = 0; i < end; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (map01) {
            if (c == '0') {
                c = 'O';
            } else if (c == '1') {
                c = (unsigned char)map01->data[0];
            }
        }
        if (casefold && c >= 'a' && c <= 'z') {
            c = (unsigned char)(c - 'a' + 'A');
        }
        const char *digit = memchr(alphabet, c, (size_t)1 << width);
        if (!digit) {
            zap_bytes_raise("base64: invalid character");
        }
        acc = (acc << width) | (uint32_t)(digit - alphabet);
        bits += width;
        if (bits >= 8) {
            bits -= 8;
            out[outlen++] = (char)((acc >> bits) & 0xff);
        }
    }
    return zap_str_adopt(out, outlen);
}

void *zap_base64_b16encode(void *bp) {
    return zap_base_power_encode(bp, ZAP_B16, 4, 2);
}

void *zap_base64_b16decode(void *sp, int64_t casefold) {
    const ZapStr *s = sp;
    if (s->len % 2) {
        zap_bytes_raise("base64: odd-length Base16 input");
    }
    return zap_base_power_decode(s, ZAP_B16, 4, s->len, casefold, NULL);
}

void *zap_base64_b32encode(void *bp, int64_t extended_hex) {
    return zap_base_power_encode(bp, extended_hex ? ZAP_B32HEX : ZAP_B32, 5, 8);
}

void *zap_base64_b32decode(void *sp, int64_t casefold, void *map, int64_t extended_hex) {
    const ZapStr *s = sp;
    const ZapStr *map01 = map;
    if (map01 && map01->len != 1) {
        zap_bytes_raise("base64: map01 must contain exactly one character");
    }
    if (s->len % 8) {
        zap_bytes_raise("base64: incorrect Base32 padding");
    }
    int64_t end = s->len;
    while (end > 0 && s->data[end - 1] == '=') {
        end--;
    }
    switch (s->len - end) {
        case 0: case 1: case 3: case 4: case 6:
            break;
        default:
            zap_bytes_raise("base64: incorrect Base32 padding");
    }
    return zap_base_power_decode(s, extended_hex ? ZAP_B32HEX : ZAP_B32, 5, end,
                                 casefold, map01);
}
