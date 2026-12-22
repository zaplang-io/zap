/* Exercise the shipping XML cursor without linking LLVM or a collector. */
#include <assert.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int64_t len;
    char data[];
} ZapStr;

typedef struct {
    int64_t size;
    int32_t kind;
    int32_t nrefs;
    const int32_t *offsets;
} ZapTypeDesc;

enum { ZAP_TD_PRECISE = 1 };

static void *allocations[256];
static size_t allocated;

static void *alloc(size_t size) {
    assert(allocated < sizeof allocations / sizeof *allocations);
    void *mem = calloc(1, size);
    assert(mem);
    allocations[allocated++] = mem;
    return mem;
}

static void reset_allocations(void) {
    while (allocated) free(allocations[--allocated]);
}

static void *zap_obj(const ZapTypeDesc *desc) { return alloc((size_t)desc->size); }
static void *zap_buf(int64_t size) { return alloc((size_t)size); }

static ZapStr *zap_str_alloc(int64_t len) {
    ZapStr *str = alloc(sizeof *str + (size_t)len + 1);
    str->len = len;
    return str;
}

static ZapStr *zap_str_new(const char *data, int64_t len) {
    ZapStr *str = alloc(sizeof *str + (size_t)len + 1);
    str->len = len;
    if (len) memcpy(str->data, data, (size_t)len);
    return str;
}

typedef struct {
    ZapStr *message;
    void *payload;
} TestError;

enum { ZAP_EXC_XML_PARSE_ERROR = 60 };
static TestError *caught;

static void *zap_exception_new(int64_t type, void *message) {
    assert(type == ZAP_EXC_XML_PARSE_ERROR);
    TestError *error = alloc(sizeof *error);
    error->message = message;
    return error;
}

static void zap_exception_set_payload(void *error, void *payload) {
    ((TestError *)error)->payload = payload;
}
static void *zap_exception_payload(void *error) { return ((TestError *)error)->payload; }
static void *zap_exception_message(void *error) { return ((TestError *)error)->message; }
/* The runtime's `zap_panic` takes a message, so a typed exception must use this. */
static void zap_raise(void *error) { caught = error; }

#include "../src/runtime/xml.inc.c"

static int64_t scan(const char *source, size_t len) {
    ZapXmlLex *cursor = zap_xml_lex_new(zap_str_new(source, (int64_t)len), 1);
    for (;;) {
        int64_t before = cursor->pos;
        int64_t token = zap_xml_lex_next(cursor);
        if (token == ZAP_XTOK_END || token == ZAP_XTOK_ERR) {
            reset_allocations();
            return token;
        }
        assert(cursor->pos > before);
        assert(cursor->pos <= cursor->len);
    }
}

static void short_strings(char *buf, size_t len, size_t remaining) {
    scan(buf, len);
    if (!remaining) return;
    const char alphabet[] = "<>/=\"'!?-[]a \t";
    for (size_t i = 0; i < sizeof alphabet - 1; ++i) {
        buf[len] = alphabet[i];
        short_strings(buf, len + 1, remaining - 1);
    }
}

static void check_stream(const char *doc, size_t len, size_t step) {
    size_t fed = 0;
    size_t count = 0;
    int64_t expected[] = {ZAP_XTOK_DOCTYPE, ZAP_XTOK_OPEN, ZAP_XTOK_ATTR,
                          ZAP_XTOK_SCLOSE, ZAP_XTOK_TEXT, ZAP_XTOK_CDATA, ZAP_XTOK_CLOSE};
    ZapXmlLex *cursor = zap_xml_stream_new();
    while (fed < len) {
        size_t n = len - fed < step ? len - fed : step;
        zap_xml_stream_feed(cursor, zap_str_new(doc + fed, (int64_t)n), 0);
        fed += n;
        int64_t token;
        while ((token = zap_xml_lex_next(cursor)) != ZAP_XTOK_NEED) {
            assert(count < sizeof expected / sizeof *expected);
            assert(token == expected[count++]);
        }
    }
    zap_xml_stream_feed(cursor, zap_str_new("", 0), 1);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_END);
    assert(count == sizeof expected / sizeof *expected);
    reset_allocations();
}

