/* zap runtime fragment: url.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * stdlib: encoding/url — RFC-3986 percent-encoding + decoding (ticket #335)
 * ---------------------------------------------------------------------------
 * Pure, dependency-free percent-encoding over raw bytes. A `ZapStr` is a byte
 * buffer and a `str`'s bytes ARE its UTF-8 encoding, so encoding proceeds
 * byte-by-byte and is automatically correct for multibyte codepoints. The
 * "unreserved" set is RFC-3986 §2.3 (`A-Z a-z 0-9 - . _ ~`); every other byte
 * encodes as `%XX` with UPPERCASE hex. This is exactly AWS SigV4's URI-encode
 * (space -> `%20`, never `+`), so `zap_url_quote` is the primitive the signer
 * calls for query keys/values and single path segments; `zap_url_quote_path`
 * leaves `/` unescaped for a whole path (encodeSlash=0). SigV4's non-S3
 * CanonicalURI double-encodes the path, i.e. quote_path(quote_path(path)); S3
 * encodes once. Decoding is the shared inverse (`%XX` -> byte), with a `_plus`
 * variant that also maps `+` -> space for form-encoded query values.
 * =========================================================================== */

/* RFC-3986 §2.3 unreserved set: never percent-encoded. */
static int zap_url_is_unreserved(unsigned char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
           (c >= '0' && c <= '9') || c == '-' || c == '.' || c == '_' || c == '~';
}

/* Percent-encode `sp` byte-by-byte. `keep_slash` passes `/` through unescaped
 * (path form); otherwise `/` is encoded too (strict / query / segment form). */
static void *zap_url_encode(void *sp, int keep_slash) {
    ZapStr *s = (ZapStr *)sp;
    int64_t n = s->len;
    const unsigned char *in = (const unsigned char *)s->data;
    static const char hex[] = "0123456789ABCDEF";
    /* worst case: every byte becomes "%XX" (3 bytes). */
    char *out = (char *)zap_buf(n > 0 ? n * 3 : 1);
    int64_t o = 0;
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = in[i];
        if (zap_url_is_unreserved(c) || (keep_slash && c == '/')) {
            out[o++] = (char)c;
        } else {
            out[o++] = '%';
            out[o++] = hex[(c >> 4) & 0xF];
            out[o++] = hex[c & 0xF];
        }
    }
    return zap_str_new(out, o);
}

void *zap_url_quote(void *sp) { return zap_url_encode(sp, 0); }
void *zap_url_quote_path(void *sp) { return zap_url_encode(sp, 1); }

/* Is byte `c` a member of the `safe` set (a ZapStr of extra characters the
 * caller wants passed through unescaped)? Linear scan — `safe` is tiny. */
static int zap_url_in_safe(unsigned char c, const ZapStr *safe) {
    for (int64_t i = 0; i < safe->len; i++) {
        if ((unsigned char)safe->data[i] == c) {
            return 1;
        }
    }
    return 0;
}

/* Percent-encode `sp`, passing through the RFC-3986 unreserved set plus every
 * byte in `safe` (Python `quote(string, safe=...)`, #1964). When `plus`, a space
 * becomes `+` rather than `%20` and `/` is NOT implicitly kept (Python
 * `quote_plus`, `application/x-www-form-urlencoded`); otherwise it is the strict
 * `quote` form (space -> `%20`). `safe` is honoured in both forms. The default
 * (empty `safe`, `plus=0`) is byte-identical to `zap_url_quote`, so SigV4 callers
 * are unaffected (D-0056). */
static void *zap_url_encode_safe(void *sp, void *safe_p, int plus) {
    ZapStr *s = (ZapStr *)sp;
    const ZapStr *safe = (const ZapStr *)safe_p;
    int64_t n = s->len;
    const unsigned char *in = (const unsigned char *)s->data;
    static const char hex[] = "0123456789ABCDEF";
    char *out = (char *)zap_buf(n > 0 ? n * 3 : 1);
    int64_t o = 0;
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = in[i];
        /* In form mode a space is always `+`, even when ' ' is in `safe`
         * (CPython quotes with `safe + ' '` then replaces ' ' with '+'), so the
         * space test precedes the safe test. */
        if (plus && c == ' ') {
            out[o++] = '+';
        } else if (zap_url_is_unreserved(c) || zap_url_in_safe(c, safe)) {
            out[o++] = (char)c;
        } else {
            out[o++] = '%';
            out[o++] = hex[(c >> 4) & 0xF];
            out[o++] = hex[c & 0xF];
        }
    }
    return zap_str_new(out, o);
}

/* `url.quote(s, safe=...)` (#1964): strict percent-encode keeping the unreserved
 * set and `safe`. `url.quote_plus(s, safe=...)`: the form variant (space -> `+`). */
void *zap_url_quote_safe(void *sp, void *safe_p) { return zap_url_encode_safe(sp, safe_p, 0); }
void *zap_url_quote_plus(void *sp, void *safe_p) { return zap_url_encode_safe(sp, safe_p, 1); }

/* Hex digit value, or -1 if `c` is not a hex digit. */
static int zap_url_hexval(unsigned char c) {
    if (c >= '0' && c <= '9') {
        return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
        return c - 'a' + 10;
    }
    if (c >= 'A' && c <= 'F') {
        return c - 'A' + 10;
    }
    return -1;
}

/* Percent-decode `s` into `out` (which the caller sizes at >= s->len bytes),
 * returning the decoded octet count. A `%` not followed by two hex digits is
 * left literal (lenient, like Python's urllib); `plus` maps `+` -> space. This
 * is the shared octet decoder — UTF-8 interpretation (if any) is layered on top
 * by the caller, so the result need not be well-formed UTF-8. */
static int64_t zap_url_decode_octets(const ZapStr *s, int plus, char *out) {
    int64_t n = s->len;
    const unsigned char *in = (const unsigned char *)s->data;
    int64_t o = 0;
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = in[i];
        if (c == '%' && i + 2 < n) {
            int hi = zap_url_hexval(in[i + 1]);
            int lo = zap_url_hexval(in[i + 2]);
            if (hi >= 0 && lo >= 0) {
                out[o++] = (char)((hi << 4) | lo);
                i += 2;
                continue;
            }
            out[o++] = (char)c; /* malformed escape: keep the literal '%'. */
        } else if (plus && c == '+') {
            out[o++] = ' ';
        } else {
            out[o++] = (char)c;
        }
    }
    return o;
}

/* Percent-decode `sp`, then interpret the decoded octets as UTF-8 under one of
 * two error modes (#1242):
 *   mode 0 "strict"  — validate as well-formed UTF-8 and raise a catchable
 *                      ValueError on any invalid sequence, exactly as
 *                      `str(bytes)` does (surrogates / overlong / out-of-range
 *                      all rejected).
 *   mode 1 "replace" — substitute U+FFFD for each maximal invalid subpart
 *                      (`zap_utf8_decode_replace`), so a lenient W3C-baggage
 *                      decode never raises. This is the default `url.unquote`
 *                      (Python `urllib.parse.unquote` parity).
 *   mode 2 "ignore"  — drop each maximal invalid subpart entirely
 *                      (`zap_utf8_decode_ignore`), never raising (#1964, Python
 *                      `unquote(..., errors="ignore")`).
 * The `%`-escape handling itself stays lenient in ALL modes (a malformed `%`
 * is left literal); only the UTF-8 validity of the decoded octets differs. */
