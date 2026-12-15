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

/* lzma.decompress(data) -> bytes. The decompressed size is unknown up front, so
 * we use the STREAMING decoder and grow the output buffer as it fills. The
 * one-shot `lzma_stream_buffer_decode` cannot be used safely here: it returns
 * LZMA_BUF_ERROR for BOTH "output buffer too small" and "input truncated/corrupt"
 * without a reliable way to tell them apart (it does not advance *out_pos on the
 * too-small case), so a grow-and-retry loop over it spins until malloc fails on
 * corrupt input (a spurious MemoryError) — exactly the #2441 bug. The streaming
 * decoder disambiguates cleanly: an exhausted output buffer is LZMA_OK with
 * avail_out == 0 (grow and continue), whereas malformed/truncated input is a
 * data/format/buf error (raise a catchable ValueError). */
void *zap_lzma_decompress(void *data_) {
    const ZapStr *s = (const ZapStr *)data_;
    lzma_stream strm = LZMA_STREAM_INIT;
    if (lzma_stream_decoder(&strm, UINT64_MAX, 0) != LZMA_OK) {
        zap_lzma_fail("lzma.decompress: decoder init failed");
    }
    size_t cap = s->len > 0 ? (size_t)s->len * 4 : 256;
    uint8_t *out = (uint8_t *)malloc(cap ? cap : 1);
    if (!out) {
        lzma_end(&strm);
        zap_sys_oom("lzma.decompress");
    }
    strm.next_in = (const uint8_t *)s->data;
    strm.avail_in = (size_t)s->len;
    strm.next_out = out;
    strm.avail_out = cap;
    for (;;) {
        lzma_ret rc = lzma_code(&strm, LZMA_FINISH);
        if (rc == LZMA_STREAM_END) {
            size_t produced = cap - strm.avail_out;
            void *r = zap_str_new((const char *)out, (int64_t)produced);
            free(out);
            lzma_end(&strm);
            return r;
        }
        if (rc == LZMA_OK) {
            /* Keep decoding. If the output buffer is exhausted, grow it first;
             * otherwise the decoder simply needs another `lzma_code` call. With
             * all input supplied up front and LZMA_FINISH, LZMA_OK always makes
             * progress (a genuinely truncated stream reports LZMA_BUF_ERROR), so
             * this never spins. */
            if (strm.avail_out == 0) {
                if (cap >= SIZE_MAX / 2) {
                    free(out);
                    lzma_end(&strm);
                    zap_lzma_fail("lzma.decompress: decompressed data too large");
                }
                size_t newcap = cap * 2;
                uint8_t *nout = (uint8_t *)realloc(out, newcap);
                if (!nout) {
                    free(out);
                    lzma_end(&strm);
                    zap_sys_oom("lzma.decompress");
                }
                out = nout;
                strm.next_out = out + cap; /* buffer was full: produced == cap */
                strm.avail_out = newcap - cap;
                cap = newcap;
            }
            continue;
        }
        /* Anything else — LZMA_DATA_ERROR / LZMA_FORMAT_ERROR / a truncated-input
         * LZMA_BUF_ERROR under LZMA_FINISH — is malformed input. */
        free(out);
        lzma_end(&strm);
        if (rc == LZMA_MEM_ERROR) {
            zap_sys_oom("lzma.decompress");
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
