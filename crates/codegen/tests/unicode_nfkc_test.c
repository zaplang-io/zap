/* Standalone unit test for the NFKC normalization runtime fragment
 * (unicode_nfkc.inc.c + its generated tables), zaplang-io/zap#1962.
 *
 * Exercises the production C directly under ASan+UBSan:
 *   1. the official Unicode NFKC conformance vectors (crates/codegen/tests/data/
 *      nfkc_conformance.txt, derived from NormalizationTest.txt 15.1.0): for
 *      every data line NFKC(source) == expected, and NFKC is idempotent
 *      (NFKC(expected) == expected);
 *   2. hand-picked vectors: the #1962 confusables, combining-class reordering,
 *      Hangul LVT (de)composition, a composition exclusion, the ASCII fast path;
 *   3. the `zap_unicode_nfkc_checknetloc` security gate: every #1962 confusable
 *      row rejects, legit non-ASCII IDN netlocs and ASCII netlocs pass.
 *
 * The fragment is self-contained (malloc/free only — no GC, no ZapStr, no
 * panic), so this harness defines no runtime stubs. The conformance fixture path
 * is argv[1] (supplied by the Rust driver). */
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "../src/runtime/unicode_ucd_tables.inc.c"
#include "../src/runtime/unicode_nfkc.inc.c"

static int failures = 0;

static void expect(int cond, const char *what) {
    if (!cond) {
        failures++;
        fprintf(stderr, "FAIL: %s\n", what);
    }
}

/* Encode a codepoint array to a malloc'd UTF-8 byte buffer; sets *n. */
static char *utf8_encode(const uint32_t *cps, int64_t ncps, int64_t *n) {
    char *buf = (char *)malloc((size_t)(ncps * 4 + 1));
    assert(buf);
    int64_t o = 0;
    for (int64_t i = 0; i < ncps; i++) {
        uint32_t c = cps[i];
        if (c < 0x80) {
            buf[o++] = (char)c;
        } else if (c < 0x800) {
            buf[o++] = (char)(0xC0 | (c >> 6));
            buf[o++] = (char)(0x80 | (c & 0x3F));
        } else if (c < 0x10000) {
            buf[o++] = (char)(0xE0 | (c >> 12));
            buf[o++] = (char)(0x80 | ((c >> 6) & 0x3F));
            buf[o++] = (char)(0x80 | (c & 0x3F));
        } else {
            buf[o++] = (char)(0xF0 | (c >> 18));
            buf[o++] = (char)(0x80 | ((c >> 12) & 0x3F));
            buf[o++] = (char)(0x80 | ((c >> 6) & 0x3F));
            buf[o++] = (char)(0x80 | (c & 0x3F));
        }
    }
    buf[o] = '\0';
    *n = o;
    return buf;
}

static int cps_eq(const uint32_t *a, int64_t na, const uint32_t *b, int64_t nb) {
    if (na != nb) {
        return 0;
    }
    for (int64_t i = 0; i < na; i++) {
        if (a[i] != b[i]) {
            return 0;
        }
    }
    return 1;
}

/* NFKC a codepoint array, asserting it matches `exp`. */
static void check_nfkc(const uint32_t *src, int64_t nsrc, const uint32_t *exp, int64_t nexp,
                       const char *what) {
    uint32_t *got = NULL;
    int64_t ngot = zap_unicode_nfkc_u32(src, nsrc, &got);
    expect(ngot >= 0, what);
    if (ngot >= 0) {
        expect(cps_eq(got, ngot, exp, nexp), what);
        free(got);
    }
}

/* Parse a space-separated hex codepoint list into a malloc'd array. */
static uint32_t *parse_hex(const char *s, int64_t *n) {
    int64_t cap = 8, len = 0;
    uint32_t *out = (uint32_t *)malloc((size_t)cap * sizeof(uint32_t));
    assert(out);
    const char *p = s;
    while (*p) {
        while (*p == ' ' || *p == '\t') {
            p++;
        }
        if (!*p) {
            break;
        }
        char *end;
        unsigned long v = strtoul(p, &end, 16);
        if (end == p) {
            break;
        }
        if (len == cap) {
            cap *= 2;
            out = (uint32_t *)realloc(out, (size_t)cap * sizeof(uint32_t));
            assert(out);
        }
        out[len++] = (uint32_t)v;
        p = end;
    }
    *n = len;
    return out;
}

