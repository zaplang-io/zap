/* zap runtime fragment: zlib.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * zlib / gzip -- DEFLATE compression (tickets #106, #2100, D-0056/D-0060). Thin
 * wrappers over the system zlib (`#include <zlib.h>`, linked `-lz`):
 *   - `zlib.compress`/`decompress` default to the zlib wrapper (RFC 1950,
 *     Adler-32 trailer, windowBits 15); a `wbits` argument selects raw DEFLATE
 *     (negative), the gzip wrapper (25..31) or, on decompress, header-window (0)
 *     and auto-detect (40..47) -- the full CPython 3.15 `wbits` surface (#2103).
 *   - `gzip.compress`/`decompress` use the gzip wrapper (RFC 1952, ISO CRC32
 *     trailer, windowBits 31); the sibling `gzip` module keeps its own two-arg
 *     signature (gzip parity is epic #2091, out of this scope).
 *   - `zlib.crc32`/`adler32` expose zlib's running checksums as unsigned 32-bit
 *     values widened to i64, with an optional starting `value` (#2103); the
 *     `crc32_combine`/`adler32_combine` helpers join two running checksums.
 *   - `zlib.compressobj`/`decompressobj` are stateful streaming objects (#2104)
 *     backed by a GC-finalized `z_stream` handle (the TLS-ctx native-handle
 *     pattern): the wrapper object runs `deflateEnd`/`inflateEnd` + `free` when
 *     the collector proves it unreachable, so no explicit close is required.
 * Both `str` and `bytes` are the same binary-safe `ZapStr`; results are `bytes`
 * (the lowering facet types every buffer result `Ty::Bytes`, #2101). A corrupt,
 * truncated or otherwise failing stream, and a bad compression level or window,
 * raise a catchable `zlib.error` (`ZAP_EXC_ZLIB_ERROR`, #2102); a zlib
 * `Z_MEM_ERROR` or a failed scratch allocation raises `MemoryError`. One-shot
 * operations and checksums split inputs into chunks to fit zlib's `avail_in`.
 * ======================================================================== */

#if !defined(ZAP_NO_ZLIB)
#include <inttypes.h>
#include <limits.h>
#include <time.h>
/* One inflate/deflate output step works on at most this many bytes, so zlib's
 * 32-bit `avail_out` never overflows regardless of total output size. */
#define ZAP_Z_CHUNK ((uInt)(1u << 16))
#ifndef ZAP_Z_INPUT_CHUNK
#define ZAP_Z_INPUT_CHUNK UINT_MAX
#endif

static uInt zap_z_input_size(size_t remaining) {
    return remaining > ZAP_Z_INPUT_CHUNK ? ZAP_Z_INPUT_CHUNK : (uInt)remaining;
}

static void zap_z_refill(z_stream *stream, const ZapStr *input, size_t *fed) {
    if (stream->avail_in == 0 && *fed < (size_t)input->len) {
        stream->next_in = (Bytef *)(input->data + *fed);
        stream->avail_in = zap_z_input_size((size_t)input->len - *fed);
        *fed += stream->avail_in;
    }
}

/* Keep both size_t and the signed Zap byte count representable. A small
 * initial allocation works for streams whose size is unknown or very large. */
static int zap_z_grow(unsigned char **buf, size_t *cap) {
    size_t limit = SIZE_MAX < INT64_MAX ? SIZE_MAX : (size_t)INT64_MAX;
    if (*cap == limit) {
        return 0;
    }
    size_t next = *cap <= limit / 2 ? *cap * 2 : limit;
    unsigned char *grown = realloc(*buf, next);
    if (!grown) {
        return 0;
    }
    *buf = grown;
    *cap = next;
    return 1;
}


/* Raise a catchable `zlib.error` carrying `msg` (never returns, #2102). */
static void *zap_z_fault(const char *msg) {
    zap_panic_typed(ZAP_EXC_ZLIB_ERROR, zap_str_new(msg, (int64_t)strlen(msg)));
    return NULL; /* unreachable: zap_panic_typed does not return */
}

/* Raise a catchable `MemoryError` for a zlib `Z_MEM_ERROR` or a failed scratch
 * allocation (#2102; CPython raises `MemoryError` for these, not `zlib.error`). */
static void *zap_z_oom(void) {
    const char *m = "Out of memory while compressing/decompressing data";
    zap_panic_typed(ZAP_EXC_MEMORY_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    return NULL; /* unreachable */
}

/* Raise a `zlib.error` whose message carries the zlib return `rc` and the
 * stream's own detail (`strm.msg`), matching CPython's
 * "Error %d while %s data: %s" phrasing (#2102). `action` is "compressing" or
 * "decompressing"; `detail` is `strm.msg` (may be NULL). */
static void *zap_z_rc_fault(int rc, const char *action, const char *detail) {
    char buf[256];
    int n;
    if (detail != NULL && detail[0] != '\0') {
        n = snprintf(buf, sizeof buf, "Error %d while %s data: %s", rc, action,
                     detail);
    } else {
        n = snprintf(buf, sizeof buf, "Error %d while %s data", rc, action);
    }
    if (n < 0) {
        n = 0;
    }
    if ((size_t)n >= sizeof buf) {
        n = (int)sizeof buf - 1;
    }
    zap_panic_typed(ZAP_EXC_ZLIB_ERROR, zap_str_new(buf, (int64_t)n));
    return NULL; /* unreachable */
}

/* zlib validates the framing as well as the DEFLATE payload. Its framing
 * diagnostics become gzip.BadGzipFile, while DEFLATE errors keep zlib.error. */
static void *zap_gzip_read_fault(int rc, const char *detail) {
    int type = ZAP_EXC_GZIP_BAD_FILE;
    const char *message = NULL;
    if (rc == Z_BUF_ERROR) {
        type = ZAP_EXC_EOF_ERROR;
        message = "Compressed file ended before the end-of-stream marker was reached";
    } else if (rc == Z_MEM_ERROR) {
        return zap_z_oom();
    } else if (rc == Z_DATA_ERROR && detail) {
        if (!strcmp(detail, "incorrect header check")) {
            message = "Not a gzipped file";
        } else if (!strcmp(detail, "unknown compression method")) {
            message = "Unknown compression method";
        } else if (!strcmp(detail, "incorrect data check")) {
            message = "CRC check failed";
        } else if (!strcmp(detail, "incorrect length check")) {
            message = "Incorrect length of data produced";
        } else if (!strcmp(detail, "header crc mismatch") ||
                   !strcmp(detail, "unknown header flags set")) {
            message = detail;
        }
    }
    if (!message) {
        return zap_z_rc_fault(rc, "decompressing", detail);
    }
    char buf[160];
    snprintf(buf, sizeof buf, "gzip: %s", message);
    zap_panic_typed(type, zap_str_new(buf, (int64_t)strlen(buf)));
    return NULL;
}

/* Copy `len` scratch bytes into a fresh GC `bytes` object (a `ZapStr` whose
 * atomic data buffer is traced through the string descriptor). */
static void *zap_z_finish_bytes(const unsigned char *buf, size_t len) {
    ZapStr *s = zap_str_alloc((int64_t)len);
    if (len > 0) {
        memcpy(s->data, buf, len);
    }
    return s;
}

/* Validate a one-shot compression `level` (-1 = default, or 0..9) the way
 * CPython does, so a bad level reports "Bad compression level" rather than the
 * generic deflate-init failure. */
static void zap_z_check_level(int64_t level) {
    if (level != Z_DEFAULT_COMPRESSION && (level < 0 || level > 9)) {
        char message[96];
        snprintf(message, sizeof message, "Bad compression level: %" PRId64, level);
        zap_z_fault(message);
    }
}

static int zap_z_window_bits(int64_t wbits) {
    if (wbits < INT_MIN || wbits > INT_MAX) {
        char message[96];
        snprintf(message, sizeof message, "Invalid window bits: %" PRId64, wbits);
        zap_z_fault(message);
    }
    return (int)wbits;
}

static uint32_t zap_gzip_mtime(int64_t mtime, int64_t now) {
    if (now) {
        mtime = (int64_t)time(NULL);
    }
    if (mtime < 0 || mtime > UINT32_MAX) {
        const char message[] = "gzip: mtime must be in 0..4294967295";
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_str_new(message, sizeof message - 1));
    }
    return (uint32_t)mtime;
}

