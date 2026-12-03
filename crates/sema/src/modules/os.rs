//! `os` module — sema facet (ticket #97, D-0056).

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_typed_args, ModuleCheck};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "os", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    if method == "getenv" {
        let optional = Ty::Optional(Box::new(Ty::Str));
        let actual = expect_typed_args(
            checker,
            "os",
            method,
            args,
            1,
            &[Ty::Str, optional.clone()],
            span,
        );
        return Some(if args.len() == 2 && actual == Ty::Str {
            Ty::Str
        } else {
            optional
        });
    }
    let (result, types, min): (Ty, &[Ty], usize) = match method {
        "strerror" => (Ty::Str, &[Ty::Int64], 1),
        "hasenv" => (Ty::Bool, &[Ty::Str], 1),
        "unsetenv" => (Ty::Unit, &[Ty::Str], 1),
        "setenv" | "putenv" => (Ty::Unit, &[Ty::Str, Ty::Str], 2),
        "getpid" => (Ty::Int64, &[], 0),
        "getcwd" | "sep" => (Ty::Str, &[], 0),
        "chdir" | "remove" | "unlink" | "rmdir" | "removedirs" => (Ty::Unit, &[Ty::Str], 1),
        "mkdir" => (Ty::Unit, &[Ty::Str, Ty::Int64], 1),
        "makedirs" => (Ty::Unit, &[Ty::Str, Ty::Int64, Ty::Bool], 1),
        "rename" | "replace" | "renames" => (Ty::Unit, &[Ty::Str, Ty::Str], 2),
        "listdir" => (Ty::List(Box::new(Ty::Str)), &[Ty::Str], 0),
        "stat" => (Ty::Named("Stat".to_owned()), &[Ty::Str], 1),
        "scandir" => (
            Ty::List(Box::new(Ty::Named("DirEntry".to_owned()))),
            &[Ty::Str],
            0,
        ),
        "walk" => (super::fs::walk_type(), &[Ty::Str, Ty::Bool, Ty::Bool], 1),
        "path_join" | "path_relpath" => (Ty::Str, &[Ty::Str, Ty::Str], 2),
        "path_exists" | "path_isabs" => (Ty::Bool, &[Ty::Str], 1),
        "path_basename" | "path_dirname" | "path_expanduser" | "path_normpath" | "path_abspath"
        | "path_realpath" => (Ty::Str, &[Ty::Str], 1),
        "path_split" | "path_splitext" => (Ty::Tuple(vec![Ty::Str, Ty::Str]), &[Ty::Str], 1),
        "environ" => (Ty::Dict(Box::new(Ty::Str), Box::new(Ty::Str)), &[], 0),
        _ => return None,
    };
    expect_typed_args(checker, "os", method, args, min, types, span);
    Some(result)
}
