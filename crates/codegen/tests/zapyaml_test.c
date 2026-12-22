/* Standalone C coverage for the event adapter and shared lexer. The JSON
 * contract supplies the same runtime shapes and exception-frame stubs. */
#define main json_contract_main
#include "zapjson_test.c"
#undef main
#undef CHECK

static int32_t yaml_test_utf8_decode(const unsigned char *data, int64_t off, int width) {
    return width == 1 ? data[off] : zap_utf8_decode(data, off, width);
}

enum { ZAP_EXC_YAML_ERROR = 64 };
#define zap_utf8_decode yaml_test_utf8_decode
#include "../src/runtime/yaml.inc.c"
#undef zap_utf8_decode

static void parsed(const char *source, const char *expected) {
    ZapYamlBuffer output = {0};
    ZapYamlProblem error = zap_yaml_parse((const unsigned char *)source, strlen(source), 0, &output);
    if (error.problem)
        fprintf(stderr, "unexpected YAML error on %s: %s\n", source, error.problem);
    assert(!error.problem);
    assert(output.len == strlen(expected) && memcmp(output.data, expected, output.len) == 0);
    free(output.data);
}

static void rejects(const char *source, int all, const char *problem) {
    ZapYamlBuffer output = {0};
    ZapYamlProblem error = zap_yaml_parse((const unsigned char *)source, strlen(source), all, &output);
    if (!error.problem)
        fprintf(stderr, "unexpected success on %s\n", source);
    assert(error.problem);
    if (problem) assert(strstr(error.problem, problem));
    free(output.data);
}

static void depth_limits(void) {
    for (size_t levels = 127; levels <= 129; levels++) {
        char source[260], expected[260];
        size_t offset = 0;
        for (size_t i = 0; i < levels; i++) {
            source[offset++] = '-';
            source[offset++] = ' ';
            expected[i] = '[';
            expected[2 * levels - i] = ']';
        }
        strcpy(source + offset, "0");
        expected[levels] = '0';
        expected[2 * levels + 1] = '\0';
        if (levels <= 128) parsed(source, expected);
        else rejects(source, 0, "nesting exceeds 128");
    }
    const size_t levels = 8192;
    char *source = malloc(2 * levels + 2);
    assert(source);
    for (size_t i = 0; i < levels; i++) memcpy(source + 2 * i, "- ", 2);
    strcpy(source + 2 * levels, "0");
    rejects(source, 0, "nesting exceeds 128");
    free(source);
}

static void encoding_and_marks(void) {
    const unsigned char le[] = {0xff, 0xfe, 'a', 0, ':', 0, ' ', 0, '1', 0};
    const unsigned char be[] = {0xfe, 0xff, 0, 'a', 0, ':', 0, ' ', 0, '1'};
    const unsigned char *inputs[] = {le, be};
    for (size_t i = 0; i < 2; i++) {
        ZapYamlBuffer output = {0};
        ZapYamlProblem result = zap_yaml_parse(inputs[i], sizeof le, 0, &output);
        assert(!result.problem && output.len == 7 && memcmp(output.data, "{\"a\":1}", 7) == 0);
        free(output.data);
    }
    const char bad[] = "é: 1\r\nκ: \xff";
    ZapYamlBuffer output = {0};
    ZapYamlProblem result = zap_yaml_parse((const unsigned char *)bad, sizeof bad - 1, 0, &output);
    assert(result.problem && result.mark.line == 1 && result.mark.column == 3);
    free(output.data);
}

static void syntax_marks(void) {
    const char eof[] = "--- ok\n--- [";
    ZapYamlBuffer output = {0};
    ZapYamlProblem error = zap_yaml_parse((const unsigned char *)eof, sizeof eof - 1, 1, &output);
    assert(error.problem && error.mark.line == 1 && error.mark.column == 5);
    free(output.data);
    const char syntax[] = "ok: 1\nb: [é, }";
    jx_in_try = 1;
    if (setjmp(jx_jmp) == 0) {
        zap_yaml_lex(zap_str_new(syntax, sizeof syntax - 1), 0);
        assert(!"expected a YAML exception");
    }
    jx_in_try = 0;
    assert(caught->type_id == ZAP_EXC_YAML_ERROR);
    assert(zap_yaml_error_line(caught) == 2);
    assert(zap_yaml_error_column(caught) > 0);
    const ZapStr *message = zap_yaml_error_problem(caught);
    assert(message->len > 0);
}