/* DEFLATE-compress `in` at `level` with the given `windowBits` wrapper (15 =
 * zlib, -9..-15 = raw, 25..31 = gzip). A bad `windowBits` fails `deflateInit2`
 * and raises `zlib.error`. */
static void *zap_z_compress(const ZapStr *in, int64_t level, int windowBits,
                            gz_header *header) {
    zap_z_check_level(level);
    z_stream strm;
    memset(&strm, 0, sizeof strm);
    int irc = deflateInit2(&strm, (int)level, Z_DEFLATED, windowBits, 8 /* memLevel */,
                           Z_DEFAULT_STRATEGY);
    if (irc == Z_MEM_ERROR) {
        return zap_z_oom();
    }
    if (irc != Z_OK) {
        return zap_z_fault("Invalid initialization option");
    }
    if (header && deflateSetHeader(&strm, header) != Z_OK) {
        deflateEnd(&strm);
        return zap_z_fault("gzip: unable to set header");
    }
    size_t fed = 0;
    size_t cap = ZAP_Z_CHUNK;
    unsigned char *scratch = (unsigned char *)malloc(cap);
    if (!scratch) {
        deflateEnd(&strm);
        return zap_z_oom();
    }
    size_t total = 0;
    int rc;
    do {
        if (total == cap && !zap_z_grow(&scratch, &cap)) {
            free(scratch);
            deflateEnd(&strm);
            return zap_z_oom();
        }
        zap_z_refill(&strm, in, &fed);
        size_t room = cap - total;
        strm.next_out = scratch + total;
        strm.avail_out = room > ZAP_Z_CHUNK ? ZAP_Z_CHUNK : (uInt)room;
        uInt before = strm.avail_out;
        rc = deflate(&strm, fed == (size_t)in->len ? Z_FINISH : Z_NO_FLUSH);
        total += (size_t)(before - strm.avail_out);
    } while (rc == Z_OK);
    deflateEnd(&strm);
    if (rc != Z_STREAM_END) {
        free(scratch);
        return zap_z_fault("while compressing data");
    }
    void *out = zap_z_finish_bytes(scratch, total);
    free(scratch);
    return out;
}

/* Inflate `in` with the given `windowBits` wrapper. `bufsize` (>0) hints the
 * initial output buffer size (CPython's `bufsize`; it never changes the
 * result). A bad `windowBits` fails `inflateInit2`; a corrupt/truncated stream
 * raises `zlib.error`; a `Z_MEM_ERROR` raises `MemoryError`. */
static void *zap_z_decompress(const ZapStr *in, int windowBits, int64_t bufsize,
                              int gzip_members) {
    z_stream strm;
    memset(&strm, 0, sizeof strm);
    int irc = inflateInit2(&strm, windowBits);
    if (irc == Z_MEM_ERROR) {
        return zap_z_oom();
    }
    if (irc != Z_OK) {
        return zap_z_fault("Invalid initialization option");
    }
    size_t fed = 0;
    size_t cap = bufsize > 0 && bufsize < ZAP_Z_CHUNK ? (size_t)bufsize : ZAP_Z_CHUNK;
    unsigned char *scratch = (unsigned char *)malloc(cap);
    if (!scratch) {
        inflateEnd(&strm);
        return zap_z_oom();
    }
    size_t total = 0;
    int rc;
    int at_header = gzip_members;
    int saw_member = 0;
    for (;;) {
        zap_z_refill(&strm, in, &fed);
        if (at_header) {
            if (saw_member) {
                while (strm.avail_in != 0 && *strm.next_in == 0) {
                    strm.next_in++;
                    strm.avail_in--;
                    zap_z_refill(&strm, in, &fed);
                }
            }
            if (strm.avail_in == 0) {
                break; /* empty input or padding after the final member */
            }
            if (*strm.next_in != 0x1f) {
                free(scratch);
                inflateEnd(&strm);
                return zap_gzip_read_fault(Z_DATA_ERROR, "incorrect header check");
            }
            at_header = 0;
        }
        if (total == cap && !zap_z_grow(&scratch, &cap)) {
            free(scratch);
            inflateEnd(&strm);
            return zap_z_oom();
        }
        size_t room = cap - total;
        strm.next_out = scratch + total;
        strm.avail_out = room > ZAP_Z_CHUNK ? ZAP_Z_CHUNK : (uInt)room;
        uInt before = strm.avail_out;
        rc = inflate(&strm, Z_NO_FLUSH);
        total += (size_t)(before - strm.avail_out);
        if (rc == Z_STREAM_END) {
            if (!gzip_members) {
                break;
            }
            rc = inflateReset(&strm);
            if (rc == Z_OK) {
                saw_member = at_header = 1;
                continue;
            }
        }
        if (rc == Z_OK) {
            continue; /* more to do; grow output on the next pass if needed */
        }
        if (rc == Z_BUF_ERROR) {
            /* No progress possible. With output room always available, this
             * means the compressed data ended mid-stream (truncated input). */
            free(scratch);
            inflateEnd(&strm);
            if (gzip_members) {
                return zap_gzip_read_fault(rc, NULL);
            }
            return zap_z_rc_fault(rc, "decompressing", "incomplete or truncated stream");
        }
        if (rc == Z_MEM_ERROR) {
            free(scratch);
            inflateEnd(&strm);
            return zap_z_oom();
        }
        /* Z_DATA_ERROR / Z_NEED_DICT / Z_STREAM_ERROR: carry zlib's own detail. */
        {
            const char *detail = strm.msg;
            free(scratch);
            char keep[200];
            keep[0] = '\0';
            if (detail != NULL) {
                snprintf(keep, sizeof keep, "%s", detail);
            }
            inflateEnd(&strm);
            if (gzip_members) {
                return zap_gzip_read_fault(rc, keep[0] ? keep : NULL);
            }
            return zap_z_rc_fault(rc, "decompressing", keep[0] ? keep : NULL);
        }
    }
    inflateEnd(&strm);
    void *out = zap_z_finish_bytes(scratch, total);
    free(scratch);
    return out;
}

