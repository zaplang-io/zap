# Merged golden fixtures (zaplang-io/zap#2206): 2 cases, one compile+link+run
# cycle. Banner `== case: <stem> ==` localizes a diff; cases in sorted-stem order
# with cN_ symbol prefixes.
#
# Nested `@repr(c)` inline aggregate layout + GEP field access (C FFI, #2224,
# follow-up to FFI-2 / #542, docs/design/c-ffi.md §4). A `@repr(c)` struct field
# whose type is itself a `@repr(c)` struct is embedded INLINE at the field's
# offset (a by-value LLVM struct member, not a pointer), so C and Zap agree on the
# bytes. These cases exercise that end-to-end:
#
# - nested_access : construct a nested `@repr(c)` value, read inner fields back
#                   through the inline GEP path (one and multiple levels deep),
#                   mutate an inner scalar and replace a whole nested member, and
#                   pass the outer aggregate BY VALUE to a function.
# - nested_layout : C shims report `sizeof`/`offsetof` of the equivalent C struct
#                   on the build target, pinning the C-ABI layout the Zap inline
#                   embedding must match. (There is no v1 way to hand a Zap-built
#                   `@repr(c)` address to C — `pin` is buffer-only, a `cptr[T]`
#                   only arrives from C — so byte-identical cross-ABI arg/return
#                   equality is asserted with by-value passing in #2225.)

extern "c":
    def zap_ffitest_nested_sizeof() -> int64
    def zap_ffitest_nested_offset_inner() -> int64
    def zap_ffitest_nested_offset_inner_y() -> int64
    def zap_ffitest_nested_offset_z() -> int64


@repr(c)
struct c0_Inner:
    int64 x
    int32 y


@repr(c)
struct c0_Outer:
    c0_Inner inner
    int64 z


@repr(c)
struct c0_A:
    int32 m


@repr(c)
struct c0_B:
    c0_A a
    int32 n


@repr(c)
struct c0_C:
    c0_B b
    int64 k


def c0_sum_outer(c0_Outer m) -> int64:
    return m.inner.x + int64(m.inner.y) + m.z


def c0_main():
    auto inr = c0_Inner(x=100, y=int32(7))
    auto o = c0_Outer(inner=inr, z=9)
    print(o.inner.x)
    print(o.inner.y)
    print(o.z)
    o.inner.x = 200
    print(o.inner.x)
    o.z = 42
    print(o.z)
    o.inner = c0_Inner(x=5, y=int32(6))
    print(o.inner.x)
    print(o.inner.y)
    print(c0_sum_outer(o))
    auto c = c0_C(b=c0_B(a=c0_A(m=int32(11)), n=int32(22)), k=33)
    print(c.b.a.m)
    print(c.b.n)
    print(c.k)


def c1_main():
    print(zap_ffitest_nested_sizeof())
    print(zap_ffitest_nested_offset_inner())
    print(zap_ffitest_nested_offset_inner_y())
    print(zap_ffitest_nested_offset_z())


def main():
    print("== case: nested_access ==")
    c0_main()
    print("== case: nested_layout ==")
    c1_main()