static void scalar_tokens(void) {
    const char source[] = "[.NaN, -.INF, +.inf, +.5, -007, 0x1A, 0o17, 1.e3, 1e-2]";
    void *cursor = zap_yaml_lex(zap_str_new(source, sizeof source - 1), 0);
    const char *raw[] = {"NaN", "-Infinity", "Infinity", ".5", "-007", "0x1A", "0o17", "1.e3", "1e-2"};
    const int kind[] = {5, 5, 5, 5, 4, 4, 4, 5, 5};
    assert(zap_json_lex_next(cursor) == ZAP_JTOK_LBRACKET);
    for (size_t i = 0; i < sizeof raw / sizeof raw[0]; i++) {
        if (i) assert(zap_json_lex_next(cursor) == ZAP_JTOK_COMMA);
        assert(zap_json_lex_next(cursor) == kind[i]);
        const ZapStr *number = zap_json_lex_num(cursor);
        assert(strcmp(number->data, raw[i]) == 0);
        if (i == 0) assert(isnan(zap_json_lex_float(cursor)));
        if (i == 1) assert(zap_json_lex_float(cursor) == -INFINITY);
        if (i == 2) assert(zap_json_lex_float(cursor) == INFINITY);
        if (i == 3) assert(zap_json_lex_float(cursor) == 0.5);
        if (i == 7) assert(zap_json_lex_float(cursor) == 1000.0);
    }
    assert(zap_json_lex_next(cursor) == ZAP_JTOK_RBRACKET);
}

/* JSON writes a character outside the BMP as two \\u escapes. A pair joins
 * wherever the JSON text sits; an unpaired half is never a character. */
static void surrogate_pairs(void) {
    parsed("a: \"\\ud83d\\ude00\"", "{\"a\":\"\xf0\x9f\x98\x80\"}");
    parsed("{\"a\": \"x\\uD83D\\uDE00y\"} # comment", "{\"a\":\"x\xf0\x9f\x98\x80y\"}");
    parsed("- \"\\ud800\\udc00\"\n- \"\\udbff\\udfff\"", "[\"\xf0\x90\x80\x80\",\"\xf4\x8f\xbf\xbf\"]");
    parsed("\"\\\n \\ud83d\\ude00\\ud83d\\ude00\"", "\"\xf0\x9f\x98\x80\xf0\x9f\x98\x80\"");
    parsed("'\\ud83d\\ude00'", "\"\\\\ud83d\\\\ude00\"");
    const char *invalid[] = {"a: \"\\ud83d\"", "a: \"\\ude00\"", "a: \"\\ude00\\ud83d\"",
        "a: \"\\ud83d\\ud83d\"", "a: \"\\ud83dx\"", "a: \"\\ud83d\\n\"", "a: \"\\ud83d\\u0041\"",
        "a: \"\\ud83d\\ude0\"", "a: \"\\ud83d\\ude0g\"", "a: \"\\ud83d\\u", "a: \"\\ud83d\\", "a: \"\\ud83d",
        "a: \"\\U0000D83D\\U0000DE00\"", "a: \"\\U0000D83D\\ude00\""};
    for (size_t i = 0; i < sizeof invalid / sizeof invalid[0]; i++)
        rejects(invalid[i], 0, "Unicode character escape");
}

