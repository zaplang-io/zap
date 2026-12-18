/* zap runtime fragment: xml.inc.c -- one translation unit: #include'd by zaprt.c at a
 * fixed position (order is semantic). NOT a standalone TU; it relies on declarations
 * made earlier in zaprt.c (and may leave a preprocessor #if open for a later
 * fragment). Registered in crates/codegen/src/runtime_manifest.rs; see
 * crates/codegen/FOLDER_ARCHITECTURE.md for the add-a-fragment checklist.
 */
/* ===========================================================================
 * stdlib: xml — core XML DOM tokenizer + escaping (ticket #351, D-0085)
 * ---------------------------------------------------------------------------
 * A flat, stateful pull-tokenizer over the UTF-8 source, mirroring the json
 * tokenizer (D-0059). The high-level tree build (`xml.parse`) and serialize walk
 * (`xml.dumps`) are Zap prelude functions that drive this cursor, so the runtime
 * never depends on the XmlElement layout. The tokenizer silently skips the XML
 * declaration / processing instructions / comments / DOCTYPE, emits CDATA as a
 * literal TEXT token, and decodes entities for TEXT and attribute values on
 * demand. The fragment-join step reuses `zap_json_join`. See design/0033-xml.md.
 * ======================================================================== */

enum {
    ZAP_XTOK_END = 0,    /* end of input                                      */
    ZAP_XTOK_OPEN = 1,   /* `<name`  — start-tag opened; name available        */
    ZAP_XTOK_ATTR = 2,   /* an attribute within a start tag (name + value)     */
    ZAP_XTOK_SCLOSE = 3, /* `>`      — start tag closed; element has content    */
    ZAP_XTOK_SELF = 4,   /* `/>`     — self-closing (empty) element            */
    ZAP_XTOK_TEXT = 5,   /* character data (value)                             */
    ZAP_XTOK_CLOSE = 6,  /* `</name>`                                          */
    ZAP_XTOK_CDATA = 7,
    ZAP_XTOK_DOCTYPE = 8,
    ZAP_XTOK_SPACE = 9,
    ZAP_XTOK_ERR = -1
};

/* The cursor holds its UTF-8 source as a TRACED reference (`src`, a `ZapStr*`),
 * not a raw interior pointer, and locates every slice by BYTE OFFSET into
 * `src->data`. This is what keeps it sound under the precise moving Immix
 * collector (#2115): the prelude builder (`__xml_parse` / `__xml_build`) allocates
 * on nearly every token while the cursor is live, so a safepoint between two
 * cursor calls can evacuate the movable `str`/`bytes` source. Because the cursor
 * is a PRECISE object whose first (and only) pointer field is `src`, the collector
 * rewrites `src` on a move (and marks the source reachable on both collectors);
 * each cursor call re-derives `src->data` fresh, so no pointer is ever cached
 * across a safepoint. A single cursor call never polls a safepoint, so `src->data`
 * stays valid for that call's duration even across its own allocations. */
typedef struct {
    ZapStr *src;     /* traced: the source str/bytes object (MUST be field 0)   */
    int64_t len;
    int64_t pos;
    int64_t kind;    /* current token kind (ZAP_XTOK_*)                        */
    int64_t in_tag;  /* inside a start tag (expecting attrs / `>` / `/>`)       */
    int64_t nmoff;   /* current token name slice: byte offset into src->data   */
    int64_t nmlen;
    int64_t vloff;   /* current token value slice: byte offset into src->data  */
    int64_t vllen;
    int64_t token_start;
    const char *error; /* static diagnostic string */
    int64_t has_ent; /* value slice contains `&` entities to decode            */
} ZapXmlLex;

/* Precise descriptor: one traced pointer (`src`) at offset 0; the rest is leaf
 * scalar state. Marking the cursor marks `src`, keeping the source reachable and
 * (under the moving collector) rewriting `src` when the source is evacuated. */
static const int32_t zap_off_xmllex[] = {(int32_t)offsetof(ZapXmlLex, src)};
static const ZapTypeDesc zap_desc_xmllex = {(int64_t)sizeof(ZapXmlLex), ZAP_TD_PRECISE, 1,
                                            zap_off_xmllex};

static int zap_xml_is_ws(char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r';
}

static int64_t zap_xml_skip_ws(const char *d, int64_t n, int64_t i) {
    while (i < n && zap_xml_is_ws(d[i])) i++;
    return i;
}