/* --- zlib wrapper (RFC 1950, Adler-32); `wbits` selects the window/wrapper --- */
void *zap_zlib_compress(void *data, int64_t level, int64_t wbits) {
    return zap_z_compress((const ZapStr *)data, level, zap_z_window_bits(wbits), NULL);
}
void *zap_zlib_decompress(void *data, int64_t wbits, int64_t bufsize) {
    return zap_z_decompress((const ZapStr *)data, zap_z_window_bits(wbits), bufsize, 0);
}

/* --- gzip wrapper (RFC 1952, ISO CRC32, poly 0x04C11DB7); fixed window --- */
void *zap_gzip_compress(void *data, int64_t level, int64_t mtime, int64_t now) {
    gz_header header = {0};
    header.time = zap_gzip_mtime(mtime, now);
    header.os = 255;
    return zap_z_compress((const ZapStr *)data, level, MAX_WBITS + 16, &header);
}
void *zap_gzip_decompress(void *data) {
    return zap_z_decompress((const ZapStr *)data, MAX_WBITS + 16, 0, 1);
}

/* --- checksums (zlib's, unsigned 32-bit widened to i64) with a start value --- */
int64_t zap_zlib_crc32(void *data, int64_t value) {
    const ZapStr *s = (const ZapStr *)data;
    uLong c = (uLong)(uint32_t)value;
    for (size_t offset = 0; offset < (size_t)s->len;) {
        uInt chunk = zap_z_input_size((size_t)s->len - offset);
        c = crc32(c, (const Bytef *)s->data + offset, chunk);
        offset += chunk;
    }
    return (int64_t)(uint32_t)c;
}
int64_t zap_zlib_adler32(void *data, int64_t value) {
    const ZapStr *s = (const ZapStr *)data;
    uLong a = (uLong)(uint32_t)value;
    for (size_t offset = 0; offset < (size_t)s->len;) {
        uInt chunk = zap_z_input_size((size_t)s->len - offset);
        a = adler32(a, (const Bytef *)s->data + offset, chunk);
        offset += chunk;
    }
    return (int64_t)(uint32_t)a;
}
int64_t zap_zlib_crc32_combine(int64_t crc1, int64_t crc2, int64_t len2) {
    uLong c = crc32_combine((uLong)(uint32_t)crc1, (uLong)(uint32_t)crc2,
                            (z_off_t)len2);
    return (int64_t)(uint32_t)c;
}
int64_t zap_zlib_adler32_combine(int64_t adler1, int64_t adler2, int64_t len2) {
    uLong a = adler32_combine((uLong)(uint32_t)adler1, (uLong)(uint32_t)adler2,
                              (z_off_t)len2);
    return (int64_t)(uint32_t)a;
}

/* --- version strings (str results) --- */
/* ZLIB_VERSION is the header the generated C compiled against (build-time);
 * ZLIB_RUNTIME_VERSION is `zlibVersion()` (the linked library at run time). */
void *zap_zlib_version(void) {
    return zap_str_new(ZLIB_VERSION, (int64_t)strlen(ZLIB_VERSION));
}
void *zap_zlib_runtime_version(void) {
    const char *v = zlibVersion();
    return zap_str_new(v, (int64_t)strlen(v));
}

/* ===== streaming objects: compressobj / decompressobj (#2104) =============
 * A GC-finalized native handle owning one `z_stream`. The wrapper object is
 * ATOMIC (its only traced-looking words are non-GC C pointers / counters), so
 * the collector never scans into it; a registered finalizer runs the matching
 * `deflateEnd`/`inflateEnd` and frees the retained C buffers exactly once when
 * the object becomes unreachable (the TLS-ctx template). Retained scratch
 * (`unused`/`tail`/`zdict`) is plain `malloc`; the per-call byte results are
 * fresh GC `ZapStr`s the caller stores in a traced prelude-struct field. */
typedef struct {
    z_stream strm;
    int is_deflate; /* 1 = compressor, 0 = decompressor */
    int inited;     /* deflateInit2/inflateInit2 succeeded (finalizer gate) */
    int finished;   /* deflate: flush(Z_FINISH) done; inflate: Z_STREAM_END */
    int wbits;      /* original window bits (for copy) */
    int level;      /* deflate level (for copy re-init only if needed) */
    unsigned char *unused;
    size_t unused_len; /* decompress: bytes after the stream end */
    unsigned char *tail;
    size_t tail_len; /* decompress: input left unconsumed under a max_length cap */
    unsigned char *zdict;
    size_t zdict_len; /* retained preset dictionary (for Z_NEED_DICT / copy) */
} ZapZlibStream;

static const ZapTypeDesc zap_desc_zlib_stream = {
    (int64_t)sizeof(ZapZlibStream), ZAP_TD_ATOMIC, 0, NULL, 0, NULL};

