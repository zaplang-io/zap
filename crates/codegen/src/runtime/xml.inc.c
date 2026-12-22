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
 * never depends on the XmlElement layout. The tokenizer checks lexical XML
 * rules and reports comments, processing instructions, DOCTYPE and CDATA so
 * the builder can enforce the document grammar. Byte input is decoded before
 * tokenization. Pull input uses the same tokenizer after a readiness probe
 * has found a complete lexical unit. See docs/XML.md.
 * ======================================================================== */

typedef enum {
    ZAP_XML_UTF8, ZAP_XML_UTF16LE, ZAP_XML_UTF16BE, ZAP_XML_LATIN1, ZAP_XML_ASCII,
    ZAP_XML_UTF16, ZAP_XML_UNKNOWN /* unresolved declaration values */
} ZapXmlEncoding;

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
    ZAP_XTOK_NEED = 10,
    ZAP_XTOK_COMMENT = 11,
    ZAP_XTOK_PI = 12,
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
    int64_t token_start, tag_start, error_code;
    const char *error; /* static diagnostic string */
    int stream, finished, first_unit, previous_cr;
    int source_has_bom;
    ZapXmlEncoding encoding;
    int stream_started, stream_bom, inspecting_decl;
    int forced; /* ZAP_XML_FORCE_* chosen by the caller, or 0 to detect */
    int prefix_len;
    char prefix[3];
    int pending_len, pending_need;
    char pending[4];
    int64_t ready, probe;
    int probe_mode, probe_nested, probe_subset;
    char probe_quote;
    int64_t base_line, base_column;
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

/* Expat's error numbers for the XML fault categories this parser recognizes. */
enum {
    ZAP_XML_INVALID_TOKEN = 4, ZAP_XML_UNCLOSED_TOKEN = 5,
    ZAP_XML_UNDEFINED_ENTITY = 11, ZAP_XML_BAD_CHAR_REF = 14,
    ZAP_XML_MISPLACED_DECL = 17, ZAP_XML_UNKNOWN_ENCODING = 18,
    ZAP_XML_INCORRECT_ENCODING = 19, ZAP_XML_UNCLOSED_CDATA = 20,
    ZAP_XML_INVALID_DECL = 30,
};

static int64_t zap_xml_bad_code(ZapXmlLex *lx, int64_t pos, int64_t code, const char *message) {
    lx->token_start = pos;
    lx->error_code = code;
    lx->error = message;
    return lx->kind = ZAP_XTOK_ERR;
}

static int64_t zap_xml_bad(ZapXmlLex *lx, int64_t pos, const char *message) {
    return zap_xml_bad_code(lx, pos, ZAP_XML_INVALID_TOKEN, message);
}

static int64_t zap_xml_decode(const char *s, int64_t n, char *out, int attr, int64_t *reference);

static int64_t zap_xml_reference_error(ZapXmlLex *lx, int64_t offset, int64_t code) {
    const char *message = code == ZAP_XML_UNDEFINED_ENTITY ? "undefined entity" :
                          code == ZAP_XML_BAD_CHAR_REF ? "invalid character reference" :
                          "invalid entity reference";
    return zap_xml_bad_code(lx, offset, code, message);
}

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

static ZapXmlEncoding zap_xml_declared_encoding(const char *name, int64_t len) {
    static const struct {
        const char *name;
        ZapXmlEncoding encoding;
    } aliases[] = {
        {"utf-8", ZAP_XML_UTF8}, {"utf8", ZAP_XML_UTF8},
        {"utf-16", ZAP_XML_UTF16},
        {"utf-16le", ZAP_XML_UTF16LE}, {"utf-16be", ZAP_XML_UTF16BE},
        {"ascii", ZAP_XML_ASCII}, {"us-ascii", ZAP_XML_ASCII}, {"us_ascii", ZAP_XML_ASCII},
        {"iso-8859-1", ZAP_XML_LATIN1}, {"iso8859-1", ZAP_XML_LATIN1}, {"iso_8859_1", ZAP_XML_LATIN1},
        {"latin-1", ZAP_XML_LATIN1}, {"latin1", ZAP_XML_LATIN1}, {"l1", ZAP_XML_LATIN1},
    };
    for (size_t i = 0; i < sizeof aliases / sizeof aliases[0]; i++) {
        if (zap_xml_ascii_eq(name, len, aliases[i].name)) return aliases[i].encoding;
    }
    return ZAP_XML_UNKNOWN;
}

