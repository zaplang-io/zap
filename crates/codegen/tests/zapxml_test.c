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
    return 0;
}