static void zap_zlib_stream_finalize(void *obj, void *cd) {
    (void)cd;
    ZapZlibStream *z = (ZapZlibStream *)obj;
    if (z->inited) {
        if (z->is_deflate) {
            deflateEnd(&z->strm);
        } else {
            inflateEnd(&z->strm);
        }
        z->inited = 0;
    }
    if (z->unused) {
        free(z->unused);
        z->unused = NULL;
    }
    if (z->tail) {
        free(z->tail);
        z->tail = NULL;
    }
    if (z->zdict) {
        free(z->zdict);
        z->zdict = NULL;
    }
}

/* Allocate + arm a fresh zeroed stream wrapper (ATOMIC objects are not zeroed by
 * the collector, so initialize explicitly). */
static ZapZlibStream *zap_zlib_stream_alloc(int is_deflate) {
    ZapZlibStream *z = (ZapZlibStream *)zap_obj(&zap_desc_zlib_stream);
    memset(z, 0, sizeof *z);
    z->is_deflate = is_deflate;
    zap_gc_register_finalizer(z, zap_zlib_stream_finalize, NULL);
    return z;
}

/* Retain a copy of the caller's preset dictionary bytes on the handle. */
static void zap_zlib_keep_zdict(ZapZlibStream *z, const ZapStr *zdict) {
    if (zdict == NULL || zdict->len <= 0) {
        return;
    }
    z->zdict = (unsigned char *)malloc((size_t)zdict->len);
    if (!z->zdict) {
        zap_z_oom();
    }
    memcpy(z->zdict, zdict->data, (size_t)zdict->len);
    z->zdict_len = (size_t)zdict->len;
}

/* These options are native int parameters in zlib and CPython. Values
 * within that range still go to deflateInit2 for domain validation. */
static int zap_z_compressobj_option(int64_t value, const char *name) {
    if (value < INT_MIN || value > INT_MAX) {
        char message[112];
        snprintf(message, sizeof message,
                 "zlib.compressobj: %s value %" PRId64 " does not fit in a C int", name, value);
        zap_panic_typed(ZAP_EXC_OVERFLOW_ERROR, zap_str_new(message, (int64_t)strlen(message)));
    }
    return (int)value;
}

void *zap_zlib_compressobj_new(int64_t level, int64_t method, int64_t wbits,
                               int64_t memLevel, int64_t strategy, void *zdict) {
    zap_z_check_level(level);
    int native_method = zap_z_compressobj_option(method, "method");
    int native_wbits = zap_z_window_bits(wbits);
    int native_mem_level = zap_z_compressobj_option(memLevel, "memLevel");
    int native_strategy = zap_z_compressobj_option(strategy, "strategy");
    ZapZlibStream *z = zap_zlib_stream_alloc(1);
    z->wbits = native_wbits;
    z->level = (int)level;
    int irc = deflateInit2(&z->strm, z->level, native_method, z->wbits,
                           native_mem_level, native_strategy);
    if (irc == Z_MEM_ERROR) {
        return zap_z_oom();
    }
    if (irc != Z_OK) {
        return zap_z_fault("Invalid initialization option");
    }
    z->inited = 1;
    const ZapStr *d = (const ZapStr *)zdict;
    if (d != NULL && d->len > 0) {
        zap_zlib_keep_zdict(z, d);
        if (deflateSetDictionary(&z->strm, (const Bytef *)d->data,
                                 (uInt)d->len) != Z_OK) {
            return zap_z_fault("Invalid dictionary");
        }
    }
    return z;
}

/* Run one deflate pass over `in`, appending output to a growable scratch, and
 * return it as fresh `bytes`. `flush_mode` is Z_NO_FLUSH for feed, or a flush
 * constant for an explicit flush. */
static void *zap_zlib_deflate_run(ZapZlibStream *z, const ZapStr *in,
                                  int flush_mode) {
    if (z->finished) {
        return zap_z_fault("compressor object already flushed");
    }
    z->strm.next_in = (Bytef *)(uintptr_t)(in ? in->data : NULL);
    z->strm.avail_in = (uInt)(in ? in->len : 0);
    size_t cap = 256;
    unsigned char *scratch = (unsigned char *)malloc(cap);
    if (!scratch) {
        return zap_z_oom();
    }
    size_t total = 0;
    int rc;
    for (;;) {
        if (total == cap) {
            cap += ZAP_Z_CHUNK;
            unsigned char *grown = (unsigned char *)realloc(scratch, cap);
            if (!grown) {
                free(scratch);
                return zap_z_oom();
            }
            scratch = grown;
        }
        size_t room = cap - total;
        z->strm.next_out = scratch + total;
        z->strm.avail_out = room > ZAP_Z_CHUNK ? ZAP_Z_CHUNK : (uInt)room;
        uInt before = z->strm.avail_out;
        rc = deflate(&z->strm, flush_mode);
        total += (size_t)(before - z->strm.avail_out);
        if (rc == Z_STREAM_ERROR) {
            free(scratch);
            return zap_z_fault("while compressing data");
        }
        if (flush_mode == Z_FINISH) {
            if (rc == Z_STREAM_END) {
                z->finished = 1;
                break;
            }
            continue; /* keep draining until the finish marker is written */
        }
        /* Feed / partial flush: stop when zlib has consumed all input and left
         * output room (no more pending output). */
        if (z->strm.avail_out != 0) {
            break;
        }
    }
    void *out = zap_z_finish_bytes(scratch, total);
    free(scratch);
    return out;
}

void *zap_zlib_compressobj_compress(void *handle, void *data) {
    return zap_zlib_deflate_run((ZapZlibStream *)handle, (const ZapStr *)data,
                                Z_NO_FLUSH);
}
void *zap_zlib_compressobj_flush(void *handle, int64_t mode) {
    return zap_zlib_deflate_run((ZapZlibStream *)handle, NULL, (int)mode);
}

void *zap_zlib_compressobj_copy(void *handle) {
    ZapZlibStream *src = (ZapZlibStream *)handle;
    if (src->finished) {
        return zap_z_fault("Inconsistent stream state");
    }
    ZapZlibStream *dst = zap_zlib_stream_alloc(1);
    dst->wbits = src->wbits;
    dst->level = src->level;
    if (deflateCopy(&dst->strm, &src->strm) != Z_OK) {
        return zap_z_fault("Inconsistent stream state");
    }
    dst->inited = 1;
    if (src->zdict) {
        dst->zdict = (unsigned char *)malloc(src->zdict_len);
        if (!dst->zdict) {
            return zap_z_oom();
        }
        memcpy(dst->zdict, src->zdict, src->zdict_len);
        dst->zdict_len = src->zdict_len;
    }
    return dst;
}

