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

/* Lex XML names, keeping the original spelling. UTF-8 is validated at input. */
static int zap_xml_name_start(unsigned char c) {
    return c >= 128 || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_';
}

static int64_t zap_xml_name_end(const char *d, int64_t n, int64_t i) {
    if (i == n || !zap_xml_name_start((unsigned char)d[i])) return i;
    int colon = 0;
    while (++i < n) {
        unsigned char c = (unsigned char)d[i];
        if (c == ':' && !colon && i + 1 < n && zap_xml_name_start((unsigned char)d[i + 1])) {
            colon = 1;
        } else if (!zap_xml_name_start(c) && !(c >= '0' && c <= '9') && c != '-' && c != '.') {
            break;
        }
    }
    return i;
}

static int64_t zap_xml_bad(ZapXmlLex *lx, int64_t pos, const char *message) {
    lx->token_start = pos;
    lx->error = message;
    return lx->kind = ZAP_XTOK_ERR;
}

static int64_t zap_xml_decode(const char *s, int64_t n, char *out);

/* Open a cursor over a str/bytes source (a ZapStr*). The source is retained via
 * the cursor's traced `src` field (see the ZapXmlLex note) rather than cached as a
 * raw interior pointer, so it survives / is relocated correctly by a moving GC. */
void *zap_xml_lex_new(void *s) {
    ZapStr *z = (ZapStr *)s;
    ZapXmlLex *lx = (ZapXmlLex *)zap_obj(&zap_desc_xmllex);
    lx->src = z;
    lx->len = z->len;
    lx->pos = zap_xml_match(z->data, z->len, 0, "\xef\xbb\xbf") ? 3 : 0;
    lx->token_start = lx->pos;
    lx->error = NULL;
    lx->kind = ZAP_XTOK_END;
    lx->in_tag = 0;
    lx->nmoff = 0;
    lx->nmlen = 0;
    lx->vloff = 0;
    lx->vllen = 0;
    lx->has_ent = 0;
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
        if (zap_xml_decode(d + vs, j - vs, NULL) < 0)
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
            if (zap_xml_decode(d + i, j - i, NULL) < 0)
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
static int64_t zap_xml_decode(const char *s, int64_t n, char *out) {
    int64_t o = 0;
    for (int64_t i = 0; i < n;) {
        uint32_t cp;
        if (s[i] != '&') {
            if (out) out[o] = s[i];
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
    int64_t o = zap_xml_decode(lx->src->data + lx->vloff, lx->vllen, out);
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
        if (c == '&') {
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
        if (c == '&') {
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

