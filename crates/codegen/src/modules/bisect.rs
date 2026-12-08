//! Runtime-symbol declarations for binary search and sorted list insertion.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let f = cg.ctx.f64_type();
    cg.declare_rt(
        "zap_bisect_float_cmp",
        &[f.into(), f.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_bisect_validate_lo", &[i.into()], None);
    let p = cg.ctx.ptr_type(AddressSpace::default());
    for (suffix, value) in [
        ("i64", i.into()),
        ("ptr", p.into()),
        ("f64", f.into()),
        ("fn", p.into()),
    ] {
        let mut args = vec![p.into(), value, i.into(), i.into()];
        if suffix == "fn" {
            args.push(p.into());
        }
        for side in ["left", "right"] {
            cg.declare_rt(
                &format!("zap_bisect_{side}_{suffix}"),
                &args,
                Some(i.into()),
            );
            cg.declare_rt(&format!("zap_bisect_insort_{side}_{suffix}"), &args, None);
        }
    }
}