void *zap_zlib_decompressobj_new(int64_t wbits, void *zdict) {
    ZapZlibStream *z = zap_zlib_stream_alloc(0);
    z->wbits = zap_z_window_bits(wbits);
    int irc = inflateInit2(&z->strm, z->wbits);
    if (irc == Z_MEM_ERROR) {
        return zap_z_oom();
    }
    if (irc != Z_OK) {
        return zap_z_fault("Invalid initialization option");
    }
    z->inited = 1;
    const ZapStr *d = (const ZapStr *)zdict;
    if (d != NULL && d->len > 0) {
        zap_zlib_keep_zdict(z, d);
        /* For raw inflate (negative wbits) the dictionary must be set up front;
         * for a wrapped stream it is applied on Z_NEED_DICT. */
        if ((int)wbits < 0) {
            if (inflateSetDictionary(&z->strm, (const Bytef *)d->data,
                                     (uInt)d->len) != Z_OK) {
                return zap_z_fault("Invalid dictionary");
            }
        }
    }
    return z;
}

/* Replace the handle's retained `unused`/`tail` buffer with a copy of
 * `src`/`len` (freeing any previous one). A zero length clears it. */
static void zap_zlib_set_buf(unsigned char **slot, size_t *slot_len,
                             const unsigned char *src, size_t len) {
    if (*slot) {
        free(*slot);
        *slot = NULL;
    }
    *slot_len = 0;
    if (len == 0) {
        return;
    }
    *slot = (unsigned char *)malloc(len);
    if (!*slot) {
        zap_z_oom();
    }
    memcpy(*slot, src, len);
    *slot_len = len;
}

void *zap_zlib_decompressobj_decompress(void *handle, void *data,
                                        int64_t max_length) {
    ZapZlibStream *z = (ZapZlibStream *)handle;
    const ZapStr *in = (const ZapStr *)data;
    size_t in_len = in ? (size_t)in->len : 0;
    const unsigned char *in_data = in ? (const unsigned char *)in->data : NULL;
    if (z->finished) {
        /* Past the stream end: no more output; extra input accrues to
         * unused_data (so concatenated-stream callers can recover it). */
        if (in_len > 0) {
            size_t n = z->unused_len + in_len;
            unsigned char *grown = (unsigned char *)realloc(z->unused, n ? n : 1);
            if (!grown) {
                return zap_z_oom();
            }
            memcpy(grown + z->unused_len, in_data, in_len);
            z->unused = grown;
            z->unused_len = n;
        }
        return zap_z_finish_bytes(NULL, 0);
    }
    z->strm.next_in = (Bytef *)(uintptr_t)in_data;
    z->strm.avail_in = (uInt)in_len;
    int capped = max_length > 0;
    size_t remaining = capped ? (size_t)max_length : 0;
    size_t cap = capped ? (remaining < 256 ? remaining + 1 : remaining)
                        : (in_len * 2 + 64);
    if (cap == 0) {
        cap = 64;
    }
    unsigned char *scratch = (unsigned char *)malloc(cap);
    if (!scratch) {
        return zap_z_oom();
    }
    size_t total = 0;
    int rc = Z_OK;
    for (;;) {
        if (capped && total == (size_t)max_length) {
            break; /* output cap reached; leftover input -> unconsumed_tail */
        }
        if (total == cap) {
            cap = cap * 2 + 64;
            unsigned char *grown = (unsigned char *)realloc(scratch, cap);
            if (!grown) {
                free(scratch);
                return zap_z_oom();
            }
            scratch = grown;
        }
        size_t room = cap - total;
        if (capped) {
            size_t left = (size_t)max_length - total;
            if (room > left) {
                room = left;
            }
        }
        z->strm.next_out = scratch + total;
        z->strm.avail_out = room > ZAP_Z_CHUNK ? ZAP_Z_CHUNK : (uInt)room;
        uInt before = z->strm.avail_out;
        rc = inflate(&z->strm, Z_NO_FLUSH);
        total += (size_t)(before - z->strm.avail_out);
        if (rc == Z_NEED_DICT) {
            if (z->zdict) {
                if (inflateSetDictionary(&z->strm, z->zdict,
                                         (uInt)z->zdict_len) != Z_OK) {
                    free(scratch);
                    return zap_z_fault("Invalid dictionary");
                }
                continue;
            }
            free(scratch);
            return zap_z_rc_fault(2, "decompressing", NULL);
        }
        if (rc == Z_STREAM_END) {
            z->finished = 1;
            break;
        }
        if (rc == Z_OK) {
            if (z->strm.avail_in == 0 && z->strm.avail_out != 0) {
                break; /* all input consumed, output not full: done for now */
            }
            continue;
        }
        if (rc == Z_BUF_ERROR) {
            /* No forward progress. Under an output cap this is simply the cap;
             * otherwise the input ran out mid-stream (truncated). */
            if (capped) {
                break;
            }
            free(scratch);
            return zap_z_rc_fault(-5, "decompressing",
                                  "incomplete or truncated stream");
        }
        if (rc == Z_MEM_ERROR) {
            free(scratch);
            return zap_z_oom();
        }
        {
            const char *detail = z->strm.msg;
            char keep[200];
            keep[0] = '\0';
            if (detail != NULL) {
                snprintf(keep, sizeof keep, "%s", detail);
            }
            free(scratch);
            return zap_z_rc_fault(rc, "decompressing", keep[0] ? keep : NULL);
        }
    }
    /* Record the input that remains unconsumed (max_length cap) as tail, and,
     * once the stream has ended, any bytes beyond it as unused_data. */
    if (z->finished) {
        zap_zlib_set_buf(&z->tail, &z->tail_len, NULL, 0);
        zap_zlib_set_buf(&z->unused, &z->unused_len,
                         (const unsigned char *)z->strm.next_in,
                         (size_t)z->strm.avail_in);
    } else {
        zap_zlib_set_buf(&z->tail, &z->tail_len,
                         (const unsigned char *)z->strm.next_in,
                         (size_t)z->strm.avail_in);
    }
    void *out = zap_z_finish_bytes(scratch, total);
    free(scratch);
    return out;
}

