/* A small, curated C header — the FFI-10 (#550) `zap bindgen` host fixture.
 * Exercises: integer #defines, an enum with implicit + explicit values, a
 * complete @repr(c) struct (incl. const char* -> cstr), an opaque/forward-
 * declared handle (cptr[Name]), a by-value struct parameter (FFI-2 by-value
 * ABI), platform + unsigned scalars under LP64, and a variadic (skipped). */
#define DEMO_VERSION 3
#define DEMO_FLAG 0x10

enum demo_status { DEMO_OK, DEMO_ERR = 5, DEMO_BUSY };

struct demo_point {
    int x;
    long y;
    const char *label;
};

struct demo_ctx; /* opaque: only ever used behind a pointer */

int demo_add(int a, int b);
double demo_scale(struct demo_point *p, double factor);
struct demo_ctx *demo_open(const char *path);
void demo_close(struct demo_ctx *c);
unsigned demo_count(struct demo_point p);
int demo_printf(const char *fmt, ...);