static void *zap_url_decode_mode(void *sp, int plus, int mode) {
    ZapStr *s = (ZapStr *)sp;
    char *buf = (char *)zap_buf(s->len > 0 ? s->len : 1);
    int64_t o = zap_url_decode_octets(s, plus, buf);
    if (mode == 1) {
        return zap_utf8_decode_replace((const unsigned char *)buf, o);
    }
    if (mode == 2) {
        return zap_utf8_decode_ignore((const unsigned char *)buf, o);
    }
    int64_t bad = 0;
    if (!zap_utf8_valid((const unsigned char *)buf, o, &bad)) {
        const char *m = "url.unquote: invalid UTF-8 in decoded bytes "
                        "(pass errors=\"replace\" to substitute U+FFFD)";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    return zap_str_new(buf, o);
}

/* Resolve an `errors` str to a decode mode, raising a catchable LookupError for
 * an unrecognized name (as CPython's codec machinery does). "strict" -> 0,
 * "replace" -> 1, "ignore" -> 2 (#1964). */
static int zap_url_errmode(void *errors_sp) {
    const ZapStr *e = (const ZapStr *)errors_sp;
    if (e->len == 6 && memcmp(e->data, "strict", 6) == 0) {
        return 0;
    }
    if (e->len == 7 && memcmp(e->data, "replace", 7) == 0) {
        return 1;
    }
    if (e->len == 6 && memcmp(e->data, "ignore", 6) == 0) {
        return 2;
    }
    const char *m = "url.unquote: errors must be \"strict\", \"replace\" or \"ignore\"";
    zap_panic_typed(ZAP_EXC_LOOKUP_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    return 0; /* unreachable: zap_panic_typed unwinds */
}

/* `url.unquote(s)` / `url.unquote_plus(s)` — default (replace) decode: invalid
 * UTF-8 in the decoded octets becomes U+FFFD and never raises (Python parity). */
void *zap_url_unquote(void *sp) { return zap_url_decode_mode(sp, 0, 1); }
void *zap_url_unquote_plus(void *sp) { return zap_url_decode_mode(sp, 1, 1); }

/* `url.unquote(s, errors=...)` / `url.unquote_plus(s, errors=...)` — the decode
 * mode is selected from the `errors` string at runtime (#1242). */
void *zap_url_unquote_e(void *sp, void *errors) {
    return zap_url_decode_mode(sp, 0, zap_url_errmode(errors));
}
void *zap_url_unquote_plus_e(void *sp, void *errors) {
    return zap_url_decode_mode(sp, 1, zap_url_errmode(errors));
}

/* `url.unquote_to_bytes(s) -> bytes` (#1964): percent-decode `%XX` to raw octets
 * and return them as `bytes`, with NO UTF-8 interpretation and NO `+` -> space
 * mapping (exactly CPython `unquote_to_bytes`). A malformed `%` escape is left
 * literal (lenient, like the str decoders). The byte buffer shares the `ZapStr`
 * carrier; the lowering types the result `bytes`, so the arbitrary (possibly
 * non-UTF-8) octets are preserved verbatim rather than validated. */
void *zap_url_unquote_to_bytes(void *sp) {
    ZapStr *s = (ZapStr *)sp;
    char *buf = (char *)zap_buf(s->len > 0 ? s->len : 1);
    int64_t o = zap_url_decode_octets(s, 0, buf);
    return zap_str_new(buf, o);
}

/* Byte-lexicographic compare of two ZapStr* (shorter sorts first on a prefix
 * tie) — the ordering AWS SigV4 applies to encoded query components. */
static int zap_url_strcmp(void *ap, void *bp) {
    ZapStr *a = (ZapStr *)ap;
    ZapStr *b = (ZapStr *)bp;
    int64_t m = a->len < b->len ? a->len : b->len;
    int c = memcmp(a->data, b->data, (size_t)m);
    if (c != 0) {
        return c < 0 ? -1 : 1;
    }
    if (a->len == b->len) {
        return 0;
    }
    return a->len < b->len ? -1 : 1;
}

/* Build a query string from a dict[str,str]. Every key and value is percent-
 * encoded with `zap_url_quote`. When `do_sort`, the `k=v` pairs are ordered by
 * encoded key then encoded value (SigV4 CanonicalQueryString); otherwise the
 * dict's iteration order is kept (unspecified — open-addressing hash order).
 * The encoded keys/values are held in traced
 * ZapLists (so a GC during the loop keeps them live) and only an int64 index
 * array — pointer-free, safe in a `zap_buf` leaf — is sorted. */
static void *zap_url_build_query(void *dp, int do_sort) {
    void *keys = zap_dict_keys_ptr(dp);
    int64_t m = zap_list_len(keys);
    void *ek = zap_list_new(); /* encoded keys   (traced) */
    void *ev = zap_list_new(); /* encoded values (traced) */
    for (int64_t i = 0; i < m; i++) {
        void *k = zap_list_get_ptr(keys, i);
        void *v = zap_dict_get_str_ptr(dp, k);
        if (v == NULL) {
            v = zap_str_new("", 0);
        }
        zap_list_push_ptr(ek, zap_url_quote(k));
        zap_list_push_ptr(ev, zap_url_quote(v));
    }
    int64_t *idx = (int64_t *)zap_buf((int64_t)sizeof(int64_t) * (m > 0 ? m : 1));
    for (int64_t i = 0; i < m; i++) {
        idx[i] = i;
    }
    if (do_sort) {
        /* insertion sort (query param counts are small); stable. */
        for (int64_t i = 1; i < m; i++) {
            int64_t cur = idx[i];
            void *ck = zap_list_get_ptr(ek, cur);
            void *cv = zap_list_get_ptr(ev, cur);
            int64_t j = i - 1;
            while (j >= 0) {
                void *jk = zap_list_get_ptr(ek, idx[j]);
                int c = zap_url_strcmp(jk, ck);
                if (c == 0) {
                    c = zap_url_strcmp(zap_list_get_ptr(ev, idx[j]), cv);
                }
                if (c <= 0) {
                    break;
                }
                idx[j + 1] = idx[j];
                j--;
            }
            idx[j + 1] = cur;
        }
    }
    void *parts = zap_list_new();
    for (int64_t t = 0; t < m; t++) {
        int64_t i = idx[t];
        if (t > 0) {
            zap_list_push_ptr(parts, zap_str_new("&", 1));
        }
        zap_list_push_ptr(parts, zap_list_get_ptr(ek, i));
        zap_list_push_ptr(parts, zap_str_new("=", 1));
        zap_list_push_ptr(parts, zap_list_get_ptr(ev, i));
    }
    return zap_json_join(parts); /* generic ZapStr*-list concatenator */
}

void *zap_url_encode_query(void *dp) { return zap_url_build_query(dp, 0); }
void *zap_url_canonical_query(void *dp) { return zap_url_build_query(dp, 1); }

/* Join two parallel raw key/value `ZapList*`s into `k=v&...`, percent-encoding
 * each component with `zap_url_encode_safe(.., safe, plus)` (#1965). `plus`
 * selects the `application/x-www-form-urlencoded` form (space -> `+`); `safe` is
 * the extra pass-through set. Caller order is preserved verbatim (no sort), so
 * interleaved repeated keys round-trip. The encoded parts are held in a traced
 * ZapList while being built (GC-safe; url runtime never collects mid-call). */
static void *zap_url_join_pairs(void *rawk, void *rawv, int64_t plus, void *safe) {
    int64_t m = zap_list_len(rawk);
    void *parts = zap_list_new();
    for (int64_t i = 0; i < m; i++) {
        if (i > 0) {
            zap_list_push_ptr(parts, zap_str_new("&", 1));
        }
        void *k = zap_list_get_ptr(rawk, i);
        void *v = zap_list_get_ptr(rawv, i);
        zap_list_push_ptr(parts, zap_url_encode_safe(k, safe, (int)plus));
        zap_list_push_ptr(parts, zap_str_new("=", 1));
        zap_list_push_ptr(parts, zap_url_encode_safe(v, safe, (int)plus));
    }
    return zap_json_join(parts);
}

/* `url.encode_query(dict, plus=, safe=)` with options (#1965). Reads the dict's
 * keys/values (iteration order — unspecified) into parallel lists and joins
 * them. Equivalent to `zap_url_encode_query` when plus=0 and safe is empty, but
 * honours the form mode and `safe` set. */
void *zap_url_encode_query_opt(void *dp, int64_t plus, void *safe) {
    void *keys = zap_dict_keys_ptr(dp);
    int64_t m = zap_list_len(keys);
    void *vals = zap_list_new();
    for (int64_t i = 0; i < m; i++) {
        void *k = zap_list_get_ptr(keys, i);
        void *v = zap_dict_get_str_ptr(dp, k);
        if (v == NULL) {
            v = zap_str_new("", 0);
        }
        zap_list_push_ptr(vals, v);
    }
    return zap_url_join_pairs(keys, vals, plus, safe);
}

/* `url.encode_query(list[(str,str)], plus=, safe=)` (#1965): the ordered-pairs
 * input form. The lowering has already destructured the `list[(str,str)]` into
 * two parallel `str` lists (an IR loop over the tuple fields), so caller order
 * and interleaved repeated keys are preserved exactly (Python `urlencode` over a
 * sequence of two-tuples). */
void *zap_url_encode_pairs(void *keys, void *vals, int64_t plus, void *safe) {
    return zap_url_join_pairs(keys, vals, plus, safe);
}

/* ===========================================================================
 * stdlib: url parse / build — urlsplit / parse_qs / urljoin (ticket #970,
 *   D-0209)
 * ---------------------------------------------------------------------------
 * The decomposition half of `encoding/url`: take a URL apart into its RFC-3986
 * components, read a `k=v&...` query string into a map, resolve a relative
 * reference against a base, and rebuild a URL from parts. Companion to the
 * percent codec above; shares `zap_url_decode_mode` (`%XX` / `+`, U+FFFD
 * replacement) and `zap_url_quote`.
 *
 * A URL is split lazily per field: `zap_url_split_fields` runs the single RFC
 * parser into slices of the original (immutable) `ZapStr`, and each of the
 * eight prelude-`UrlParts` getters (`zap_url_scheme`/`has_authority`/`userinfo`/
 * `host`/`port`/`path`/`query`/`fragment`) copies out its slice. This mirrors
 * the `KeyInfo` getters (crypto #643): re-parsing a short URL per field is
 * trivial and keeps the parser single-sourced. Only `zap_url_port` validates
 * (a non-numeric / out-of-range port raises a catchable `ValueError`, like
 * Python's `SplitResult.port`); every other getter is lenient like `urlsplit`.
 * =========================================================================== */

/* Parsed slices into a URL's immutable bytes. `port` is -1 when absent; a
 * present-but-malformed port sets `port_valid = 0` so the port getter can raise.
 * `host` is an IPv6 literal WITHOUT its surrounding brackets (Python `.hostname`
 * form); `zap_url_build` re-wraps a host containing ':'. */
typedef struct {
    const char *scheme;
    int64_t scheme_len;
    int has_authority;
    /* The raw authority (`netloc`) slice, between "//" and the next '/','?','#'
     * or end — exactly the bytes Python `SplitResult.netloc` returns, brackets,
     * userinfo and an invalid/padded port included. `url.join` reuses it verbatim
     * so a relative reference never rewrites a passed-through authority (#1961). */
    const char *netloc;
    int64_t netloc_len;
    const char *userinfo;
    int64_t userinfo_len;
    const char *host;
    int64_t host_len;
    int64_t port; /* -1 when no `:port` is present */
    int port_valid;
    const char *path;
    int64_t path_len;
    const char *query;
    int64_t query_len;
    const char *fragment;
    int64_t fragment_len;
    /* 0 when the authority is structurally well-formed; non-zero for a malformed
     * bracketed host (`[` without `]`, junk after `]`, or bracket content that is
     * not an IP-literal). `zap_url_check` turns this into a catchable ValueError
     * from `url.split` / `url.join` (#1962). */
    int structural_err;
} ZapUrlFields;

/* Structural validation of a bracketed authority host (#1962), matching the
 * cases Python `urlsplit` rejects without pulling in a full RFC-5952 numeric
 * IPv6 parser (that pairs with the IDNA/host work, not this bug fix): the host
 * between `host_start` and `b` must be a well-formed `[...]` literal — closed,
 * with nothing but an optional `:port` after `]`, and content that is either an
 * IPvFuture (`v<hex>.<non-empty>`) or an IPv6 address (contains ':' and only
 * IPv6-literal bytes `[0-9A-Fa-f:.]` plus an optional `%zone-id` tail). Returns 1
 * when the (bracketed) host is malformed, 0 otherwise. A non-bracketed host is
 * never rejected here. */
static int zap_url_bad_bracket_host(const char *p, int64_t host_start, int64_t b) {
    if (host_start >= b || p[host_start] != '[') {
        return 0; /* not a bracketed host */
    }
    int64_t close = host_start + 1;
    while (close < b && p[close] != ']') {
        close++;
    }
    if (close >= b) {
        return 1; /* unclosed '[' */
    }
    /* nothing but ":" + port may follow "]". */
    if (close + 1 < b && p[close + 1] != ':') {
        return 1;
    }
    int64_t cs = host_start + 1, ce = close; /* bracket content [cs, ce) */
    if (cs >= ce) {
        return 1; /* empty "[]" */
    }
    if (p[cs] == 'v' || p[cs] == 'V') {
        /* IPvFuture: v 1*HEXDIG "." 1*( unreserved / sub-delims / ":" ) */
        int64_t i = cs + 1;
        int64_t hex = 0;
        while (i < ce && zap_url_hexval((unsigned char)p[i]) >= 0) {
            i++;
            hex++;
        }
        if (hex == 0 || i >= ce || p[i] != '.' || i + 1 >= ce) {
            return 1;
        }
        return 0;
    }
    /* IPv6: must contain ':' and only IPv6-literal bytes, with an optional
     * "%zone-id" tail (which may carry any non-']' bytes). */
    int seen_colon = 0;
    for (int64_t i = cs; i < ce; i++) {
        unsigned char c = (unsigned char)p[i];
        if (c == '%') {
            return seen_colon ? 0 : 1; /* zone-id tail; valid only after IPv6 */
        }
        if (c == ':') {
            seen_colon = 1;
            continue;
        }
        if (c != '.' && zap_url_hexval(c) < 0) {
            return 1; /* non-IPv6 byte (e.g. "[abc]") */
        }
    }
    return seen_colon ? 0 : 1;
}

static int zap_url_is_scheme_char(unsigned char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
           (c >= '0' && c <= '9') || c == '+' || c == '-' || c == '.';
}

/* RFC-3986 §3 split of `sp` into `f`. Never raises (port validity is reported
 * via `port_valid` for the caller to act on). `allow_frag` (Python `urlsplit`'s
 * `allow_fragments`, #1968): when 0 the leading `#...` is NOT split off as a
 * fragment — it stays part of whatever component it falls in (path / query, or
 * even the authority), exactly as CPython does. The 2-argument
 * `zap_url_split_fields` wrapper keeps the default (`allow_frag = 1`) so the
 * existing getters are unchanged. */
static void zap_url_split_fields_ex(const void *sp, int allow_frag, ZapUrlFields *f) {
    const ZapStr *s = (const ZapStr *)sp;
    memset(f, 0, sizeof(*f));
    f->port = -1;
    f->port_valid = 1;

    /* Input sanitising, matching Python `urlsplit` (#1962): strip every leading
     * C0 control or space (bytes 0x00-0x20), then remove ALL tab / CR / LF
     * anywhere in the URL. Because removing an interior tab/CR/LF makes the kept
     * bytes non-contiguous (e.g. "ex\nample" -> "example"), we parse a cleaned
     * COPY and point every field slice into it; the field getters copy their
     * slice out (`zap_str_new`) before the buffer can be reclaimed, so the
     * lifetime is safe. Idempotent, so the per-field re-parse is consistent. */
    int64_t raw_n = s->len;
    const char *raw = s->data;
    int64_t lead = 0;
    while (lead < raw_n && (unsigned char)raw[lead] <= 0x20) {
        lead++;
    }
    char *clean = (char *)zap_buf(raw_n - lead > 0 ? raw_n - lead : 1);
    int64_t cn = 0;
    for (int64_t i = lead; i < raw_n; i++) {
        unsigned char c = (unsigned char)raw[i];
        if (c == '\t' || c == '\n' || c == '\r') {
            continue;
        }
        clean[cn++] = (char)c;
    }
    const char *p = clean;
    int64_t n = cn;

    /* 1. fragment: everything after the first '#' (only when `allow_frag`;
     *    otherwise the '#...' stays in the following components, #1968). */
    int64_t end = n;
    if (allow_frag) {
        for (int64_t i = 0; i < end; i++) {
            if (p[i] == '#') {
                f->fragment = p + i + 1;
                f->fragment_len = end - (i + 1);
                end = i;
                break;
            }
        }
    }

    /* 2. scheme: ALPHA *( ALPHA / DIGIT / "+" / "-" / "." ) ":" before any of
     *    '/', '?'. A leading digit disqualifies it (RFC-3986 §3.1). */
    int64_t rest = 0;
    if (end > 0 && ((p[0] >= 'A' && p[0] <= 'Z') || (p[0] >= 'a' && p[0] <= 'z'))) {
        int64_t j = 1;
        while (j < end && zap_url_is_scheme_char((unsigned char)p[j])) {
            j++;
        }
        if (j < end && p[j] == ':') {
            f->scheme = p;
            f->scheme_len = j;
            rest = j + 1;
        }
    }

    /* 3. authority: present iff the remainder begins with "//". It runs to the
     *    next '/', '?' or end. */
    int64_t auth_start = -1, auth_end = -1;
    if (end - rest >= 2 && p[rest] == '/' && p[rest + 1] == '/') {
        f->has_authority = 1;
        auth_start = rest + 2;
        auth_end = auth_start;
        while (auth_end < end && p[auth_end] != '/' && p[auth_end] != '?') {
            auth_end++;
        }
        rest = auth_end;
        /* raw authority slice (Python `SplitResult.netloc`), reused verbatim by
         * `url.join` so a resolved reference never rewrites the authority. */
        f->netloc = p + auth_start;
        f->netloc_len = auth_end - auth_start;
    }

    /* 4. query: after the first '?' in the remainder; path is before it. */
    int64_t path_start = rest, path_end = end;
    for (int64_t i = rest; i < end; i++) {
        if (p[i] == '?') {
            path_end = i;
            f->query = p + i + 1;
            f->query_len = end - (i + 1);
            break;
        }
    }
    f->path = p + path_start;
    f->path_len = path_end - path_start;

    /* 5. decompose the authority: [ userinfo "@" ] host [ ":" port ]. userinfo
     *    is everything up to the RIGHTMOST '@' (Python `rpartition('@')`). */
    if (f->has_authority) {
        int64_t a = auth_start, b = auth_end;
        int64_t at = -1;
        for (int64_t i = a; i < b; i++) {
            if (p[i] == '@') {
                at = i;
            }
        }
        int64_t host_start = a;
        if (at >= 0) {
            f->userinfo = p + a;
            f->userinfo_len = at - a;
            host_start = at + 1;
        }
        /* Bracket validation (#1962): a '[' without a matching ']' (or a ']' with
         * no '[') in the authority, and a malformed bracketed host, are rejected
         * like Python `urlsplit` ("Invalid IPv6 URL"). `zap_url_check` surfaces
         * this as a catchable ValueError. */
        int has_open = 0, has_close = 0;
        for (int64_t i = a; i < b; i++) {
            if (p[i] == '[') {
                has_open = 1;
            } else if (p[i] == ']') {
                has_close = 1;
            }
        }
        if (has_open != has_close) {
            f->structural_err = 1;
        } else if (zap_url_bad_bracket_host(p, host_start, b)) {
            f->structural_err = 1;
        }
        /* host + optional port. */
        if (host_start < b && p[host_start] == '[') {
            /* IPv6 / IPvFuture literal: host is between the brackets. */
            int64_t close = host_start + 1;
            while (close < b && p[close] != ']') {
                close++;
            }
            f->host = p + host_start + 1;
            f->host_len = (close < b ? close : b) - (host_start + 1);
            int64_t after = (close < b) ? close + 1 : b;
            if (after < b && p[after] == ':') {
                /* port text after "]:" */
                int64_t ps = after + 1, pe = b;
                int64_t val = 0, ok = 1;
                for (int64_t i = ps; i < pe; i++) {
                    if (p[i] < '0' || p[i] > '9') {
                        ok = 0;
                        break;
                    }
                    val = val * 10 + (p[i] - '0');
                    if (val > 65535) {
                        ok = 0;
                        break;
                    }
                }
                if (ps == pe) {
                    /* "]:" with no port text — lenient: no port. */
                    f->port = -1;
                    f->port_valid = 1;
                } else {
                    /* a non-empty but non-numeric / out-of-range port is invalid
                     * (raises in the getter). */
                    f->port_valid = ok;
                    f->port = ok ? val : -1;
                }
            }
        } else {
            /* reg-name host: split on the FIRST ':' (Python `partition(':')`). */
            int64_t colon = -1;
            for (int64_t i = host_start; i < b; i++) {
                if (p[i] == ':') {
                    colon = i;
                    break;
                }
            }
            if (colon < 0) {
                f->host = p + host_start;
                f->host_len = b - host_start;
            } else {
                f->host = p + host_start;
                f->host_len = colon - host_start;
                int64_t ps = colon + 1, pe = b;
                int64_t val = 0, ok = 1;
                for (int64_t i = ps; i < pe; i++) {
                    if (p[i] < '0' || p[i] > '9') {
                        ok = 0;
                        break;
                    }
                    val = val * 10 + (p[i] - '0');
                    if (val > 65535) {
                        ok = 0;
                        break;
                    }
                }
                if (ps == pe) {
                    /* "host:" with no port text — lenient: no port. */
                    f->port = -1;
                    f->port_valid = 1;
                } else {
                    /* a non-empty but non-numeric / out-of-range port is invalid
                     * (raises in the getter). */
                    f->port_valid = ok;
                    f->port = ok ? val : -1;
                }
            }
        }
    }
}

/* Default (`allow_frag = 1`) split used by the one-argument `url.split(s)`
 * getters, unchanged from #970 / #1962. */
static void zap_url_split_fields(const void *sp, ZapUrlFields *f) {
    zap_url_split_fields_ex(sp, 1, f);
}

/* Validate a URL's authority structure and raise a catchable ValueError on a
 * malformed bracketed host (#1962), the way Python `urlsplit` does. `url.split`
 * emits this as the first (throwing) step, before composing the fields, so any
 * caller that only reads e.g. `.scheme` still sees the error; `url.join` runs it
 * on both inputs. A well-formed (or authority-less) URL returns silently. */
void zap_url_check(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    if (f.structural_err) {
        const char *m = "url.split: invalid bracketed host in URL";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    /* NFKC confusable-netloc check (#1962), matching CPython `urlsplit`
     * `_checknetloc`: a non-ASCII authority that gains a `/?#@:` delimiter under
     * NFKC normalization is rejected, so a full-width `＠` / `／` / `＃` (or
     * `℀`->`a/c`) cannot smuggle an authority delimiter past the parser. Legit
     * IDN hosts (münchen.example) and ASCII authorities are unaffected. The
     * helper lives in unicode_nfkc.inc.c (same translation unit). */
    if (f.has_authority && zap_unicode_nfkc_checknetloc(f.netloc, f.netloc_len)) {
        char buf[512];
        const char *pre = "url.split: netloc '";
        const char *post = "' contains invalid characters under NFKC normalization";
        size_t o = 0;
        size_t plen = strlen(pre);
        memcpy(buf, pre, plen);
        o += plen;
        /* copy as much of the netloc as fits, leaving room for the suffix + NUL */
        size_t room = sizeof(buf) - strlen(post) - 1 - o;
        size_t nl = (size_t)(f.netloc_len > 0 ? f.netloc_len : 0);
        if (nl > room) {
            nl = room;
        }
        memcpy(buf + o, f.netloc, nl);
        o += nl;
        size_t slen = strlen(post);
        memcpy(buf + o, post, slen);
        o += slen;
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(buf, (int64_t)o));
    }
}

/* scheme (lowercased, RFC-3986 §3.1 scheme is case-insensitive). */
void *zap_url_scheme(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    if (f.scheme_len <= 0) {
        return zap_str_new("", 0);
    }
    char *out = (char *)zap_buf(f.scheme_len);
    for (int64_t i = 0; i < f.scheme_len; i++) {
        unsigned char c = (unsigned char)f.scheme[i];
        out[i] = (c >= 'A' && c <= 'Z') ? (char)(c - 'A' + 'a') : (char)c;
    }
    return zap_str_new(out, f.scheme_len);
}

int64_t zap_url_has_authority(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    return f.has_authority ? 1 : 0;
}

void *zap_url_userinfo(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    return zap_str_new(f.userinfo ? f.userinfo : "", f.userinfo_len);
}

void *zap_url_host(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    return zap_str_new(f.host ? f.host : "", f.host_len);
}

/* port — -1 when absent; raises a catchable ValueError for a present but
 * non-numeric / out-of-range port (Python `SplitResult.port` semantics). */
int64_t zap_url_port(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    if (!f.port_valid) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("url.split: invalid port in URL", 30));
    }
    return f.port;
}