void *zap_zlib_decompressobj_flush(void *handle, int64_t length) {
    ZapZlibStream *z = (ZapZlibStream *)handle;
    if (z->finished || z->tail_len == 0) {
        return zap_z_finish_bytes(NULL, 0);
    }
    /* Drain any remaining buffered input. `length` only hints the buffer size. */
    z->strm.next_in = (Bytef *)(uintptr_t)z->tail;
    z->strm.avail_in = (uInt)z->tail_len;
    size_t cap = length > 0 ? (size_t)length : (z->tail_len * 2 + 64);
    if (cap == 0) {
        cap = 64;
    }
    unsigned char *scratch = (unsigned char *)malloc(cap);
    if (!scratch) {
        return zap_z_oom();
    }
    size_t total = 0;
    int rc;
    for (;;) {
        if (total == cap) {
            cap = cap * 2 + 64;
            unsigned char *grown = (unsigned char *)realloc(scratch, cap);
            if (!grown) {
                free(scratch);
                return zap_z_oom();
            }
            scratch = grown;
        }
        size_t room = cap - total;
        z->strm.next_out = scratch + total;
        z->strm.avail_out = room > ZAP_Z_CHUNK ? ZAP_Z_CHUNK : (uInt)room;
        uInt before = z->strm.avail_out;
        rc = inflate(&z->strm, Z_FINISH);
        total += (size_t)(before - z->strm.avail_out);
        if (rc == Z_STREAM_END) {
            z->finished = 1;
            break;
        }
        if (rc == Z_OK || rc == Z_BUF_ERROR) {
            if (z->strm.avail_out != 0) {
                break;
            }
            continue;
        }
        free(scratch);
        return zap_z_rc_fault(rc, "decompressing",
                              z->strm.msg ? z->strm.msg : NULL);
    }
    zap_zlib_set_buf(&z->tail, &z->tail_len, NULL, 0);
    void *out = zap_z_finish_bytes(scratch, total);
    free(scratch);
    return out;
}

void *zap_zlib_decompressobj_copy(void *handle) {
    ZapZlibStream *src = (ZapZlibStream *)handle;
    ZapZlibStream *dst = zap_zlib_stream_alloc(0);
    dst->wbits = src->wbits;
    dst->finished = src->finished;
    if (!src->finished) {
        if (inflateCopy(&dst->strm, &src->strm) != Z_OK) {
            return zap_z_fault("Inconsistent stream state");
        }
        dst->inited = 1;
    }
    if (src->zdict) {
        dst->zdict = (unsigned char *)malloc(src->zdict_len);
        if (!dst->zdict) {
            return zap_z_oom();
        }
        memcpy(dst->zdict, src->zdict, src->zdict_len);
        dst->zdict_len = src->zdict_len;
    }
    if (src->unused) {
        dst->unused = (unsigned char *)malloc(src->unused_len);
        if (!dst->unused) {
            return zap_z_oom();
        }
        memcpy(dst->unused, src->unused, src->unused_len);
        dst->unused_len = src->unused_len;
    }
    if (src->tail) {
        dst->tail = (unsigned char *)malloc(src->tail_len);
        if (!dst->tail) {
            return zap_z_oom();
        }
        memcpy(dst->tail, src->tail, src->tail_len);
        dst->tail_len = src->tail_len;
    }
    return dst;
}

void *zap_zlib_decompressobj_unused_data(void *handle) {
    ZapZlibStream *z = (ZapZlibStream *)handle;
    return zap_z_finish_bytes(z->unused, z->unused_len);
}
void *zap_zlib_decompressobj_unconsumed_tail(void *handle) {
    ZapZlibStream *z = (ZapZlibStream *)handle;
    return zap_z_finish_bytes(z->tail, z->tail_len);
}
int64_t zap_zlib_decompressobj_eof(void *handle) {
    ZapZlibStream *z = (ZapZlibStream *)handle;
    return z->finished ? 1 : 0;
}
/* The file wrappers own the source/sink and its lifetime. This codec holds
 * only zlib state, a bounded compressed input chunk and member metadata. */
#define ZAP_GZIP_BLOCK 8192
typedef struct {
    z_stream stream;
    gz_header header;
    unsigned char input[ZAP_GZIP_BLOCK];
    unsigned char member_name[4096];
    unsigned char last_member_name[4096];
    unsigned char *write_name;
    int writing;
    int inited;
    int source_eof;
    int done;
    int at_header;
    int saw_member;
    int recorded_header;
    int64_t mtime;
} ZapGzipCodec;

static const ZapTypeDesc zap_desc_gzip_codec = {
    (int64_t)sizeof(ZapGzipCodec), ZAP_TD_ATOMIC, 0, NULL, 0, NULL};

static void zap_gzip_codec_drop(void *obj, void *cd) {
    (void)cd;
    ZapGzipCodec *codec = obj;
    if (codec->inited) {
        if (codec->writing) {
            deflateEnd(&codec->stream);
        } else {
            inflateEnd(&codec->stream);
        }
        codec->inited = 0;
    }
    free(codec->write_name);
    codec->write_name = NULL;
}

static unsigned char *zap_gzip_filename(const ZapStr *path) {
    size_t end = (size_t)path->len;
    size_t start = end;
    while (start > 0 && path->data[start - 1] != '/'
#if defined(_WIN32)
           && path->data[start - 1] != '\\'
#endif
    ) {
        start--;
    }
    if (end - start >= 3 && !memcmp(path->data + end - 3, ".gz", 3)) {
        end -= 3;
    }
    if (start == end) {
        return NULL;
    }
    unsigned char *name = malloc(end - start + 1);
    if (!name) {
        return zap_z_oom();
    }
    /* FNAME is Latin-1. Every non-ASCII Latin-1 code point has a
     * two-byte UTF-8 encoding led by C2 or C3. Omit the whole field if
     * the basename contains a different code point or malformed UTF-8. */
    size_t out = 0;
    for (size_t i = start; i < end; i++) {
        unsigned char c = (unsigned char)path->data[i];
        if ((c == 0xc2 || c == 0xc3) && i + 1 < end &&
            ((unsigned char)path->data[i + 1] & 0xc0) == 0x80) {
            unsigned char tail = (unsigned char)path->data[++i];
            c = (unsigned char)(((c & 3) << 6) | (tail & 63));
        } else if (c == 0 || c >= 128) {
            free(name);
            return NULL;
        }
        name[out++] = c;
    }
    name[out] = 0;
    return name;
}

