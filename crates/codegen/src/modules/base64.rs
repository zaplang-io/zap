//! `base64` module — runtime-symbol declarations (ticket #337, D-0056).
//!
//! Runtime codecs use the shared `ZapStr*` representation of str and bytes.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    // (data, urlsafe, pad) -> str
    cg.declare_rt(
        "zap_base64_encode",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    // (s, urlsafe) -> bytes
    cg.declare_rt("zap_base64_decode", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_base64_b64encode",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_base64_b64decode",
        &[p.into(), p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_base64_urlsafe_b64decode",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_base64_encodebytes", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_base64_b16encode", &[p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_base64_b16decode",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_base64_b32encode",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_base64_b32decode",
        &[p.into(), i.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_base64_a85encode",
        &[p.into(), i.into(), i.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_base64_a85decode",
        &[p.into(), i.into(), i.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_base64_b85encode",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_base64_b85decode",
        &[p.into(), i.into()],
        Some(p.into()),
    );
}
