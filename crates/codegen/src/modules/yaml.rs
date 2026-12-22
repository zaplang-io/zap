//! YAML runtime symbols for the parser, exceptions and derive indentation.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let p = cg.ctx.ptr_type(AddressSpace::default());
    let i = cg.ctx.i64_type();
    cg.declare_rt("zap_yaml_lex", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_yaml_quote",
        &[p.into(), i.into(), i.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_yaml_error_new",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_yaml_error_problem", &[p.into()], Some(p.into()));
    for name in ["zap_yaml_error_line", "zap_yaml_error_column"] {
        cg.declare_rt(name, &[p.into()], Some(i.into()));
    }
    // @derive(Yaml) `to_yaml` block encoder: indent a nested child's YAML.
    cg.declare_rt("zap_yaml_indent", &[p.into(), p.into()], Some(p.into()));
}