static int zap_gzip_codec_header(ZapGzipCodec *codec) {
    memset(&codec->header, 0, sizeof codec->header);
    codec->member_name[0] = 0;
    codec->recorded_header = 0;
    codec->header.name = codec->member_name;
    codec->header.name_max = sizeof codec->member_name - 1;
    return inflateGetHeader(&codec->stream, &codec->header);
}

void *zap_gzip_codec_new(int64_t writing, int64_t level, void *path, int64_t mtime,
                         int64_t now) {
    if (writing) {
        zap_z_check_level(level);
        mtime = zap_gzip_mtime(mtime, now);
    }
    ZapGzipCodec *codec = zap_obj(&zap_desc_gzip_codec);
    memset(codec, 0, sizeof *codec);
    codec->writing = writing != 0;
    codec->at_header = 1;
    codec->mtime = -1;
    zap_gc_register_finalizer(codec, zap_gzip_codec_drop, NULL);
    int rc;
    if (writing) {
        codec->write_name = zap_gzip_filename(path);
        codec->mtime = mtime;
        codec->header.time = (uLong)mtime;
        codec->header.os = 255;
        codec->header.name = codec->write_name;
        rc = deflateInit2(&codec->stream, (int)level, Z_DEFLATED,
                          MAX_WBITS + 16, 8, Z_DEFAULT_STRATEGY);
    } else {
        rc = inflateInit2(&codec->stream, MAX_WBITS + 16);
    }
    if (rc == Z_OK) {
        codec->inited = 1;
        rc = writing ? deflateSetHeader(&codec->stream, &codec->header)
                     : zap_gzip_codec_header(codec);
        if (rc == Z_OK) {
            return codec;
        }
    }
    zap_gzip_codec_drop(codec, NULL);
    return rc == Z_MEM_ERROR ? zap_z_oom() : zap_z_fault("gzip: stream initialization failed");
}

void zap_gzip_codec_close(void *handle) { zap_gzip_codec_drop(handle, NULL); }

static void zap_gzip_codec_value_error(const char *message) {
    zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(message, (int64_t)strlen(message)));
}

int64_t zap_gzip_codec_done(void *handle) {
    return ((ZapGzipCodec *)handle)->done;
}

int64_t zap_gzip_codec_needs_input(void *handle) {
    ZapGzipCodec *codec = handle;
    return !codec->source_eof && codec->stream.avail_in == 0;
}

int64_t zap_gzip_codec_mtime(void *handle) {
    return ((ZapGzipCodec *)handle)->mtime;
}

void *zap_gzip_codec_member_name(void *handle) {
    ZapGzipCodec *codec = handle;
    const unsigned char *name = codec->writing ? codec->write_name : codec->last_member_name;
    return name ? zap_z_finish_bytes(name, strlen((const char *)name)) : zap_str_alloc(0);
}

void zap_gzip_codec_feed(void *handle, void *data) {
    ZapGzipCodec *codec = handle;
    const ZapStr *bytes = data;
    if ((size_t)bytes->len > sizeof codec->input || codec->stream.avail_in != 0) {
        zap_gzip_codec_value_error("gzip: invalid source read size");
    }
    if (bytes->len == 0) {
        codec->source_eof = 1;
        return;
    }
    memcpy(codec->input, bytes->data, (size_t)bytes->len);
    codec->stream.next_in = codec->input;
    codec->stream.avail_in = (uInt)bytes->len;
}

void zap_gzip_codec_rewind(void *handle) {
    ZapGzipCodec *codec = handle;
    int rc = inflateReset(&codec->stream);
    if (rc == Z_OK) {
        rc = zap_gzip_codec_header(codec);
    }
    if (rc != Z_OK) {
        zap_gzip_read_fault(rc, codec->stream.msg);
    }
    codec->stream.avail_in = 0;
    codec->source_eof = codec->done = codec->saw_member = 0;
    codec->at_header = 1;
    codec->mtime = -1;
    codec->last_member_name[0] = 0;
}

void *zap_gzip_codec_read(void *handle, int64_t count) {
    ZapGzipCodec *codec = handle;
    z_stream *stream = &codec->stream;
    unsigned char output[ZAP_GZIP_BLOCK];
    if (count < 0 || count > ZAP_GZIP_BLOCK) {
        zap_gzip_codec_value_error("gzip: invalid block size");
    }
    stream->next_out = output;
    stream->avail_out = (uInt)count;
    while (!codec->done && stream->avail_out != 0) {
        if (codec->at_header) {
            while (codec->saw_member && stream->avail_in != 0 && *stream->next_in == 0) {
                stream->next_in++;
                stream->avail_in--;
            }
            if (stream->avail_in == 0) {
                codec->done = codec->source_eof;
                break;
            }
            if (*stream->next_in != 0x1f) {
                return zap_gzip_read_fault(Z_DATA_ERROR, "incorrect header check");
            }
            codec->at_header = 0;
        }
        int rc = inflate(stream, Z_NO_FLUSH);
        if (codec->header.done == 1 && !codec->recorded_header) {
            codec->mtime = (int64_t)codec->header.time;
            memcpy(codec->last_member_name, codec->member_name, sizeof codec->last_member_name);
            codec->recorded_header = 1;
        }
        if (rc == Z_STREAM_END) {
            codec->saw_member = codec->at_header = 1;
            rc = inflateReset(stream);
            if (rc == Z_OK) {
                rc = zap_gzip_codec_header(codec);
            }
            if (rc != Z_OK) {
                return zap_gzip_read_fault(rc, stream->msg);
            }
            continue;
        }
        if (rc == Z_BUF_ERROR && !codec->source_eof && stream->avail_in == 0) {
            break;
        }
        if (rc != Z_OK) {
            return zap_gzip_read_fault(rc, stream->msg);
        }
        if (stream->avail_in == 0 && !codec->source_eof) {
            break;
        }
    }
    return zap_z_finish_bytes(output, (size_t)count - stream->avail_out);
}

