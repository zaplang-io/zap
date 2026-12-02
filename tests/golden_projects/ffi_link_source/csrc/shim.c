/* Vendored C compiled + linked by `link: source "csrc/shim.c"` (FFI-7 / #547).
 * The `#include "shim_consts.h"` resolves through the `-I<package-dir>` the
 * vendored-C compile adds (a shim may include its own headers). `shim_add` is
 * called from Zap through an `extern "c"` declaration; its C symbol name is used
 * verbatim (extern names are never module-mangled). `int64_t` matches Zap's
 * `int64` at the ABI boundary (FFI-2 / #542), like the FFI-3 test shims. */
#include <stdint.h>

#include "shim_consts.h"

int64_t shim_add(int64_t a, int64_t b) {
    return a + b + SHIM_BIAS;
}
