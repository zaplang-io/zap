# Merged golden fixtures (zaplang-io/zap#2206 convention): C FFI `extern` surface
# syntax (FFI-1 / #541, epic #539), one compile+link+run cycle. Banner
# `== case: <stem> ==` localizes a diff.
#
# An `extern "c":` block of bodyless `def` declarations parses and is carried in
# the AST; a declaration that is never CALLED lowers to nothing and links
# cleanly, so a program merely CONTAINING the block compiles, links and runs end
# to end (the observable output comes only from `main`).
#
# The `link:` block was inert in FFI-1 but is ACTIVE from FFI-7 (#547): it now
# emits real linker inputs (`system "x"` → `-lx`, `static`/`source` → an
# archive / a compiled vendored object). End-to-end link coverage therefore
# needs real vendored files, so it lives in the project fixtures under
# `tests/golden_projects/ffi_link_*` rather than in this single-file golden.

# === case: ffi_extern_block ===
# An `extern "c":` block of bodyless `def` declarations: a zero-arg and a
# multi-arg signature, a non-void and a `void` return, and a generic FFI type
# argument `cptr[PGconn]` (an ordinary type expression). None is called, so the
# block is inert and the program runs its `main` unchanged.
extern "c":
    def sum_of_squares(int64 n) -> int64
    def PQconnectdb(cstr dsn) -> cptr[PGconn]
    def PQstatus(cptr[PGconn] conn) -> int32
    def PQfinish(cptr[PGconn] conn) -> void
    def init()

def c0_main():
    print("extern block is inert")

def main():
    print("== case: ffi_extern_block ==")
    c0_main()
