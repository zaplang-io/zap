/* FFI-10 breadth end-to-end fixture (#2273/#2277): a transitive include
 * (`lib_opts` from lib_types.h), a function-pointer parameter mapped to `cfn`
 * (FFI-10a) and called by C, a by-value pulled struct, and an integer #define. */
#include "lib_types.h"
#define LIB_SCALE 3
int lib_scaled(struct lib_opts o);
int lib_apply(int x, int (*fn)(int));