static int zap_xml_match(const char *d, int64_t n, int64_t i, const char *literal) {
    size_t len = strlen(literal);
    return i <= n && (uint64_t)(n - i) >= len && memcmp(d + i, literal, len) == 0;
}

static int64_t zap_xml_read_utf8(const char *d, int64_t n, int64_t i, uint32_t *cp);

/* XML 1.0 Fifth Edition NameStartChar / NameChar, with one QName colon. */
static int zap_xml_name_start(uint32_t c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_' ||
           (c >= 0xc0 && c <= 0xd6) || (c >= 0xd8 && c <= 0xf6) ||
           (c >= 0xf8 && c <= 0x2ff) || (c >= 0x370 && c <= 0x37d) ||
           (c >= 0x37f && c <= 0x1fff) || (c >= 0x200c && c <= 0x200d) ||
           (c >= 0x2070 && c <= 0x218f) || (c >= 0x2c00 && c <= 0x2fef) ||
           (c >= 0x3001 && c <= 0xd7ff) || (c >= 0xf900 && c <= 0xfdcf) ||
           (c >= 0xfdf0 && c <= 0xfffd) || (c >= 0x10000 && c <= 0xeffff);
}

static int zap_xml_name_char(uint32_t c) {
    return zap_xml_name_start(c) || (c >= '0' && c <= '9') || c == '-' || c == '.' ||
           c == 0xb7 || (c >= 0x300 && c <= 0x36f) || (c >= 0x203f && c <= 0x2040);
}

static int64_t zap_xml_name_end(const char *d, int64_t n, int64_t i) {
    if (i == n) return i;
    uint32_t cp;
    int64_t next = zap_xml_read_utf8(d, n, i, &cp);
    if (next < 0 || !zap_xml_name_start(cp)) return i;
    i = next;
    int colon = 0;
    while (i < n) {
        if (d[i] == ':' && !colon && i + 1 < n) {
            next = zap_xml_read_utf8(d, n, i + 1, &cp);
            if (next < 0 || !zap_xml_name_start(cp)) break;
            colon = 1;
        } else {
            next = zap_xml_read_utf8(d, n, i, &cp);
            if (next < 0 || !zap_xml_name_char(cp)) break;
        }
        i = next;
    }
    return i;
}

int64_t zap_xml_valid_name(void *sp) {
    ZapStr *s = sp;
    return s->len > 0 && zap_xml_name_end(s->data, s->len, 0) == s->len;
}

static int64_t zap_xml_bad(ZapXmlLex *lx, int64_t pos, const char *message) {
    lx->token_start = pos;
    lx->error = message;
    return lx->kind = ZAP_XTOK_ERR;
}

static int64_t zap_xml_decode(const char *s, int64_t n, char *out, int attr);

typedef enum {
    ZAP_XML_UTF8, ZAP_XML_UTF16LE, ZAP_XML_UTF16BE, ZAP_XML_LATIN1, ZAP_XML_ASCII
} ZapXmlEncoding;

static int zap_xml_char(uint32_t cp);
static int64_t zap_xml_utf8(unsigned long cp, char *out);

/* Decode one scalar, returning -1 for an invalid UTF-8 sequence. */
static int64_t zap_xml_read_utf8(const char *d, int64_t n, int64_t i, uint32_t *cp) {
    unsigned char first = (unsigned char)d[i++];
    if (first < 128) {
        *cp = first;
        return i;
    }
    int width = first < 0xe0 ? 2 : first < 0xf0 ? 3 : 4;
    if (first < 0xc2 || first > 0xf4 || n - i < width - 1) return -1;
    uint32_t value = first & (0x7f >> width);
    for (int k = 1; k < width; k++) {
        unsigned char next = (unsigned char)d[i++];
        if ((next & 0xc0) != 0x80) return -1;
        value = (value << 6) | (next & 0x3f);
    }
    if ((width == 3 && value < 0x800) || (width == 4 && value < 0x10000)) return -1;
    *cp = value;
    return i;
}

static uint32_t zap_xml_word(const char *d, ZapXmlEncoding enc) {
    unsigned char a = (unsigned char)d[0], b = (unsigned char)d[1];
    return enc == ZAP_XML_UTF16LE ? (uint32_t)a | ((uint32_t)b << 8)
                                : (uint32_t)b | ((uint32_t)a << 8);
}

