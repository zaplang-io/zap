# Merged golden fixtures (zaplang-io/zap#2206): 4 cases, one compile+link+run
# cycle. Banner `== case: <stem> ==` localizes a diff; cases in sorted-stem order
# with cN_ symbol prefixes.
#
# By-value `@repr(c)` aggregate passing across the C boundary (C FFI, #2225,
# follow-up to FFI-3 / #543, docs/design/c-ffi.md §4). A `@repr(c)` struct passed
# or returned BY VALUE is classified per the platform C ABI (x86-64 System V
# eightbyte INTEGER/SSE + MEMORY; aarch64 AAPCS HFA / GPR pairs / indirect) and
# coerced to the matching register / `byval` / `sret` form. Each case calls a
# `zap_ffitest_*` C reference shim (compiled into the runtime, zaprt.c) that takes
# the aggregate by value — and some return one by value — so the layout the Zap
# coercion produces is checked against a real C compiler on the build target. The
# by-value argument is spilled to a stack copy in the GC-active region before the
# FFI-0 boundary bracket, so the coercion reads a non-moving copy (stable under
# both collectors, no heap race in the blocked window). Arithmetic is integer so
# the output is exact under both collectors and both arches.
#
# - byval_big  : a 24-byte aggregate — SysV MEMORY (`byval`) argument and `sret`
#                return; AAPCS by hidden reference.
# - byval_mix  : an 8-byte mixed int+float struct — one eightbyte that merges to
#                INTEGER (SysV) / one GPR (AAPCS).
# - byval_pair : two int64 — two INTEGER eightbytes / a GPR pair, passed AND
#                returned by value.
# - byval_sse  : two float64 — two SSE eightbytes (SysV) / a 2-element HFA (AAPCS).

extern "c":
    def zap_ffitest_pair_sum(c2_Pair p) -> int64
    def zap_ffitest_pair_make(int64 a, int64 b) -> c2_Pair
    def zap_ffitest_dvec_code(c3_Dvec v) -> int64
    def zap_ffitest_mix_tag(c1_Mix m) -> int64
    def zap_ffitest_big_sum(c0_Big b) -> int64
    def zap_ffitest_big_make(int64 a, int64 b, int64 c) -> c0_Big


@repr(c)
struct c0_Big:
    int64 a
    int64 b
    int64 c


@repr(c)
struct c1_Mix:
    int32 i
    float32 f


@repr(c)
struct c2_Pair:
    int64 a
    int64 b


@repr(c)
struct c3_Dvec:
    float64 x
    float64 y


def c0_big():
    auto b = c0_Big(a=1, b=2, c=3)
    print(zap_ffitest_big_sum(b))
    auto made = zap_ffitest_big_make(100, 200, 300)
    print(made.a)
    print(made.b)
    print(made.c)


def c1_mix():
    auto m = c1_Mix(i=int32(7), f=float32(3.0))
    print(zap_ffitest_mix_tag(m))


def c2_pair():
    auto p = c2_Pair(a=3, b=4)
    print(zap_ffitest_pair_sum(p))
    auto made = zap_ffitest_pair_make(10, 20)
    print(made.a)
    print(made.b)


def c3_sse():
    auto v = c3_Dvec(x=12.0, y=34.0)
    print(zap_ffitest_dvec_code(v))


def main():
    print("== case: byval_big ==")
    c0_big()
    print("== case: byval_mix ==")
    c1_mix()
    print("== case: byval_pair ==")
    c2_pair()
    print("== case: byval_sse ==")
    c3_sse()
