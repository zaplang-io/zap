//! C-ABI classification for **by-value** `@repr(c)` aggregate passing across an
//! `extern "c"` boundary (C FFI, #2225, epic #539, `docs/design/c-ffi.md` §4).
//!
//! FFI-2/FFI-3 pass a `@repr(c)` struct only *by pointer* (`cptr[T]`). Passing or
//! returning one **by value** needs the platform calling convention's aggregate
//! classification — the step a C frontend (clang) performs and emits as coerced
//! IR, because LLVM does **not** apply the C ABI to an aggregate that appears
//! verbatim in a signature. This module is that classifier, kept in `ir_core`
//! (no LLVM dependency) so the subtle logic is unit-tested on the host without an
//! LLVM build; codegen translates a [`CAbiArg`] into inkwell parameter/return
//! types and `byval`/`sret` attributes.
//!
//! Two targets, both LP64: **x86-64 System V** (eightbyte INTEGER/SSE
//! classification, the 2-eightbyte cap, MEMORY → `byval`) and **aarch64 AAPCS**
//! (HFA/HVA in SIMD registers, a ≤16-byte composite in GPR pairs, a larger
//! composite by hidden reference).
//!
//! **Register exhaustion.** The classifier is *per type*: it emits the coerced
//! word sequence and relies on LLVM's backend to assign those words to registers
//! or spill them to the stack, which reproduces the ABI for the overwhelming
//! majority of signatures. The one case this does not reproduce exactly is the
//! SysV "all-or-nothing" MEMORY demotion of a *mixed-class* aggregate under
//! precise register pressure (many aggregate args); that is a documented v1
//! limitation of the Experimental C-FFI surface (#2225 / STABILITY.md), not a
//! silent claim of completeness.

use crate::{StructLayout, Ty};

/// The target C ABI. Both of Zap's supported FFI targets are LP64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CAbi {
    /// x86-64 System V (Linux / macOS).
    SysV,
    /// aarch64 AAPCS (Linux / macOS).
    Aapcs,
}

/// One register-sized piece an aggregate is coerced into when passed **directly**
/// in registers. Codegen maps `Int(n)` to the `iN*8`-bit integer type (a general
/// register) and `Float(n)` to the `n`-byte floating type (`float`/`double`, an
/// SSE/SIMD register).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CWord {
    /// An integer word of this many **bytes** (1, 2, 4, or 8).
    Int(u32),
    /// A floating word of this many **bytes** (4 = `float`, 8 = `double`).
    Float(u32),
}

/// One coerced register piece plus the **byte offset** within the aggregate it is
/// loaded from / stored to. Eightbyte and GPR-pair pieces sit at `e*8`; HFA float
/// members sit at `i*elem_size`, so the offset is carried explicitly rather than
/// assumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CPiece {
    pub offset: u32,
    pub word: CWord,
}

/// How a `@repr(c)` aggregate crosses the boundary by value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CAbiArg {
    /// Passed in registers, coerced to these pieces in order. Empty for a
    /// zero-sized aggregate (passed as nothing).
    Direct(Vec<CPiece>),
    /// Passed/returned indirectly through a pointer. `on_stack == true` is the
    /// SysV **MEMORY** class: the caller copies the aggregate to the stack and
    /// passes its address as a hidden `byval` pointer. `on_stack == false` is the
    /// AAPCS rule for a composite larger than 16 bytes: passed by a hidden
    /// reference the caller materializes. In **return** position either form
    /// becomes the `sret` hidden first pointer parameter and the function returns
    /// `void`.
    Indirect { on_stack: bool },
}

/// A flattened scalar leaf of a `@repr(c)` aggregate: its byte `offset` from the
/// aggregate base, its `size`, and whether it is a floating-point value (which
/// drives SysV SSE classification and AAPCS HFA detection). Nested `@repr(c)`
/// members (#2224) are flattened in, so a leaf list describes the whole tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Leaf {
    offset: u32,
    size: u32,
    is_float: bool,
}