static void quote_round_trip(void) {
    const char original[] = "a long  string with   multiple spaces, \\ and \" and \n"
                            "\\x literal, \t text \xc3\xa9 \xf0\x9f\x98\x80";
    const ZapStr *input = zap_str_new(original, sizeof original - 1);
    for (int64_t unicode = 0; unicode <= 1; unicode++) {
        for (int64_t width = 0; width <= 32; width++) {
            const ZapStr *quoted = zap_yaml_quote((void *)input, unicode, width, 0, 2);
            ZapYamlBuffer json = {0};
            ZapYamlBuffer actual = {0};
            zap_yaml_json_string(&json, (const unsigned char *)original, sizeof original - 1);
            ZapYamlProblem error = zap_yaml_parse((const unsigned char *)quoted->data,
                                                  (size_t)quoted->len, 0, &actual);
            if (error.problem) fprintf(stderr, "width %lld: %s\n%s\n",
                                       (long long)width, error.problem, quoted->data);
            assert(!error.problem);
            assert(json.len == actual.len && memcmp(json.data, actual.data, json.len) == 0);
            free(json.data);
            free(actual.data);
        }
    }
}

int main(void) {
    parsed("", "null");
    parsed("\xef\xbb\xbf---\r'a': 1\r\nb: 2\r...", "{\"a\":1,\"b\":2}");
    parsed("--- {a: [web, 'prod', True, ~,], b: {}}\n...", "{\"a\":[\"web\",\"prod\",true,null],\"b\":{}}");
    parsed("-   a: 1\n    b: 2\n- - 3\n  - 4\n- -", "[{\"a\":1,\"b\":2},[3,4],[null]]");
    parsed("don't: it's # comment\nq: 'it''s'\n", "{\"don't\":\"it's\",\"q\":\"it's\"}");
    parsed("x: |+\n  text # data\n\nq: >-\n  one\n  two\nz: 'line\n  break'\n",
           "{\"x\":\"text # data\\u000a\\u000a\",\"q\":\"one two\",\"z\":\"line break\"}");
    parsed("x: \"\\x41\\0\\a\\ \\N\\U0001F600\t\"\n", "{\"x\":\"A\\u0000\\u0007 \xc2\x85\xf0\x9f\x98\x80\\u0009\"}");
    parsed("['true', yes, tRuE, 0b101, 1_000, 12:30, 2024-01-02]", "[\"true\",\"yes\",\"tRuE\",\"0b101\",\"1_000\",\"12:30\",\"2024-01-02\"]");
    parsed("? a\n: 1", "{\"a\":1}");
    parsed("'{a}'", "\"{a}\"");
    parsed("'<<': 1", "{\"<<\":1}");
    const char *invalid[] = {"a: 1\nb", "a: 1\n- b", "- a\n-2\n- c", "a:\n    b: 1\n  c: 2",
        "  a: 1\nb: 2", "a: 1\n...\nb: 2", "a: 'abc", "a: 'abc' junk",
        "a: \"x\", \"admin\": true", "- \"x\", \"y\"", "a: [1], \"admin\": true", "[1, 2",
        "{a: 1}junk", "a: @x", "a: `x", "a: %x", "a: }", "a: ]", "a: ,x", "a: - b",
        "a: b: c", ": 1", "? [a, b]\n: 1", "a: |0\n  text", "a: >--\n  text",
        "%YAML 1.1\n---\na: 1", "%TAG !foo! tag:example.com,2026:\n---\na: 1"};
    for (size_t i = 0; i < sizeof invalid / sizeof invalid[0]; i++) rejects(invalid[i], 0, NULL);
    rejects("a: 1\n---\nb: 2", 0, "expected one");
    rejects("a: &x 1\nb: *x", 0, "anchors");
    rejects("a: *missing", 0, "aliases");
    rejects("[*missing]", 0, "aliases");
    rejects("&x [*x]", 0, "anchors");
    rejects("<<: {a: 1}", 0, "merge keys");
    rejects("{<<: {a: 1}}", 0, "merge keys");
    rejects("a: !!str 1", 0, "tags");
    rejects("a: !!int '3'", 0, "tags");
    rejects("[!!binary aGk=]", 0, "tags");
    rejects("!!set {a, b}", 0, "tags");
    rejects("!!python/object/apply:os.system [id]", 0, "tags");
    rejects("--- ok\n--- [", 1, NULL);
    depth_limits();
    encoding_and_marks();
    syntax_marks();
    scalar_tokens();
    surrogate_pairs();
    quote_round_trip();
    puts("YAML event adapter contract passed");
    return 0;
}