static void check_stream_bom(void) {
    ZapXmlLex *cursor = zap_xml_stream_new();
    zap_xml_stream_feed(cursor, zap_str_new("\xef\xbb\xbf", 3), 0);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_NEED);
    zap_xml_stream_feed(cursor, zap_str_new("\xef\xbb\xbf<a/>", 7), 0);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_TEXT);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_OPEN);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_SELF);
    reset_allocations();
}

/* Split at every byte boundary, including the BOM, declaration, CRLF,
 * surrogate pair and lexical delimiters. Also exercise one-byte feeds. */
/* The caller-selected codec for check_stream_encoding (0 detects). */
static int64_t forced_mode;

static void check_stream_encoding(const char *doc, size_t len, const char *value,
                                  int64_t error_code) {
    ZapStr *chunk = zap_str_alloc((int64_t)len);
    for (size_t split = 0; split <= len; split++) {
        ZapXmlLex *cursor = zap_xml_stream_new();
        if (forced_mode) zap_xml_stream_encoding(cursor, forced_mode);
        size_t pos = 0;
        int64_t token = ZAP_XTOK_NEED;
        int saw_value = 0;
        while (token == ZAP_XTOK_NEED && pos < len) {
            size_t end = split == 0 ? pos + 1 : pos < split ? split : len;
            memcpy(chunk->data, doc + pos, end - pos);
            chunk->len = (int64_t)(end - pos);
            zap_xml_stream_feed(cursor, chunk, 0);
            pos = end;
            while ((token = zap_xml_lex_next(cursor)) > 0 && token != ZAP_XTOK_NEED) {
                if (token == ZAP_XTOK_TEXT && value) {
                    ZapStr *text = zap_xml_lex_value(cursor);
                    assert(text->len == (int64_t)strlen(value));
                    assert(!memcmp(text->data, value, (size_t)text->len));
                    saw_value++;
                }
            }
        }
        if (token == ZAP_XTOK_NEED) {
            chunk->len = 0;
            zap_xml_stream_feed(cursor, chunk, 1);
            token = zap_xml_lex_next(cursor);
        }
        if (error_code) {
            assert(token == ZAP_XTOK_ERR);
            assert(cursor->error_code == error_code);
        } else {
            assert(token == ZAP_XTOK_END);
            assert(saw_value == 1);
        }
        while (allocated > 1) free(allocations[--allocated]);
    }
    reset_allocations();
}

static size_t encode_utf16(char *out, const char *ascii, int big_endian, int bom) {
    size_t n = 0;
    if (bom) {
        out[n++] = (char)(big_endian ? 0xfe : 0xff);
        out[n++] = (char)(big_endian ? 0xff : 0xfe);
    }
    for (; *ascii; ascii++) {
        uint16_t word = (unsigned char)*ascii;
        if (*ascii == '@') {
            out[n++] = (char)(big_endian ? 0xd8 : 0x3c);
            out[n++] = (char)(big_endian ? 0x3c : 0xd8);
            word = 0xdf0d;
        }
        out[n++] = (char)(big_endian ? word >> 8 : word);
        out[n++] = (char)(big_endian ? word : word >> 8);
    }
    return n;
}