/* Resolve a byte declaration against the physical byte signature. Without a BOM,
 * a UTF-8 probe also admits an ASCII-compatible single-byte codec. Generic UTF-16
 * requires a byte signature to supply its byte order. */
static int zap_xml_resolve_encoding(ZapXmlLex *lx, ZapXmlEncoding *actual,
                                    int bom, int64_t offset, int64_t len) {
    if (!len) return 1;
    ZapXmlEncoding declared = zap_xml_declared_encoding(lx->src->data + offset, len);
    if (declared == ZAP_XML_UNKNOWN) {
        zap_xml_bad_code(lx, offset, ZAP_XML_UNKNOWN_ENCODING, "unknown XML encoding");
        return 0;
    }
    if (declared == *actual ||
        (declared == ZAP_XML_UTF16 && (*actual == ZAP_XML_UTF16LE || *actual == ZAP_XML_UTF16BE)))
        return 1;
    if (*actual == ZAP_XML_UTF8 && !bom && (declared == ZAP_XML_LATIN1 || declared == ZAP_XML_ASCII)) {
        *actual = declared;
        return 1;
    }
    zap_xml_bad_code(lx, offset, ZAP_XML_INCORRECT_ENCODING,
                     "encoding specified in XML declaration is incorrect");
    return 0;
}

