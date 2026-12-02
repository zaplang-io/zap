# FFI-7 (#547): a `link: source` naming a file that does not exist is a build
# error (ZAP5163), raised at link-directive resolution in modlink.
extern "c":
    def shim_add(c_int a, c_int b) -> c_int

link:
    source "csrc/nope.c"

def main():
    print(shim_add(2, 3))