/// `(size, is_float)` for a scalar `@repr(c)` field type (align == size for all
/// of these on the LP64 targets). `None` for a non-scalar (a nested struct is
/// handled by the recursion in [`size_align`] / [`collect`]).
fn scalar_size(t: Ty) -> Option<(u32, bool)> {
    Some(match t {
        // `bool` is `i1`, stored in 1 byte; the fixed-width ints and `char`
        // (a 32-bit codepoint) take their natural width.
        Ty::I1 | Ty::I8 | Ty::U8 => (1, false),
        Ty::I16 | Ty::U16 => (2, false),
        Ty::I32 | Ty::U32 | Ty::Char => (4, false),
        // `usize` lowers to `U64`; a tier-1 enum is an `i64` scalar.
        Ty::I64 | Ty::U64 | Ty::Enum(_) => (8, false),
        Ty::F32 => (4, true),
        Ty::F64 => (8, true),
        // A raw C pointer (`cptr`/`cstr`) is a pointer-width integer-class value.
        Ty::CPtr => (8, false),
        _ => return None,
    })
}

#[inline]
fn align_up(n: u32, a: u32) -> u32 {
    debug_assert!(a.is_power_of_two());
    (n + a - 1) & !(a - 1)
}

/// `(size, align)` of a `@repr(c)` field type, with the standard C layout
/// (declared order, natural alignment, LLVM's default non-packed layout == the
/// C ABI on the supported targets). A nested `@repr(c)` struct recurses; a packed
/// bitfield struct (I#173) is its single backing integer.
fn size_align(structs: &[StructLayout], t: Ty) -> (u32, u32) {
    if let Ty::Struct(fsid) = t {
        let sl = &structs[fsid as usize];
        if let Some(p) = &sl.packed {
            let (sz, _) = scalar_size(p.backing).unwrap_or((8, false));
            return (sz, sz);
        }
        let mut cursor = 0u32;
        let mut max_align = 1u32;
        for f in &sl.fields {
            let (fsz, fa) = size_align(structs, *f);
            let off = align_up(cursor, fa);
            cursor = off + fsz;
            max_align = max_align.max(fa);
        }
        return (align_up(cursor, max_align), max_align);
    }
    let (sz, _) = scalar_size(t).unwrap_or((8, false));
    (sz, sz)
}

/// Append `sid`'s scalar leaves (recursing into nested `@repr(c)` members, #2224)
/// at byte `base`.
fn collect(structs: &[StructLayout], sid: u32, base: u32, out: &mut Vec<Leaf>) {
    let sl = &structs[sid as usize];
    if let Some(p) = &sl.packed {
        // A packed `@repr(c)` bitfield struct is one backing integer — a single
        // integer-class leaf, holding no floats.
        let (sz, _) = scalar_size(p.backing).unwrap_or((8, false));
        out.push(Leaf {
            offset: base,
            size: sz,
            is_float: false,
        });
        return;
    }
    let mut cursor = 0u32;
    for f in &sl.fields {
        let (fsz, fa) = size_align(structs, *f);
        let off = align_up(cursor, fa);
        match f {
            Ty::Struct(fsid) => collect(structs, *fsid, base + off, out),
            _ => {
                let (sz, is_float) = scalar_size(*f).unwrap_or((fsz, false));
                out.push(Leaf {
                    offset: base + off,
                    size: sz,
                    is_float,
                });
            }
        }
        cursor = off + fsz;
    }
}

/// Round a byte count up to the next power-of-two integer-word width (1, 2, 4, 8)
/// — the width codegen loads for a (possibly partial trailing) eightbyte so it
/// never reads past the aggregate.
fn int_word_bytes(bytes: u32) -> u32 {
    match bytes {
        0 | 1 => 1,
        2 => 2,
        3 | 4 => 4,
        _ => 8,
    }
}

/// Classify how a `@repr(c)` struct `sid` is passed/returned by value under `abi`.
/// The result is the same for argument and return position; the caller turns an
/// [`CAbiArg::Indirect`] in return position into the `sret` hidden parameter.
pub fn classify(structs: &[StructLayout], sid: u32, abi: CAbi) -> CAbiArg {
    let (size, _align) = size_align(structs, Ty::Struct(sid));
    let mut leaves = Vec::new();
    collect(structs, sid, 0, &mut leaves);
    match abi {
        CAbi::SysV => classify_sysv(size, &leaves),
        CAbi::Aapcs => classify_aapcs(size, &leaves),
    }
}

