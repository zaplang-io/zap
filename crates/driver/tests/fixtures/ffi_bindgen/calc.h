/* FFI-10 (#550) end-to-end fixture header: a tiny calc API that `zap bindgen`
 * turns into an extern "c": block + an @repr(c) struct + a const #define, which
 * are then compiled and CALLED through the FFI boundary. */
#define CALC_BIAS 10

struct calc_pair {
    int a;
    int b;
};

int calc_add(int a, int b);
int calc_sum_pair(struct calc_pair p);
