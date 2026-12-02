# FFI-7 (#547) end-to-end: a `link: source "…"` directive compiles and links a
# vendored C file, and an `extern "c"` declaration calls into it. Proves the
# whole build path — directive resolution (modlink), vendored-C compile with the
# zaprt toolchain, the `-I<package-dir>` sibling-header include, link, and the
# FFI-3 call boundary — produces the right value. `shim_add(2, 3)` returns
# `2 + 3 + SHIM_BIAS(10) = 15`.
extern "c":
    def shim_add(int64 a, int64 b) -> int64

link:
    source "csrc/shim.c"

def main():
    print(shim_add(2, 3))
