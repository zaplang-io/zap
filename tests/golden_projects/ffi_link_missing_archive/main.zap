# FFI-7 (#547): a `link: static` naming a vendored archive that is not present
# (`libshim.a` is not in this package) is a build error (ZAP5164).
extern "c":
    def shim_add(c_int a, c_int b) -> c_int

link:
    static "shim"

def main():
    print(shim_add(2, 3))
