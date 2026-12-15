/* zap runtime fragment: lzma.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c. Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * lzma -- xz / lzma compression (#2441). Thin one-shot wrappers over the system
 * liblzma (`#include <lzma.h>`, linked `-llzma`), mirroring the zlib binding:
 *   - `lzma.compress(data, preset=6) -> bytes`   (the .xz container, CRC64 check)
 *   - `lzma.decompress(data) -> bytes`           (auto-detects .xz)
 * Both `str` and `bytes` are the same binary-safe `ZapStr`; results are `bytes`.
 * A corrupt or truncated stream raises a catchable `ValueError` (lzma has no
 * dedicated error class in v1 -- a documented divergence from CPython's
 * `lzma.LZMAError`); a scratch-allocation failure raises `MemoryError`. Linked
 * only when the program reaches a `zap_lzma_*` seam (#853); otherwise the entry
 * points are `-DZAP_NO_LZMA` stubs that reference no liblzma symbol.
 * ======================================================================== */

#if !defined(ZAP_NO_LZMA)
#include <lzma.h>

static void zap_lzma_fail(const char *msg) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
}

/* lzma.compress(data, preset=6) -> bytes (the .xz container). */
void *zap_lzma_compress(void *data_, int64_t preset) {
    const ZapStr *s = (const ZapStr *)data_;
    uint32_t p = preset < 0 ? 6u : (preset > 9 ? 9u : (uint32_t)preset);
    size_t cap = lzma_stream_buffer_bound((size_t)s->len);
    uint8_t *out = (uint8_t *)malloc(cap ? cap : 1);
    if (!out) {
        zap_sys_oom("lzma.compress");
    }
    size_t pos = 0;
    lzma_ret rc = lzma_easy_buffer_encode(p, LZMA_CHECK_CRC64, NULL,
                                          (const uint8_t *)s->data, (size_t)s->len, out,
                                          &pos, cap);
    if (rc != LZMA_OK) {
        free(out);
        zap_lzma_fail("lzma.compress: compression failed");
    }
    void *r = zap_str_new((const char *)out, (int64_t)pos);
    free(out);
    return r;
}

/* lzma.decompress(data) -> bytes. The decompressed size is unknown, so grow the
 * output buffer and retry on LZMA_BUF_ERROR. */
void *zap_lzma_decompress(void *data_) {
    const ZapStr *s = (const ZapStr *)data_;
    size_t cap = s->len > 0 ? (size_t)s->len * 4 : 256;
    for (;;) {
        uint8_t *out = (uint8_t *)malloc(cap ? cap : 1);
        if (!out) {
            zap_sys_oom("lzma.decompress");
        }
        size_t in_pos = 0;
        size_t out_pos = 0;
        uint64_t memlimit = UINT64_MAX;
        lzma_ret rc = lzma_stream_buffer_decode(&memlimit, 0, NULL,
                                                (const uint8_t *)s->data, &in_pos,
                                                (size_t)s->len, out, &out_pos, cap);
        if (rc == LZMA_OK) {
            void *r = zap_str_new((const char *)out, (int64_t)out_pos);
            free(out);
            return r;
        }
        free(out);
        /* LZMA_BUF_ERROR is ambiguous: it means EITHER the output buffer was too
         * small OR the input is truncated/corrupt. Only grow-and-retry when the
         * output buffer was actually filled to the brim (out_pos == cap), which
         * is the genuine "need more room" signal; otherwise the decoder stopped
         * early on malformed input and growing the buffer would loop until malloc
         * fails (a spurious MemoryError on corrupt data). A truncated stream that
         * happens to fill exactly `cap` costs at most one extra grow before
         * out_pos < cap settles it. */
        if (rc == LZMA_BUF_ERROR && out_pos == cap && cap < (SIZE_MAX / 2)) {
            cap *= 2;
            continue;
        }
        zap_lzma_fail("lzma.decompress: corrupt or truncated input");
    }
}

#else /* ZAP_NO_LZMA -- xz/lzma backend gated off (#853): the program never
       * reaches a `zap_lzma_*` seam, so liblzma is not linked and <lzma.h> is not
       * included. The entry points still lower and link, each raising a catchable
       * ValueError if somehow reached. */
static void *zap_lzma_unavailable(void) {
    const char *m = "lzma compression is unavailable in this build "
                    "(the program's import graph reaches no lzma use; see #853)";
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    return NULL; /* unreachable */
}
void *zap_lzma_compress(void *data_, int64_t preset) {
    (void)data_;
    (void)preset;
    return zap_lzma_unavailable();
}
void *zap_lzma_decompress(void *data_) {
    (void)data_;
    return zap_lzma_unavailable();
}
#endif /* ZAP_NO_LZMA */
