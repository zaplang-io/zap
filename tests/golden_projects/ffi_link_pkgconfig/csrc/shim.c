/* FFI-7a (#2322) end-to-end demonstrator: a vendored shim that includes a
 * system library's header (zlib.h, found via the `pkg_config "zlib"` probe's
 * `--cflags`) and calls into it (zlibVersion, resolved by the probe's `--libs`
 * `-lz`). Returns 1 when zlib reports a non-empty version string, proving the
 * probe wired both the compile and the link; 0 otherwise. */
#include <zlib.h>

int shim_zlib_ok(void) {
    const char *v = zlibVersion();
    return (v != 0 && v[0] != 0) ? 1 : 0;
}
