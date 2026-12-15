//! `lzma` module — runtime-symbol declarations (#2441).
//!
//! xz/lzma one-shot compress/decompress. The C implementations wrap the system
//! liblzma (linked with `-llzma`) and live in
//! `crates/codegen/src/runtime/lzma.inc.c`. `str`/`bytes` values are `void*` (a
//! `ZapStr*`); `i64` carries the preset.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    // compress(data, preset) -> bytes; decompress(data) -> bytes.
    cg.declare_rt("zap_lzma_compress", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_lzma_decompress", &[p.into()], Some(p.into()));
}
