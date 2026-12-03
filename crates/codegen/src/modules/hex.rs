//! Runtime declarations for the shared hex codecs.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let ptr = cg.ctx.ptr_type(AddressSpace::default());
    let p = ptr.into();
    let i = cg.ctx.i64_type().into();
    cg.declare_rt("zap_hex_encode", &[p, i, i, i, p, i, i], Some(ptr.into()));
    cg.declare_rt("zap_hex_decode", &[p, i, i, i], Some(ptr.into()));
    cg.declare_rt("zap_bytes_fromhex", &[p, i], Some(ptr.into()));
}
