# Merged golden fixtures (zaplang-io/zap#2206 convention): C FFI `extern`/`link`
# surface syntax (FFI-1 / #541, epic #539), one compile+link+run cycle. Banner
# `== case: <stem> ==` localizes a diff.
#
# FFI-1 is SURFACE SYNTAX ONLY: an `extern`/`link` block parses and is carried in
# the AST but has no type/ABI meaning (FFI-2 / #542) and no codegen (FFI-3 /
# #543) yet — the front end accepts and otherwise ignores it. These cases prove a
# program CONTAINING the blocks still compiles, links and runs end to end (the
# blocks lower to nothing); the observable output comes only from `main`.

# === case: ffi_extern_block ===
# An `extern "c":` block of bodyless `def` declarations: a zero-arg and a
# multi-arg signature, a non-void and a `void` return, and a generic FFI type
# argument `cptr[PGconn]` (an ordinary type expression in FFI-1). The block is
# inert, so the program runs its `main` unchanged.
extern "c":
    def sum_of_squares(int64 n) -> int64
    def PQconnectdb(cstr dsn) -> cptr[PGconn]
    def PQstatus(cptr[PGconn] conn) -> int32
    def PQfinish(cptr[PGconn] conn) -> void
    def init()

def c0_main():
    print("extern block is inert")

# === case: ffi_link_block ===
# A `link:` block with all three linkage directives — `system`/`static`/
# `source`. Inert in FFI-1 (no linker flags emitted until FFI-7 / #549).
link:
    system "pq"
    static "pq"
    source "csrc/shim.c"

def c1_main():
    print("link block is inert")

def main():
    print("== case: ffi_extern_block ==")
    c0_main()
    print("== case: ffi_link_block ==")
    c1_main()