void *zap_gzip_codec_write(void *handle, void *data, int64_t flush) {
    ZapGzipCodec *codec = handle;
    z_stream *stream = &codec->stream;
    const ZapStr *bytes = data;
    if (bytes->len > ZAP_GZIP_BLOCK) {
        zap_gzip_codec_value_error("gzip: invalid block size");
    }
    unsigned char output[ZAP_GZIP_BLOCK];
    size_t used = 0, cap = sizeof output;
    unsigned char *scratch = NULL;
    stream->next_in = (Bytef *)bytes->data;
    stream->avail_in = (uInt)bytes->len;
    for (;;) {
        stream->next_out = (scratch ? scratch : output) + used;
        stream->avail_out = (uInt)(cap - used);
        int rc = deflate(stream, (int)flush);
        used = cap - stream->avail_out;
        if (rc == Z_STREAM_END || (stream->avail_out != 0 &&
            (rc == Z_OK || (rc == Z_BUF_ERROR && stream->avail_in == 0)))) {
            break;
        }
        if (rc != Z_OK) {
            free(scratch);
            return rc == Z_MEM_ERROR ? zap_z_oom()
                                      : zap_z_rc_fault(rc, "compressing", stream->msg);
        }
        if (!scratch) {
            scratch = malloc(cap);
            if (scratch) {
                memcpy(scratch, output, used);
            }
            if (!scratch) {
                return zap_z_oom();
            }
        }
        if (!zap_z_grow(&scratch, &cap)) {
            free(scratch);
            return zap_z_oom();
        }
    }
    void *result = zap_z_finish_bytes(scratch ? scratch : output, used);
    free(scratch);
    return result;
}

#else /* ZAP_NO_ZLIB -- zlib/gzip backend gated off (#853): the program's import
       * graph never reaches a `zap_zlib_*`/`zap_gzip_*` seam, so libz is not
       * linked and <zlib.h> is not included. The entry points still lower and
       * link, but each raises a catchable Zap exception if somehow reached --
       * the same shape as the portable CPython stubs (D-0153). */
static void *zap_z_unavailable(void) {
    const char *m = "zlib/gzip compression is unavailable in this build "
                    "(the program's import graph reaches no compression use; see #853)";
    zap_panic_typed(ZAP_EXC_ZLIB_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    return NULL; /* unreachable: zap_panic_typed does not return */
}
void *zap_zlib_compress(void *data, int64_t level, int64_t wbits) {
    (void)data;
    (void)level;
    (void)wbits;
    return zap_z_unavailable();
}
void *zap_zlib_decompress(void *data, int64_t wbits, int64_t bufsize) {
    (void)data;
    (void)wbits;
    (void)bufsize;
    return zap_z_unavailable();
}
void *zap_gzip_compress(void *data, int64_t level, int64_t mtime, int64_t now) {
    (void)data;
    (void)level;
    (void)mtime;
    (void)now;
    return zap_z_unavailable();
}
void *zap_gzip_decompress(void *data) {
    (void)data;
    return zap_z_unavailable();
}
int64_t zap_zlib_crc32(void *data, int64_t value) {
    (void)data;
    (void)value;
    zap_z_unavailable();
    return 0;
}
int64_t zap_zlib_adler32(void *data, int64_t value) {
    (void)data;
    (void)value;
    zap_z_unavailable();
    return 0;
}
int64_t zap_zlib_crc32_combine(int64_t crc1, int64_t crc2, int64_t len2) {
    (void)crc1;
    (void)crc2;
    (void)len2;
    zap_z_unavailable();
    return 0;
}
int64_t zap_zlib_adler32_combine(int64_t adler1, int64_t adler2, int64_t len2) {
    (void)adler1;
    (void)adler2;
    (void)len2;
    zap_z_unavailable();
    return 0;
}
void *zap_zlib_version(void) { return zap_z_unavailable(); }
void *zap_zlib_runtime_version(void) { return zap_z_unavailable(); }
void *zap_zlib_compressobj_new(int64_t level, int64_t method, int64_t wbits,
                               int64_t memLevel, int64_t strategy, void *zdict) {
    (void)level;
    (void)method;
    (void)wbits;
    (void)memLevel;
    (void)strategy;
    (void)zdict;
    return zap_z_unavailable();
}
void *zap_zlib_compressobj_compress(void *handle, void *data) {
    (void)handle;
    (void)data;
    return zap_z_unavailable();
}
void *zap_zlib_compressobj_flush(void *handle, int64_t mode) {
    (void)handle;
    (void)mode;
    return zap_z_unavailable();
}
void *zap_zlib_compressobj_copy(void *handle) {
    (void)handle;
    return zap_z_unavailable();
}
void *zap_zlib_decompressobj_new(int64_t wbits, void *zdict) {
    (void)wbits;
    (void)zdict;
    return zap_z_unavailable();
}
void *zap_zlib_decompressobj_decompress(void *handle, void *data,
                                        int64_t max_length) {
    (void)handle;
    (void)data;
    (void)max_length;
    return zap_z_unavailable();
}
void *zap_zlib_decompressobj_flush(void *handle, int64_t length) {
    (void)handle;
    (void)length;
    return zap_z_unavailable();
}
void *zap_zlib_decompressobj_copy(void *handle) {
    (void)handle;
    return zap_z_unavailable();
}
void *zap_zlib_decompressobj_unused_data(void *handle) {
    (void)handle;
    return zap_z_unavailable();
}
void *zap_zlib_decompressobj_unconsumed_tail(void *handle) {
    (void)handle;
    return zap_z_unavailable();
}
int64_t zap_zlib_decompressobj_eof(void *handle) {
    (void)handle;
    zap_z_unavailable();
    return 0;
}
void *zap_gzip_codec_new(int64_t writing, int64_t level, void *path, int64_t mtime, int64_t now) {
    (void)writing; (void)level; (void)path; (void)mtime; (void)now;
    return zap_z_unavailable();
}
void zap_gzip_codec_close(void *handle) {
    (void)handle;
    zap_z_unavailable();
}
int64_t zap_gzip_codec_done(void *handle) {
    (void)handle;
    zap_z_unavailable();
    return 0;
}
int64_t zap_gzip_codec_needs_input(void *handle) {
    (void)handle;
    zap_z_unavailable();
    return 0;
}
int64_t zap_gzip_codec_mtime(void *handle) {
    (void)handle;
    zap_z_unavailable();
    return 0;
}
void zap_gzip_codec_feed(void *handle, void *data) {
    (void)handle; (void)data;
    zap_z_unavailable();
}
void zap_gzip_codec_rewind(void *handle) {
    (void)handle;
    zap_z_unavailable();
}
void *zap_gzip_codec_read(void *handle, int64_t count) {
    (void)handle; (void)count;
    return zap_z_unavailable();
}
void *zap_gzip_codec_write(void *handle, void *data, int64_t flush) {
    (void)handle; (void)data; (void)flush;
    return zap_z_unavailable();
}
void *zap_gzip_codec_member_name(void *handle) {
    (void)handle;
    return zap_z_unavailable();
}
#endif /* ZAP_NO_ZLIB */
