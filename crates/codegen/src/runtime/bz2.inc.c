/* zap runtime fragment: bz2.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c. Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * bz2 -- bzip2 compression (#2441). Thin one-shot wrappers over the system
 * libbz2 (`#include <bzlib.h>`, linked `-lbz2`), mirroring the zlib binding:
 *   - `bz2.compress(data, compresslevel=9) -> bytes`
 *   - `bz2.decompress(data) -> bytes`
 * Both `str` and `bytes` are the same binary-safe `ZapStr`; results are `bytes`
 * (the lowering facet types every buffer result `Ty::Bytes`). A corrupt or
 * truncated stream, or a bad level, raises a catchable `ValueError`
 * (bz2 has no dedicated error class in v1 -- a documented divergence from
 * CPython's `OSError`); a scratch-allocation failure raises `MemoryError`.
 * Linked only when the program reaches a `zap_bz2_*` seam (#853); otherwise the
 * entry points are `-DZAP_NO_BZ2` stubs that reference no libbz2 symbol.
 * ======================================================================== */

#if !defined(ZAP_NO_BZ2)
#include <bzlib.h>
#include <limits.h>

static void zap_bz2_fail(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

/* bz2.compress(data, compresslevel=9) -> bytes. */
void *zap_bz2_compress(void *data_, int64_t level) {
    const ZapStr *s = (const ZapStr *)data_;
    if (level < 1) {
        level = 1;
    }
    if (level > 9) {
        level = 9;
    }
    if (s->len > (int64_t)UINT_MAX) {
        zap_bz2_fail("bz2.compress: input larger than 4 GiB is not supported");
    }
    /* libbz2 worst case: input + 1% + 600 bytes. */
    unsigned int dlen = (unsigned int)s->len + (unsigned int)(s->len / 100) + 600;
    char *out = (char *)malloc(dlen);
    if (!out) {
        zap_sys_oom("bz2.compress");
    }
    int rc = BZ2_bzBuffToBuffCompress(out, &dlen, (char *)s->data, (unsigned int)s->len,
                                      (int)level, 0, 0);
    if (rc != BZ_OK) {
        free(out);
        zap_bz2_fail("bz2.compress: compression failed");
    }
    void *r = zap_str_new(out, (int64_t)dlen);
    free(out);
    return r;
}

/* bz2.decompress(data) -> bytes. The decompressed size is unknown, so grow the
 * output buffer and retry on BZ_OUTBUFF_FULL. */
void *zap_bz2_decompress(void *data_) {
    const ZapStr *s = (const ZapStr *)data_;
    if (s->len > (int64_t)UINT_MAX) {
        zap_bz2_fail("bz2.decompress: input larger than 4 GiB is not supported");
    }
    size_t cap = s->len > 0 ? (size_t)s->len * 4 : 256;
    for (;;) {
        unsigned int dlen = cap > (size_t)UINT_MAX ? UINT_MAX : (unsigned int)cap;
        char *out = (char *)malloc(dlen ? dlen : 1);
        if (!out) {
            zap_sys_oom("bz2.decompress");
        }
        int rc = BZ2_bzBuffToBuffDecompress(out, &dlen, (char *)s->data,
                                            (unsigned int)s->len, 0, 0);
        if (rc == BZ_OK) {
            void *r = zap_str_new(out, (int64_t)dlen);
            free(out);
            return r;
        }
        free(out);
        if (rc == BZ_OUTBUFF_FULL && cap < (SIZE_MAX / 2)) {
            cap *= 2;
            continue;
        }
        zap_bz2_fail(rc == BZ_OUTBUFF_FULL
                         ? "bz2.decompress: output too large"
                         : "bz2.decompress: corrupt or truncated input");
    }
}

#else /* ZAP_NO_BZ2 -- bzip2 backend gated off (#853): the program never reaches
       * a `zap_bz2_*` seam, so libbz2 is not linked and <bzlib.h> is not
       * included. The entry points still lower and link, each raising a catchable
       * ValueError if somehow reached. */
static void *zap_bz2_unavailable(void) {
    const char *m = "bz2 compression is unavailable in this build "
                    "(the program's import graph reaches no bz2 use; see #853)";
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    return NULL; /* unreachable */
}
void *zap_bz2_compress(void *data_, int64_t level) {
    (void)data_;
    (void)level;
    return zap_bz2_unavailable();
}
void *zap_bz2_decompress(void *data_) {
    (void)data_;
    return zap_bz2_unavailable();
}
#endif /* ZAP_NO_BZ2 */
