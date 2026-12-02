# FFI-7 (#547): a `link: system` library name that is not a bare library token
# (here it contains a space) is rejected (ZAP5165) so a directive can never
# inject extra linker/shell arguments.
extern "c":
    def shim_add(c_int a, c_int b) -> c_int

link:
    system "foo bar"

def main():
    print(shim_add(2, 3))