static void check_stream_encodings(void) {
    const char latin[] = "<?xml version='1.0' encoding='ISO-8859-1'?><r>\xe9\r\nX</r>";
    const char ascii[] = "<?xml version='1.0' encoding='US-ASCII'?><r>&#233;</r>";
    const char bad_ascii[] = "<?xml version='1.0' encoding='ASCII'?><r>\xe9</r>";
    const char bad_bom[] = "\xef\xbb\xbf<?xml version='1.0' encoding='ASCII'?><r/>";
    const char unsupported[] = "<?xml version='1.0' encoding='utf-32'?><r/>";
    const char broken_decl[] = "<?xml version='1.0' encoding='utf-8'";
    check_stream_encoding(latin, sizeof latin - 1, "\xc3\xa9\nX", 0);
    check_stream_encoding(ascii, sizeof ascii - 1, "\xc3\xa9", 0);
    check_stream_encoding(bad_ascii, sizeof bad_ascii - 1, NULL, ZAP_XML_INVALID_TOKEN);
    check_stream_encoding(bad_bom, sizeof bad_bom - 1, NULL, ZAP_XML_INCORRECT_ENCODING);
    check_stream_encoding(unsupported, sizeof unsupported - 1, NULL, ZAP_XML_UNKNOWN_ENCODING);
    check_stream_encoding(broken_decl, sizeof broken_decl - 1, NULL, ZAP_XML_INVALID_DECL);
    check_stream_encoding("\xef\xbb", 2, NULL, ZAP_XML_INVALID_TOKEN);
    check_stream_encoding("\xff", 1, NULL, ZAP_XML_INVALID_TOKEN);
    for (int be = 0; be <= 1; be++) {
        char wide[256];
        const char *decl = be ? "<?xml version='1.0' encoding='UTF-16BE'?><r>@\r\nX</r>" :
                                "<?xml version='1.0' encoding='UTF-16LE'?><r>@\r\nX</r>";
        for (int bom = 0; bom <= 1; bom++) {
            size_t len = encode_utf16(wide, decl, be, bom);
            check_stream_encoding(wide, len, "\xf0\x9f\x8c\x8d\nX", 0);
            check_stream_encoding(wide, len - 1, NULL, ZAP_XML_INVALID_TOKEN);
        }
        size_t len = encode_utf16(wide, "<r>@", be, 1);
        check_stream_encoding(wide, len - 2, NULL, ZAP_XML_INVALID_TOKEN);
        len = encode_utf16(wide, "<r>@x</r>", be, 1);
        wide[2 + 2 * 3 + 2 + (be ? 0 : 1)] = 'a';
        check_stream_encoding(wide, len, NULL, ZAP_XML_INVALID_TOKEN);
        len = encode_utf16(wide, "<?xml version='1.0' encoding='UTF-8'?><r/>", be, 1);
        check_stream_encoding(wide, len, NULL, ZAP_XML_INCORRECT_ENCODING);
    }
}

static void check_encoding_declaration(const char *doc, size_t len, const char *value,
                                       int64_t code, const char *message) {
    ZapXmlLex *cursor = zap_xml_lex_new(zap_str_new(doc, (int64_t)len), 1);
    if (code) {
        assert(zap_xml_lex_next(cursor) == ZAP_XTOK_ERR);
        assert(cursor->error_code == code);
        assert(!strcmp(cursor->error, message));
        reset_allocations();
        cursor = zap_xml_stream_new();
        zap_xml_stream_feed(cursor, zap_str_new(doc, (int64_t)len), 1);
        assert(zap_xml_lex_next(cursor) == ZAP_XTOK_ERR);
        assert(!strcmp(cursor->error, message));
    } else {
        assert(zap_xml_lex_next(cursor) == ZAP_XTOK_OPEN);
        assert(zap_xml_lex_next(cursor) == ZAP_XTOK_SCLOSE);
        assert(zap_xml_lex_next(cursor) == ZAP_XTOK_TEXT);
        ZapStr *result = zap_xml_lex_value(cursor);
        assert(result->len == (int64_t)strlen(value));
        assert(!memcmp(result->data, value, (size_t)result->len));
        assert(zap_xml_lex_next(cursor) == ZAP_XTOK_CLOSE);
        assert(zap_xml_lex_next(cursor) == ZAP_XTOK_END);
    }
    reset_allocations();
    check_stream_encoding(doc, len, value, code);
}

