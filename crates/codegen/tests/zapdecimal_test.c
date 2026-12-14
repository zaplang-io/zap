/* Standalone checks of the native Decimal bridge with a malloc-backed ZapStr. */
#include <assert.h>
#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    int64_t len;
    char data[];
} ZapStr;

enum {
    ZAP_EXC_VALUE_ERROR = 3,
    ZAP_EXC_ZERO_DIVISION_ERROR = 9,
    ZAP_EXC_MEMORY_ERROR = 18,
    ZAP_EXC_OVERFLOW_ERROR = 25
};

static jmp_buf exception;
static int64_t exception_type;

static void *zap_str_new(const char *text, int64_t len) {
    ZapStr *str = malloc(sizeof(*str) + (size_t)len + 1);
    assert(str);
    str->len = len;
    memcpy(str->data, text, (size_t)len);
    str->data[len] = '\0';
    return str;
}

static void zap_panic_typed(int64_t type, void *message) {
    free(message);
    exception_type = type;
    longjmp(exception, 1);
}

#include "runtime/decimal_engine.inc.c"

static ZapStr *text(const char *s) {
    return zap_str_new(s, (int64_t)strlen(s));
}

static void assert_text(ZapStr *actual, const char *expected) {
    if (strcmp(actual->data, expected)) {
        fprintf(stderr, "expected [%s], got [%s]\n", expected, actual->data);
        abort();
    }
    free(actual);
}

static void check_format(const char *value, const char *format, const char *expected) {
    ZapStr *v = text(value);
    ZapStr *f = text(format);
    if (!setjmp(exception)) {
        ZapStr *result = zap_decimal_format(v, f);
        assert(expected);
        assert_text(result, expected);
    } else {
        assert(!expected && exception_type == ZAP_EXC_VALUE_ERROR);
    }
    free(f);
    free(v);
}

static void check_eval(const char *op, const char *a, const char *b, const char *c,
                       int64_t prec, const char *mode, const char *expected,
                       int64_t error) {
    ZapStr *operation = text(op);
    ZapStr *first = text(a);
    ZapStr *second = text(b);
    ZapStr *third = text(c);
    ZapStr *rounding = text(mode);
    if (!setjmp(exception)) {
        ZapStr *result = zap_decimal_eval(operation, first, second, third, prec, rounding);
        assert(!error);
        assert_text(result, expected);
    } else {
        assert(error == exception_type);
    }
    free(rounding);
    free(third);
    free(second);
    free(first);
    free(operation);
}

int main(void) {
    const char *even = "ROUND_HALF_EVEN";
    check_format("123456789123456789123456.005", ",.2f", "123,456,789,123,456,789,123,456.00");
    check_format("-0.00", ".1f", "-0.0");
    check_format("-NaN42", ">8f", "  -NaN42");
    check_eval("sqrt", "2", "", "", 3, even, "1.41", 0);
    check_eval("sqrt", "2", "", "", 3, "ROUND_UP", "1.42", 0);
    check_eval("sqrt", "4", "", "", 3, "ROUND_UP", "2", 0);
    check_eval("sqrt", "-1", "", "", 3, even, NULL, ZAP_EXC_VALUE_ERROR);
    check_eval("sqrt", "-0.00", "", "", 3, even, "-0.0", 0);
    check_eval("fma", "9.999", "9.999", "-99.980001", 3, even, "0.000000", 0);
    check_eval("divide", "1", "0", "", 28, even, NULL, ZAP_EXC_ZERO_DIVISION_ERROR);
    check_eval("divide", "-1", "Infinity", "", 28, even, "-0E-1000026", 0);
    check_eval("add", "sNaN7", "1", "", 28, even, NULL, ZAP_EXC_VALUE_ERROR);
    check_eval("compare_total", "-0", "0", "", 28, even, "-1", 0);
    check_eval("exp", "-2500000000", "", "", 28, even, "0E-1000000027", 0);
    check_eval("exp", "-2500000000", "", "", 3, "ROUND_DOWN", "0E-1000000002", 0);
    check_eval("exp", "-2500000000", "", "", 3, "ROUND_UP", "1E-1000000002", 0);
    check_eval("exp", "2500000000", "", "", 28, even, NULL, ZAP_EXC_OVERFLOW_ERROR);
    check_eval("scaleb", "-1E-1000000000", "-50", "", 28, even, "-0E-1000000027", 0);
    check_eval("scaleb", "1E-1000000000", "-2", "", 28, even, "1E-1000000002", 0);
    check_eval("scaleb", "-1E-1000000000", "-50", "", 3, "ROUND_FLOOR", "-1E-1000000002", 0);
    check_format("1E-10001", "f", NULL);
    check_format("1E-10001", "F", NULL);
    check_format("1E-10003", "%", NULL);
    check_format("1E+9999", ".2%", NULL);
    check_format("-1E-1000000000", ".2f", "-0.00");
    check_format("1E-1000000000", ".2%", "0.00%");
    check_format("1E-1000000000", "e", "1e-1000000000");
    puts("Decimal C bridge checks passed");
    return 0;
}
