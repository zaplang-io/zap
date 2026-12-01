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
