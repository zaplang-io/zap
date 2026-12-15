//! `bz2` module — runtime-symbol declarations (#2441).
//!
//! bzip2 one-shot compress/decompress. The C implementations wrap the system
//! libbz2 (linked with `-lbz2`) and live in `crates/codegen/src/runtime/bz2.inc.c`.
//! `str`/`bytes` values are `void*` (a `ZapStr*`); `i64` carries the level.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    // compress(data, compresslevel) -> bytes; decompress(data) -> bytes.
    cg.declare_rt("zap_bz2_compress", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_bz2_decompress", &[p.into()], Some(p.into()));
}