static void check_encoding_aliases_and_errors(void) {
    const char *latin[] = {"LATIN1", "Iso8859-1", "iso_8859_1", "l1"};
    char doc[192];
    for (size_t i = 0; i < sizeof latin / sizeof *latin; ++i) {
        int len = snprintf(doc, sizeof doc, "<?xml version='1.0' encoding='%s'?><r>\xe9</r>", latin[i]);
        check_encoding_declaration(doc, (size_t)len, "\xc3\xa9", 0, NULL);
    }
    const char ascii[] = "<?xml version='1.0' encoding='us_ascii'?><r>&#233;</r>";
    check_encoding_declaration(ascii, sizeof ascii - 1, "\xc3\xa9", 0, NULL);

    const char numeric[] = "<?xml version='1.0' encoding='646'?><r/>";
    const char unknown[] = "<?xml version='1.0' encoding='cp1252'?><r/>";
    const char mismatch[] = "<?xml version='1.0' encoding='UTF-16'?><r/>";
    const char bom_mismatch[] = "\xef\xbb\xbf<?xml version='1.0' encoding='latin1'?><r/>";
    check_encoding_declaration(numeric, sizeof numeric - 1, NULL, ZAP_XML_INVALID_DECL,
                               "invalid XML declaration");
    check_encoding_declaration(unknown, sizeof unknown - 1, NULL, ZAP_XML_UNKNOWN_ENCODING,
                               "unknown XML encoding");
    check_encoding_declaration(mismatch, sizeof mismatch - 1, NULL, ZAP_XML_INCORRECT_ENCODING,
                               "encoding specified in XML declaration is incorrect");
    check_encoding_declaration(bom_mismatch, sizeof bom_mismatch - 1, NULL, ZAP_XML_INCORRECT_ENCODING,
                               "encoding specified in XML declaration is incorrect");
    for (int be = 0; be <= 1; ++be) {
        char wide[224];
        size_t len = encode_utf16(wide, unknown, be, 1);
        check_encoding_declaration(wide, len, NULL, ZAP_XML_UNKNOWN_ENCODING, "unknown XML encoding");
        const char *opposite = be ? "utf-16le" : "utf-16be";
        snprintf(doc, sizeof doc, "<?xml version='1.0' encoding='%s'?><r/>", opposite);
        len = encode_utf16(wide, doc, be, 0);
        check_encoding_declaration(wide, len, NULL, ZAP_XML_INCORRECT_ENCODING,
                                   "encoding specified in XML declaration is incorrect");
    }
}

/* A caller-selected codec ignores the declared encoding and strips only its
 * own byte order mark, at every split point and with one-byte feeds. */
static void check_forced_encodings(void) {
    const char latin[] = "<?xml version='1.0' encoding='utf-8'?><r>\xe9</r>";
    const char text[] = "<?xml version='1.0' encoding='utf-16'?><r>\xc3\xa9</r>";
    const char unknown[] = "<?xml version='1.0' encoding='cp1252'?><r>\xe9</r>";
    const char utf8_bom[] = "\xef\xbb\xbf<?xml version='1.0' encoding='latin1'?><r>\xc3\xa9</r>";
    const char ascii[] = "<?xml version='1.0' encoding='latin1'?><r>\xe9</r>";
    forced_mode = ZAP_XML_FORCE_LATIN1;
    check_stream_encoding(latin, sizeof latin - 1, "\xc3\xa9", 0);
    check_stream_encoding(unknown, sizeof unknown - 1, "\xc3\xa9", 0);
    /* A Latin-1 override keeps UTF-8 BOM bytes as text: the builder then
     * rejects content before the root, as CPython does. */
    ZapXmlLex *bom = zap_xml_stream_new();
    zap_xml_stream_encoding(bom, ZAP_XML_FORCE_LATIN1);
    zap_xml_stream_feed(bom, zap_str_new("\xef\xbb\xbf<r/>", 7), 1);
    assert(zap_xml_lex_next(bom) == ZAP_XTOK_TEXT);
    assert(((ZapStr *)zap_xml_lex_value(bom))->len == 6);
    reset_allocations();
    forced_mode = ZAP_XML_FORCE_TEXT;
    check_stream_encoding(text, sizeof text - 1, "\xc3\xa9", 0);
    check_stream_encoding(latin, sizeof latin - 1, NULL, ZAP_XML_INVALID_TOKEN);
    forced_mode = ZAP_XML_FORCE_UTF8;
    check_stream_encoding(utf8_bom, sizeof utf8_bom - 1, "\xc3\xa9", 0);
    forced_mode = ZAP_XML_FORCE_ASCII;
    check_stream_encoding(ascii, sizeof ascii - 1, NULL, ZAP_XML_INVALID_TOKEN);
    char wide[256];
    const char *decl = "<?xml version='1.0' encoding='latin1'?><r>@</r>";
    for (int be = 0; be <= 1; be++) {
        for (int bom = 0; bom <= 1; bom++) {
            size_t len = encode_utf16(wide, decl, be, bom);
            forced_mode = ZAP_XML_FORCE_UTF16;
            check_stream_encoding(wide, len, "\xf0\x9f\x8c\x8d", 0);
            forced_mode = be ? ZAP_XML_FORCE_UTF16BE : ZAP_XML_FORCE_UTF16LE;
            check_stream_encoding(wide, len, "\xf0\x9f\x8c\x8d", 0);
            if (bom) {
                /* The opposite byte order reads the BOM as U+FFFE. */
                forced_mode = be ? ZAP_XML_FORCE_UTF16LE : ZAP_XML_FORCE_UTF16BE;
                check_stream_encoding(wide, len, NULL, ZAP_XML_INVALID_TOKEN);
            }
        }
    }
    forced_mode = 0;

    /* Selection is fixed once input arrives, and invalid modes are ignored. */
    ZapXmlLex *cursor = zap_xml_stream_new();
    zap_xml_stream_feed(cursor, zap_str_new("<", 1), 0);
    zap_xml_stream_encoding(cursor, ZAP_XML_FORCE_LATIN1);
    assert(cursor->forced == 0);
    cursor = zap_xml_stream_new();
    zap_xml_stream_encoding(cursor, 0);
    zap_xml_stream_encoding(cursor, ZAP_XML_FORCE_ASCII + 1);
    assert(cursor->forced == 0 && cursor->inspecting_decl);
    reset_allocations();
}

