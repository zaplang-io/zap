//! `@repr(c)` C-ABI struct layout — lowering (ZIR) checks (C FFI, FFI-2 / #542,
//! `docs/design/c-ffi.md` §4).
//!
//! These host-only checks (no LLVM) pin the *lowering* half of the `@repr(c)`
//! layout contract: a `@repr(c)` struct is marked `repr_c` AND a value aggregate
//! (`is_value`), its fields are carried in DECLARED order with their real ZIR
//! types, and a raw-C-pointer field lowers to the GC-transparent
//! [`Ty::CPtr`] (so the aggregate is a collector leaf). The remaining half — the
//! actual byte offsets / padding / `sizeof` the target datalayout supplies — is
//! LLVM's and is pinned by the `repr_c_layout` golden on CI (local LLVM is down).

use zapc_ir::{lower_module, Module, Ty};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn struct_by_name<'a>(m: &'a Module, name: &str) -> &'a zapc_ir::ir::StructLayout {
    m.structs
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no struct named {name} in {:?}",
                m.structs.iter().map(|s| &s.name).collect::<Vec<_>>()
            )
        })
}

#[test]
fn repr_c_struct_is_a_value_aggregate_with_the_flag() {
    // A plain `@repr(c) struct` (no `value struct` keyword) lowers to a value
    // aggregate (`is_value`) carrying the `repr_c` marker, so codegen pins the C
    // layout and passes it by value.
    let m = lower_ok(
        "@repr(c)\nstruct Timespec:\n    int64 tv_sec\n    int64 tv_nsec\n\
         def main():\n    auto t = Timespec(tv_sec=1, tv_nsec=2)\n    print(t.tv_sec)\n",
    );
    let ts = struct_by_name(&m, "Timespec");
    assert!(ts.repr_c, "Timespec should be @repr(c)");
    assert!(ts.is_value, "@repr(c) implies a value aggregate");
}

#[test]
fn repr_c_preserves_declared_field_order_and_types() {
    // Fields are emitted in declared order with their real ZIR scalar types — the
    // mixed-width case (`int8` then `int64`) the C ABI pads. Order + types are the
    // part lowering fixes; the padding itself is LLVM's (CI golden).
    let m = lower_ok(
        "@repr(c)\nstruct Mixed:\n    int8 a\n    int64 b\n    int16 c\n\
         def main():\n    auto x = Mixed(a=int8(1), b=2, c=int16(3))\n    print(x.b)\n",
    );
    let mixed = struct_by_name(&m, "Mixed");
    assert_eq!(mixed.fields, vec![Ty::I8, Ty::I64, Ty::I16]);
}

#[test]
fn repr_c_c_aliases_lower_to_platform_widths() {
    // The `c_*` aliases lower to their LP64 fixed-width scalar.
    let m = lower_ok(
        "@repr(c)\nstruct CWidths:\n    c_char a\n    c_int b\n    c_long c\n    c_size d\n\
         def main():\n    auto x = CWidths(a=int8(1), b=int32(2), c=3, d=usize(4))\n    print(x.c)\n",
    );
    let cw = struct_by_name(&m, "CWidths");
    assert_eq!(cw.fields, vec![Ty::I8, Ty::I32, Ty::I64, Ty::U64]);
}

#[test]
fn repr_c_cptr_field_is_gc_transparent() {
    // A `cptr[T]` field lowers to the raw `Ty::CPtr` — physically a pointer but
    // EXCLUDED from `is_ptr`, so the collector never traces it and the aggregate
    // (all scalar + C-pointer fields) is a GC leaf. (No value is constructed; a
    // `cptr` value needs the FFI-3 boundary — only the LAYOUT is under test.)
    let m = lower_ok(
        "@repr(c)\nstruct Handle:\n    cptr[int64] raw\n    int32 kind\n\
         def main():\n    print(0)\n",
    );
    let h = struct_by_name(&m, "Handle");
    assert_eq!(h.fields, vec![Ty::CPtr, Ty::I32]);
    assert!(!Ty::CPtr.is_ptr(), "a raw C pointer must be GC-transparent");
    // A GC pointer (e.g. `str`) IS a traced pointer — the contrast the collector
    // relies on.
    assert!(Ty::Ptr.is_ptr());
}

#[test]
fn a_plain_struct_is_not_repr_c() {
    let m = lower_ok(
        "struct Plain:\n    int64 x\n\
         def main():\n    auto p = Plain(x=1)\n    print(p.x)\n",
    );
    assert!(!struct_by_name(&m, "Plain").repr_c);
}

fn struct_index(m: &Module, name: &str) -> u32 {
    m.structs
        .iter()
        .position(|s| s.name == name)
        .unwrap_or_else(|| panic!("no struct named {name}")) as u32
}