fn classify_sysv(size: u32, leaves: &[Leaf]) -> CAbiArg {
    if size == 0 {
        return CAbiArg::Direct(vec![]);
    }
    // More than two eightbytes → MEMORY class (passed via a hidden `byval`
    // pointer; `sret` in return position).
    if size > 16 {
        return CAbiArg::Indirect { on_stack: true };
    }
    let n = size.div_ceil(8) as usize; // 1 or 2 eightbytes
                                       // Per-eightbyte class: 0 = NoClass, 1 = SSE, 2 = INTEGER. The SysV merge rule
                                       // is "INTEGER wins over SSE wins over NoClass", i.e. the max.
    let mut cls = [0u8; 2];
    for lf in leaves {
        let lo = (lf.offset / 8) as usize;
        let hi = ((lf.offset + lf.size - 1) / 8) as usize;
        let c = if lf.is_float { 1 } else { 2 };
        for slot in cls[lo..=hi.min(n - 1)].iter_mut() {
            *slot = (*slot).max(c);
        }
    }
    let mut words = Vec::with_capacity(n);
    for (e, &c) in cls.iter().enumerate().take(n) {
        let bytes = (size - (e as u32) * 8).min(8);
        let word = if c == 1 {
            // An SSE eightbyte: `float` if only 4 bytes are present, else a
            // `double`-sized SSE register.
            CWord::Float(if bytes <= 4 { 4 } else { 8 })
        } else {
            // INTEGER (or an empty NoClass eightbyte, which cannot occur for a
            // non-zero covered eightbyte) → an integer register sized to the
            // bytes actually present.
            CWord::Int(int_word_bytes(bytes))
        };
        words.push(CPiece {
            offset: (e as u32) * 8,
            word,
        });
    }
    CAbiArg::Direct(words)
}

