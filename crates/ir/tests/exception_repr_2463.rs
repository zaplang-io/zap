//! #2463: `repr(e)` of an exception value names its **dynamic** class, as in
//! Python (`Exception e = ValueError("bad")` → `ValueError('bad')`), including
//! the element repr of a `list[Exception]`. The class name comes from the
//! runtime (`zap_exception_type_name`): built-in classes from the runtime's
//! id table, user `@exception` classes from names registered once at startup
//! (`zap_exception_register_name`, beside the family edges). `str(e)` / `print`
//! / f-strings still render the message. Host-only (no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Func, Inst, Module};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs.iter().find(|f| f.name == name).expect("function")
}

fn calls_anywhere(m: &Module, callee: &str) -> usize {
    m.funcs
        .iter()
        .flat_map(|f| f.blocks.iter())
        .flat_map(|b| b.insts.iter())
        .filter(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => func == callee,
            _ => false,
        })
        .count()
}

fn strconsts(f: &Func) -> Vec<String> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::StrConst { bytes, .. } => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        })
        .collect()
}

const DECLS: &str = "\
@exception
struct AppError:
    str message
    int64 code

@exception(AppError)
struct DbError:
    str message

";

#[test]
fn repr_of_an_exception_value_reads_the_dynamic_class() {
    let m = lower_ok("def main():\n    Exception e = ValueError(\"bad\")\n    print(repr(e))\n");
    assert!(calls_anywhere(&m, "zap_exception_type_name") >= 1);
    // The static class is no longer baked in as the repr prefix.
    assert!(!strconsts(func(&m, "main"))
        .iter()
        .any(|s| s == "Exception("));
}

#[test]
fn list_of_exceptions_repr_reads_each_dynamic_class() {
    let m = lower_ok("def main():\n    list[Exception] xs = [ValueError(\"bad\"), KeyError(\"k\")]\n    print(xs)\n");
    assert!(calls_anywhere(&m, "zap_exception_type_name") >= 1);
}

#[test]
fn str_print_and_fstring_still_render_the_message() {
    let m = lower_ok("def main():\n    Exception e = ValueError(\"bad\")\n    print(e)\n    print(str(e))\n    print(f\"{e}\")\n");
    assert_eq!(calls_anywhere(&m, "zap_exception_type_name"), 0);
}

#[test]
fn user_exception_names_are_registered_at_startup() {
    let m = lower_ok(&format!(
        "{DECLS}def main():\n    Exception e = DbError(\"x\")\n    print(repr(e))\n"
    ));
    let init = m
        .funcs
        .iter()
        .find(|f| f.name.contains("init_globals"))
        .expect("init globals");
    let regs = init
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| matches!(i, Inst::Call { func, .. } if func == "zap_exception_register_name"))
        .count();
    assert_eq!(regs, 2, "one registration per @exception class");
    let names = strconsts(init);
    assert!(names.iter().any(|s| s == "AppError"), "{names:?}");
    assert!(names.iter().any(|s| s == "DbError"), "{names:?}");
}

#[test]
fn a_program_without_user_exceptions_registers_no_names() {
    let m = lower_ok("def main():\n    Exception e = ValueError(\"bad\")\n    print(repr(e))\n");
    assert_eq!(calls_anywhere(&m, "zap_exception_register_name"), 0);
}