#[test]
fn repr_c_nested_field_lowers_as_inline_struct_not_ptr() {
    // #2224: a nested `@repr(c)` struct field is carried in the parent's layout
    // as `Ty::Struct(inner_sid)` (the INLINE aggregate), NOT a bare `Ty::Ptr`.
    // This is the lowering half of the inline-embedding contract; codegen maps
    // the `Ty::Struct` member to the inline LLVM struct type (not a pointer) and
    // GEPs into the same allocation (CI golden).
    let m = lower_ok(
        "@repr(c)\nstruct Inner:\n    int64 x\n    int32 y\n\
         @repr(c)\nstruct Outer:\n    Inner i\n    int64 z\n\
         def main():\n    print(0)\n",
    );
    let inner_sid = struct_index(&m, "Inner");
    let outer = struct_by_name(&m, "Outer");
    assert!(
        outer.repr_c && outer.is_value,
        "Outer is a @repr(c) aggregate"
    );
    assert_eq!(
        outer.fields,
        vec![Ty::Struct(inner_sid), Ty::I64],
        "the nested @repr(c) field must lower as an inline Ty::Struct, not Ty::Ptr"
    );
    // The nested type is itself @repr(c) (so codegen embeds it inline), and a
    // @repr(c) aggregate holds no GC pointers, so neither struct is traced into:
    // `Ty::Struct` is physically a pointer in the generic case, but a @repr(c)
    // parent is a collector leaf — that invariant is asserted by the layout
    // golden; here we pin the field TYPE carried to codegen.
    assert!(struct_by_name(&m, "Inner").repr_c);
}

#[test]
fn repr_c_multi_level_nesting_lowers_each_field_as_struct() {
    // Three levels: C embeds B embeds A, each as an inline aggregate member.
    let m = lower_ok(
        "@repr(c)\nstruct A:\n    int32 x\n\
         @repr(c)\nstruct B:\n    A a\n    int32 y\n\
         @repr(c)\nstruct C:\n    B b\n    int64 z\n\
         def main():\n    print(0)\n",
    );
    let a_sid = struct_index(&m, "A");
    let b_sid = struct_index(&m, "B");
    assert_eq!(
        struct_by_name(&m, "B").fields,
        vec![Ty::Struct(a_sid), Ty::I32]
    );
    assert_eq!(
        struct_by_name(&m, "C").fields,
        vec![Ty::Struct(b_sid), Ty::I64]
    );
}

#[test]
fn repr_c_nested_construct_pass_and_mutate_lowers() {
    // #2224 end-to-end lowering: construct a nested `@repr(c)` value, read inner
    // fields (inline GEP), mutate an inner scalar, replace the whole nested
    // member, and pass the outer BY VALUE. The by-value pass copies the aggregate
    // (copy_value_struct), which for the inline nested field must NOT recurse
    // through a `StructNew` (that allocation/safepoint between obtaining the
    // interior source pointer and reading it could relocate the container under
    // moving Immix). This pins that the whole program lowers without error.
    lower_ok(
        "@repr(c)\nstruct Inner:\n    int64 x\n    int32 y\n\
         @repr(c)\nstruct Outer:\n    Inner i\n    int64 z\n\
         def sum_outer(Outer m) -> int64:\n    return m.i.x + int64(m.i.y) + m.z\n\
         def main():\n\
         \x20   auto o = Outer(i=Inner(x=1, y=int32(2)), z=3)\n\
         \x20   print(o.i.x)\n\
         \x20   o.i.x = 9\n\
         \x20   o.i = Inner(x=5, y=int32(6))\n\
         \x20   print(sum_outer(o))\n",
    );
}

#[test]
fn repr_c_cptr_back_edge_is_a_pointer_not_inline() {
    // The recursive-via-pointer shape: a `cptr[Node]` back-edge is the raw
    // `Ty::CPtr` (a pointer), NOT an inline `Ty::Struct` — so no infinite-size
    // aggregate and the node stays a GC leaf.
    let m = lower_ok(
        "@repr(c)\nstruct Node:\n    int64 v\n    cptr[Node] next\n\
         def main():\n    print(0)\n",
    );
    assert_eq!(struct_by_name(&m, "Node").fields, vec![Ty::I64, Ty::CPtr]);
}

#[test]
fn repr_c_value_struct_bitfields_pack_into_one_backing_int() {
    // A `@repr(c) value struct` of bitfields reuses the I#173 packed layout: one
    // backing integer, no pointer members — already a C-ABI bitfield unit.
    let m = lower_ok(
        "@repr(c)\nvalue struct Flags:\n    uint8 lo : 3\n    uint8 hi : 5\n\
         def main():\n    auto f = Flags(lo=uint8(1), hi=uint8(2))\n    print(f.lo)\n",
    );
    let flags = struct_by_name(&m, "Flags");
    assert!(flags.repr_c);
    assert!(
        flags.packed.is_some(),
        "an all-bitfield struct is packed (I#173)"
    );
}
