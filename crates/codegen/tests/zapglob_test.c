/* Exercise the real fs.glob path helpers (zap_glob_dup / zap_glob_join /
 * zap_glob_split) from the `os_glob_path.inc.c` runtime fragment, under
 * ASan+UBSan.
 *
 * Regression guard for #2436: `zap_glob_join(a, b)` built the joined path with
 * `zap_glob_dup(a, la + 1 + lb)`, but `a` holds only `la` bytes, so the memcpy
 * inside `zap_glob_dup` over-read `1 + lb` bytes past the end of `a`
 * (heap-buffer-overflow READ). The ASan FFI-golden leg passed only by
 * heap-layout luck. This harness allocates `a` as its own exact-sized heap
 * buffer (exactly as the runtime does, via the real `zap_glob_dup`), so the
 * over-read lands in the ASan redzone and aborts deterministically before the
 * fix, and the join output is asserted byte-for-byte after it.
 *
 * The pure path helpers were split out of os_fs.inc.c into their own fragment
 * so this harness can compile them standalone with only the tiny ABI prelude
 * below (ZapStr + zap_str_new + zap_panic_typed), without dragging in the whole
 * os/sys/io/process runtime. */
#include <assert.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- minimal runtime ABI prelude (normally supplied by zaprt.c) ---------- */

typedef struct {
    int64_t len;
    char data[];
} ZapStr;

/* Only the OOM tag the glob helpers name; the value is irrelevant to the stub. */
enum { ZAP_EXC_RUNTIME_ERROR = 3 };

static jmp_buf g_thrown;
static int64_t g_exc_type;
static char g_exc_msg[256];

static void *zap_str_new(const char *data, int64_t len) {
    ZapStr *s = (ZapStr *)malloc(sizeof(ZapStr) + (size_t)len);
    assert(s);
    s->len = len;
    if (len > 0) {
        memcpy(s->data, data, (size_t)len);
    }
    return s;
}

/* The glob helpers only reach this on malloc failure (never in these tests). */
static _Noreturn void zap_panic_typed(int64_t type, void *value) {
    const ZapStr *s = (const ZapStr *)value;
    g_exc_type = type;
    size_t n = (size_t)s->len;
    if (n >= sizeof(g_exc_msg)) {
        n = sizeof(g_exc_msg) - 1;
    }
    memcpy(g_exc_msg, s->data, n);
    g_exc_msg[n] = '\0';
    longjmp(g_thrown, 1);
}

/* Keep LeakSanitizer quiet: this harness stubs the allocator with malloc and
 * never frees the ZapStr OOM-message blocks. macOS has no LSan, so this only
 * bites the Linux CI leg (see memory: c-harness-lsan-gc-stub). */
const char *__asan_default_options(void);
const char *__asan_default_options(void) {
    return "detect_leaks=0";
}

#include "../src/runtime/os_glob_path.inc.c"

/* ---- test helpers -------------------------------------------------------- */

/* A heap copy of exactly strlen(s)+1 bytes, matching how the runtime produces
 * the parent path that zap_glob_join receives (so an over-read hits a redzone).
 * Uses the real fragment helper under test. */
static char *heap_dup(const char *s) {
    return zap_glob_dup(s, strlen(s));
}

static void expect_join(const char *a, const char *b, const char *want) {
    char *ha = heap_dup(a);
    char *hb = heap_dup(b);
    char *got = zap_glob_join(ha, hb); /* #2436: over-read of `ha` fired here */
    assert(got != NULL);
    assert(strcmp(got, want) == 0);
    assert(strlen(got) == strlen(want));
    free(got);
    free(ha);
    free(hb);
}

static void expect_split(const char *p, const char *want_dn, const char *want_bn) {
    char *hp = heap_dup(p);
    char *dn = NULL;
    char *bn = NULL;
    zap_glob_split(hp, &dn, &bn);
    assert(dn && bn);
    assert(strcmp(dn, want_dn) == 0);
    assert(strcmp(bn, want_bn) == 0);
    free(dn);
    free(bn);
    free(hp);
}

/* ---- zap_glob_join: byte-correctness + the #2436 over-read ---------------- */

static void test_join(void) {
    /* Empty parent: os.path.join("", b) == b (the la == 0 fast path). */
    expect_join("", "foo", "foo");
    expect_join("", "", "");

    /* Single-char parent: the 2-byte region from the #2436 ASan report. The
     * buggy code copied la+1+lb (= 1+1+3 = 5) bytes from a 2-byte `a`. */
    expect_join("a", "b", "a/b");
    expect_join("a", "bcd", "a/bcd");

    /* Multi-char parent without a trailing separator (the common glob case). */
    expect_join("sub", "f.txt", "sub/f.txt");
    expect_join("dir/sub", "leaf", "dir/sub/leaf");

    /* Empty child: a non-empty parent still gets a trailing separator, so the
     * over-read (reading `b`'s bytes too) also covers lb == 0. */
    expect_join("sub", "", "sub/");
    expect_join("a", "", "a/");

    /* A longer parent than child and vice versa, to stress copy lengths. */
    expect_join("longparentname", "x", "longparentname/x");
    expect_join("x", "longchildname", "x/longchildname");

    /* Absolute child resets the join to just the child (os.path.join). The
     * child, not the parent, is copied, so no over-read of `a` either way. */
    expect_join("sub", "/abs", "/abs");
    expect_join("", "/abs", "/abs");
    expect_join("parent", "/a/b/c", "/a/b/c");

    /* Multibyte (UTF-8) parent and child: the helper is byte-oriented, so the
     * joined bytes must be the concatenation with a single '/'. */
    expect_join("\xc3\xa9", "\xe2\x82\xac", "\xc3\xa9/\xe2\x82\xac"); /* é / € */
    expect_join("caf\xc3\xa9", "men\xc3\xbc", "caf\xc3\xa9/men\xc3\xbc");

    /* A parent that itself contains separators (already-joined prefix). */
    expect_join("a/b/c", "d", "a/b/c/d");
}

/* ---- zap_glob_split: posixpath.split faithfulness ------------------------ */

static void test_split(void) {
    expect_split("", "", "");
    expect_split("a", "", "a");
    expect_split("a/b", "a", "b");
    expect_split("a/b/c", "a/b", "c");
    expect_split("sub/", "sub", "");         /* trailing slash => empty base   */
    expect_split("a//b", "a", "b");          /* only the last run splits       */
    expect_split("dir//", "dir", "");        /* trailing-slash run stripped    */
    expect_split("/", "/", "");              /* root: the slash head is kept   */
    expect_split("/abs", "/", "abs");        /* absolute: head normalizes to / */
    expect_split("/a/b", "/a", "b");
}

/* ---- zap_glob_dup: exact length + NUL ------------------------------------ */

static void test_dup(void) {
    char *d = zap_glob_dup("hello", 5);
    assert(strcmp(d, "hello") == 0);
    assert(d[5] == '\0');
    free(d);
    /* A short prefix copy: only `n` bytes, then a NUL (never reads past). */
    char *p = zap_glob_dup("hello", 2);
    assert(strcmp(p, "he") == 0);
    assert(p[2] == '\0');
    free(p);
    /* Zero length: a lone NUL, no read of the source. */
    char *z = zap_glob_dup("", 0);
    assert(z[0] == '\0');
    free(z);
}

int main(void) {
    test_dup();
    test_join();
    test_split();
    printf("zapglob_test: OK\n");
    return 0;
}
