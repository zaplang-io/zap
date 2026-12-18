/* Standalone C coverage for the event adapter and shared lexer. The JSON
 * contract supplies the same runtime shapes and exception-frame stubs. */
#define main json_contract_main
#include "zapjson_test.c"
#undef main
#undef CHECK

static int32_t yaml_test_utf8_decode(const unsigned char *data, int64_t off, int width) {
    return width == 1 ? data[off] : zap_utf8_decode(data, off, width);
}

enum { ZAP_EXC_YAML_ERROR = 60 };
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

int main(void) {
    parsed("", "null");
    depth_limits();
    puts("YAML event adapter contract passed");
    return 0;
}
