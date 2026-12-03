//! `os` module — sema facet (ticket #97, D-0056).

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_typed_args, ModuleCheck};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "os", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    let (result, types): (Ty, &[Ty]) = match method {
        "strerror" => (Ty::Str, &[Ty::Int64]),
        "getenv" => (Ty::Str, &[Ty::Str]),
        "hasenv" => (Ty::Bool, &[Ty::Str]),
        "setenv" => (Ty::Unit, &[Ty::Str, Ty::Str]),
        "getpid" => (Ty::Int64, &[]),
        "getcwd" | "sep" => (Ty::Str, &[]),
        "chdir" | "mkdir" | "remove" | "rmdir" => (Ty::Unit, &[Ty::Str]),
        "listdir" => (Ty::List(Box::new(Ty::Str)), &[Ty::Str]),
        "path_join" | "path_relpath" => (Ty::Str, &[Ty::Str, Ty::Str]),
        "path_exists" | "path_isabs" => (Ty::Bool, &[Ty::Str]),
        "path_basename" | "path_dirname" | "path_expanduser" | "path_normpath" | "path_abspath"
        | "path_realpath" => (Ty::Str, &[Ty::Str]),
        "path_split" | "path_splitext" => (Ty::Tuple(vec![Ty::Str, Ty::Str]), &[Ty::Str]),
        "environ" => (Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str)), &[]),
        _ => return None,
    };
    expect_typed_args(checker, "os", method, args, types.len(), types, span);
    Some(result)
}
