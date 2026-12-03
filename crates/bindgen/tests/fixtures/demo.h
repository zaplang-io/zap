/* A small, curated C header — the FFI-10 (#550) `zap bindgen` host fixture.
 * Exercises the v1 subset AND the breadth follow-ups FFI-10a..e (#2273-#2277):
 * integer/string/float #defines (10c), an enum with implicit + explicit values,
 * a complete @repr(c) struct (incl. const char* -> cstr), an opaque/forward-
 * declared handle (cptr[Name]), a by-value struct parameter (FFI-2 by-value
 * ABI), platform + unsigned scalars under LP64, a function-pointer parameter and
 * a function-pointer struct field -> cfn (10a), an all-bitfield struct (10b), an
 * anonymous nested aggregate (10b), a by-value union (10b, not bound), and a
 * variadic (10d, not bound). */
#define DEMO_VERSION 3
#define DEMO_FLAG 0x10
#define DEMO_NAME "demo"
#define DEMO_PI 3.14159

enum demo_status { DEMO_OK, DEMO_ERR = 5, DEMO_BUSY };

struct demo_point {
    int x;
    long y;
    const char *label;
};

struct demo_ctx; /* opaque: only ever used behind a pointer */

/* FFI-10b: an all-bitfield struct within one machine word -> @repr(c) value struct. */
struct demo_flags {
    unsigned int lo : 3;
    unsigned int hi : 5;
};

/* FFI-10b: an anonymous nested aggregate -> synthesized `demo_pair_inner`. */
struct demo_pair {
    int tag;
    struct {
        int a;
        int b;
    } inner;
};

/* FFI-10a: function-pointer fields -> cfn (a C allocator-hook table). */
struct demo_hooks {
    void *(*alloc)(unsigned long);
    void (*free)(void *);
};

/* FFI-10b: a by-value union is not bound (no Zap union type); noted. */
union demo_variant {
    int i;
    float f;
};

int demo_add(int a, int b);
double demo_scale(struct demo_point *p, double factor);
struct demo_ctx *demo_open(const char *path);
void demo_close(struct demo_ctx *c);
unsigned demo_count(struct demo_point p);
/* FFI-10a: a function-pointer parameter -> cfn. */
void demo_each(struct demo_point *p, int (*visit)(int, int));
int demo_printf(const char *fmt, ...);