static void check_encoded_values(void) {
    const char latin[] =
        "<?xml version='1.0' encoding='ISO-8859-1'?><a key='\xe9\r\n&#13;\t'>&#x0000000000041;</a>";
    ZapXmlLex *cursor = zap_xml_lex_new(zap_str_new(latin, sizeof latin - 1), 1);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_OPEN);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_ATTR);
    ZapStr *value = zap_xml_lex_value(cursor);
    assert(value->len == 5 && memcmp(value->data, "\xc3\xa9 \r ", 5) == 0);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_SCLOSE);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_TEXT);
    value = zap_xml_lex_value(cursor);
    assert(value->len == 1 && value->data[0] == 'A');
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_CLOSE);
    assert(zap_xml_lex_next(cursor) == ZAP_XTOK_END);
    reset_allocations();

    const char *invalid[] = {
        "<a>&#xD800;</a>", "<a>&#0;</a>", "<a>&name;</a>", "<a>&#X41;</a>",
        "<a>\xed\xa0\x80</a>", "<a>\xc0\xaf</a>", "<a>\xf4\x90\x80\x80</a>",
        "<?xml version='1.0' encoding='unknown'?><a/>",
    };
    for (size_t i = 0; i < sizeof invalid / sizeof *invalid; ++i) {
        assert(scan(invalid[i], strlen(invalid[i])) == ZAP_XTOK_ERR);
    }

    const char utf16[] = { (char)0xff, (char)0xfe, '<', 0, 'a', 0, '/', 0, '>', 0 };
    assert(scan(utf16, sizeof utf16) == ZAP_XTOK_END);
    assert(scan(utf16, sizeof utf16 - 1) == ZAP_XTOK_ERR);
}

