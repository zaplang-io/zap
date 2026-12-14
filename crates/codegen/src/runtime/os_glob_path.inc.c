/* zap runtime fragment: os_glob_path.inc.c -- the pure, platform-independent
 * path helpers of `fs.glob` (#2027), split out of os_fs.inc.c so they can be
 * unit-tested in isolation under ASan/UBSan (see crates/codegen/tests/
 * zapglob_test.c + zapglob_c.rs, the #2436 regression guard). ONE translation
 * unit: #include'd by zaprt.c immediately BEFORE os_fs.inc.c, which defines the
 * rest of the glob engine (glob0/1/2, rlistdir, iglob, fs.glob) on top of these.
 * Registered in crates/codegen/src/runtime_manifest.rs.
 *
 * Depends only on libc (malloc/free/memcpy/strlen, stat/lstat) and the two
 * exception entry points `zap_str_new` / `zap_panic_typed` already declared by
 * zaprt.c. The system headers below are also pulled in by os_fs.inc.c; the
 * include guards make the duplication harmless, and they let this fragment
 * compile standalone in the unit-test harness. */
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

/* Growable array of NUL-terminated result paths (relative to the glob root). */
typedef struct {
    char **items;
    size_t len, cap;
} zap_glob_acc;

static char *zap_glob_dup(const char *s, size_t n) {
    char *out = (char *)malloc(n + 1);
    if (!out) {
        const char *m = "out of memory";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (n > 0) {
        memcpy(out, s, n);
    }
    out[n] = '\0';
    return out;
}

static void zap_glob_push(zap_glob_acc *a, const char *s) {
    if (a->len == a->cap) {
        a->cap = a->cap ? a->cap * 2 : 16;
        a->items = (char **)realloc(a->items, a->cap * sizeof(char *));
        if (!a->items) {
            const char *m = "out of memory";
            zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        }
    }
    a->items[a->len++] = zap_glob_dup(s, strlen(s));
}

/* Join `a`/`b` with a '/', or just `b` when `a` is empty or `b` is absolute
 * (os.path.join semantics). Caller frees. */
static char *zap_glob_join(const char *a, const char *b) {
    size_t la = strlen(a), lb = strlen(b);
    if (lb > 0 && b[0] == '/') {
        return zap_glob_dup(b, lb); /* an absolute `b` resets the join */
    }
    if (la == 0) {
        return zap_glob_dup(b, lb);
    }
    /* #2436: allocate the whole join (`la + 1 sep + lb + NUL`) and copy only
     * `a`'s own `la` bytes. The old `zap_glob_dup(a, la + 1 + lb)` asked dup to
     * memcpy `1 + lb` bytes PAST the end of `a` (a heap-buffer-overflow READ
     * that ASan caught only when the trailing bytes happened to land in a
     * redzone). The separator and `b` are written explicitly below. */
    char *out = (char *)malloc(la + 1 + lb + 1);
    if (!out) {
        const char *m = "out of memory";
        zap_panic_typed(ZAP_EXC_RUNTIME_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    memcpy(out, a, la);
    out[la] = '/';
    memcpy(out + la + 1, b, lb);
    out[la + 1 + lb] = '\0';
    return out;
}

/* --- glob (#2027): CPython `glob.glob`-faithful, but cycle-safe --------------
 *
 * Mirrors CPython's `_iglob`/`_glob0`/`_glob1`/`_glob2`/`_rlistdir`. `*`/`?`/
 * `[seq]` match within one segment (the #2025 matcher); `**` spans directories;
 * literal `.`/`..` segments resolve for traversal yet appear in the result; a
 * trailing `/` matches directories only; an absolute pattern searches from `/`
 * and returns absolute paths. Symlinked directories ARE followed, but a
 * directory already on the current descent path is not re-entered, so a symlink
 * cycle yields a finite result (the documented divergence from CPython, whose
 * `**` walk is bounded only by ELOOP). Results are root-relative and sorted. */

static int zap_glob_isdir(const char *p) {
    struct stat st;
    return stat(p, &st) == 0 && S_ISDIR(st.st_mode);
}
static int zap_glob_lexists(const char *p) {
    struct stat st;
#if defined(ZAP_PLATFORM_WINDOWS)
    return stat(p, &st) == 0; /* no lstat on the MSVC/MinGW CRT */
#else
    return lstat(p, &st) == 0;
#endif
}
static int zap_glob_has_magic(const char *s, int64_t n) {
    for (int64_t i = 0; i < n; i++) {
        if (s[i] == '*' || s[i] == '?' || s[i] == '[') {
            return 1;
        }
    }
    return 0;
}
static int zap_glob_is_recursive(const char *s) {
    return s[0] == '*' && s[1] == '*' && s[2] == '\0';
}

/* posixpath.split of the NUL-terminated `p`: *dn / *bn are freshly allocated. */
static void zap_glob_split(const char *p, char **dn, char **bn) {
    int64_t len = (int64_t)strlen(p);
    int64_t i = len;
    while (i > 0 && p[i - 1] != '/') {
        i--;
    }
    *bn = zap_glob_dup(p + i, (size_t)(len - i));
    int64_t hlen = i;
    int all_slash = 1;
    for (int64_t k = 0; k < hlen; k++) {
        if (p[k] != '/') {
            all_slash = 0;
            break;
        }
    }
    if (hlen > 0 && !all_slash) {
        while (hlen > 0 && p[hlen - 1] == '/') {
            hlen--;
        }
    }
    *dn = zap_glob_dup(p, (size_t)hlen);
}