void *zap_url_path(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    return zap_str_new(f.path ? f.path : "", f.path_len);
}

void *zap_url_query(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    return zap_str_new(f.query ? f.query : "", f.query_len);
}

void *zap_url_fragment(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    return zap_str_new(f.fragment ? f.fragment : "", f.fragment_len);
}

/* Raw authority slice (Python `SplitResult.netloc`) — the common-path getter for
 * the new `UrlParts.netloc` field (#1967). Brackets / userinfo / an invalid or
 * padded port are preserved verbatim. */
void *zap_url_netloc(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    return zap_str_new(f.netloc ? f.netloc : "", f.netloc_len);
}

/* ===========================================================================
 * Option-aware split getters (url.split with scheme=/allow_fragments=, and
 * url.parse, #1967/#1968). Each re-parses with the caller's `allow_frag`
 * (the `zap_url_split_fields_ex` core). The scheme getter falls back to `dflt`
 * when the URL carries no scheme (Python `urlsplit(url, scheme=...)`); the
 * default is used verbatim (only a URL-derived scheme is lower-cased). The port
 * getter raises on an invalid port; `zap_url_check_opt` raises on a malformed
 * bracketed host.
 * =========================================================================== */
static void *zap_url_scheme_lower(const ZapUrlFields *f) {
    char *out = (char *)zap_buf(f->scheme_len > 0 ? f->scheme_len : 1);
    for (int64_t i = 0; i < f->scheme_len; i++) {
        unsigned char c = (unsigned char)f->scheme[i];
        out[i] = (c >= 'A' && c <= 'Z') ? (char)(c - 'A' + 'a') : (char)c;
    }
    return zap_str_new(out, f->scheme_len);
}