static void zap_xml_prepare(ZapXmlLex *lx, int raw_bytes) {
    const char *d = lx->src->data;
    const int64_t n = lx->len;
    ZapXmlEncoding enc = ZAP_XML_UTF8;
    int64_t start = 0;
    int utf8_bom = zap_xml_match(d, n, 0, "\xef\xbb\xbf");
    if (utf8_bom) {
        start = 3;
        lx->source_has_bom = 1;
    }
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
        zap_xml_bad_code(lx, start, ZAP_XML_INVALID_DECL, "invalid XML declaration");
        return;
    }
    if (!utf16 && raw_bytes && !zap_xml_resolve_encoding(lx, &enc, utf8_bom, enc_start, enc_len))
        return;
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
            if (out) {
                lx->src = zap_str_new(out, written);
                lx->len = written;
                lx->source_has_bom = 0;
                i = written;
            }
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
        lx->source_has_bom = 0;
        start = 0;
    }
    int64_t body = zap_xml_declaration(lx->src->data, lx->len, start, &enc_start, &enc_len);
    if (body < 0) {
        zap_xml_bad_code(lx, start, ZAP_XML_INVALID_DECL, "invalid XML declaration");
    } else if (!utf16 || zap_xml_resolve_encoding(lx, &enc, 0, enc_start, enc_len)) {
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
    lx->base_line = 1;
    lx->first_unit = 1;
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

static int zap_xml_dtd_keyword(const char *d, int64_t n, int64_t i, const char *word) {
    int64_t end = i + (int64_t)strlen(word);
    return end < n && zap_xml_match(d, n, i, word) && zap_xml_is_ws(d[end]);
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
            } else if (zap_xml_dtd_keyword(d, n, i, "<!ENTITY") ||
                       zap_xml_dtd_keyword(d, n, i, "<!NOTATION") ||
                       zap_xml_dtd_keyword(d, n, i, "<!ELEMENT") ||
                       zap_xml_dtd_keyword(d, n, i, "<!ATTLIST")) {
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

enum {
    ZAP_XML_PROBE_TEXT = 1, ZAP_XML_PROBE_TAG, ZAP_XML_PROBE_PI,
    ZAP_XML_PROBE_COMMENT, ZAP_XML_PROBE_CDATA, ZAP_XML_PROBE_DOCTYPE,
};

/* The readiness probe visits each new byte once. It only locates a complete
 * lexical unit; the regular cursor still validates every byte of that unit. */
static int zap_xml_probe(ZapXmlLex *lx, const char *d, int64_t n) {
    if (lx->finished || lx->pos < lx->ready) return 1;
    if (lx->pos == n) return 0;
    if (!lx->probe_mode) {
        int64_t at = lx->pos;
        lx->probe = at;
        if (d[at] != '<') {
            lx->probe_mode = ZAP_XML_PROBE_TEXT;
        } else {
            if (n - at < 2) return 0;
            switch (d[at + 1]) {
                case '?':
                    lx->probe_mode = ZAP_XML_PROBE_PI;
                    lx->probe += 2;
                    break;
                case '!':
                    if (n - at < 3) return 0;
                    if (d[at + 2] == '-') {
                        if (n - at < 4) return 0;
                        lx->probe_mode = ZAP_XML_PROBE_COMMENT;
                        lx->probe += 4;
                    } else if (d[at + 2] == '[') {
                        if (n - at < 9) return 0;
                        lx->probe_mode = ZAP_XML_PROBE_CDATA;
                        lx->probe += 9;
                    } else {
                        if (n - at < 9) return 0;
                        lx->probe_mode = ZAP_XML_PROBE_DOCTYPE;
                        lx->probe += 9;
                    }
                    break;
                default:
                    lx->probe_mode = ZAP_XML_PROBE_TAG;
                    lx->probe++;
                    break;
            }
        }
    }
    while (lx->probe < n) {
        int64_t i = lx->probe;
        char ch = d[i];
        int mode = lx->probe_mode;
        if (mode == ZAP_XML_PROBE_TEXT) {
            if (ch == '<') {
                lx->ready = i;
                break;
            }
        } else if (mode == ZAP_XML_PROBE_PI || lx->probe_nested == ZAP_XML_PROBE_PI) {
            if (ch == '?' && n - i < 2) return 0;
            if (zap_xml_match(d, n, i, "?>")) {
                if (mode == ZAP_XML_PROBE_PI) {
                    lx->ready = i + 2;
                    break;
                }
                lx->probe += 2;
                lx->probe_nested = 0;
                continue;
            }
        } else if (mode == ZAP_XML_PROBE_COMMENT || lx->probe_nested == ZAP_XML_PROBE_COMMENT ||
                   mode == ZAP_XML_PROBE_CDATA) {
            int cdata = mode == ZAP_XML_PROBE_CDATA;
            if (ch == (cdata ? ']' : '-') && n - i < 3) return 0;
            if (zap_xml_match(d, n, i, cdata ? "]]>" : "-->")) {
                if (!lx->probe_nested) {
                    lx->ready = i + 3;
                    break;
                }
                lx->probe += 3;
                lx->probe_nested = 0;
                continue;
            }
        } else if (lx->probe_quote) {
            if (ch == lx->probe_quote) lx->probe_quote = 0;
        } else if (ch == '"' || ch == '\'') {
            lx->probe_quote = ch;
        } else if (mode == ZAP_XML_PROBE_DOCTYPE && ch == '[') {
            lx->probe_subset = 1;
        } else if (mode == ZAP_XML_PROBE_DOCTYPE && ch == ']') {
            lx->probe_subset = 0;
        } else if (lx->probe_subset && ch == '<') {
            if (n - i < 4) return 0;
            if (zap_xml_match(d, n, i, "<!--")) {
                lx->probe_nested = ZAP_XML_PROBE_COMMENT;
                lx->probe += 4;
                continue;
            }
            if (zap_xml_match(d, n, i, "<?")) {
                lx->probe_nested = ZAP_XML_PROBE_PI;
                lx->probe += 2;
                continue;
            }
        } else if (ch == '>' && !lx->probe_subset) {
            lx->ready = i + 1;
            break;
        }
        lx->probe++;
    }
    if (lx->pos == lx->ready || lx->probe == n) return 0;
    lx->probe_mode = 0;
    lx->probe_nested = 0;
    lx->probe_quote = 0;
    lx->probe_subset = 0;
    return 1;
}

static void zap_xml_advance_location(const char *d, int64_t count, int64_t *line,
                                     int64_t *column) {
    for (int64_t i = 0; i < count; i++) {
        unsigned char ch = (unsigned char)d[i];
        if (ch == '\r' || ch == '\n') {
            if (ch == '\n' && i > 0 && d[i - 1] == '\r') continue;
            (*line)++;
            *column = 0;
        } else if ((ch & 0xc0) != 0x80) {
            (*column)++;
        }
    }
}

void *zap_xml_stream_new(void) {
    ZapXmlLex *lx = zap_xml_lex_new(zap_str_new("", 0), 0);
    lx->stream = 1;
    lx->inspecting_decl = 1;
    return lx;
}

/* An ASCII-compatible declaration can change the codec for the remainder of
 * this same feed. Check for it as its scalars are written, before decoding
 * any of the following bytes. The cursor still consumes it as a lexical unit. */
static void zap_xml_stream_declaration(ZapXmlLex *lx) {
    const char *d = lx->src->data;
    const int64_t n = lx->len;
    if (n <= 5) {
        lx->inspecting_decl = memcmp(d, "<?xml", (size_t)n) == 0;
        return;
    }
    if (!zap_xml_is_ws(d[5])) {
        lx->inspecting_decl = 0;
        return;
    }
    if (d[n - 2] != '?' || d[n - 1] != '>') return;
    lx->inspecting_decl = 0;
    int64_t offset = 0, size = 0;
    if (zap_xml_declaration(d, n, 0, &offset, &size) < 0) {
        zap_xml_bad_code(lx, 0, ZAP_XML_INVALID_DECL, "invalid XML declaration");
    } else {
        zap_xml_resolve_encoding(lx, &lx->encoding, lx->stream_bom, offset, size);
    }
}

static void zap_xml_stream_byte(ZapXmlLex *lx, unsigned char ch) {
    uint32_t cp = ch;
    ZapXmlEncoding enc = lx->encoding;
    if (enc == ZAP_XML_UTF8 || enc == ZAP_XML_UTF16LE || enc == ZAP_XML_UTF16BE) {
        if (lx->pending_len == 0) {
            lx->pending_need = enc != ZAP_XML_UTF8 ? 2 :
                               ch < 128 ? 1 : ch < 0xe0 ? 2 : ch < 0xf0 ? 3 : 4;
            if (enc == ZAP_XML_UTF8 && ch >= 128 && (ch < 0xc2 || ch > 0xf4)) {
                zap_xml_bad(lx, lx->len, "invalid XML stream UTF-8");
                return;
            }
        } else if (enc == ZAP_XML_UTF8 && (ch & 0xc0) != 0x80) {
            zap_xml_bad(lx, lx->len, "invalid XML stream UTF-8");
            return;
        }
        lx->pending[lx->pending_len++] = (char)ch;
        if (lx->pending_len < lx->pending_need) return;
        if (enc != ZAP_XML_UTF8 && lx->pending_len == 2) {
            uint32_t word = zap_xml_word(lx->pending, enc);
            if (word >= 0xd800 && word <= 0xdbff) {
                lx->pending_need = 4;
                return;
            }
        }
        int64_t end = enc == ZAP_XML_UTF8 ?
            zap_xml_read_utf8(lx->pending, lx->pending_len, 0, &cp) :
            zap_xml_read_utf16(lx->pending, lx->pending_len, 0, enc, &cp);
        if (end < 0) {
            zap_xml_bad(lx, lx->len, "invalid XML stream byte sequence");
            return;
        }
        lx->pending_len = 0;
    }
    if (!zap_xml_char(cp) || (enc == ZAP_XML_ASCII && cp > 127)) {
        zap_xml_bad(lx, lx->len, "invalid XML stream character");
        return;
    }
    if (!(lx->previous_cr && cp == '\n')) {
        lx->len += zap_xml_utf8(cp == '\r' ? '\n' : cp, lx->src->data + lx->len);
        if (lx->inspecting_decl) zap_xml_stream_declaration(lx);
    }
    lx->previous_cr = cp == '\r';
}

/* Caller-selected stream codecs. The values are shared with the prelude's
 * `__xml_stream_mode`. Decoded text arrives as UTF-8 and has no BOM. */
enum {
    ZAP_XML_FORCE_TEXT = 1, ZAP_XML_FORCE_UTF8 = 2, ZAP_XML_FORCE_UTF16 = 3,
    ZAP_XML_FORCE_UTF16LE = 4, ZAP_XML_FORCE_UTF16BE = 5,
    ZAP_XML_FORCE_LATIN1 = 6, ZAP_XML_FORCE_ASCII = 7
};

/* Select the stream codec before the first feed. A caller-selected codec
 * ignores the encoding named by an XML declaration and strips only a byte
 * order mark that belongs to that codec. */
void zap_xml_stream_encoding(void *h, int64_t mode) {
    ZapXmlLex *lx = h;
    if (lx->stream_started || lx->prefix_len || mode < ZAP_XML_FORCE_TEXT ||
        mode > ZAP_XML_FORCE_ASCII) return;
    lx->forced = (int)mode;
    lx->inspecting_decl = 0;
}

static int zap_xml_forced_start(ZapXmlLex *lx, unsigned char a, unsigned char b) {
    int two = lx->prefix_len >= 2;
    switch (lx->forced) {
        case ZAP_XML_FORCE_UTF8:
            return lx->prefix_len == 3 && a == 0xef && b == 0xbb &&
                   (unsigned char)lx->prefix[2] == 0xbf ? 3 : 0;
        case ZAP_XML_FORCE_UTF16:
            lx->encoding = two && ((a == 0xfe && b == 0xff) || (a == 0 && b != 0)) ?
                ZAP_XML_UTF16BE : ZAP_XML_UTF16LE;
            return two && ((a == 0xff && b == 0xfe) || (a == 0xfe && b == 0xff)) ? 2 : 0;
        case ZAP_XML_FORCE_UTF16LE:
            lx->encoding = ZAP_XML_UTF16LE;
            return two && a == 0xff && b == 0xfe ? 2 : 0;
        case ZAP_XML_FORCE_UTF16BE:
            lx->encoding = ZAP_XML_UTF16BE;
            return two && a == 0xfe && b == 0xff ? 2 : 0;
        case ZAP_XML_FORCE_LATIN1: lx->encoding = ZAP_XML_LATIN1; return 0;
        case ZAP_XML_FORCE_ASCII: lx->encoding = ZAP_XML_ASCII; return 0;
        default: return 0;
    }
}

static void zap_xml_stream_start(ZapXmlLex *lx, int finished) {
    unsigned char a = (unsigned char)lx->prefix[0];
    unsigned char b = (unsigned char)lx->prefix[1];
    int skip = 0;
    if (!finished && (lx->prefix_len < 2 ||
                      (a == 0xef && b == 0xbb && lx->prefix_len < 3))) return;
    if (lx->forced) {
        skip = zap_xml_forced_start(lx, a, b);
    } else if (lx->prefix_len >= 2) {
        if ((a == 0xff && b == 0xfe) || (a == '<' && b == 0)) {
            lx->encoding = ZAP_XML_UTF16LE;
            skip = a == 0xff ? 2 : 0;
        } else if ((a == 0xfe && b == 0xff) || (a == 0 && b == '<')) {
            lx->encoding = ZAP_XML_UTF16BE;
            skip = a == 0xfe ? 2 : 0;
        } else if (lx->prefix_len == 3 && a == 0xef && b == 0xbb &&
                   (unsigned char)lx->prefix[2] == 0xbf) {
            skip = 3;
        }
    }
    lx->stream_started = 1;
    lx->stream_bom = skip != 0;
    for (int i = skip; i < lx->prefix_len && lx->kind != ZAP_XTOK_ERR; i++)
        zap_xml_stream_byte(lx, (unsigned char)lx->prefix[i]);
}

/* Keep only unconsumed UTF-8 tokens, up to three bytes for encoding detection,
 * up to four bytes of a scalar, and the cross-chunk CRLF state. */
void zap_xml_stream_feed(void *h, void *chunk, int64_t finished) {
    ZapXmlLex *lx = h;
    ZapStr *bytes = chunk;
    if (lx->finished || lx->kind == ZAP_XTOK_ERR) return;
    if (lx->pos > 0) {
        zap_xml_advance_location(lx->src->data, lx->pos, &lx->base_line, &lx->base_column);
        lx->len -= lx->pos;
        memmove(lx->src->data, lx->src->data + lx->pos, (size_t)lx->len);
        lx->ready = lx->ready > lx->pos ? lx->ready - lx->pos : 0;
        lx->probe = lx->probe > lx->pos ? lx->probe - lx->pos : 0;
        lx->pos = 0;
    }
    if (bytes->len > (INT64_MAX - lx->len - 8) / 2) {
        zap_xml_bad(lx, lx->len, "XML token is too large");
        return;
    }
    int64_t need = lx->len + bytes->len * 2 + 8;
    if (need > lx->src->len) {
        int64_t cap = lx->src->len > 1024 ? lx->src->len : 1024;
        while (cap < need && cap <= (INT64_MAX - (int64_t)sizeof(ZapStr)) / 2) cap *= 2;
        if (cap < need) {
            zap_xml_bad(lx, lx->len, "XML token is too large");
            return;
        }
        ZapStr *buf = zap_str_alloc(cap);
        memcpy(buf->data, lx->src->data, (size_t)lx->len);
        lx->src = buf;
    }
    for (int64_t i = 0; i < bytes->len && lx->kind != ZAP_XTOK_ERR; i++) {
        if (lx->stream_started) {
            zap_xml_stream_byte(lx, (unsigned char)bytes->data[i]);
        } else {
            lx->prefix[lx->prefix_len++] = bytes->data[i];
            zap_xml_stream_start(lx, 0);
        }
    }
    lx->finished = finished != 0;
    if (lx->finished && !lx->stream_started) zap_xml_stream_start(lx, 1);
    if (lx->finished && lx->pending_len && lx->kind != ZAP_XTOK_ERR)
        zap_xml_bad(lx, lx->len, "incomplete XML stream byte sequence");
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
        if (i == n || (d[i] == '/' && i == n - 1))
            return zap_xml_bad_code(lx, lx->tag_start, ZAP_XML_UNCLOSED_TOKEN, "unterminated start tag");
        if (d[i] == '/')
            return zap_xml_bad(lx, i + 1, "expected '>' immediately after '/'");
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
        int64_t reference = 0;
        int64_t decoded = zap_xml_decode(d + vs, j - vs, NULL, 1, &reference);
        if (decoded < 0) return zap_xml_reference_error(lx, vs + reference, -decoded);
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
        if (lx->stream && !zap_xml_probe(lx, d, n)) return ZAP_XTOK_NEED;
        lx->token_start = i;
        if (lx->stream && lx->first_unit) {
            int64_t encoding = 0, size = 0;
            int64_t start = zap_xml_declaration(d, n, i, &encoding, &size);
            if (start < 0) return zap_xml_bad_code(lx, i, ZAP_XML_INVALID_DECL, "invalid XML declaration");
            lx->first_unit = 0;
            if (start != i) {
                lx->pos = start;
                continue;
            }
        }
        if (i == n) return lx->kind = ZAP_XTOK_END;
        if (d[i] != '<') {
            int64_t j = i;
            while (j < n && d[j] != '<') {
                if (zap_xml_match(d, n, j, "]]>"))
                    return zap_xml_bad(lx, j, "unexpected CDATA terminator");
                j++;
            }
            int64_t reference = 0;
            int64_t decoded = zap_xml_decode(d + i, j - i, NULL, 0, &reference);
            if (decoded < 0) return zap_xml_reference_error(lx, i + reference, -decoded);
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
                return zap_xml_bad_code(lx, i, ZAP_XML_MISPLACED_DECL, "XML declaration must be at the start");
            if (j == target || (j < n && !zap_xml_is_ws(d[j]) && !zap_xml_match(d, n, j, "?>")))
                return zap_xml_bad(lx, j, "invalid processing instruction");
            int64_t name_end = j;
            int64_t data_start = zap_xml_skip_ws(d, n, j);
            j = data_start;
            while (j < n && !zap_xml_match(d, n, j, "?>")) j++;
            if (j == n) return zap_xml_bad_code(lx, i, ZAP_XML_UNCLOSED_TOKEN, "unterminated processing instruction");
            lx->nmoff = target;
            lx->nmlen = name_end - target;
            lx->vloff = data_start;
            lx->vllen = j - data_start;
            lx->has_ent = 0;
            lx->pos = j + 2;
            return lx->kind = ZAP_XTOK_PI;
        }
        if (zap_xml_match(d, n, i, "<!--")) {
            int64_t j = i + 4;
            while (j < n && !zap_xml_match(d, n, j, "--")) j++;
            if (!zap_xml_match(d, n, j, "-->"))
                return zap_xml_bad(lx, j, "invalid or unterminated comment");
            lx->vloff = i + 4;
            lx->vllen = j - lx->vloff;
            lx->has_ent = 0;
            lx->pos = j + 3;
            return lx->kind = ZAP_XTOK_COMMENT;
        }
        if (zap_xml_match(d, n, i, "<![CDATA[")) {
            int64_t cs = i + 9;
            int64_t ce = cs;
            while (ce < n && !zap_xml_match(d, n, ce, "]]>")) ce++;
            if (ce == n) return zap_xml_bad_code(lx, n, ZAP_XML_UNCLOSED_CDATA, "unterminated CDATA section");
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
            lx->token_start = ns;
            lx->pos = j + 1;
            return lx->kind = ZAP_XTOK_CLOSE;
        }
        lx->tag_start = i;
        lx->pos = ne;
        lx->in_tag = 1;
        return lx->kind = ZAP_XTOK_OPEN;
    }
}

typedef struct {
    ZapStr *msg;
    int64_t line, column, code;
} ZapXmlError;

static const int32_t zap_off_xmlerror[] = {(int32_t)offsetof(ZapXmlError, msg)};
static const ZapTypeDesc zap_desc_xmlerror = {
    (int64_t)sizeof(ZapXmlError), ZAP_TD_PRECISE, 1, zap_off_xmlerror
};

int64_t zap_xml_lex_offset(void *h) { return ((ZapXmlLex *)h)->token_start; }

/* The start tag's name and attribute offsets remain valid until its final
 * token, even in pull mode, which only exposes complete start tags. */
void zap_xml_lex_fail(void *h, void *fallback, int64_t code, int64_t offset) {
    ZapXmlLex *lx = h;
    ZapStr *message = fallback;
    if (lx->error) {
        message = zap_str_new(lx->error, (int64_t)strlen(lx->error));
        code = lx->error_code;
    }
    if (offset < 0 || offset > lx->len) offset = lx->token_start;
    int64_t line = lx->base_line;
    int64_t column = lx->base_column;
    const char *d = lx->src->data;
    int64_t start = lx->source_has_bom ? 3 : 0;
    if (offset >= start)
        zap_xml_advance_location(d + start, offset - start, &line, &column);
    char suffix[96];
    int len = snprintf(suffix, sizeof suffix, ": line %lld, column %lld",
                       (long long)line, (long long)column);
    char *display = zap_buf(message->len + len);
    memcpy(display, message->data, (size_t)message->len);
    memcpy(display + message->len, suffix, (size_t)len);
    void *exc = zap_exception_new(ZAP_EXC_XML_PARSE_ERROR,
                                  zap_str_new(display, message->len + len));
    ZapXmlError *payload = zap_obj(&zap_desc_xmlerror);
    payload->msg = message;
    payload->line = line;
    payload->column = column;
    payload->code = code;
    zap_exception_set_payload(exc, payload);
    zap_raise(exc);
}

int64_t zap_xml_error_line(void *exc) {
    ZapXmlError *payload = zap_exception_payload(exc);
    return payload ? payload->line : 1;
}

int64_t zap_xml_error_column(void *exc) {
    ZapXmlError *payload = zap_exception_payload(exc);
    return payload ? payload->column : 0;
}

int64_t zap_xml_error_code(void *exc) {
    ZapXmlError *payload = zap_exception_payload(exc);
    return payload ? payload->code : 0;
}

void *zap_xml_error_msg(void *exc) {
    ZapXmlError *payload = zap_exception_payload(exc);
    return payload ? payload->msg : zap_exception_message(exc);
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
static int64_t zap_xml_decode(const char *s, int64_t n, char *out, int attr, int64_t *reference) {
    int64_t o = 0;
    for (int64_t i = 0; i < n;) {
        uint32_t cp;
        if (s[i] != '&') {
            if (out) out[o] = attr && zap_xml_is_ws(s[i]) ? ' ' : s[i];
            o++;
            i++;
            continue;
        }
        if (reference) *reference = i;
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
                if (digit >= base) return -ZAP_XML_INVALID_TOKEN;
                cp = cp * base + digit;
                if (cp > 0x10ffff) return -ZAP_XML_BAD_CHAR_REF;
            }
            if (i == start || i == n) return -ZAP_XML_INVALID_TOKEN;
            if (!zap_xml_char(cp)) return -ZAP_XML_BAD_CHAR_REF;
            i++;
        } else {
            int64_t name = zap_xml_name_end(s, n, i + 1);
            if (name > i + 1 && name < n && s[name] == ';') return -ZAP_XML_UNDEFINED_ENTITY;
            return -ZAP_XML_INVALID_TOKEN;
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
    int64_t o = zap_xml_decode(lx->src->data + lx->vloff, lx->vllen, out, lx->kind == ZAP_XTOK_ATTR, NULL);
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