static void run_conformance(const char *path) {
    FILE *f = fopen(path, "r");
    if (!f) {
        fprintf(stderr, "FAIL: cannot open conformance fixture %s\n", path);
        failures++;
        return;
    }
    char line[4096];
    int64_t nlines = 0;
    while (fgets(line, sizeof(line), f)) {
        if (line[0] == '#' || line[0] == '\n' || line[0] == '\0') {
            continue;
        }
        char *semi = strchr(line, ';');
        if (!semi) {
            continue;
        }
        *semi = '\0';
        char *exp_s = semi + 1;
        int64_t nsrc = 0, nexp = 0;
        uint32_t *src = parse_hex(line, &nsrc);
        uint32_t *exp = parse_hex(exp_s, &nexp);
        /* NFKC(source) == expected */
        uint32_t *got = NULL;
        int64_t ngot = zap_unicode_nfkc_u32(src, nsrc, &got);
        if (ngot < 0 || !cps_eq(got, ngot, exp, nexp)) {
            if (failures < 20) {
                fprintf(stderr, "FAIL conformance: source line %lld\n", (long long)nlines);
            }
            failures++;
        }
        free(got);
        /* idempotence: NFKC(expected) == expected */
        uint32_t *got2 = NULL;
        int64_t ngot2 = zap_unicode_nfkc_u32(exp, nexp, &got2);
        if (ngot2 < 0 || !cps_eq(got2, ngot2, exp, nexp)) {
            if (failures < 20) {
                fprintf(stderr, "FAIL idempotence: line %lld\n", (long long)nlines);
            }
            failures++;
        }
        free(got2);
        free(src);
        free(exp);
        nlines++;
    }
    fclose(f);
    printf("conformance lines checked: %lld\n", (long long)nlines);
    expect(nlines > 18000, "conformance fixture had the expected row count");
}

/* checknetloc helper: build a UTF-8 netloc from codepoints and assert verdict. */
static void check_netloc(const uint32_t *cps, int64_t n, int expect_reject, const char *what) {
    int64_t blen = 0;
    char *b = utf8_encode(cps, n, &blen);
    int got = zap_unicode_nfkc_checknetloc(b, blen);
    expect(got == expect_reject, what);
    free(b);
}

