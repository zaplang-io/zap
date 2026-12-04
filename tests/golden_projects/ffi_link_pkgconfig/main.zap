# FFI-7a (#2322) end-to-end: a `pkg_config` probe. The compiler runs
# `pkg-config --cflags --libs zlib`, validates each emitted flag to the bounded
# -I/-D/-L/-l set, feeds the `--cflags` to the vendored shim compile and the
# `--libs` (`-lz`) to the link. The shim includes zlib's header (found via the
# probe's `--cflags`) and calls `zlibVersion()` (resolved by the probe's `-lz`),
# so a 1 proves the probe wired BOTH the compile and the link.
extern "c":
    def shim_zlib_ok() -> c_int

link:
    pkg_config "zlib"
    source "csrc/shim.c"

def main():
    print(shim_zlib_ok())
