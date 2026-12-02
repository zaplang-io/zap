# FFI-7 (#547): a `link` path that escapes the package's own source directory
# (here via `..`) is rejected as a supply-chain guardrail (ZAP5166), before any
# C compile runs.
extern "c":
    def shim_add(c_int a, c_int b) -> c_int

link:
    source "../shim.c"

def main():
    print(shim_add(2, 3))