static int64_t zap_xml_read_utf16(const char *d, int64_t n, int64_t i,
                                  ZapXmlEncoding enc, uint32_t *cp) {
    if (n - i < 2) return -1;
    uint32_t first = zap_xml_word(d + i, enc);
    i += 2;
    if (first >= 0xd800 && first <= 0xdbff) {
        if (n - i < 2) return -1;
        uint32_t second = zap_xml_word(d + i, enc);
        if (second < 0xdc00 || second > 0xdfff) return -1;
        first = 0x10000 + ((first - 0xd800) << 10) + second - 0xdc00;
        i += 2;
    }
    *cp = first;
    return i;
}

static int zap_xml_ascii_eq(const char *name, int64_t len, const char *lower) {
    if ((uint64_t)len != strlen(lower)) return 0;
    for (int64_t i = 0; i < len; i++) {
        char c = name[i];
        if (c >= 'A' && c <= 'Z') c = (char)(c - 'A' + 'a');
        if (c != lower[i]) return 0;
    }
    return 1;
}

/* Parse the XML 1.0 declaration, if present. Return the encoding span (if
 * supplied) and the end of the declaration, or -1 on invalid syntax. */
static int64_t zap_xml_declaration(const char *d, int64_t n, int64_t start,
                                    int64_t *enc_start, int64_t *enc_len) {
    *enc_len = 0;
    if (!zap_xml_match(d, n, start, "<?xml") || n - start < 6 ||
        !zap_xml_is_ws(d[start + 5])) return start;

    const char *keys[] = {"version", "encoding", "standalone"};
    int64_t i = start + 5;
    for (int field = 0; field < 3; field++) {
        int64_t k = zap_xml_skip_ws(d, n, i);
        if (field > 0 && zap_xml_match(d, n, k, "?>")) return k + 2;
        if (k == i) return -1;
        if (!zap_xml_match(d, n, k, keys[field])) {
            if (field == 1) continue;
            return -1;
        }
        k = zap_xml_skip_ws(d, n, k + (int64_t)strlen(keys[field]));
        if (k == n || d[k] != '=') return -1;
        k = zap_xml_skip_ws(d, n, k + 1);
        if (k == n || (d[k] != '"' && d[k] != '\'')) return -1;
        char quote = d[k++];
        int64_t value = k;
        while (k < n && d[k] != quote) k++;
        if (k == n) return -1;
        int64_t size = k - value;
        if (field == 0 && (size != 3 || memcmp(d + value, "1.0", 3) != 0)) return -1;
        if (field == 1) {
            *enc_start = value;
            *enc_len = size;
            if (!size) return -1;
            for (int64_t a = value; a < k; a++) {
                char c = d[a];
                if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z')) continue;
                if (a == value || !((c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-'))
                    return -1;
            }
        }
        if (field == 2 && !((size == 3 && memcmp(d + value, "yes", 3) == 0) ||
                            (size == 2 && memcmp(d + value, "no", 2) == 0))) return -1;
        i = k + 1;
    }
    i = zap_xml_skip_ws(d, n, i);
    return zap_xml_match(d, n, i, "?>") ? i + 2 : -1;
}

static int zap_xml_encoding_is(const char *d, int64_t size, ZapXmlEncoding enc) {
    switch (enc) {
        case ZAP_XML_UTF8: return zap_xml_ascii_eq(d, size, "utf-8") ||
                                  zap_xml_ascii_eq(d, size, "utf8");
        case ZAP_XML_UTF16LE: return zap_xml_ascii_eq(d, size, "utf-16") ||
                                     zap_xml_ascii_eq(d, size, "utf-16le");
        case ZAP_XML_UTF16BE: return zap_xml_ascii_eq(d, size, "utf-16") ||
                                     zap_xml_ascii_eq(d, size, "utf-16be");
        case ZAP_XML_ASCII: return zap_xml_ascii_eq(d, size, "ascii") ||
                                   zap_xml_ascii_eq(d, size, "us-ascii");
        case ZAP_XML_LATIN1: return zap_xml_ascii_eq(d, size, "iso-8859-1") ||
                                    zap_xml_ascii_eq(d, size, "latin-1");
    }
    return 0;
}

static void zap_xml_prepare(ZapXmlLex *lx, int raw_bytes) {
    const char *d = lx->src->data;
    const int64_t n = lx->len;
    ZapXmlEncoding enc = ZAP_XML_UTF8;
    int64_t start = 0;
    int utf8_bom = zap_xml_match(d, n, 0, "\xef\xbb\xbf");
    if (utf8_bom) start = 3;
    if (raw_bytes && n >= 2) {
        const unsigned char *bytes = (const unsigned char *)d;
        if (bytes[0] == 0xff && bytes[1] == 0xfe) { enc = ZAP_XML_UTF16LE; start = 2; }
        else if (bytes[0] == 0xfe && bytes[1] == 0xff) { enc = ZAP_XML_UTF16BE; start = 2; }
        else if (bytes[0] == '<' && bytes[1] == 0) enc = ZAP_XML_UTF16LE;
        else if (bytes[0] == 0 && bytes[1] == '<') enc = ZAP_XML_UTF16BE;
    }
    const int utf16 = enc == ZAP_XML_UTF16LE || enc == ZAP_XML_UTF16BE;
    int64_t enc_start = 0, enc_len = 0;
    if (!utf16 && zap_xml_declaration(d, n, start, &enc_start, &enc_len) < 0) {
        zap_xml_bad(lx, start, "invalid XML declaration");
        return;
    }
    if (!utf16 && raw_bytes && enc_len && !zap_xml_encoding_is(d + enc_start, enc_len, enc)) {
        if (!utf8_bom && zap_xml_encoding_is(d + enc_start, enc_len, ZAP_XML_LATIN1)) {
            enc = ZAP_XML_LATIN1;
        } else if (!utf8_bom && zap_xml_encoding_is(d + enc_start, enc_len, ZAP_XML_ASCII)) {
            enc = ZAP_XML_ASCII;
        } else {
            zap_xml_bad(lx, enc_start, "unsupported or conflicting XML encoding");
            return;
        }
    }
    /* Keep the input object for the common case. Normalization and conversion
     * each need at most two UTF-8 bytes per input byte. */
    int convert = utf16 || enc == ZAP_XML_LATIN1 || memchr(d, '\r', (size_t)n) != NULL;
    if (convert && n > INT64_MAX / 2) {
        zap_xml_bad(lx, 0, "XML document is too large");
        return;
    }
    char *out = convert ? zap_buf(n * 2) : NULL;
    int64_t written = 0;
    int prev_cr = 0;
    for (int64_t i = start; i < n;) {
        uint32_t cp = (unsigned char)d[i];
        int64_t end = i + 1;
        if (enc == ZAP_XML_UTF8) end = zap_xml_read_utf8(d, n, i, &cp);
        if (utf16) end = zap_xml_read_utf16(d, n, i, enc, &cp);
        if (end < 0 || !zap_xml_char(cp) || (enc == ZAP_XML_ASCII && cp > 127)) {
            zap_xml_bad(lx, i, "invalid XML character or byte sequence");
            return;
        }
        if (out && !(prev_cr && cp == '\n')) {
            written += zap_xml_utf8(cp == '\r' ? '\n' : cp, out + written);
        }
        prev_cr = cp == '\r';
        i = end;
    }
    if (out) {
        lx->src = zap_str_new(out, written);
        lx->len = written;
        start = 0;
    }
    int64_t body = zap_xml_declaration(lx->src->data, lx->len, start, &enc_start, &enc_len);
    if (body < 0) {
        zap_xml_bad(lx, start, "invalid XML declaration");
    } else if (utf16 && enc_len && !zap_xml_encoding_is(lx->src->data + enc_start, enc_len, enc)) {
        zap_xml_bad(lx, enc_start, "conflicting UTF-16 declaration");
    } else {
        lx->pos = body;
    }
}

/* Open a cursor over a str/bytes source (a ZapStr*). The source is retained via
 * the cursor's traced `src` field (see the ZapXmlLex note) rather than cached as a
 * raw interior pointer, so it survives / is relocated correctly by a moving GC. */
void *zap_xml_lex_new(void *s, int64_t raw_bytes) {
    ZapStr *z = (ZapStr *)s;
    ZapXmlLex *lx = (ZapXmlLex *)zap_obj(&zap_desc_xmllex);
    lx->src = z;
    lx->len = z->len;
    lx->pos = 0;
    lx->token_start = lx->pos;
    lx->error = NULL;
    lx->kind = ZAP_XTOK_END;
    lx->in_tag = 0;
    lx->nmoff = 0;
    lx->nmlen = 0;
    lx->vloff = 0;
    lx->vllen = 0;
    lx->has_ent = 0;
    zap_xml_prepare(lx, raw_bytes != 0);
    return lx;
}

/* Consume the external identifier and the optional internal subset without
 * interpreting any DTD declarations. In particular, entity declarations
 * never acquire bindings. Quotes, comments and PIs have their own delimiters. */
static int64_t zap_xml_doctype_end(const char *d, int64_t n, int64_t i) {
    if (i == n || !zap_xml_is_ws(d[i])) return -1;
    i = zap_xml_skip_ws(d, n, i);
    int64_t end = zap_xml_name_end(d, n, i);
    if (end == i) return -1;
    i = zap_xml_skip_ws(d, n, end);
    int literals = 0;
    if (zap_xml_match(d, n, i, "SYSTEM")) literals = 1;
    else if (zap_xml_match(d, n, i, "PUBLIC")) literals = 2;
    if (literals) {
        i += 6;
        for (int k = 0; k < literals; k++) {
            int64_t start = zap_xml_skip_ws(d, n, i);
            if (start == i || start == n || (d[start] != '"' && d[start] != '\''))
                return -1;
            char quote = d[start];
            i = start + 1;
            while (i < n && d[i] != quote) i++;
            if (i == n) return -1;
            i++;
        }
        i = zap_xml_skip_ws(d, n, i);
    }
    if (i < n && d[i] == '[') {
        i++;
        while (i < n && d[i] != ']') {
            if (zap_xml_is_ws(d[i])) {
                i++;
            } else if (zap_xml_match(d, n, i, "<!--")) {
                i += 4;
                while (i < n && !zap_xml_match(d, n, i, "--")) i++;
                if (!zap_xml_match(d, n, i, "-->")) return -1;
                i += 3;
            } else if (zap_xml_match(d, n, i, "<?")) {
                i += 2;
                while (i < n && !zap_xml_match(d, n, i, "?>")) i++;
                if (i == n) return -1;
                i += 2;
            } else if (d[i] == '%') {
                int64_t name = i + 1;
                i = zap_xml_name_end(d, n, name);
                if (i == name || i == n || d[i++] != ';') return -1;
            } else if (zap_xml_match(d, n, i, "<!ENTITY ") ||
                       zap_xml_match(d, n, i, "<!NOTATION ") ||
                       zap_xml_match(d, n, i, "<!ELEMENT ") ||
                       zap_xml_match(d, n, i, "<!ATTLIST ")) {
                i += 2;
                char quote = 0;
                while (i < n && (quote || d[i] != '>')) {
                    char ch = d[i++];
                    if (quote) {
                        if (ch == quote) quote = 0;
                    } else if (ch == '\'' || ch == '"') {
                        quote = ch;
                    } else if (ch == '<' || ch == ']') {
                        return -1;
                    }
                }
                if (i == n) return -1;
                i++;
            } else {
                return -1;
            }
        }
        if (i == n) return -1;
        i = zap_xml_skip_ws(d, n, i + 1);
    }
    return i < n && d[i] == '>' ? i + 1 : -1;
}

/* Advance to and classify the next token; returns (and stores) its kind. `d` is
 * re-derived from the traced source on entry and is never cached across a call. */
int64_t zap_xml_lex_next(void *h) {
    ZapXmlLex *lx = (ZapXmlLex *)h;
    if (lx->kind == ZAP_XTOK_ERR) return ZAP_XTOK_ERR;
    const char *d = lx->src->data;
    int64_t n = lx->len;

    if (lx->in_tag) {
        int64_t i = zap_xml_skip_ws(d, n, lx->pos);
        lx->token_start = i;
        if (zap_xml_match(d, n, i, "/>")) {
            lx->pos = i + 2;
            lx->in_tag = 0;
            return lx->kind = ZAP_XTOK_SELF;
        }
        if (i < n && d[i] == '>') {
            lx->pos = i + 1;
            lx->in_tag = 0;
            return lx->kind = ZAP_XTOK_SCLOSE;
        }
        int64_t ne = zap_xml_name_end(d, n, i);
        if (ne == i || i == lx->pos)
            return zap_xml_bad(lx, i, "expected a space and attribute or the end of the start tag");
        int64_t j = zap_xml_skip_ws(d, n, ne);
        if (j == n || d[j] != '=')
            return zap_xml_bad(lx, j, "expected '=' after attribute name");
        j = zap_xml_skip_ws(d, n, j + 1);
        if (j == n || (d[j] != '"' && d[j] != '\''))
            return zap_xml_bad(lx, j, "expected a quoted attribute value");
        char quote = d[j++];
        int64_t vs = j;
        while (j < n && d[j] != quote && d[j] != '<') j++;
        if (j == n || d[j] != quote)
            return zap_xml_bad(lx, j, "invalid or unterminated attribute value");
        if (zap_xml_decode(d + vs, j - vs, NULL, 1) < 0)
            return zap_xml_bad(lx, vs, "invalid entity reference");
        lx->nmoff = i;
        lx->nmlen = ne - i;
        lx->vloff = vs;
        lx->vllen = j - vs;
        lx->has_ent = 1;
        lx->pos = j + 1;
        return lx->kind = ZAP_XTOK_ATTR;
    }

    for (;;) {
        int64_t i = lx->pos;
        lx->token_start = i;
        if (i == n) return lx->kind = ZAP_XTOK_END;
        if (d[i] != '<') {
            int64_t j = i;
            while (j < n && d[j] != '<') {
                if (zap_xml_match(d, n, j, "]]>"))
                    return zap_xml_bad(lx, j, "unexpected CDATA terminator");
                j++;
            }
            if (zap_xml_decode(d + i, j - i, NULL, 0) < 0)
                return zap_xml_bad(lx, i, "invalid entity reference");
            lx->vloff = i;
            lx->vllen = j - i;
            lx->has_ent = 1;
            lx->pos = j;
            return lx->kind = (zap_xml_skip_ws(d, j, i) == j ? ZAP_XTOK_SPACE : ZAP_XTOK_TEXT);
        }
        if (zap_xml_match(d, n, i, "<?")) {
            int64_t target = i + 2;
            int64_t j = zap_xml_name_end(d, n, target);
            if (zap_xml_ascii_eq(d + target, j - target, "xml"))
                return zap_xml_bad(lx, i, "XML declaration must be at the start");
            if (j == target || (j < n && !zap_xml_is_ws(d[j]) && !zap_xml_match(d, n, j, "?>")))
                return zap_xml_bad(lx, j, "invalid processing instruction");
            while (j < n && !zap_xml_match(d, n, j, "?>")) j++;
            if (j == n) return zap_xml_bad(lx, i, "unterminated processing instruction");
            lx->pos = j + 2;
            continue;
        }
        if (zap_xml_match(d, n, i, "<!--")) {
            int64_t j = i + 4;
            while (j < n && !zap_xml_match(d, n, j, "--")) j++;
            if (!zap_xml_match(d, n, j, "-->"))
                return zap_xml_bad(lx, j, "invalid or unterminated comment");
            lx->pos = j + 3;
            continue;
        }
        if (zap_xml_match(d, n, i, "<![CDATA[")) {
            int64_t cs = i + 9;
            int64_t ce = cs;
            while (ce < n && !zap_xml_match(d, n, ce, "]]>")) ce++;
            if (ce == n) return zap_xml_bad(lx, i, "unterminated CDATA section");
            lx->vloff = cs;
            lx->vllen = ce - cs;
            lx->has_ent = 0;
            lx->pos = ce + 3;
            return lx->kind = ZAP_XTOK_CDATA;
        }
        if (zap_xml_match(d, n, i, "<!DOCTYPE")) {
            int64_t end = zap_xml_doctype_end(d, n, i + 9);
            if (end < 0) return zap_xml_bad(lx, i, "invalid or unterminated DOCTYPE");
            lx->pos = end;
            return lx->kind = ZAP_XTOK_DOCTYPE;
        }
        int close = zap_xml_match(d, n, i, "</");
        int64_t ns = i + (close ? 2 : 1);
        int64_t ne = zap_xml_name_end(d, n, ns);
        if (ns == ne) return zap_xml_bad(lx, ns, "expected an XML name");
        lx->nmoff = ns;
        lx->nmlen = ne - ns;
        if (close) {
            int64_t j = zap_xml_skip_ws(d, n, ne);
            if (j == n || d[j] != '>')
                return zap_xml_bad(lx, j, "expected '>' after closing name");
            lx->pos = j + 1;
            return lx->kind = ZAP_XTOK_CLOSE;
        }
        lx->pos = ne;
        lx->in_tag = 1;
        return lx->kind = ZAP_XTOK_OPEN;
    }
}

/* The source stays available for diagnostics while the cursor is live. */
void zap_xml_lex_fail(void *h, void *fallback) {
    ZapXmlLex *lx = h;
    ZapStr *message = fallback;
    if (lx->error) message = zap_str_new(lx->error, (int64_t)strlen(lx->error));
    int64_t line = 1;
    int64_t column = 0;
    const char *d = lx->src->data;
    int64_t start = zap_xml_match(d, lx->len, 0, "\xef\xbb\xbf") ? 3 : 0;
    for (int64_t i = start; i < lx->token_start; i++) {
        unsigned char ch = (unsigned char)d[i];
        if (ch == '\r' || ch == '\n') {
            if (ch == '\n' && i > start && d[i - 1] == '\r') continue;
            line++;
            column = 0;
        } else if ((ch & 0xc0) != 0x80) {
            column++;
        }
    }
    char suffix[96];
    int len = snprintf(suffix, sizeof suffix, ": line %lld, column %lld",
                       (long long)line, (long long)column);
    char *display = zap_buf(message->len + len);
    memcpy(display, message->data, (size_t)message->len);
    memcpy(display + message->len, suffix, (size_t)len);
    void *exc = zap_exception_new(ZAP_EXC_XML_PARSE_ERROR,
                                  zap_str_new(display, message->len + len));
    int64_t *location = zap_buf(2 * sizeof *location);
    location[0] = line;
    location[1] = column;
    zap_exception_set_payload(exc, location);
    zap_panic(exc);
}

int64_t zap_xml_error_line(void *exc) {
    int64_t *location = zap_exception_payload(exc);
    return location ? location[0] : 1;
}

int64_t zap_xml_error_column(void *exc) {
    int64_t *location = zap_exception_payload(exc);
    return location ? location[1] : 0;
}

/* The current token's name (OPEN / ATTR / CLOSE). The source pointer is re-derived
 * from the traced `src` here (never cached across the earlier `_lex_next`), and the
 * copy in `zap_str_new` runs within this one call, so no move can invalidate it. */
void *zap_xml_lex_name(void *h) {
    ZapXmlLex *lx = (ZapXmlLex *)h;
    return zap_str_new(lx->src->data + lx->nmoff, lx->nmlen);
}

/* Encode a Unicode code point as UTF-8 into `out`; returns the byte count. */
static int64_t zap_xml_utf8(unsigned long cp, char *out) {
    if (cp < 0x80) {
        out[0] = (char)cp;
        return 1;
    }
    if (cp < 0x800) {
        out[0] = (char)(0xC0 | (cp >> 6));
        out[1] = (char)(0x80 | (cp & 0x3F));
        return 2;
    }
    if (cp < 0x10000) {
        out[0] = (char)(0xE0 | (cp >> 12));
        out[1] = (char)(0x80 | ((cp >> 6) & 0x3F));
        out[2] = (char)(0x80 | (cp & 0x3F));
        return 3;
    }
    out[0] = (char)(0xF0 | (cp >> 18));
    out[1] = (char)(0x80 | ((cp >> 12) & 0x3F));
    out[2] = (char)(0x80 | ((cp >> 6) & 0x3F));
    out[3] = (char)(0x80 | (cp & 0x3F));
    return 4;
}

static int zap_xml_char(uint32_t cp) {
    return cp == 9 || cp == 10 || cp == 13 || (cp >= 32 && cp <= 0xd7ff) ||
           (cp >= 0xe000 && cp <= 0xfffd) || (cp >= 0x10000 && cp <= 0x10ffff);
}

/* Decode references or validate them when out is NULL. An error is terminal,
 * so repeated ampersands or long digit sequences still take linear time. */
static int64_t zap_xml_decode(const char *s, int64_t n, char *out, int attr) {
    int64_t o = 0;
    for (int64_t i = 0; i < n;) {
        uint32_t cp;
        if (s[i] != '&') {
            if (out) out[o] = attr && zap_xml_is_ws(s[i]) ? ' ' : s[i];
            o++;
            i++;
            continue;
        }
        if (zap_xml_match(s, n, i, "&lt;")) { cp = '<'; i += 4; }
        else if (zap_xml_match(s, n, i, "&gt;")) { cp = '>'; i += 4; }
        else if (zap_xml_match(s, n, i, "&amp;")) { cp = '&'; i += 5; }
        else if (zap_xml_match(s, n, i, "&quot;")) { cp = '"'; i += 6; }
        else if (zap_xml_match(s, n, i, "&apos;")) { cp = '\''; i += 6; }
        else if (zap_xml_match(s, n, i, "&#")) {
            i += 2;
            unsigned base = 10;
            if (i < n && s[i] == 'x') { base = 16; i++; }
            int64_t start = i;
            cp = 0;
            while (i < n && s[i] != ';') {
                unsigned char c = (unsigned char)s[i++];
                unsigned digit = (c >= '0' && c <= '9') ? (unsigned)(c - '0') :
                                 (c >= 'a' && c <= 'f') ? (unsigned)(c - 'a' + 10) :
                                 (c >= 'A' && c <= 'F') ? (unsigned)(c - 'A' + 10) : 16;
                if (digit >= base) return -1;
                cp = cp * base + digit;
                if (cp > 0x10ffff) return -1;
            }
            if (i == start || i == n || !zap_xml_char(cp)) return -1;
            i++;
        } else {
            return -1;
        }
        char scratch[4];
        o += zap_xml_utf8(cp, out ? out + o : scratch);
    }
    return o;
}

/* The current token's value (ATTR value / TEXT content), entity-decoded. The
 * source pointer is re-derived from the traced `src` at each use (after `zap_buf`
 * in the entity path), so no allocation in this call can leave it dangling. */
void *zap_xml_lex_value(void *h) {
    ZapXmlLex *lx = (ZapXmlLex *)h;
    if (!lx->has_ent) {
        return zap_str_new(lx->src->data + lx->vloff, lx->vllen);
    }
    char *out = (char *)zap_buf(lx->vllen > 0 ? lx->vllen : 1);
    int64_t o = zap_xml_decode(lx->src->data + lx->vloff, lx->vllen, out, lx->kind == ZAP_XTOK_ATTR);
    return zap_str_new(out, o);
}

/* Escape text content: `&` `<` `>`. */
void *zap_xml_esc_text(void *sp) {
    ZapStr *s = (ZapStr *)sp;
    int64_t n = s->len;
    const char *in = s->data;
    char *out = (char *)zap_buf(n * 5 > 0 ? n * 5 : 1); /* worst case `&amp;` */
    int64_t o = 0;
    for (int64_t i = 0; i < n; i++) {
        char c = in[i];
        if (c == '\r') {
            memcpy(out + o, "&#13;", 5);
            o += 5;
        } else if (c == '&') {
            memcpy(out + o, "&amp;", 5);
            o += 5;
        } else if (c == '<') {
            memcpy(out + o, "&lt;", 4);
            o += 4;
        } else if (c == '>') {
            memcpy(out + o, "&gt;", 4);
            o += 4;
        } else {
            out[o++] = c;
        }
    }
    return zap_str_new(out, o);
}

/* Escape an attribute value and wrap it in double quotes: `&` `<` `"`. */
void *zap_xml_esc_attr(void *sp) {
    ZapStr *s = (ZapStr *)sp;
    int64_t n = s->len;
    const char *in = s->data;
    char *out = (char *)zap_buf(n * 6 + 2); /* worst case `&quot;` + two quotes */
    int64_t o = 0;
    out[o++] = '"';
    for (int64_t i = 0; i < n; i++) {
        char c = in[i];
        if (c == '\r' || c == '\n' || c == '\t') {
            const char *reference = c == '\r' ? "&#13;" : c == '\n' ? "&#10;" : "&#09;";
            memcpy(out + o, reference, 5);
            o += 5;
        } else if (c == '>') {
            memcpy(out + o, "&gt;", 4);
            o += 4;
        } else if (c == '&') {
            memcpy(out + o, "&amp;", 5);
            o += 5;
        } else if (c == '<') {
            memcpy(out + o, "&lt;", 4);
            o += 4;
        } else if (c == '"') {
            memcpy(out + o, "&quot;", 6);
            o += 6;
        } else {
            out[o++] = c;
        }
    }
    out[o++] = '"';
    return zap_str_new(out, o);
}

