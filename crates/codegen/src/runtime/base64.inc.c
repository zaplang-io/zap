/* Base-N codecs. Included by zaprt.c after bytes.inc.c for zap_bytes_raise. */
static const char ZAP_B64_STD[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static const char ZAP_B64_URL[65] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/* encode(data, urlsafe, pad) -> str. `urlsafe` picks the `-_` alphabet; `pad`
 * adds the `=` padding to a multiple of 4 chars. */
void *zap_base64_encode(void *bp, int64_t urlsafe, int64_t pad) {
    const ZapStr *b = (const ZapStr *)bp;
    const unsigned char *d = (const unsigned char *)b->data;
    int64_t n = b->len;
    const char *alpha = urlsafe ? ZAP_B64_URL : ZAP_B64_STD;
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

/* The 6-bit value of a base64 character, or -1. Accepts both the standard
 * (`+`/`/`) and URL-safe (`-`/`_`) alphabets, so decode is lenient about which
 * variant it is given. */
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
    if (c == '+' || c == '-') {
        return 62;
    }
    if (c == '/' || c == '_') {
        return 63;
    }
    return -1;
}

/* Zap's short names allow completely omitted padding and ASCII space, tab,
 * CR and LF. Once padding starts it must complete the final group; no payload
 * may follow it. The urlsafe entry point uses the URL-safe decoder policy. */
void *zap_base64_decode(void *sp, int64_t urlsafe) {
    (void)urlsafe;
    const ZapStr *s = (const ZapStr *)sp;
    char *out = zap_buf(s->len / 4 * 3 + 3);
    int64_t outlen = 0;
    uint32_t acc = 0;
    int digits = 0;
    int padding = 0;
    for (int64_t i = 0; i < s->len; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (c == '\n' || c == '\r' || c == ' ' || c == '\t') {
            continue;
        }
        if (c == '=') {
            if (digits < 2 || ++padding > 4 - digits) {
                zap_bytes_raise("base64: incorrect padding");
            }
            continue;
        }
        if (padding) {
            zap_bytes_raise("base64: data after padding");
        }
        int v = zap_b64_val(c);
        if (v < 0) {
            zap_bytes_raise("base64: invalid character");
        }
        acc = (acc << 6) | (uint32_t)v;
        if (digits != 0) {
            out[outlen++] = (char)((acc >> (6 - digits * 2)) & 0xff);
        }
        digits = (digits + 1) % 4;
    }
    if (digits == 1 || (padding && padding != 4 - digits)) {
        zap_bytes_raise("base64: incorrect padding");
    }
    return zap_str_adopt(out, outlen);
}
