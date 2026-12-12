/* Unicode NFKC normalization (unicodedata.normalize("NFKC", s)-grade) plus the
 * `url.split` confusable-netloc security check (zaplang-io/zap#1962).
 *
 * This fragment is pure C over byte / codepoint buffers: no GC objects, no
 * ZapStr, no raising. Working buffers use malloc/free (internal scratch, never
 * exposed to zap-land), so there is nothing for the collector to root. The
 * backing UCD tables live in the generated unicode_ucd_tables.inc.c, which the
 * runtime manifest concatenates immediately before this file.
 *
 * NFKC = full compatibility decomposition -> canonical ordering (stable sort by
 * canonical combining class within each run of non-starters) -> canonical
 * composition (UAX #15). Hangul is handled algorithmically. Validated against
 * the official NormalizationTest.txt (Unicode 15.1.0) and a full single-
 * codepoint sweep by the unicode_nfkc isolation harness.
 *
 * `zap_url_check` (url.inc.c) calls zap_unicode_nfkc_checknetloc on a non-ASCII
 * authority to reject CPython-style NFKC confusables (full-width `＠ ／ ＃ ： ？`,
 * `℀`->`a/c`, ...) that would smuggle a `/?#@:` delimiter into the netloc. */

/* Hangul algorithmic (de)composition constants (UAX #15, section 10.2). */
#define ZAP_HANGUL_SBASE 0xAC00
#define ZAP_HANGUL_LBASE 0x1100
#define ZAP_HANGUL_VBASE 0x1161
#define ZAP_HANGUL_TBASE 0x11A7
#define ZAP_HANGUL_LCOUNT 19
#define ZAP_HANGUL_VCOUNT 21
#define ZAP_HANGUL_TCOUNT 28
#define ZAP_HANGUL_NCOUNT (ZAP_HANGUL_VCOUNT * ZAP_HANGUL_TCOUNT)
#define ZAP_HANGUL_SCOUNT (ZAP_HANGUL_LCOUNT * ZAP_HANGUL_NCOUNT)

static int zap_hangul_is_syllable(uint32_t cp) {
    return cp >= ZAP_HANGUL_SBASE && cp < (uint32_t)(ZAP_HANGUL_SBASE + ZAP_HANGUL_SCOUNT);
}

