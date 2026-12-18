/* Exercise the shipping XML cursor without linking LLVM or a collector. */
#include <assert.h>
#include <stddef.h>
#include <stdint.h>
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

static ZapStr *zap_str_new(const char *data, int64_t len) {
    ZapStr *str = alloc(sizeof *str + (size_t)len + 1);
    str->len = len;
    if (len) memcpy(str->data, data, (size_t)len);
    return str;
}

#include "../src/runtime/xml.inc.c"

static int64_t scan(const char *source, size_t len) {
    ZapXmlLex *cursor = zap_xml_lex_new(zap_str_new(source, (int64_t)len));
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
    return 0;
}