static void check_misc_tokens(void) {
    const char doc[] = "<?xml version='1.0'?><?pre ?>\n<!--a\r\nb--><r><?in  &raw; ?></r><!--end-->";
    const int64_t expected[] = {ZAP_XTOK_PI, ZAP_XTOK_SPACE, ZAP_XTOK_COMMENT, ZAP_XTOK_OPEN,
                                ZAP_XTOK_SCLOSE, ZAP_XTOK_PI, ZAP_XTOK_CLOSE, ZAP_XTOK_COMMENT};
    for (size_t step = 1; step < sizeof doc; step++) {
        ZapXmlLex *cursor = zap_xml_stream_new();
        size_t count = 0;
        for (size_t pos = 0; pos < sizeof doc - 1;) {
            size_t size = sizeof doc - 1 - pos;
            if (size > step) size = step;
            zap_xml_stream_feed(cursor, zap_str_new(doc + pos, (int64_t)size), 0);
            pos += size;
            int64_t token;
            while ((token = zap_xml_lex_next(cursor)) != ZAP_XTOK_NEED) {
                assert(count < sizeof expected / sizeof *expected);
                assert(token == expected[count]);
                if (count == 0 || count == 5) {
                    ZapStr *name = zap_xml_lex_name(cursor);
                    ZapStr *value = zap_xml_lex_value(cursor);
                    assert(!strcmp(name->data, count == 0 ? "pre" : "in"));
                    assert(!strcmp(value->data, count == 0 ? "" : "&raw; "));
                }
                if (count == 2 || count == 7) {
                    ZapStr *value = zap_xml_lex_value(cursor);
                    assert(!strcmp(value->data, count == 2 ? "a\nb" : "end"));
                }
                count++;
            }
        }
        zap_xml_stream_feed(cursor, zap_str_new("", 0), 1);
        assert(zap_xml_lex_next(cursor) == ZAP_XTOK_END);
        assert(count == sizeof expected / sizeof *expected);
        reset_allocations();
    }
    const char *bad[] = {"<r/><!--x--z-->", "<r/><?x no-end", "<r/><? bad?>", "<r/><?XML?>"};
    for (size_t i = 0; i < sizeof bad / sizeof *bad; i++)
        assert(scan(bad[i], strlen(bad[i])) == ZAP_XTOK_ERR);
}

static void check_location(void) {
    const char xml[] = "<aa>\r\n  <b/";
    ZapXmlLex *cursor = zap_xml_lex_new(zap_str_new(xml, sizeof xml - 1), 1);
    int64_t token = ZAP_XTOK_END;
    for (size_t calls = 0; calls < sizeof xml; calls++) {
        token = zap_xml_lex_next(cursor);
        if (token == ZAP_XTOK_ERR) break;
    }
    assert(token == ZAP_XTOK_ERR);
    zap_xml_lex_fail(cursor, zap_str_new("fallback", 8), 2, -1);
    assert(zap_xml_error_line(caught) == 2);
    assert(zap_xml_error_column(caught) == 2);
    assert(zap_xml_error_code(caught) == 5);
    assert(!strcmp(((ZapStr *)zap_xml_error_msg(caught))->data, "unterminated start tag"));
    assert(strstr(caught->message->data, "line 2, column 2"));
    reset_allocations();
}

int main(void) {
    const char *invalid[] = {
        "<a/", "<a / >", "<a//>", "<a b='x'/", "<a><b/", "<a x='1' / >",
    };
    for (size_t i = 0; i < sizeof invalid / sizeof *invalid; ++i) {
        assert(scan(invalid[i], strlen(invalid[i])) == ZAP_XTOK_ERR);
    }

    const char doc[] = "<root a='&amp;'><child/>text<![CDATA[x]]></root>";
    for (size_t len = 0; len < sizeof doc; ++len) scan(doc, len);
    char buf[4];
    short_strings(buf, 0, sizeof buf);
    const char stream[] =
        "\xef\xbb\xbf<?xml version='1.0'?><!DOCTYPE r [<!-- ]> -->]>"
        "<r a='\xc3\xa9'>&amp;<![CDATA[\xf0\x9f\x8c\x8d]]></r>";
    for (size_t step = 1; step < sizeof stream; ++step) {
        check_stream(stream, sizeof stream - 1, step);
    }
    const char dtd[] = "<!DOCTYPE r [<!ENTITY\tx 'y'><!ELEMENT\nr EMPTY>]><r/>";
    assert(scan(dtd, sizeof dtd - 1) == ZAP_XTOK_END);
    const char bad_dtd[] = "<!DOCTYPE r [<!ENTITYx 'y'>]><r/>";
    assert(scan(bad_dtd, sizeof bad_dtd - 1) == ZAP_XTOK_ERR);
    check_location();
    check_encoded_values();
    check_stream_bom();
    check_stream_encodings();
    check_encoding_aliases_and_errors();
    check_forced_encodings();
    check_misc_tokens();
    return 0;
}