static void run_handpicked(void) {
    /* --- core NFKC vectors --- */
    /* ASCII fast path: unchanged. */
    {
        uint32_t s[] = {'a', 'b', 'c'};
        check_nfkc(s, 3, s, 3, "ascii unchanged");
    }
    /* Confusables that expand/map under NFKC. */
    {
        uint32_t s[] = {0xFF20}, e[] = {'@'};
        check_nfkc(s, 1, e, 1, "U+FF20 -> @");
    }
    {
        uint32_t s[] = {0xFF0F}, e[] = {'/'};
        check_nfkc(s, 1, e, 1, "U+FF0F -> /");
    }
    {
        uint32_t s[] = {0xFF03}, e[] = {'#'};
        check_nfkc(s, 1, e, 1, "U+FF03 -> #");
    }
    {
        uint32_t s[] = {0xFF1A}, e[] = {':'};
        check_nfkc(s, 1, e, 1, "U+FF1A -> :");
    }
    {
        uint32_t s[] = {0xFF1F}, e[] = {'?'};
        check_nfkc(s, 1, e, 1, "U+FF1F -> ?");
    }
    {
        uint32_t s[] = {0x2100}, e[] = {'a', '/', 'c'};
        check_nfkc(s, 1, e, 3, "U+2100 -> a/c");
    }
    {
        uint32_t s[] = {0x2105}, e[] = {'c', '/', 'o'};
        check_nfkc(s, 1, e, 3, "U+2105 -> c/o");
    }
    {
        uint32_t s[] = {0x2106}, e[] = {'c', '/', 'u'};
        check_nfkc(s, 1, e, 3, "U+2106 -> c/u");
    }
    /* Composition: a + combining diaeresis -> ä (U+00E4). */
    {
        uint32_t s[] = {'a', 0x0308}, e[] = {0x00E4};
        check_nfkc(s, 2, e, 1, "a + U+0308 -> U+00E4");
    }
    /* Combining-class reordering: base + U+0323 (below,220) + U+0301 (above,230)
     * -> composed to U+1EA1 (a-dot-below) + U+0301 (stable order keeps 220<230).
     * Using 'e': e + 0x0301 + 0x0323 reorders to e+0x0323+0x0301 then composes
     * e+0x0323 -> U+1EB9, leaving 0x0301. */
    {
        uint32_t s[] = {'e', 0x0301, 0x0323}, e[] = {0x1EB9, 0x0301};
        check_nfkc(s, 3, e, 2, "reorder e+0301+0323 -> 1EB9+0301");
    }
    /* Hangul: L V T jamo -> single syllable, and round-trips. */
    {
        uint32_t s[] = {0x1100, 0x1161, 0x11A8}, e[] = {0xAC01};
        check_nfkc(s, 3, e, 1, "Hangul jamo -> syllable U+AC01");
    }
    {
        uint32_t s[] = {0xAC01}, e[] = {0xAC01};
        check_nfkc(s, 1, e, 1, "Hangul syllable idempotent");
    }
    /* Composition exclusion: U+2126 OHM SIGN -> U+03A9 (Greek capital omega). */
    {
        uint32_t s[] = {0x2126}, e[] = {0x03A9};
        check_nfkc(s, 1, e, 1, "U+2126 ohm -> U+03A9 omega");
    }

    /* --- checknetloc verdicts (#1962) --- */
    /* ASCII authority: never rejected. */
    {
        uint32_t s[] = {'h', 'o', 's', 't', ':', '8', '0'};
        check_netloc(s, 7, 0, "ascii netloc accepted");
    }
    /* Legit IDN host: ü stays, no delimiter introduced. */
    {
        uint32_t s[] = {'m', 0x00FC, 'n', 'c', 'h', 'e', 'n', '.', 'e', 'x'};
        check_netloc(s, 10, 0, "IDN muenchen accepted");
    }
    /* Confusable @ (full-width). */
    {
        uint32_t s[] = {'a', 0xFF20, 'e', 'v', 'i', 'l', '.', 'c', 'o', 'm'};
        check_netloc(s, 10, 1, "fullwidth @ rejected");
    }
    /* Confusable # (full-width) — the #1962 table row a＃@evil.com. */
    {
        uint32_t s[] = {'a', 0xFF03, '@', 'e', 'v', 'i', 'l', '.', 'c', 'o', 'm'};
        check_netloc(s, 11, 1, "fullwidth # rejected (1962 row)");
    }
    /* Confusable / (full-width). */
    {
        uint32_t s[] = {'a', 0xFF0F, 'b'};
        check_netloc(s, 3, 1, "fullwidth / rejected");
    }
    /* Confusable expansion ℀ -> a/c introduces '/'. */
    {
        uint32_t s[] = {'x', 0x2100, 'y'};
        check_netloc(s, 3, 1, "U+2100 a/c rejected");
    }
    /* Non-ASCII that normalizes but introduces NO delimiter: accepted. */
    {
        uint32_t s[] = {'a', 0x0308, 'b'};
        check_netloc(s, 3, 0, "non-ascii no-delimiter accepted");
    }
}

int main(int argc, char **argv) {
    run_handpicked();
    if (argc > 1) {
        run_conformance(argv[1]);
    } else {
        fprintf(stderr, "FAIL: conformance fixture path not provided\n");
        failures++;
    }
    if (failures) {
        fprintf(stderr, "%d failure(s)\n", failures);
        return 1;
    }
    printf("unicode_nfkc: all checks passed\n");
    return 0;
}
