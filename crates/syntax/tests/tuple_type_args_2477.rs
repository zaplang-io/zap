//! #2477: `tuple[A, B, ...]` with two or more type arguments is the FIXED
//! heterogeneous tuple `(A, B, ...)`, Python's meaning. Before #2477 every
//! argument after the first was silently dropped, so `tuple[str, int64]`
//! resolved to the variadic `tuple[str]` (#1461). The one-argument `tuple[T]`
//! stays the variadic tuple, and Python's spelling of it, `tuple[T, ...]`, is
//! accepted. The parser desugars the multi-argument form to `Type::Tuple`, so
//! sema, mono and IR lowering all see one form.

use zapc_syntax::ast::{Item, Stmt, Type};
use zapc_syntax::parser::parse_str;

fn param_type(src: &str) -> Type {
    let (m, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    match &m.items[0] {
        Item::Function(f) => f.params[0].ty.clone().expect("typed param"),
        other => panic!("not a function: {other:?}"),
    }
}

fn named(t: &Type) -> (&str, usize) {
    match t {
        Type::Named { name, args, .. } => (name.as_str(), args.len()),
        other => panic!("expected a named type, got {other:?}"),
    }
}

fn tuple_elems(t: &Type) -> Vec<String> {
    match t {
        Type::Tuple { elems, .. } => elems
            .iter()
            .map(|e| match e {
                Type::Named { name, .. } => name.clone(),
                Type::Tuple { .. } => "<tuple>".to_string(),
                Type::Func { .. } => "<fn>".to_string(),
            })
            .collect(),
        other => panic!("expected a fixed tuple type, got {other:?}"),
    }
}

#[test]
fn two_arguments_are_a_fixed_pair() {
    let t = param_type("def f(tuple[str, int64] t):\n    pass\n");
    assert_eq!(tuple_elems(&t), ["str", "int64"]);
}

#[test]
fn three_and_more_arguments_are_kept_in_order() {
    let t = param_type("def f(tuple[str, int64, float64, bool] t):\n    pass\n");
    assert_eq!(tuple_elems(&t), ["str", "int64", "float64", "bool"]);
}

#[test]
fn one_argument_stays_the_variadic_tuple() {
    let t = param_type("def f(tuple[int64] t):\n    pass\n");
    assert_eq!(named(&t), ("tuple", 1));
}

#[test]
fn python_variadic_spelling_is_the_one_argument_form() {
    let t = param_type("def f(tuple[int64, ...] t):\n    pass\n");
    assert_eq!(named(&t), ("tuple", 1));
}

#[test]
fn nested_multi_argument_tuples_desugar_at_every_level() {
    let t = param_type("def f(list[tuple[str, tuple[int64, bool]]] t):\n    pass\n");
    let Type::Named { name, args, .. } = &t else {
        panic!("{t:?}")
    };
    assert_eq!(name, "list");
    assert_eq!(tuple_elems(&args[0]), ["str", "<tuple>"]);
    let Type::Tuple { elems, .. } = &args[0] else {
        unreachable!()
    };
    assert_eq!(tuple_elems(&elems[1]), ["int64", "bool"]);
}

#[test]
fn optional_and_dict_arguments_desugar() {
    let t = param_type("def f(Optional[tuple[str, int64]] t):\n    pass\n");
    let Type::Named { args, .. } = &t else {
        panic!()
    };
    assert_eq!(tuple_elems(&args[0]), ["str", "int64"]);
    let t = param_type("def f(dict[str, tuple[int64, int64]] t):\n    pass\n");
    let Type::Named { args, .. } = &t else {
        panic!()
    };
    assert_eq!(named(&args[0]), ("str", 0));
    assert_eq!(tuple_elems(&args[1]), ["int64", "int64"]);
}

#[test]
fn other_generic_types_are_not_desugared() {
    let t = param_type("def f(dict[str, int64] t):\n    pass\n");
    assert_eq!(named(&t), ("dict", 2));
}

#[test]
fn local_annotation_desugars() {
    let (m, perrs, lerrs) = parse_str("def main():\n    tuple[str, int64] u = (\"a\", 2)\n");
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let Item::Function(f) = &m.items[0] else {
        panic!()
    };
    let Stmt::Let { ty: Some(ty), .. } = &f.body.stmts[0] else {
        panic!("{:?}", f.body.stmts[0])
    };
    assert_eq!(tuple_elems(ty), ["str", "int64"]);
}

#[track_caller]
fn parse_errors(src: &str) -> Vec<String> {
    let (_, perrs, _) = parse_str(src);
    perrs.into_iter().map(|e| e.message).collect()
}

#[test]
fn ellipsis_elsewhere_is_a_located_error() {
    let errs = parse_errors("def f(tuple[...] t):\n    pass\n");
    assert!(errs.iter().any(|m| m.contains("`...`")), "{errs:?}");
    let errs = parse_errors("def f(list[int64, ...] t):\n    pass\n");
    assert!(errs.iter().any(|m| m.contains("`...`")), "{errs:?}");
    let errs = parse_errors("def f(tuple[int64, ..., ...] t):\n    pass\n");
    assert!(errs.iter().any(|m| m.contains("`...`")), "{errs:?}");
    let errs = parse_errors("def f(tuple[int64, ..., str] t):\n    pass\n");
    assert!(
        errs.iter()
            .any(|m| m.contains("no type argument after `...`")),
        "{errs:?}"
    );
}
