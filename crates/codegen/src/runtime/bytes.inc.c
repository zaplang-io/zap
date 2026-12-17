/* zap runtime fragment: bytes.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * `bytes` (ticket #337) reuses the ZapStr length-prefixed byte buffer.
 * These entry points provide byte-wise indexing, slicing, decoding and
 * construction from a list of ints. Every
 * result is a freshly allocated ZapStr over a pointer-free leaf buffer, so the
 * precise collector traces it correctly. `bytes` and `str` share the ZapStr
 * object — the only runtime distinction is these byte-wise helpers.
 * =========================================================================== */

/* Raise a catchable ValueError carrying `msg` (so a bad codec input behaves
 * like `raise`: a `try/except` can catch it, and an uncaught one exits 1 with
 * the message, ticket #337). Never returns. */
__attribute__((noreturn)) static void zap_bytes_raise(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    abort(); /* unreachable after unwinding */
}

/* b[i] -> the byte at byte index `i` as an int64 in 0..=255. Negative indices
 * count from the end; out-of-range faults (matches zap_str_index behavior). */
int64_t zap_bytes_index(void *bp, int64_t idx) {
    const ZapStr *b = (const ZapStr *)bp;
    int64_t n = b->len;
    if (idx < 0) {
        idx += n;
    }
    if (idx < 0 || idx >= n) {
        const char *m = "bytes index out of range";
        zap_panic_typed(ZAP_EXC_INDEX_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    return (int64_t)(unsigned char)b->data[idx];
}

/* b[lo:hi:step] -> bytes, Python slice semantics by byte. Mirrors
 * zap_str_slice but indexes raw bytes (no UTF-8 decoding). */
void *zap_bytes_slice(void *bp, int64_t lo, int64_t hi, int64_t step, int64_t has_lo,
                      int64_t has_hi, int64_t has_step) {
    const ZapStr *b = (const ZapStr *)bp;
    int64_t n = b->len;
    int64_t st = has_step ? step : 1;
    if (st == 0) {
        const char *m = "slice step cannot be zero";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t start;
    int64_t stop;
    if (st > 0) {
        start = has_lo ? zap_slice_pos(lo, n) : 0;
        stop = has_hi ? zap_slice_pos(hi, n) : n;
    } else {
        start = has_lo ? zap_slice_neg(lo, n) : n - 1;
        stop = has_hi ? zap_slice_neg(hi, n) : -1;
    }
    if (st == 1) {
        if (start >= stop) {
            return zap_str_new("", 0);
        }
        return zap_str_new(b->data + start, stop - start);
    }
    char *buf = (char *)zap_buf(n > 0 ? n : 1);
    int64_t outlen = 0;
    for (int64_t k = start; (st > 0) ? (k < stop) : (k > stop); k += st) {
        buf[outlen++] = b->data[k];
    }
    return zap_str_adopt(buf, outlen);
}

/* bytes([...]): build bytes from a list of int64 element words, each validated
 * to lie in 0..=255 (raises ValueError). */
void *zap_bytes_from_list(void *lp) {
    ZapList *l = (ZapList *)lp;
    int64_t n = l->len;
    char *buf = (char *)zap_buf(n > 0 ? n : 1);
    for (int64_t i = 0; i < n; i++) {
        int64_t v = l->data[i];
        if (v < 0 || v > 255) {
            zap_bytes_raise("bytes(): list element out of range(0..256)");
        }
        buf[i] = (char)(unsigned char)v;
    }
    return zap_str_adopt(buf, n);
}

/* Strict UTF-8 well-formedness check (RFC 3629): rejects overlong encodings,
 * surrogates (U+D800..U+DFFF) and code points above U+10FFFF. On failure returns
 * 0 and sets *bad to the offending byte offset. */
static int zap_utf8_valid(const unsigned char *d, int64_t n, int64_t *bad) {
    int64_t i = 0;
    while (i < n) {
        unsigned char c = d[i];
        if (c < 0x80) {
            i++;
            continue;
        }
        int w;
        uint32_t cp;
        uint32_t min;
        if ((c & 0xE0) == 0xC0) {
            w = 2;
            cp = c & 0x1F;
            min = 0x80;
        } else if ((c & 0xF0) == 0xE0) {
            w = 3;
            cp = c & 0x0F;
            min = 0x800;
        } else if ((c & 0xF8) == 0xF0) {
            w = 4;
            cp = c & 0x07;
            min = 0x10000;
        } else {
            *bad = i;
            return 0;
        }
        if (i + w > n) {
            *bad = i;
            return 0;
        }
        for (int k = 1; k < w; k++) {
            unsigned char cc = d[i + k];
            if ((cc & 0xC0) != 0x80) {
                *bad = i + k;
                return 0;
            }
            cp = (cp << 6) | (uint32_t)(cc & 0x3F);
        }
        if (cp < min || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) {
            *bad = i;
            return 0;
        }
        i += w;
    }
    return 1;
}

/* UTF-8 decode with U+FFFD substitution of maximal subparts (Unicode §3.9,
 * "Best Practices for U+FFFD Substitution" / WHATWG Encoding utf-8 decoder).
 * Each maximal invalid subsequence is replaced by a single U+FFFD (the 3-byte
 * sequence EF BF BD); well-formed sequences (including surrogate / overlong
 * rejection, matching `zap_utf8_valid`) pass through verbatim. The result is
 * therefore always well-formed UTF-8. The replacement COUNT matches CPython's
 * `bytes.decode("utf-8", "replace")` and `urllib.parse.unquote(errors="replace")`
 * so decoded W3C-baggage octets agree codepoint-for-codepoint (#1242). Returns a
 * fresh `str`; never raises. */
static void *zap_utf8_decode_replace(const unsigned char *d, int64_t n) {
    /* An invalid byte becomes the 3-byte U+FFFD while a valid byte copies 1:1, so
     * n*3 is a safe upper bound on the output length (n > 0). */
    char *out = (char *)zap_buf(n > 0 ? n * 3 : 1);
    int64_t o = 0;
    int64_t i = 0;
    while (i < n) {
        unsigned char c = d[i];
        if (c < 0x80) {
            out[o++] = (char)c;
            i++;
            continue;
        }
        int w;                  /* total length of a well-formed sequence here */
        unsigned char lo2, hi2; /* the (restricted) legal range of the 2nd byte */
        if (c >= 0xC2 && c <= 0xDF) {
            w = 2, lo2 = 0x80, hi2 = 0xBF;
        } else if (c == 0xE0) {
            w = 3, lo2 = 0xA0, hi2 = 0xBF; /* reject the 3-byte overlong range */
        } else if (c >= 0xE1 && c <= 0xEC) {
            w = 3, lo2 = 0x80, hi2 = 0xBF;
        } else if (c == 0xED) {
            w = 3, lo2 = 0x80, hi2 = 0x9F; /* reject surrogates U+D800..U+DFFF */
        } else if (c >= 0xEE && c <= 0xEF) {
            w = 3, lo2 = 0x80, hi2 = 0xBF;
        } else if (c == 0xF0) {
            w = 4, lo2 = 0x90, hi2 = 0xBF; /* reject the 4-byte overlong range */
        } else if (c >= 0xF1 && c <= 0xF3) {
            w = 4, lo2 = 0x80, hi2 = 0xBF;
        } else if (c == 0xF4) {
            w = 4, lo2 = 0x80, hi2 = 0x8F; /* reject code points above U+10FFFF */
        } else {
            /* An invalid lead byte (0x80..0xC1 continuation/overlong, 0xF5..0xFF):
             * one U+FFFD, consume exactly the one byte. */
            out[o++] = (char)0xEF, out[o++] = (char)0xBF, out[o++] = (char)0xBD;
            i++;
            continue;
        }
        /* Walk the continuation bytes. The maximal subpart is the lead plus every
         * continuation that stayed in range; a bad or missing (truncated) byte
         * ends the subpart WITHOUT being consumed, so it is re-examined next. */
        int accepted = 1; /* the lead byte is always part of the subpart */
        int bad = 0;
        for (int k = 1; k < w; k++) {
            if (i + k >= n) {
                bad = 1; /* truncated multibyte sequence */
                break;
            }
            unsigned char cc = d[i + k];
            unsigned char lo = (k == 1) ? lo2 : 0x80;
            unsigned char hi = (k == 1) ? hi2 : 0xBF;
            if (cc < lo || cc > hi) {
                bad = 1;
                break;
            }
            accepted++;
        }
        if (bad) {
            out[o++] = (char)0xEF, out[o++] = (char)0xBF, out[o++] = (char)0xBD;
            i += accepted; /* consume only the subpart; the bad byte is re-read */
            continue;
        }
        for (int k = 0; k < w; k++) {
            out[o++] = (char)d[i + k];
        }
        i += w;
    }
    return zap_str_adopt(out, o);
}

/* str(bytes): validate the bytes are well-formed UTF-8 (faulting with a clear
 * error otherwise) and return them as a str. str/bytes share the ZapStr layout,
 * so the result is a fresh str over a copy of the same bytes. */
void *zap_bytes_to_str(void *bp) {
    const ZapStr *b = (const ZapStr *)bp;
    int64_t bad = 0;
    if (!zap_utf8_valid((const unsigned char *)b->data, b->len, &bad)) {
        zap_bytes_raise("str(bytes): invalid UTF-8");
    }
    return zap_str_new(b->data, b->len);
}

/* --- str(bytes, encoding[, errors]) decode (#1459) ----------------------------
 *
 * Encodings: utf-8, ascii and latin-1 under CPython's names and aliases
 * (zap_codec_kind, #2523). errors: strict (UnicodeDecodeError), replace
 * (U+FFFD), ignore (drop), backslashreplace. An unknown encoding or handler
 * raises LookupError, as in CPython. */

/* Case-insensitive equality of a ZapStr against an ASCII-lowercase literal. */
static int zap_str_ieq(const ZapStr *s, const char *lit) {
    size_t n = strlen(lit);
    if ((size_t)s->len != n) {
        return 0;
    }
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s->data[i];
        if (c >= 'A' && c <= 'Z') {
            c = (unsigned char)(c + 32);
        }
        if (c != (unsigned char)lit[i]) {
            return 0;
        }
    }
    return 1;
}

/* UTF-8 decode dropping each maximal invalid subpart (the `ignore` twin of
 * `zap_utf8_decode_replace`): same maximal-subpart walk, but a bad lead byte or
 * truncated/invalid sequence is skipped with no U+FFFD emitted. Output is at
 * most `n` bytes. Never raises. */
static void *zap_utf8_decode_ignore(const unsigned char *d, int64_t n) {
    char *out = (char *)zap_buf(n > 0 ? n : 1);
    int64_t o = 0;
    int64_t i = 0;
    while (i < n) {
        unsigned char c = d[i];
        if (c < 0x80) {
            out[o++] = (char)c;
            i++;
            continue;
        }
        int w;
        unsigned char lo2, hi2;
        if (c >= 0xC2 && c <= 0xDF) {
            w = 2, lo2 = 0x80, hi2 = 0xBF;
        } else if (c == 0xE0) {
            w = 3, lo2 = 0xA0, hi2 = 0xBF;
        } else if (c >= 0xE1 && c <= 0xEC) {
            w = 3, lo2 = 0x80, hi2 = 0xBF;
        } else if (c == 0xED) {
            w = 3, lo2 = 0x80, hi2 = 0x9F;
        } else if (c >= 0xEE && c <= 0xEF) {
            w = 3, lo2 = 0x80, hi2 = 0xBF;
        } else if (c == 0xF0) {
            w = 4, lo2 = 0x90, hi2 = 0xBF;
        } else if (c >= 0xF1 && c <= 0xF3) {
            w = 4, lo2 = 0x80, hi2 = 0xBF;
        } else if (c == 0xF4) {
            w = 4, lo2 = 0x80, hi2 = 0x8F;
        } else {
            i++; /* invalid lead byte: drop exactly one */
            continue;
        }
        int accepted = 1;
        int bad = 0;
        for (int k = 1; k < w; k++) {
            if (i + k >= n) {
                bad = 1;
                break;
            }
            unsigned char cc = d[i + k];
            unsigned char lo = (k == 1) ? lo2 : 0x80;
            unsigned char hi = (k == 1) ? hi2 : 0xBF;
            if (cc < lo || cc > hi) {
                bad = 1;
                break;
            }
            accepted++;
        }
        if (bad) {
            i += accepted; /* drop the subpart; the bad byte is re-read */
            continue;
        }
        for (int k = 0; k < w; k++) {
            out[o++] = (char)d[i + k];
        }
        i += w;
    }
    return zap_str_adopt(out, o);
}

/* latin-1 (ISO-8859-1) decode: byte b -> code point U+00bb; never fails, so the
 * `errors` handler is irrelevant. A byte >= 0x80 becomes a 2-byte UTF-8
 * sequence. */
static void *zap_latin1_decode(const unsigned char *d, int64_t n) {
    char *out = (char *)zap_buf(n > 0 ? n * 2 : 1);
    int64_t o = 0;
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = d[i];
        if (c < 0x80) {
            out[o++] = (char)c;
        } else {
            out[o++] = (char)(0xC0 | (c >> 6));
            out[o++] = (char)(0x80 | (c & 0x3F));
        }
    }
    return zap_str_adopt(out, o);
}

/* Shared with zap_str_encode_to below (#2519): codec-name lookup with CPython's
 * normalization and aliases, and the LookupError raise. */
static int zap_codec_kind(const ZapStr *enc);
static void zap_codec_lookup_fail(const char *prefix, const ZapStr *name, const char *suffix);

/* The first invalid UTF-8 sequence in d[from, n) under CPython's rules (no
 * overlongs, surrogates or code points above U+10FFFF), or -1. On a hit, *end
 * is the exclusive end of the range CPython's decoder reports (the start byte
 * plus any valid continuation prefix) and *reason its reason (#2523). The json
 * decoder keeps its own copy (zap_json_utf8_bad / zap_json_raise_utf8) so its
 * standalone C harness does not need this fragment. */
static int64_t zap_utf8_next_error(const unsigned char *d, int64_t from, int64_t n,
                                   int64_t *end, const char **reason) {
    int64_t i = from;
    while (i < n) {
        unsigned char c = d[i];
        if (c < 0x80) {
            i++;
            continue;
        }
        int width = (c >= 0xc2 && c <= 0xdf) ? 2 : (c >= 0xe0 && c <= 0xef) ? 3
            : (c >= 0xf0 && c <= 0xf4) ? 4 : 0;
        if (width == 0) {
            *end = i + 1;
            *reason = "invalid start byte";
            return i;
        }
        unsigned char lo = c == 0xe0 ? 0xa0 : c == 0xf0 ? 0x90 : 0x80;
        unsigned char hi = c == 0xed ? 0x9f : c == 0xf4 ? 0x8f : 0xbf;
        int64_t e = i + 1;
        if (e < n && d[e] >= lo && d[e] <= hi) {
            e++;
            while (e < n && e < i + width && (d[e] & 0xc0) == 0x80) {
                e++;
            }
        }
        if (e == i + width) {
            i = e;
            continue;
        }
        *end = e;
        *reason = e == n ? "unexpected end of data" : "invalid continuation byte";
        return i;
    }
    return -1;
}

/* Raise CPython's UnicodeDecodeError for d[bad, end): one byte is named by
 * value, a longer range by its positions. */
static void zap_decode_raise(const char *codec, const unsigned char *d, int64_t bad, int64_t end,
                             const char *reason) {
    char buf[160];
    int m = end - bad > 1
        ? snprintf(buf, sizeof buf, "'%s' codec can't decode bytes in position %lld-%lld: %s",
                   codec, (long long)bad, (long long)(end - 1), reason)
        : snprintf(buf, sizeof buf, "'%s' codec can't decode byte 0x%02x in position %lld: %s",
                   codec, (unsigned)d[bad], (long long)bad, reason);
    if (m < 0) {
        m = 0;
    }
    if (m >= (int)sizeof buf) {
        m = (int)sizeof buf - 1;
    }
    zap_panic_typed(ZAP_EXC_UNICODE_DECODE_ERROR, zap_str_new(buf, (int64_t)m));
}

/* The decode error handler, resolved only when an error needs it (as in
 * CPython): 0 strict, 1 replace, 2 ignore, 3 backslashreplace. surrogateescape
 * and surrogatepass would produce lone surrogates, which a Zap str cannot
 * hold, so they act as strict. xmlcharrefreplace is encode-only: CPython
 * raises TypeError. Any other name raises LookupError. */
static int zap_decode_mode(const ZapStr *er) {
    if (er->len == 0 || zap_str_ieq(er, "strict") || zap_str_ieq(er, "surrogateescape") ||
        zap_str_ieq(er, "surrogatepass")) {
        return 0;
    }
    if (zap_str_ieq(er, "replace")) {
        return 1;
    }
    if (zap_str_ieq(er, "ignore")) {
        return 2;
    }
    if (zap_str_ieq(er, "backslashreplace")) {
        return 3;
    }
    if (zap_str_ieq(er, "xmlcharrefreplace")) {
        const char *m = "don't know how to handle UnicodeDecodeError in error callback";
        zap_panic_typed(ZAP_EXC_TYPE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    zap_codec_lookup_fail("unknown error handler name '", er, "'");
    return 0; /* unreachable */
}

/* Append the handler's output for the undecodable bytes d[bad, end). `out` has
 * room for 4 bytes per input byte. */
static int64_t zap_decode_handle(int mode, const unsigned char *d, int64_t bad, int64_t end,
                                 char *out, int64_t o) {
    if (mode == 1) {
        out[o++] = (char)0xEF;
        out[o++] = (char)0xBF;
        out[o++] = (char)0xBD;
    } else if (mode == 3) {
        static const char hex[] = "0123456789abcdef";
        for (int64_t k = bad; k < end; k++) {
            out[o++] = '\\';
            out[o++] = 'x';
            out[o++] = hex[d[k] >> 4];
            out[o++] = hex[d[k] & 0xF];
        }
    }
    return o; /* mode 2 (ignore): nothing */
}

/* str(bytes, encoding, errors) (#1459, #2523): decode `bp` under CPython's
 * rules. The encoding name goes through the same lookup as str.encode; an
 * unknown one raises LookupError. A strict failure raises UnicodeDecodeError
 * with CPython's message; the handler is consulted only when a byte cannot be
 * decoded. latin-1 never fails. The lowering passes "strict" when no errors
 * argument is given. */
void *zap_str_decode(void *bp, void *enc_p, void *errs_p) {
    const ZapStr *b = (const ZapStr *)bp;
    const ZapStr *enc = (const ZapStr *)enc_p;
    const ZapStr *er = (const ZapStr *)errs_p;
    const unsigned char *d = (const unsigned char *)b->data;
    int64_t n = b->len;
    int kind = zap_codec_kind(enc);
    if (kind < 0) {
        zap_codec_lookup_fail("unknown encoding: ", enc, "");
    }
    if (kind == 2) {
        return zap_latin1_decode(d, n);
    }
    int64_t end = 0;
    const char *reason = "";
    int64_t bad;
    if (kind == 0) {
        bad = zap_utf8_next_error(d, 0, n, &end, &reason);
    } else {
        bad = -1;
        for (int64_t k = 0; k < n; k++) {
            if (d[k] >= 0x80) {
                bad = k;
                end = k + 1;
                reason = "ordinal not in range(128)";
                break;
            }
        }
    }
    if (bad < 0) {
        return zap_str_new(b->data, n);
    }
    int mode = zap_decode_mode(er);
    const char *codec = kind == 0 ? "utf-8" : "ascii";
    if (mode == 0) {
        zap_decode_raise(codec, d, bad, end, reason);
    }
    if (kind == 0 && mode == 1) {
        return zap_utf8_decode_replace(d, n);
    }
    if (kind == 0 && mode == 2) {
        return zap_utf8_decode_ignore(d, n);
    }
    char *out = (char *)zap_buf(n * 4 + 1);
    int64_t o = 0;
    int64_t i = 0;
    while (bad >= 0) {
        memcpy(out + o, d + i, (size_t)(bad - i));
        o += bad - i;
        o = zap_decode_handle(mode, d, bad, end, out, o);
        i = end;
        if (kind == 0) {
            bad = zap_utf8_next_error(d, i, n, &end, &reason);
        } else {
            bad = -1;
            for (int64_t k = i; k < n; k++) {
                if (d[k] >= 0x80) {
                    bad = k;
                    end = k + 1;
                    break;
                }
            }
        }
    }
    memcpy(out + o, d + i, (size_t)(n - i));
    o += n - i;
    return zap_str_adopt(out, o);
}

/* --- str.encode(encoding, errors) / bytes(str, encoding, errors) (#2519) -----
 *
 * The inverse of zap_str_decode, following CPython's codecs:
 *   - the encoding name is normalized as CPython's encodings.normalize_encoding
 *     does (ASCII-lowercased, every run of characters other than letters,
 *     digits and '.' becomes one '_', no leading or trailing '_') and then
 *     matched against the alias sets of utf_8, ascii and latin_1. Any other
 *     name raises LookupError("unknown encoding: <name>").
 *   - utf-8 never fails (a Zap str holds only Unicode scalar values), so the
 *     errors argument is not consulted, as in CPython.
 *   - ascii / latin-1 fail on a code point >= 128 / >= 256. strict raises
 *     UnicodeEncodeError (a ValueError) with CPython's message for the run of
 *     consecutive unencodable characters; replace writes '?', ignore drops
 *     it, xmlcharrefreplace writes a decimal character reference and
 *     backslashreplace writes Python's backslash-x / -u / -U escape.
 *     surrogateescape / surrogatepass behave like strict
 *     (they only change the handling of surrogates, which a Zap str never
 *     holds). Any other handler name raises LookupError("unknown error handler
 *     name '<name>'") when an unencodable character is met, as in CPython. */

/* 0 utf-8, 1 ascii, 2 latin-1, -1 unknown. */
static int zap_codec_kind(const ZapStr *enc) {
    char norm[64];
    int64_t o = 0;
    int pending = 0;
    for (int64_t i = 0; i < enc->len; i++) {
        unsigned char c = (unsigned char)enc->data[i];
        if (c >= 'A' && c <= 'Z') {
            c = (unsigned char)(c + 32);
        }
        int keep = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '.';
        if (!keep) {
            pending = 1;
            continue;
        }
        if (o + 2 >= (int64_t)sizeof norm) {
            return -1;
        }
        if (pending && o > 0) {
            norm[o++] = '_';
        }
        pending = 0;
        norm[o++] = (char)c;
    }
    norm[o] = '\0';
    static const char *const utf8[] = {"utf_8", "utf8", "u8", "utf", "utf8_ucs2", "utf8_ucs4",
                                       "cp65001", NULL};
    static const char *const ascii[] = {"ascii", "646", "ansi_x3.4_1968", "ansi_x3_4_1968",
                                        "ansi_x3.4_1986", "cp367", "csascii", "ibm367",
                                        "iso646_us", "iso_646.irv_1991", "iso_ir_6", "us",
                                        "us_ascii", NULL};
    static const char *const latin1[] = {"latin_1", "8859", "cp819", "csisolatin1", "ibm819",
                                         "iso8859", "iso8859_1", "iso_8859_1",
                                         "iso_8859_1_1987", "iso_ir_100", "l1", "latin",
                                         "latin1", NULL};
    const char *const *sets[3] = {utf8, ascii, latin1};
    for (int k = 0; k < 3; k++) {
        for (const char *const *a = sets[k]; *a; a++) {
            if (strcmp(norm, *a) == 0) {
                return k;
            }
        }
    }
    return -1;
}

static void zap_codec_lookup_fail(const char *prefix, const ZapStr *name, const char *suffix) {
    char buf[160];
    int m = snprintf(buf, sizeof buf, "%s%.*s%s", prefix,
                     (int)(name->len > 100 ? 100 : name->len), name->data, suffix);
    if (m < 0) {
        m = 0;
    }
    if (m >= (int)sizeof buf) {
        m = (int)sizeof buf - 1;
    }
    zap_panic_typed(ZAP_EXC_LOOKUP_ERROR, zap_str_new(buf, (int64_t)m));
}

/* Decode one UTF-8 scalar from a valid str at d[i]; stores its width. */
static uint32_t zap_enc_next_cp(const unsigned char *d, int64_t i, int *w) {
    unsigned char c = d[i];
    if (c < 0x80) {
        *w = 1;
        return c;
    }
    if (c < 0xE0) {
        *w = 2;
        return ((uint32_t)(c & 0x1F) << 6) | (d[i + 1] & 0x3F);
    }
    if (c < 0xF0) {
        *w = 3;
        return ((uint32_t)(c & 0x0F) << 12) | ((uint32_t)(d[i + 1] & 0x3F) << 6) |
               (d[i + 2] & 0x3F);
    }
    *w = 4;
    return ((uint32_t)(c & 0x07) << 18) | ((uint32_t)(d[i + 1] & 0x3F) << 12) |
           ((uint32_t)(d[i + 2] & 0x3F) << 6) | (d[i + 3] & 0x3F);
}

/* CPython's escape for one code point in a message or backslashreplace: the
 * backslash-x form (2 hex digits) below 256, backslash-u (4) below 0x10000,
 * else backslash-U (8). `out` holds at least 24 bytes. Returns the length. */
static int zap_enc_escape(uint32_t cp, char *out) {
    if (cp < 0x100) {
        return snprintf(out, 24, "\\x%02x", (unsigned)cp);
    }
    if (cp < 0x10000) {
        return snprintf(out, 24, "\\u%04x", (unsigned)cp);
    }
    return snprintf(out, 24, "\\U%08x", (unsigned)cp);
}

void *zap_str_encode_to(void *sp, void *enc_p, void *errs_p) {
    const ZapStr *s = (const ZapStr *)sp;
    const ZapStr *enc = (const ZapStr *)enc_p;
    const ZapStr *er = (const ZapStr *)errs_p;
    int kind = zap_codec_kind(enc);
    if (kind < 0) {
        zap_codec_lookup_fail("unknown encoding: ", enc, "");
    }
    if (kind == 0) {
        return zap_str_new(s->data, s->len);
    }
    const char *codec = kind == 1 ? "ascii" : "latin-1";
    uint32_t limit = kind == 1 ? 0x80u : 0x100u;
    const unsigned char *d = (const unsigned char *)s->data;
    int64_t n = s->len;
    /* Worst case: backslashreplace writes 10 bytes per code point, and a code
     * point takes at least one input byte. */
    char *out = (char *)zap_buf(n > 0 ? n * 10 : 1);
    int64_t o = 0;
    int64_t pos = 0; /* code point index of d[i] */
    int64_t i = 0;
    while (i < n) {
        int w;
        uint32_t cp = zap_enc_next_cp(d, i, &w);
        if (cp < limit) {
            out[o++] = (char)cp;
            i += w;
            pos++;
            continue;
        }
        /* The run of consecutive unencodable code points starting here. */
        int64_t run_end_i = i;
        int64_t run_len = 0;
        while (run_end_i < n) {
            int w2;
            uint32_t c2 = zap_enc_next_cp(d, run_end_i, &w2);
            if (c2 < limit) {
                break;
            }
            run_end_i += w2;
            run_len++;
        }
        int mode;
        if (er->len == 0 || zap_str_ieq(er, "strict") || zap_str_ieq(er, "surrogateescape") ||
            zap_str_ieq(er, "surrogatepass")) {
            mode = 0;
        } else if (zap_str_ieq(er, "replace")) {
            mode = 1;
        } else if (zap_str_ieq(er, "ignore")) {
            mode = 2;
        } else if (zap_str_ieq(er, "xmlcharrefreplace")) {
            mode = 3;
        } else if (zap_str_ieq(er, "backslashreplace")) {
            mode = 4;
        } else {
            zap_codec_lookup_fail("unknown error handler name '", er, "'");
            mode = 0; /* unreachable */
        }
        if (mode == 0) {
            char buf[160];
            int m;
            if (run_len == 1) {
                char esc[24];
                zap_enc_escape(cp, esc);
                m = snprintf(buf, sizeof buf,
                             "'%s' codec can't encode character '%s' in position %lld: "
                             "ordinal not in range(%u)",
                             codec, esc, (long long)pos, (unsigned)limit);
            } else {
                m = snprintf(buf, sizeof buf,
                             "'%s' codec can't encode characters in position %lld-%lld: "
                             "ordinal not in range(%u)",
                             codec, (long long)pos, (long long)(pos + run_len - 1),
                             (unsigned)limit);
            }
            if (m < 0) {
                m = 0;
            }
            if (m >= (int)sizeof buf) {
                m = (int)sizeof buf - 1;
            }
            zap_panic_typed(ZAP_EXC_UNICODE_ENCODE_ERROR, zap_str_new(buf, (int64_t)m));
        }
        while (i < run_end_i) {
            uint32_t c3 = zap_enc_next_cp(d, i, &w);
            if (mode == 1) {
                out[o++] = '?';
            } else if (mode == 3) {
                char ref[24];
                int r = snprintf(ref, sizeof ref, "&#%u;", (unsigned)c3);
                memcpy(out + o, ref, (size_t)r);
                o += r;
            } else if (mode == 4) {
                char esc[24];
                int r = zap_enc_escape(c3, esc);
                memcpy(out + o, esc, (size_t)r);
                o += r;
            }
            /* mode == 2 (ignore): drop it */
            i += w;
            pos++;
        }
    }
    return zap_str_adopt(out, o);
}

/* bytes.maketrans(frm, to) -> a freshly-allocated 256-byte translation table:
 * the identity map (table[i] == i) except that each byte frm[i] maps to to[i]
 * (ticket #1099, Python `bytes.maketrans` parity). `frm` and `to` must have
 * equal length; a mismatch raises a catchable error (Python raises ValueError).
 * A later frm[i] overrides an earlier one for the same source byte, matching
 * CPython's left-to-right fill. The result is a fresh 256-byte ZapStr/bytes. */
void *zap_bytes_maketrans(void *fp, void *tp) {
    const ZapStr *frm = (const ZapStr *)fp;
    const ZapStr *to = (const ZapStr *)tp;
    if (frm->len != to->len) {
        const char *m = "bytes.maketrans(): arguments must have equal length";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    char *buf = (char *)zap_buf(256);
    for (int i = 0; i < 256; i++) {
        buf[i] = (char)(unsigned char)i;
    }
    for (int64_t i = 0; i < frm->len; i++) {
        buf[(unsigned char)frm->data[i]] = to->data[i];
    }
    return zap_str_adopt(buf, 256);
}

/* seq.translate(table) / seq.translate(table, delete) -> bytes (ticket #1099,
 * Python `bytes.translate` parity). `table` must be exactly 256 bytes (a mismatch
 * raises a catchable error). The whole buffer is rewritten in a single native
 * pass: out[i] = table[seq[i]]. With a `delete` set (`has_delete` != 0), any
 * input byte whose value appears in `delete` is dropped from the output BEFORE
 * translation — i.e. deletion wins over remapping, matching CPython. Bytes are
 * treated unsigned (0..=255), so the high bytes 0x80..0xFF index the table
 * correctly with no sign extension. The result is a fresh ZapStr/bytes. */
void *zap_bytes_translate(void *sp, void *tp, void *dp, int64_t has_delete) {
    const ZapStr *s = (const ZapStr *)sp;
    const ZapStr *table = (const ZapStr *)tp;
    if (table->len != 256) {
        const char *m = "bytes.translate(): table must be exactly 256 bytes";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    int64_t n = s->len;
    char *buf = (char *)zap_buf(n > 0 ? n : 1);
    int64_t outlen = 0;
    if (has_delete) {
        const ZapStr *del = (const ZapStr *)dp;
        unsigned char drop[256];
        memset(drop, 0, sizeof(drop));
        for (int64_t i = 0; i < del->len; i++) {
            drop[(unsigned char)del->data[i]] = 1;
        }
        for (int64_t i = 0; i < n; i++) {
            unsigned char c = (unsigned char)s->data[i];
            if (drop[c]) {
                continue;
            }
            buf[outlen++] = table->data[c];
        }
    } else {
        for (int64_t i = 0; i < n; i++) {
            unsigned char c = (unsigned char)s->data[i];
            buf[outlen++] = table->data[c];
        }
    }
    return zap_str_adopt(buf, outlen);
}