/* canonical combining class (0 for anything not in the table). */
static int zap_ucd_lookup_ccc(uint32_t cp) {
    int64_t lo = 0, hi = zap_ucd_ccc_count - 1;
    while (lo <= hi) {
        int64_t mid = lo + (hi - lo) / 2;
        uint32_t m = zap_ucd_ccc[mid].cp;
        if (m == cp) {
            return zap_ucd_ccc[mid].ccc;
        }
        if (m < cp) {
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    return 0;
}

/* one-level decomposition slice for `cp`, or NULL (no mapping / Hangul). */
static const ZapUcdDecomp *zap_ucd_lookup_decomp(uint32_t cp) {
    int64_t lo = 0, hi = zap_ucd_decomp_count - 1;
    while (lo <= hi) {
        int64_t mid = lo + (hi - lo) / 2;
        uint32_t m = zap_ucd_decomp[mid].cp;
        if (m == cp) {
            return &zap_ucd_decomp[mid];
        }
        if (m < cp) {
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    return NULL;
}

/* primary canonical composite for the pair (a, b), or 0 if none. 0 is never a
 * valid composite, so it doubles as "absent". */
static uint32_t zap_ucd_lookup_comp(uint32_t a, uint32_t b) {
    int64_t lo = 0, hi = zap_ucd_comp_count - 1;
    while (lo <= hi) {
        int64_t mid = lo + (hi - lo) / 2;
        uint32_t ma = zap_ucd_comp[mid].a, mb = zap_ucd_comp[mid].b;
        if (ma == a && mb == b) {
            return zap_ucd_comp[mid].composite;
        }
        if (ma < a || (ma == a && mb < b)) {
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    return 0;
}

/* A growable u32 buffer used as normalization scratch. */
typedef struct {
    uint32_t *data;
    int64_t len;
    int64_t cap;
} ZapCpBuf;

static int zap_cpbuf_push(ZapCpBuf *b, uint32_t cp) {
    if (b->len == b->cap) {
        int64_t ncap = b->cap ? b->cap * 2 : 16;
        uint32_t *nd = (uint32_t *)realloc(b->data, (size_t)ncap * sizeof(uint32_t));
        if (!nd) {
            return 0;
        }
        b->data = nd;
        b->cap = ncap;
    }
    b->data[b->len++] = cp;
    return 1;
}

/* Full (recursive) compatibility decomposition of `cp` into `out`, with Hangul
 * expanded algorithmically. Returns 0 on allocation failure. */
static int zap_nfkc_decompose_cp(uint32_t cp, ZapCpBuf *out) {
    if (zap_hangul_is_syllable(cp)) {
        uint32_t s = cp - ZAP_HANGUL_SBASE;
        uint32_t l = ZAP_HANGUL_LBASE + s / ZAP_HANGUL_NCOUNT;
        uint32_t v = ZAP_HANGUL_VBASE + (s % ZAP_HANGUL_NCOUNT) / ZAP_HANGUL_TCOUNT;
        uint32_t t = ZAP_HANGUL_TBASE + s % ZAP_HANGUL_TCOUNT;
        if (!zap_cpbuf_push(out, l) || !zap_cpbuf_push(out, v)) {
            return 0;
        }
        if (t != ZAP_HANGUL_TBASE && !zap_cpbuf_push(out, t)) {
            return 0;
        }
        return 1;
    }
    const ZapUcdDecomp *d = zap_ucd_lookup_decomp(cp);
    if (!d) {
        return zap_cpbuf_push(out, cp);
    }
    for (int i = 0; i < d->len; i++) {
        if (!zap_nfkc_decompose_cp(zap_ucd_decomp_seq[d->off + i], out)) {
            return 0;
        }
    }
    return 1;
}

/* Stable canonical ordering: within each maximal run of non-starters (ccc != 0)
 * reorder ascending by ccc, preserving the order of equal-ccc marks. */
static void zap_nfkc_canonical_order(uint32_t *cps, int64_t n) {
    int64_t i = 0;
    while (i < n) {
        if (zap_ucd_lookup_ccc(cps[i]) == 0) {
            i++;
            continue;
        }
        int64_t j = i;
        while (j < n && zap_ucd_lookup_ccc(cps[j]) != 0) {
            j++;
        }
        /* insertion sort [i, j) by ccc — stable, and the runs are short. */
        for (int64_t k = i + 1; k < j; k++) {
            uint32_t v = cps[k];
            int cv = zap_ucd_lookup_ccc(v);
            int64_t m = k - 1;
            while (m >= i && zap_ucd_lookup_ccc(cps[m]) > cv) {
                cps[m + 1] = cps[m];
                m--;
            }
            cps[m + 1] = v;
        }
        i = j;
    }
}

/* Canonical composition in place (UAX #15). Returns the new length. */
static int64_t zap_nfkc_compose(uint32_t *cps, int64_t n) {
    if (n == 0) {
        return 0;
    }
    int64_t out = 1; /* cps[0] kept */
    int64_t last_starter = (zap_ucd_lookup_ccc(cps[0]) == 0) ? 0 : -1;
    int last_cc = zap_ucd_lookup_ccc(cps[0]);
    for (int64_t idx = 1; idx < n; idx++) {
        uint32_t ch = cps[idx];
        int cc = zap_ucd_lookup_ccc(ch);
        int composed = 0;
        if (last_starter != -1) {
            int not_blocked = (out - 1 == last_starter) || (last_cc < cc);
            if (not_blocked) {
                uint32_t L = cps[last_starter];
                uint32_t p = 0;
                if (L >= ZAP_HANGUL_LBASE && L < (uint32_t)(ZAP_HANGUL_LBASE + ZAP_HANGUL_LCOUNT) &&
                    ch >= ZAP_HANGUL_VBASE && ch < (uint32_t)(ZAP_HANGUL_VBASE + ZAP_HANGUL_VCOUNT)) {
                    p = ZAP_HANGUL_SBASE +
                        ((L - ZAP_HANGUL_LBASE) * ZAP_HANGUL_VCOUNT + (ch - ZAP_HANGUL_VBASE)) *
                            ZAP_HANGUL_TCOUNT;
                } else if (zap_hangul_is_syllable(L) && (L - ZAP_HANGUL_SBASE) % ZAP_HANGUL_TCOUNT == 0 &&
                           ch > ZAP_HANGUL_TBASE && ch < (uint32_t)(ZAP_HANGUL_TBASE + ZAP_HANGUL_TCOUNT)) {
                    p = L + (ch - ZAP_HANGUL_TBASE);
                } else {
                    p = zap_ucd_lookup_comp(L, ch);
                }
                if (p != 0) {
                    cps[last_starter] = p;
                    composed = 1;
                }
            }
        }
        if (!composed) {
            cps[out++] = ch;
            if (cc == 0) {
                last_starter = out - 1;
            }
            last_cc = cc;
        }
    }
    return out;
}

/* NFKC-normalize the codepoint array `in`/`n`. On success returns the output
 * length and sets *out to a malloc'd buffer (caller frees); on allocation
 * failure returns -1 and leaves *out NULL. */
static int64_t zap_unicode_nfkc_u32(const uint32_t *in, int64_t n, uint32_t **out) {
    *out = NULL;
    ZapCpBuf buf = {NULL, 0, 0};
    for (int64_t i = 0; i < n; i++) {
        if (!zap_nfkc_decompose_cp(in[i], &buf)) {
            free(buf.data);
            return -1;
        }
    }
    zap_nfkc_canonical_order(buf.data, buf.len);
    int64_t len = zap_nfkc_compose(buf.data, buf.len);
    if (buf.data == NULL) {
        /* n == 0: hand back a non-NULL empty buffer so callers can free it. */
        buf.data = (uint32_t *)malloc(1);
        if (!buf.data) {
            return -1;
        }
    }
    *out = buf.data;
    return len;
}

/* Decode UTF-8 [p, n) into a malloc'd codepoint array; returns the count and
 * sets *out, or -1 (with *out NULL) on an encoding error or allocation failure.
 * Strict: overlong forms, surrogates and out-of-range scalars are errors. */
static int64_t zap_nfkc_utf8_decode(const char *p, int64_t n, uint32_t **out) {
    *out = NULL;
    ZapCpBuf buf = {NULL, 0, 0};
    int64_t i = 0;
    while (i < n) {
        unsigned char c = (unsigned char)p[i];
        uint32_t cp;
        int64_t extra;
        uint32_t minv;
        if (c < 0x80) {
            cp = c;
            extra = 0;
            minv = 0;
        } else if ((c & 0xE0) == 0xC0) {
            cp = c & 0x1F;
            extra = 1;
            minv = 0x80;
        } else if ((c & 0xF0) == 0xE0) {
            cp = c & 0x0F;
            extra = 2;
            minv = 0x800;
        } else if ((c & 0xF8) == 0xF0) {
            cp = c & 0x07;
            extra = 3;
            minv = 0x10000;
        } else {
            free(buf.data);
            return -1;
        }
        if (i + extra >= n) {
            free(buf.data);
            return -1;
        }
        for (int64_t k = 0; k < extra; k++) {
            unsigned char cc = (unsigned char)p[i + 1 + k];
            if ((cc & 0xC0) != 0x80) {
                free(buf.data);
                return -1;
            }
            cp = (cp << 6) | (cc & 0x3F);
        }
        if (cp < minv || cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF)) {
            free(buf.data);
            return -1;
        }
        if (!zap_cpbuf_push(&buf, cp)) {
            free(buf.data);
            return -1;
        }
        i += extra + 1;
    }
    if (buf.data == NULL) {
        buf.data = (uint32_t *)malloc(1);
        if (!buf.data) {
            return -1;
        }
    }
    *out = buf.data;
    return buf.len;
}

/* CPython `urllib.parse._checknetloc` (3.13). The authority `netloc`/`n` is
 * already the raw bytes between `//` and the next `/?#`. Returns 1 if the URL
 * must be rejected (NFKC normalization of the netloc, after removing the
 * delimiters it already contains, introduces a new `/?#@:`), 0 otherwise.
 *
 *   ascii netloc           -> 0 (fast path; legit IDN still handled below)
 *   invalid UTF-8          -> 0 (not a confusable vector; nothing to raise on)
 *   NFKC leaves it unchanged -> 0
 *   else, any of /?#@: appears after NFKC -> 1
 *
 * This accepts legitimate non-ASCII IDN hosts (münchen.example) and rejects
 * confusables such as `a＃@evil.com` (＃ -> #) per #1962. */
static int zap_unicode_nfkc_checknetloc(const char *netloc, int64_t n) {
    if (n <= 0) {
        return 0;
    }
    int ascii = 1;
    for (int64_t i = 0; i < n; i++) {
        if ((unsigned char)netloc[i] >= 0x80) {
            ascii = 0;
            break;
        }
    }
    if (ascii) {
        return 0;
    }

    /* n2 = netloc with the delimiters it already contains removed, so only a
     * delimiter *introduced* by normalization counts (CPython replaces
     * '@' ':' '#' '?' with ''). These are ASCII, so the removal is byte-safe. */
    char *n2 = (char *)malloc((size_t)n > 0 ? (size_t)n : 1);
    if (!n2) {
        return 0; /* out of memory: do not spuriously reject */
    }
    int64_t n2_len = 0;
    for (int64_t i = 0; i < n; i++) {
        char ch = netloc[i];
        if (ch == '@' || ch == ':' || ch == '#' || ch == '?') {
            continue;
        }
        n2[n2_len++] = ch;
    }

    uint32_t *cps = NULL;
    int64_t ncps = zap_nfkc_utf8_decode(n2, n2_len, &cps);
    if (ncps < 0) {
        free(n2);
        return 0; /* invalid UTF-8: not a confusable vector */
    }
    uint32_t *norm = NULL;
    int64_t nnorm = zap_unicode_nfkc_u32(cps, ncps, &norm);
    free(cps);
    if (nnorm < 0) {
        free(n2);
        return 0; /* allocation failure: do not spuriously reject */
    }

    /* Unchanged under NFKC -> nothing introduced. Compare codepoint-wise against
     * the pre-normalization sequence (re-decode n2 is avoided: ncps/cps already
     * freed, so compare lengths + re-encode-free by decoding n2 again). */
    int changed = 0;
    {
        uint32_t *orig = NULL;
        int64_t norig = zap_nfkc_utf8_decode(n2, n2_len, &orig);
        if (norig < 0) {
            changed = 1; /* unreachable (decoded once already), be conservative */
        } else {
            if (norig != nnorm) {
                changed = 1;
            } else {
                for (int64_t i = 0; i < nnorm; i++) {
                    if (orig[i] != norm[i]) {
                        changed = 1;
                        break;
                    }
                }
            }
            free(orig);
        }
    }
    free(n2);
    if (!changed) {
        free(norm);
        return 0;
    }

    int reject = 0;
    for (int64_t i = 0; i < nnorm; i++) {
        uint32_t c = norm[i];
        if (c == '/' || c == '?' || c == '#' || c == '@' || c == ':') {
            reject = 1;
            break;
        }
    }
    free(norm);
    return reject;
}
