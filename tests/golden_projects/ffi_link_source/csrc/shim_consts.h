/* A sibling header for the vendored shim, resolved via the `-I<package-dir>`
 * the FFI-7 vendored-C compile adds (so a shim may `#include` its own headers).
 * If the include path were wrong, the shim would fail to compile and the golden
 * would fail — so this value being observable end to end proves `-I` works. */
#define SHIM_BIAS 10