fn classify_aapcs(size: u32, leaves: &[Leaf]) -> CAbiArg {
    // HFA/HVA: 1..=4 members, ALL floating-point and ALL the same size. Passed in
    // consecutive SIMD registers — this is checked FIRST because an HFA of four
    // `double`s is 32 bytes yet still register-passed (so the >16 rule must not
    // pre-empt it).
    if !leaves.is_empty() && leaves.len() <= 4 && leaves.iter().all(|l| l.is_float) {
        let s0 = leaves[0].size;
        if leaves.iter().all(|l| l.size == s0) {
            // Each HFA member sits at `i * elem_size` (consecutive, not
            // eightbyte-aligned), each in its own SIMD register.
            let pieces = (0..leaves.len() as u32)
                .map(|i| CPiece {
                    offset: i * s0,
                    word: CWord::Float(s0),
                })
                .collect();
            return CAbiArg::Direct(pieces);
        }
    }
    if size == 0 {
        return CAbiArg::Direct(vec![]);
    }
    // A composite larger than 16 bytes is passed by a hidden reference (and
    // returned via `sret`).
    if size > 16 {
        return CAbiArg::Indirect { on_stack: false };
    }
    // A small composite (≤16 bytes, not an HFA) is passed in 1–2 general
    // registers as integer words (AAPCS has no SSE-eightbyte split for a
    // non-HFA composite).
    let n = size.div_ceil(8) as usize;
    let mut words = Vec::with_capacity(n);
    for e in 0..n {
        let bytes = (size - (e as u32) * 8).min(8);
        words.push(CPiece {
            offset: (e as u32) * 8,
            word: CWord::Int(int_word_bytes(bytes)),
        });
    }
    CAbiArg::Direct(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StructLayout;

    /// Build a flat `@repr(c)` [`StructLayout`] from field types.
    fn repr_c(name: &str, fields: &[Ty]) -> StructLayout {
        StructLayout {
            name: name.to_string(),
            fields: fields.to_vec(),
            is_value: true,
            inline: false,
            packed: None,
            repr_c: true,
        }
    }

    /// Classify a single flat struct given its fields (it is sid 0).
    fn cls(fields: &[Ty], abi: CAbi) -> CAbiArg {
        let structs = vec![repr_c("S", fields)];
        classify(&structs, 0, abi)
    }

    /// An integer coerce piece at `off` of `bytes`.
    fn ip(off: u32, bytes: u32) -> CPiece {
        CPiece {
            offset: off,
            word: CWord::Int(bytes),
        }
    }
    /// A floating coerce piece at `off` of `bytes`.
    fn fp(off: u32, bytes: u32) -> CPiece {
        CPiece {
            offset: off,
            word: CWord::Float(bytes),
        }
    }
    fn direct(pieces: Vec<CPiece>) -> CAbiArg {
        CAbiArg::Direct(pieces)
    }

    // ---- layout model -------------------------------------------------------

    #[test]
    fn size_align_matches_c_padding() {
        // { i8; i64; i16 } → i8@0, pad, i64@8, i16@16 → size 24, align 8.
        let s = vec![repr_c("S", &[Ty::I8, Ty::I64, Ty::I16])];
        assert_eq!(size_align(&s, Ty::Struct(0)), (24, 8));
        // { i32; i32 } → 8 bytes, align 4.
        let s = vec![repr_c("S", &[Ty::I32, Ty::I32])];
        assert_eq!(size_align(&s, Ty::Struct(0)), (8, 4));
        // { i8 } → 1 byte.
        let s = vec![repr_c("S", &[Ty::I8])];
        assert_eq!(size_align(&s, Ty::Struct(0)), (1, 1));
    }

    #[test]
    fn nested_layout_flattens_offsets() {
        // Inner { i64 x; i32 y } (size 16), Outer { Inner i; i64 z } (size 24).
        let structs = vec![
            repr_c("Inner", &[Ty::I64, Ty::I32]),
            repr_c("Outer", &[Ty::Struct(0), Ty::I64]),
        ];
        assert_eq!(size_align(&structs, Ty::Struct(1)), (24, 8));
        let mut leaves = Vec::new();
        collect(&structs, 1, 0, &mut leaves);
        assert_eq!(
            leaves,
            vec![
                Leaf {
                    offset: 0,
                    size: 8,
                    is_float: false
                }, // Inner.x
                Leaf {
                    offset: 8,
                    size: 4,
                    is_float: false
                }, // Inner.y
                Leaf {
                    offset: 16,
                    size: 8,
                    is_float: false
                }, // Outer.z
            ]
        );
    }

    // ---- SysV: all-integer --------------------------------------------------

    #[test]
    fn sysv_small_ints_one_or_two_gpr() {
        // 4 bytes → one 4-byte int word at offset 0.
        assert_eq!(cls(&[Ty::I32], CAbi::SysV), direct(vec![ip(0, 4)]));
        // 8 bytes → one 8-byte int word.
        assert_eq!(cls(&[Ty::I64], CAbi::SysV), direct(vec![ip(0, 8)]));
        // 16 bytes (two i64) → two 8-byte int words (the 2-eightbyte cap exactly).
        assert_eq!(
            cls(&[Ty::I64, Ty::I64], CAbi::SysV),
            direct(vec![ip(0, 8), ip(8, 8)])
        );
        // { i64; i32 } is sizeof 16 (padded to 8-align): trailing eightbyte is a
        // full 8 bytes → Int(8), Int(8).
        assert_eq!(
            cls(&[Ty::I64, Ty::I32], CAbi::SysV),
            direct(vec![ip(0, 8), ip(8, 8)])
        );
        // { i32; i32; i32 } is sizeof 12 (align 4): eightbyte 0 = 8 bytes → Int(8),
        // trailing eightbyte = 4 bytes → a 4-byte int word (never reads past).
        assert_eq!(
            cls(&[Ty::I32, Ty::I32, Ty::I32], CAbi::SysV),
            direct(vec![ip(0, 8), ip(8, 4)])
        );
    }

    #[test]
    fn sysv_over_two_eightbytes_is_memory() {
        // 24 bytes (> 16) → MEMORY → byval.
        assert_eq!(
            cls(&[Ty::I64, Ty::I64, Ty::I64], CAbi::SysV),
            CAbiArg::Indirect { on_stack: true }
        );
        // 17 bytes straddles past the 16-byte boundary → MEMORY.
        assert_eq!(
            cls(&[Ty::I64, Ty::I64, Ty::I8], CAbi::SysV),
            CAbiArg::Indirect { on_stack: true }
        );
    }

    // ---- SysV: SSE / mixed classes -----------------------------------------

    #[test]
    fn sysv_floats_are_sse() {
        // { f64 } → one SSE double.
        assert_eq!(cls(&[Ty::F64], CAbi::SysV), direct(vec![fp(0, 8)]));
        // { f32 } → one SSE float (4 bytes present).
        assert_eq!(cls(&[Ty::F32], CAbi::SysV), direct(vec![fp(0, 4)]));
        // { f64; f64 } → two SSE doubles.
        assert_eq!(
            cls(&[Ty::F64, Ty::F64], CAbi::SysV),
            direct(vec![fp(0, 8), fp(8, 8)])
        );
        // { f32; f32 } packs into ONE eightbyte, all-float → one SSE word (8 bytes
        // present → double-sized SSE register holding the two floats).
        assert_eq!(cls(&[Ty::F32, Ty::F32], CAbi::SysV), direct(vec![fp(0, 8)]));
    }

    #[test]
    fn sysv_mixed_eightbyte_is_integer() {
        // { f32; i32 } in one eightbyte: SSE merged with INTEGER → INTEGER.
        assert_eq!(cls(&[Ty::F32, Ty::I32], CAbi::SysV), direct(vec![ip(0, 8)]));
        // { i64; f64 }: eightbyte 0 INTEGER, eightbyte 1 SSE.
        assert_eq!(
            cls(&[Ty::I64, Ty::F64], CAbi::SysV),
            direct(vec![ip(0, 8), fp(8, 8)])
        );
        // { f64; i64 }: eightbyte 0 SSE, eightbyte 1 INTEGER.
        assert_eq!(
            cls(&[Ty::F64, Ty::I64], CAbi::SysV),
            direct(vec![fp(0, 8), ip(8, 8)])
        );
    }

    #[test]
    fn sysv_pointer_field_is_integer() {
        assert_eq!(
            cls(&[Ty::CPtr, Ty::I64], CAbi::SysV),
            direct(vec![ip(0, 8), ip(8, 8)])
        );
    }

    // ---- AAPCS --------------------------------------------------------------

    #[test]
    fn aapcs_hfa_in_simd() {
        // { f32; f32; f32 } → HFA of 3 floats at 0/4/8 (NOT the SysV eightbyte pack).
        assert_eq!(
            cls(&[Ty::F32, Ty::F32, Ty::F32], CAbi::Aapcs),
            direct(vec![fp(0, 4), fp(4, 4), fp(8, 4)])
        );
        // { f64 x4 } = 32 bytes but a 4-double HFA → SIMD regs at 0/8/16/24 (NOT
        // indirect, despite exceeding 16 bytes — HFA is checked first).
        assert_eq!(
            cls(&[Ty::F64, Ty::F64, Ty::F64, Ty::F64], CAbi::Aapcs),
            direct(vec![fp(0, 8), fp(8, 8), fp(16, 8), fp(24, 8)])
        );
    }

    #[test]
    fn aapcs_not_hfa_cases() {
        // 5 floats → not an HFA (> 4 members); 20 bytes > 16 → indirect by ref.
        assert_eq!(
            cls(&[Ty::F32, Ty::F32, Ty::F32, Ty::F32, Ty::F32], CAbi::Aapcs),
            CAbiArg::Indirect { on_stack: false }
        );
        // mixed float sizes → not an HFA; 16 bytes → two GPR words.
        assert_eq!(
            cls(&[Ty::F32, Ty::F64], CAbi::Aapcs),
            direct(vec![ip(0, 8), ip(8, 8)])
        );
    }

    #[test]
    fn aapcs_small_composite_in_gpr_pairs() {
        // { i32; i32 } = 8 bytes → one GPR word.
        assert_eq!(
            cls(&[Ty::I32, Ty::I32], CAbi::Aapcs),
            direct(vec![ip(0, 8)])
        );
        // { i64; i32 } = sizeof 16 (padded) ≤ 16 → two GPR words (8 + 8).
        assert_eq!(
            cls(&[Ty::I64, Ty::I32], CAbi::Aapcs),
            direct(vec![ip(0, 8), ip(8, 8)])
        );
        // { i32; i32; i32 } = sizeof 12 ≤ 16 → two GPR words (8 + 4).
        assert_eq!(
            cls(&[Ty::I32, Ty::I32, Ty::I32], CAbi::Aapcs),
            direct(vec![ip(0, 8), ip(8, 4)])
        );
        // { i8; f32 } mixed (not HFA), 8 bytes → one GPR word.
        assert_eq!(cls(&[Ty::I8, Ty::F32], CAbi::Aapcs), direct(vec![ip(0, 8)]));
    }

    #[test]
    fn aapcs_large_composite_by_reference() {
        // 24 bytes, not an HFA → by hidden reference (on_stack == false).
        assert_eq!(
            cls(&[Ty::I64, Ty::I64, Ty::I64], CAbi::Aapcs),
            CAbiArg::Indirect { on_stack: false }
        );
    }

    // ---- nested @repr(c) (#2224) feeds classification ----------------------

    #[test]
    fn nested_repr_c_classifies_by_flattened_leaves() {
        // Inner { i64; i32 } (12→pad 16), Outer { Inner; i64 } = 24 bytes.
        let structs = vec![
            repr_c("Inner", &[Ty::I64, Ty::I32]),
            repr_c("Outer", &[Ty::Struct(0), Ty::I64]),
        ];
        // 24 bytes > 16 → SysV MEMORY, AAPCS by reference.
        assert_eq!(
            classify(&structs, 1, CAbi::SysV),
            CAbiArg::Indirect { on_stack: true }
        );
        assert_eq!(
            classify(&structs, 1, CAbi::Aapcs),
            CAbiArg::Indirect { on_stack: false }
        );

        // A small nested all-float aggregate is an HFA under AAPCS:
        // FPair { f32; f32 }, Quad { FPair; FPair } = 4 floats, 16 bytes.
        let structs = vec![
            repr_c("FPair", &[Ty::F32, Ty::F32]),
            repr_c("Quad", &[Ty::Struct(0), Ty::Struct(0)]),
        ];
        assert_eq!(
            classify(&structs, 1, CAbi::Aapcs),
            direct(vec![fp(0, 4), fp(4, 4), fp(8, 4), fp(12, 4)])
        );
        // Under SysV the same 16-byte all-float aggregate is two SSE eightbytes
        // (each holding two packed floats).
        assert_eq!(
            classify(&structs, 1, CAbi::SysV),
            direct(vec![fp(0, 8), fp(8, 8)])
        );
    }

    // ---- packed bitfield @repr(c) ------------------------------------------

    #[test]
    fn packed_bitfield_struct_is_its_backing_int() {
        use crate::{BitField, PackedLayout};
        let packed = StructLayout {
            name: "Flags".to_string(),
            fields: vec![Ty::U8, Ty::U8],
            is_value: true,
            inline: false,
            packed: Some(PackedLayout {
                backing: Ty::U8,
                fields: vec![
                    BitField {
                        offset: 0,
                        width: 3,
                        signed: false,
                    },
                    BitField {
                        offset: 3,
                        width: 5,
                        signed: false,
                    },
                ],
            }),
            repr_c: true,
        };
        let structs = vec![packed];
        // One 1-byte integer word either way.
        assert_eq!(classify(&structs, 0, CAbi::SysV), direct(vec![ip(0, 1)]));
        assert_eq!(classify(&structs, 0, CAbi::Aapcs), direct(vec![ip(0, 1)]));
    }
}