void *zap_url_scheme_opt(void *sp, void *dflt, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    if (f.scheme_len > 0) {
        return zap_url_scheme_lower(&f);
    }
    const ZapStr *d = (const ZapStr *)dflt;
    return zap_str_new(d->data, d->len);
}
int64_t zap_url_has_authority_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    return f.has_authority ? 1 : 0;
}
void *zap_url_userinfo_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    return zap_str_new(f.userinfo ? f.userinfo : "", f.userinfo_len);
}
void *zap_url_host_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    return zap_str_new(f.host ? f.host : "", f.host_len);
}
int64_t zap_url_port_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    if (!f.port_valid) {
        zap_panic_typed(ZAP_EXC_VALUE_ERROR,
                        zap_str_new("url.split: invalid port in URL", 30));
    }
    return f.port;
}
void *zap_url_path_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    return zap_str_new(f.path ? f.path : "", f.path_len);
}
void *zap_url_query_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    return zap_str_new(f.query ? f.query : "", f.query_len);
}
void *zap_url_fragment_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    return zap_str_new(f.fragment ? f.fragment : "", f.fragment_len);
}
void *zap_url_netloc_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    return zap_str_new(f.netloc ? f.netloc : "", f.netloc_len);
}
void zap_url_check_opt(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    if (f.structural_err) {
        const char *m = "url.split: invalid bracketed host in URL";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
}

/* ===========================================================================
 * WHATWG-style accessor helpers (#1967), backing `UrlParts.hostname()` /
 * `.username()` / `.password()`. They parse the raw `netloc` the way Python's
 * `SplitResult` properties do: userinfo is everything before the LAST '@', and
 * within it the FIRST ':' splits username / password. `hostname()` ASCII-lower-
 * cases the (already bracket-stripped) host — no IDNA / Unicode folding.
 * =========================================================================== */
void *zap_url_lower(void *sp) {
    const ZapStr *s = (const ZapStr *)sp;
    char *out = (char *)zap_buf(s->len > 0 ? s->len : 1);
    for (int64_t i = 0; i < s->len; i++) {
        unsigned char c = (unsigned char)s->data[i];
        out[i] = (c >= 'A' && c <= 'Z') ? (char)(c - 'A' + 'a') : (char)c;
    }
    return zap_str_new(out, s->len);
}
/* Index of the LAST '@' in (`p`,`n`), or -1. */
static int64_t zap_url_last_at(const char *p, int64_t n) {
    for (int64_t i = n - 1; i >= 0; i--) {
        if (p[i] == '@') {
            return i;
        }
    }
    return -1;
}
/* 1 iff the netloc carries userinfo (contains '@'); username/password are None
 * in Python when this is 0. */
int64_t zap_url_ui_has(void *np) {
    const ZapStr *s = (const ZapStr *)np;
    return zap_url_last_at(s->data, s->len) >= 0 ? 1 : 0;
}
/* The username: the userinfo (before the last '@') up to its first ':'. */
void *zap_url_ui_user(void *np) {
    const ZapStr *s = (const ZapStr *)np;
    int64_t at = zap_url_last_at(s->data, s->len);
    if (at < 0) {
        return zap_str_new("", 0);
    }
    int64_t c = -1;
    for (int64_t i = 0; i < at; i++) {
        if (s->data[i] == ':') {
            c = i;
            break;
        }
    }
    int64_t ulen = (c >= 0) ? c : at;
    return zap_str_new(s->data, ulen);
}
/* 1 iff the userinfo contains a ':' (password present; None in Python otherwise). */
int64_t zap_url_ui_has_pass(void *np) {
    const ZapStr *s = (const ZapStr *)np;
    int64_t at = zap_url_last_at(s->data, s->len);
    if (at < 0) {
        return 0;
    }
    for (int64_t i = 0; i < at; i++) {
        if (s->data[i] == ':') {
            return 1;
        }
    }
    return 0;
}
/* The password: the userinfo after its first ':'. */
void *zap_url_ui_pass(void *np) {
    const ZapStr *s = (const ZapStr *)np;
    int64_t at = zap_url_last_at(s->data, s->len);
    if (at < 0) {
        return zap_str_new("", 0);
    }
    int64_t c = -1;
    for (int64_t i = 0; i < at; i++) {
        if (s->data[i] == ':') {
            c = i;
            break;
        }
    }
    if (c < 0) {
        return zap_str_new("", 0);
    }
    return zap_str_new(s->data + c + 1, at - (c + 1));
}

/* Emit a validated port (0-65535, so at most five digits) as ':' + decimal into
 * `out` at offset `*o`. The caller guarantees the range, so the fixed six-byte
 * scratch never overflows (the #1959 guard: `zap_url_build` rejects an
 * out-of-range port before calling, and the parser caps `url.join`'s port at
 * 65535). */
static void zap_url_emit_port(char *out, int64_t *o, int64_t port) {
    out[(*o)++] = ':';
    char tmp[6];
    int t = 0;
    int64_t v = port;
    if (v == 0) {
        tmp[t++] = '0';
    }
    while (v > 0) {
        tmp[t++] = (char)('0' + (v % 10));
        v /= 10;
    }
    while (t > 0) {
        out[(*o)++] = tmp[--t];
    }
}

/* Reassemble a URL from the eight prelude-`UrlParts` fields (`url.build`, the
 * inverse of `url.split` / Python `urlunsplit`). Round-trips a normalized URL:
 * `build(split(s)) == s`.
 *
 * Semantics match CPython `urlunsplit` (#1960), using the explicit
 * `has_authority` bit (D-0209) in place of Python's `netloc`-truthiness /
 * `uses_netloc` heuristic:
 *   - An authority is emitted when `has_authority` is set OR any of userinfo /
 *     host / port is non-empty, so a non-empty host/userinfo/port is never
 *     silently dropped. A host containing ':' (an unbracketed IPv6 literal) is
 *     re-wrapped in `[...]`.
 *   - With an authority and a non-empty path that does not start with '/', a '/'
 *     is inserted, so a relative path never fuses into the host (`http://h` + `p`
 *     -> `http://h/p`, not `http://hp`).
 *   - With NO authority and a path that begins with "//", a leading "//" is
 *     prepended so the path cannot re-parse as an authority (`//evil.com/x` ->
 *     `////evil.com/x`, matching `urlunsplit`).
 *
 * A port other than -1 (absent) or 0-65535 raises a catchable ValueError
 * (#1959) — this is the only way `url.build` raises, so its lowering is a
 * throwing call. */
void *zap_url_build(void *scheme_p, int64_t has_authority, void *userinfo_p,
                    void *host_p, int64_t port, void *path_p, void *query_p,
                    void *fragment_p) {
    const ZapStr *scheme = (const ZapStr *)scheme_p;
    const ZapStr *userinfo = (const ZapStr *)userinfo_p;
    const ZapStr *host = (const ZapStr *)host_p;
    const ZapStr *path = (const ZapStr *)path_p;
    const ZapStr *query = (const ZapStr *)query_p;
    const ZapStr *fragment = (const ZapStr *)fragment_p;

    /* #1959: reject an out-of-range port (anything but -1 or 0-65535) rather
     * than overflowing the digit scratch or emitting an invalid URL. */
    if (port != -1 && (port < 0 || port > 65535)) {
        const char *m = "url.build: port out of range (expected -1 or 0-65535)";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }

    int emit_auth = has_authority || userinfo->len > 0 || host->len > 0 || port >= 0;

    /* Upper bound: all components + separators ("://", "@", "[]", ":65535"), an
     * inserted path '/' or a leading "//" guard, "?" and "#". */
    int64_t cap = scheme->len + userinfo->len + host->len + path->len +
                  query->len + fragment->len + 24;
    char *out = (char *)zap_buf(cap);
    int64_t o = 0;

    if (scheme->len > 0) {
        memcpy(out + o, scheme->data, (size_t)scheme->len);
        o += scheme->len;
        out[o++] = ':';
    }
    if (emit_auth) {
        out[o++] = '/';
        out[o++] = '/';
        if (userinfo->len > 0) {
            memcpy(out + o, userinfo->data, (size_t)userinfo->len);
            o += userinfo->len;
            out[o++] = '@';
        }
        int ipv6 = 0;
        for (int64_t i = 0; i < host->len; i++) {
            if (host->data[i] == ':') {
                ipv6 = 1;
                break;
            }
        }
        if (ipv6) {
            out[o++] = '[';
        }
        memcpy(out + o, host->data, (size_t)host->len);
        o += host->len;
        if (ipv6) {
            out[o++] = ']';
        }
        if (port >= 0) {
            zap_url_emit_port(out, &o, port);
        }
        /* insert '/' so a non-empty relative path cannot fuse into the host. */
        if (path->len > 0 && path->data[0] != '/') {
            out[o++] = '/';
        }
    } else if (path->len >= 2 && path->data[0] == '/' && path->data[1] == '/') {
        /* no authority but the path starts "//": guard it so a round-trip
         * cannot read the path as an authority (urlunsplit). */
        out[o++] = '/';
        out[o++] = '/';
    }
    memcpy(out + o, path->data, (size_t)path->len);
    o += path->len;
    if (query->len > 0) {
        out[o++] = '?';
        memcpy(out + o, query->data, (size_t)query->len);
        o += query->len;
    }
    if (fragment->len > 0) {
        out[o++] = '#';
        memcpy(out + o, fragment->data, (size_t)fragment->len);
        o += fragment->len;
    }
    return zap_str_new(out, o);
}

/* Parse `k=v&k=v` into a dict. `multi` accumulates every value under its key in
 * a `list[str]` (Python `parse_qs`); otherwise the first value wins and the map
 * is `dict[str,str]` (a scalar convenience). Keys and values are `unquote_plus`-
 * decoded (`%XX`, `+`->space) and the decoded octets interpreted as UTF-8 with
 * U+FFFD substituted for each maximal invalid subpart (CPython
 * `parse_qs(..., errors="replace")` parity, #1963 — the result is always
 * well-formed UTF-8, never the raw non-UTF-8 bytes); a malformed `%XX` escape is
 * still left literal (lenient). A pair with no '=' keeps the key with an empty value, and
 * an empty value is kept (blank-value-friendly, Go `url.ParseQuery` form, not
 * Python's default drop). Empty segments (`&&`, leading/trailing `&`) are
 * skipped. Both ';' and '&' are NOT both separators — only '&' (Python 3.10+). */
static void *zap_url_parse_query_impl(void *qp, int multi) {
    const ZapStr *q = (const ZapStr *)qp;
    const char *p = q->data;
    int64_t n = q->len;
    void *d = zap_dict_new();
    int64_t i = 0;
    while (i < n) {
        /* one `seg` = bytes up to the next '&' (or end). */
        int64_t seg_start = i;
        while (i < n && p[i] != '&') {
            i++;
        }
        int64_t seg_end = i;
        if (i < n) {
            i++; /* skip '&' */
        }
        if (seg_end == seg_start) {
            continue; /* empty segment */
        }
        /* split the segment on the FIRST '='. */
        int64_t eq = -1;
        for (int64_t j = seg_start; j < seg_end; j++) {
            if (p[j] == '=') {
                eq = j;
                break;
            }
        }
        const char *kptr;
        int64_t klen;
        const char *vptr;
        int64_t vlen;
        if (eq < 0) {
            kptr = p + seg_start;
            klen = seg_end - seg_start;
            vptr = p + seg_end;
            vlen = 0;
        } else {
            kptr = p + seg_start;
            klen = eq - seg_start;
            vptr = p + eq + 1;
            vlen = seg_end - (eq + 1);
        }
        /* `zap_url_decode_mode` takes a ZapStr*, so wrap the slices first. Decode
         * with `+`->space and U+FFFD replacement for invalid UTF-8 (#1963), so a
         * key/value built from non-UTF-8 percent escapes is well-formed UTF-8 (as
         * CPython `parse_qs` with the default errors="replace"), never raw bytes. */
        void *kraw = zap_str_new(kptr, klen);
        void *vraw = zap_str_new(vptr, vlen);
        void *key = zap_url_decode_mode(kraw, 1, 1);
        void *val = zap_url_decode_mode(vraw, 1, 1);
        if (multi) {
            void *lst = NULL;
            if (zap_dict_contains_str(d, key)) {
                lst = zap_dict_get_str_ptr(d, key);
            }
            if (lst == NULL) {
                lst = zap_list_new();
                zap_dict_set_str_ptr(d, key, lst);
            }
            zap_list_push_ptr(lst, val);
        } else {
            if (!zap_dict_contains_str(d, key)) {
                zap_dict_set_str_ptr(d, key, val);
            }
        }
    }
    return d;
}

void *zap_url_parse_query(void *qp) { return zap_url_parse_query_impl(qp, 1); }
void *zap_url_parse_query_first(void *qp) { return zap_url_parse_query_impl(qp, 0); }

/* Count non-overlapping occurrences of `sep` (length `sl` >= 1) in (`p`,`n`). */
static int64_t zap_url_count_sep(const char *p, int64_t n, const char *sep, int64_t sl) {
    int64_t cnt = 0;
    for (int64_t i = 0; i + sl <= n;) {
        if (memcmp(p + i, sep, (size_t)sl) == 0) {
            cnt++;
            i += sl;
        } else {
            i++;
        }
    }
    return cnt;
}

/* Shared parse core for parse_qsl / parse_qs with options (#1966), matching
 * CPython 3.13 `parse_qsl`. Splits (`q`) on the `sep` substring; for each
 * segment the first `=` partitions name/value; keys/values are unquote_plus-
 * decoded under `mode` and pushed (in order) into the parallel `keys`/`vals`
 * lists. `keep_blank` keeps a segment whose value is empty; `strict` raises a
 * catchable ValueError for a segment with no `=` (and for an empty segment);
 * `max_fields >= 0` raises if `1 + count(sep)` exceeds it (the DoS guard). An
 * empty `sep` raises ValueError. Caller order is preserved verbatim. */
static void zap_url_qsl_fill(const ZapStr *q, int64_t keep_blank, int64_t strict,
                             int64_t max_fields, const ZapStr *sep, int mode,
                             void *keys, void *vals) {
    const char *p = q->data;
    int64_t n = q->len;
    const char *sd = sep->data;
    int64_t sl = sep->len;
    if (sl == 0) {
        const char *m = "url.parse_qsl: separator must be a non-empty string";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }
    if (n == 0) {
        return; /* empty query -> no pairs (CPython returns []). */
    }
    if (max_fields >= 0) {
        int64_t num_fields = 1 + zap_url_count_sep(p, n, sd, sl);
        if (max_fields < num_fields) {
            const char *m = "url.parse_qsl: max number of fields exceeded";
            zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
        }
    }
    int64_t start = 0;
    while (1) {
        int64_t pos = -1;
        for (int64_t j = start; j + sl <= n; j++) {
            if (memcmp(p + j, sd, (size_t)sl) == 0) {
                pos = j;
                break;
            }
        }
        int64_t seg_start = start;
        int64_t seg_end = (pos >= 0) ? pos : n;
        int64_t seglen = seg_end - seg_start;
        if (seglen > 0 || strict) {
            int64_t eq = -1;
            for (int64_t j = seg_start; j < seg_end; j++) {
                if (p[j] == '=') {
                    eq = j;
                    break;
                }
            }
            int has_eq = (eq >= 0);
            if (!has_eq && strict) {
                const char *m = "url.parse_qsl: bad query field";
                zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
            }
            const char *kp = p + seg_start;
            int64_t klen = has_eq ? (eq - seg_start) : seglen;
            const char *vp = has_eq ? (p + eq + 1) : (p + seg_end);
            int64_t vlen = has_eq ? (seg_end - (eq + 1)) : 0;
            if (vlen > 0 || keep_blank) {
                void *key = zap_url_decode_mode(zap_str_new(kp, klen), 1, mode);
                void *val = zap_url_decode_mode(zap_str_new(vp, vlen), 1, mode);
                zap_list_push_ptr(keys, key);
                zap_list_push_ptr(vals, val);
            }
        }
        if (pos < 0) {
            break;
        }
        start = pos + sl;
    }
}

/* `url.parse_qsl(q, ...)` -> list[(str,str)] (#1966): returns a 2-element list
 * [keys, vals] of parallel `str` lists; the lowering zips them into the interned
 * `(str,str)` tuples (the runtime cannot build a tuple with the IR's interned
 * sid). Throwing (strict / max_num_fields / empty separator / unknown errors). */
void *zap_url_parse_pairs(void *qp, int64_t keep_blank, int64_t strict,
                          int64_t max_fields, void *sep, void *errors) {
    int mode = zap_url_errmode(errors);
    void *keys = zap_list_new();
    void *vals = zap_list_new();
    zap_url_qsl_fill((const ZapStr *)qp, keep_blank, strict, max_fields,
                     (const ZapStr *)sep, mode, keys, vals);
    void *out = zap_list_new();
    zap_list_push_ptr(out, keys);
    zap_list_push_ptr(out, vals);
    return out;
}

/* `url.parse_query(q, ...)` / `url.parse_query_first(q, ...)` with options
 * (#1966): the option-aware dict builders. `multi` accumulates every value under
 * its key in a `list[str]` (parse_query, dict[str,list[str]]); otherwise the
 * first value wins (parse_query_first, dict[str,str]). Throwing like
 * `zap_url_parse_pairs`. */
void *zap_url_parse_query_e(void *qp, int64_t keep_blank, int64_t strict,
                            int64_t max_fields, void *sep, void *errors,
                            int64_t multi) {
    int mode = zap_url_errmode(errors);
    void *keys = zap_list_new();
    void *vals = zap_list_new();
    zap_url_qsl_fill((const ZapStr *)qp, keep_blank, strict, max_fields,
                     (const ZapStr *)sep, mode, keys, vals);
    void *d = zap_dict_new();
    int64_t m = zap_list_len(keys);
    for (int64_t i = 0; i < m; i++) {
        void *k = zap_list_get_ptr(keys, i);
        void *v = zap_list_get_ptr(vals, i);
        if (multi) {
            void *lst = NULL;
            if (zap_dict_contains_str(d, k)) {
                lst = zap_dict_get_str_ptr(d, k);
            }
            if (lst == NULL) {
                lst = zap_list_new();
                zap_dict_set_str_ptr(d, k, lst);
            }
            zap_list_push_ptr(lst, v);
        } else {
            if (!zap_dict_contains_str(d, k)) {
                zap_dict_set_str_ptr(d, k, v);
            }
        }
    }
    return d;
}

/* Build `k=v&...` from a `dict[str, list[str]]`, percent-encoding every key and
 * value with `zap_url_quote` and emitting one `k=v` per value (repeated keys),
 * in the dict's iteration order (unspecified). Companion to `encode_query`
 * (which is `dict[str,str]`); no sorting (use `canonical_query` for that). */
void *zap_url_encode_query_multi(void *dp) {
    void *keys = zap_dict_keys_ptr(dp);
    int64_t m = zap_list_len(keys);
    void *parts = zap_list_new();
    int first = 1;
    for (int64_t i = 0; i < m; i++) {
        void *k = zap_list_get_ptr(keys, i);
        void *ek = zap_url_quote(k);
        void *vals = zap_dict_get_str_ptr(dp, k); /* ZapList* of ZapStr* */
        int64_t vn = (vals != NULL) ? zap_list_len(vals) : 0;
        if (vn == 0) {
            /* a key mapped to an empty list emits nothing (no `k=`). */
            continue;
        }
        for (int64_t j = 0; j < vn; j++) {
            if (!first) {
                zap_list_push_ptr(parts, zap_str_new("&", 1));
            }
            first = 0;
            zap_list_push_ptr(parts, ek);
            zap_list_push_ptr(parts, zap_str_new("=", 1));
            zap_list_push_ptr(parts, zap_url_quote(zap_list_get_ptr(vals, j)));
        }
    }
    return zap_json_join(parts);
}

/* A '/'-split path segment: a slice into a (cleaned) URL buffer. */
typedef struct {
    const char *p;
    int64_t n;
} ZapUrlSeg;

/* Split a path slice (`p`,`n`) on '/' into `segs`, returning the segment count.
 * "a/b" -> ["a","b"]; "/a" -> ["","a"]; "" -> [""]; "a/" -> ["a",""]. `segs`
 * must hold at least (number of '/') + 1 entries, i.e. `n + 1`. */
static int64_t zap_url_split_path(const char *p, int64_t n, ZapUrlSeg *segs) {
    int64_t cnt = 0, start = 0;
    for (int64_t i = 0; i <= n; i++) {
        if (i == n || p[i] == '/') {
            segs[cnt].p = p + start;
            segs[cnt].n = i - start;
            cnt++;
            start = i + 1;
        }
    }
    return cnt;
}

/* Does a segment equal the literal (`lit`,`litn`)? (for "." and ".."). */
static int zap_url_seg_eq(const ZapUrlSeg *s, const char *lit, int64_t litn) {
    return s->n == litn && memcmp(s->p, lit, (size_t)litn) == 0;
}

/* Resolve a (possibly relative) reference `ref` against a base URL `base`,
 * matching CPython `urllib.parse.urljoin` (#1961; keeps the #970 / RFC-3986 §5.4
 * vectors). This is NOT the RFC-3986 §5.2 transform-reference algorithm: like
 * CPython it resolves the path by SEGMENTS, so a relative base stays relative
 * (`join("a/b","../c") == "c"`, not `/c`) and excess ".." is dropped without
 * anchoring to root; and it passes a reference's authority (`netloc`) through
 * verbatim, so an invalid/padded port, bracket text or empty userinfo is
 * preserved rather than rewritten from the decomposed host (#1961 §2). An empty
 * base or reference returns the other operand unchanged. A malformed bracketed
 * host in either operand raises a catchable ValueError, as `url.split` does
 * (#1962), so the lowering is a throwing call. `allow_frag` (Python urljoin's
 * `allow_fragments`, #1968) is threaded into both splits: when 0, a '#...' in
 * either operand stays in the path/query rather than becoming a fragment. */
void *zap_url_join_ex(void *base_p, void *ref_p, int64_t allow_frag) {
    const ZapStr *base = (const ZapStr *)base_p;
    const ZapStr *ref = (const ZapStr *)ref_p;
    /* empty operands: urljoin returns the other side verbatim. */
    if (base->len == 0) {
        return zap_str_new(ref->data, ref->len);
    }
    if (ref->len == 0) {
        return zap_str_new(base->data, base->len);
    }

    ZapUrlFields b, r;
    zap_url_split_fields_ex(base_p, (int)allow_frag, &b);
    zap_url_split_fields_ex(ref_p, (int)allow_frag, &r);
    if (b.structural_err || r.structural_err) {
        const char *m = "url.join: invalid bracketed host in URL";
        zap_panic_typed(ZAP_EXC_VALUE_ERROR, zap_str_new(m, (int64_t)strlen(m)));
    }

    int ref_has_scheme = (r.scheme_len > 0);
    /* a reference carrying its own scheme that differs from the base's is an
     * absolute URL: return it unchanged (schemes compared case-insensitively). */
    if (ref_has_scheme) {
        int same = (r.scheme_len == b.scheme_len);
        if (same) {
            for (int64_t i = 0; i < r.scheme_len; i++) {
                unsigned char x = (unsigned char)r.scheme[i];
                unsigned char y = (unsigned char)b.scheme[i];
                if (x >= 'A' && x <= 'Z') {
                    x = (unsigned char)(x - 'A' + 'a');
                }
                if (y >= 'A' && y <= 'Z') {
                    y = (unsigned char)(y - 'A' + 'a');
                }
                if (x != y) {
                    same = 0;
                    break;
                }
            }
        }
        if (!same) {
            return zap_str_new(ref->data, ref->len);
        }
    }

    /* chosen scheme = the reference's if it has one, else the base's. */
    const char *t_scheme = ref_has_scheme ? r.scheme : b.scheme;
    int64_t t_scheme_len = ref_has_scheme ? r.scheme_len : b.scheme_len;

    int t_auth;
    const char *t_netloc;
    int64_t t_netloc_len;
    const char *t_query;
    int64_t t_query_len;
    const char *t_path;
    int64_t t_path_len;

    /* the fragment is always the reference's (present iff it carried a '#'). */
    const char *t_frag = r.fragment;
    int64_t t_frag_len = r.fragment_len;

    if (r.has_authority) {
        /* reference has an authority: its netloc and path win unchanged. */
        t_auth = 1;
        t_netloc = r.netloc;
        t_netloc_len = r.netloc_len;
        t_path = r.path;
        t_path_len = r.path_len;
        t_query = r.query;
        t_query_len = r.query_len;
    } else {
        /* inherit the base's authority (passed through verbatim). */
        t_auth = b.has_authority;
        t_netloc = b.netloc;
        t_netloc_len = b.netloc_len;
        if (r.path_len == 0) {
            /* empty reference path: keep the base path; the query is the
             * reference's if present, else the base's. */
            t_path = b.path;
            t_path_len = b.path_len;
            if (r.query != NULL) {
                t_query = r.query;
                t_query_len = r.query_len;
            } else {
                t_query = b.query;
                t_query_len = b.query_len;
            }
        } else {
            t_query = r.query;
            t_query_len = r.query_len;
            /* segment resolution (CPython urljoin). */
            int64_t cap_segs = b.path_len + r.path_len + 4;
            ZapUrlSeg *segs =
                (ZapUrlSeg *)zap_buf((int64_t)sizeof(ZapUrlSeg) * cap_segs);
            int64_t ns = 0;
            if (r.path[0] == '/') {
                /* an absolute reference path ignores the base path entirely. */
                ns = zap_url_split_path(r.path, r.path_len, segs);
            } else {
                /* base_parts + ref_parts, with the base's last (non-directory)
                 * segment dropped, then empty segments strictly between the
                 * first and last removed (filter(None, seg[1:-1])). */
                ZapUrlSeg *all =
                    (ZapUrlSeg *)zap_buf((int64_t)sizeof(ZapUrlSeg) * cap_segs);
                int64_t nall = zap_url_split_path(b.path, b.path_len, all);
                if (nall > 0 && all[nall - 1].n != 0) {
                    nall--;
                }
                nall += zap_url_split_path(r.path, r.path_len, all + nall);
                if (nall > 0) {
                    segs[ns++] = all[0];
                }
                for (int64_t i = 1; i + 1 < nall; i++) {
                    if (all[i].n > 0) {
                        segs[ns++] = all[i];
                    }
                }
                if (nall > 1) {
                    segs[ns++] = all[nall - 1];
                }
            }
            /* resolve "." and ".." (".." pops, underflow ignored). */
            ZapUrlSeg *res =
                (ZapUrlSeg *)zap_buf((int64_t)sizeof(ZapUrlSeg) * cap_segs);
            int64_t nres = 0;
            for (int64_t i = 0; i < ns; i++) {
                if (zap_url_seg_eq(&segs[i], "..", 2)) {
                    if (nres > 0) {
                        nres--;
                    }
                } else if (zap_url_seg_eq(&segs[i], ".", 1)) {
                    continue;
                } else {
                    res[nres++] = segs[i];
                }
            }
            /* a trailing "." / ".." leaves a directory, i.e. a trailing '/'. */
            if (ns > 0 && (zap_url_seg_eq(&segs[ns - 1], ".", 1) ||
                           zap_url_seg_eq(&segs[ns - 1], "..", 2))) {
                res[nres].p = "";
                res[nres].n = 0;
                nres++;
            }
            /* join with '/', or "/" when nothing is left. */
            int64_t pcap = b.path_len + r.path_len + 2;
            char *path_buf = (char *)zap_buf(pcap > 0 ? pcap : 1);
            int64_t pl = 0;
            if (nres == 0) {
                path_buf[pl++] = '/';
            } else {
                for (int64_t i = 0; i < nres; i++) {
                    if (i > 0) {
                        path_buf[pl++] = '/';
                    }
                    memcpy(path_buf + pl, res[i].p, (size_t)res[i].n);
                    pl += res[i].n;
                }
            }
            t_path = path_buf;
            t_path_len = pl;
        }
    }

    /* Reassemble (urlunsplit shape, keyed on the explicit authority bit and the
     * raw netloc slice). The scheme is lower-cased; an authority forces a '/'
     * before a non-empty relative path, and an authority-less path starting
     * "//" is guarded with a leading "//". */
    int64_t cap =
        t_scheme_len + t_netloc_len + t_path_len + t_query_len + t_frag_len + 24;
    char *out = (char *)zap_buf(cap);
    int64_t o = 0;
    if (t_scheme_len > 0) {
        for (int64_t i = 0; i < t_scheme_len; i++) {
            unsigned char c = (unsigned char)t_scheme[i];
            out[o++] = (c >= 'A' && c <= 'Z') ? (char)(c - 'A' + 'a') : (char)c;
        }
        out[o++] = ':';
    }
    if (t_auth) {
        out[o++] = '/';
        out[o++] = '/';
        memcpy(out + o, t_netloc, (size_t)t_netloc_len);
        o += t_netloc_len;
        if (t_path_len > 0 && t_path[0] != '/') {
            out[o++] = '/';
        }
    } else if (t_path_len >= 2 && t_path[0] == '/' && t_path[1] == '/') {
        out[o++] = '/';
        out[o++] = '/';
    }
    memcpy(out + o, t_path, (size_t)t_path_len);
    o += t_path_len;
    /* emit '?' iff the target carries a query component (NULL => absent; a
     * present-but-empty query "?" is preserved, D-0209 / RFC-3986 §5.3). */
    if (t_query != NULL) {
        out[o++] = '?';
        memcpy(out + o, t_query, (size_t)t_query_len);
        o += t_query_len;
    }
    if (t_frag != NULL) {
        out[o++] = '#';
        memcpy(out + o, t_frag, (size_t)t_frag_len);
        o += t_frag_len;
    }
    return zap_str_new(out, o);
}

/* Default (`allow_frag = 1`) join for the two-argument `url.join(base, ref)`. */
void *zap_url_join(void *base_p, void *ref_p) {
    return zap_url_join_ex(base_p, ref_p, 1);
}

/* ===========================================================================
 * stdlib: url defrag / parse / unparse (ticket #1968)
 * ---------------------------------------------------------------------------
 * `url.defrag` splits off the fragment; `url.parse` / `url.unparse` add the
 * legacy `;params` component Python keeps distinct in `ParseResult` (vs the
 * `SplitResult` that `url.split` mirrors). WHATWG has no params; this is the
 * Python-compat layer. `ParseResult` carries the same fields as `UrlParts` plus
 * `params`, so its WHATWG accessors behave identically.
 * =========================================================================== */

/* Reassemble a URL from split fields with NO fragment (`url.defrag`'s first
 * result = urlunsplit(split(s) with fragment="")). Uses the raw netloc slice and
 * the explicit authority bit, matching `zap_url_join`'s urlunsplit tail: the
 * scheme is lower-cased, an authority forces a '/' before a non-empty relative
 * path, and an authority-less path starting "//" is guarded. */
void *zap_url_defrag_url(void *sp) {
    ZapUrlFields f;
    zap_url_split_fields(sp, &f);
    int64_t cap = f.scheme_len + f.netloc_len + f.path_len + f.query_len + 24;
    char *out = (char *)zap_buf(cap > 0 ? cap : 1);
    int64_t o = 0;
    if (f.scheme_len > 0) {
        for (int64_t i = 0; i < f.scheme_len; i++) {
            unsigned char c = (unsigned char)f.scheme[i];
            out[o++] = (c >= 'A' && c <= 'Z') ? (char)(c - 'A' + 'a') : (char)c;
        }
        out[o++] = ':';
    }
    if (f.has_authority) {
        out[o++] = '/';
        out[o++] = '/';
        memcpy(out + o, f.netloc, (size_t)f.netloc_len);
        o += f.netloc_len;
        if (f.path_len > 0 && f.path[0] != '/') {
            out[o++] = '/';
        }
    } else if (f.path_len >= 2 && f.path[0] == '/' && f.path[1] == '/') {
        out[o++] = '/';
        out[o++] = '/';
    }
    memcpy(out + o, f.path, (size_t)f.path_len);
    o += f.path_len;
    if (f.query != NULL) {
        out[o++] = '?';
        memcpy(out + o, f.query, (size_t)f.query_len);
        o += f.query_len;
    }
    return zap_str_new(out, o);
}

/* The schemes for which CPython `urlparse` recognises a `;params` component
 * (`urllib.parse.uses_params`), compared case-insensitively against `sc`. An
 * empty scheme ("") is included, so a scheme-less URL still yields params. */
static int zap_url_uses_params(const char *sc, int64_t n) {
    static const char *const L[] = {
        "",     "ftp",   "hdl",  "prospero", "http", "imap", "https", "shttp",
        "rtsp", "rtspu", "sip",  "sips",     "mms",  "sftp", "tel"};
    for (size_t k = 0; k < sizeof(L) / sizeof(L[0]); k++) {
        int64_t m = (int64_t)strlen(L[k]);
        if (m != n) {
            continue;
        }
        int eq = 1;
        for (int64_t i = 0; i < n; i++) {
            unsigned char c = (unsigned char)sc[i];
            if (c >= 'A' && c <= 'Z') {
                c = (unsigned char)(c - 'A' + 'a');
            }
            if (c != (unsigned char)L[k][i]) {
                eq = 0;
                break;
            }
        }
        if (eq) {
            return 1;
        }
    }
    return 0;
}

/* Index of the ';' that begins the `;params` of a path (CPython `_splitparams`),
 * or -1 when there is none. If the path has a '/', the ';' is searched for from
 * the LAST '/' onward (so params attach to the final segment only); otherwise
 * the first ';' anywhere. */
static int64_t zap_url_params_at(const char *path, int64_t n) {
    int64_t last_slash = -1;
    for (int64_t i = 0; i < n; i++) {
        if (path[i] == '/') {
            last_slash = i;
        }
    }
    int64_t from = (last_slash >= 0) ? last_slash : 0;
    for (int64_t i = from; i < n; i++) {
        if (path[i] == ';') {
            return i;
        }
    }
    return -1;
}

/* `url.parse` path field: the path with any `;params` stripped (only for a
 * uses_params scheme). */
void *zap_url_pr_path(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    if (zap_url_uses_params(f.scheme ? f.scheme : "", f.scheme_len)) {
        int64_t i = zap_url_params_at(f.path, f.path_len);
        if (i >= 0) {
            return zap_str_new(f.path, i);
        }
    }
    return zap_str_new(f.path ? f.path : "", f.path_len);
}

/* `url.parse` params field: the `;params` content (after the ';'), or "". */
void *zap_url_pr_params(void *sp, int64_t allow_frag) {
    ZapUrlFields f;
    zap_url_split_fields_ex(sp, (int)allow_frag, &f);
    if (zap_url_uses_params(f.scheme ? f.scheme : "", f.scheme_len)) {
        int64_t i = zap_url_params_at(f.path, f.path_len);
        if (i >= 0) {
            return zap_str_new(f.path + i + 1, f.path_len - (i + 1));
        }
    }
    return zap_str_new("", 0);
}

/* `url.unparse` path reassembly: `path;params` when params is non-empty, else
 * `path` (CPython urlunparse reinserts params before urlunsplit). */
void *zap_url_join_params(void *path_p, void *params_p) {
    const ZapStr *path = (const ZapStr *)path_p;
    const ZapStr *params = (const ZapStr *)params_p;
    if (params->len == 0) {
        return zap_str_new(path->data, path->len);
    }
    int64_t n = path->len + 1 + params->len;
    char *out = (char *)zap_buf(n > 0 ? n : 1);
    int64_t o = 0;
    memcpy(out + o, path->data, (size_t)path->len);
    o += path->len;
    out[o++] = ';';
    memcpy(out + o, params->data, (size_t)params->len);
    o += params->len;
    return zap_str_new(out, o);
}
