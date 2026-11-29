//! Parser shape of the `Any` boundary cast `expr as T` (#1727, ADR
//! `decisions/lang/1724-any-type.md`), and that it never steals the `as` of a
//! `with` / `import` / pattern binding.

use zapc_syntax::ast::{BinOp, Expr, Type};
use zapc_syntax::parser::{parse_expr_fragment, parse_str};

#[track_caller]
fn expr(src: &str) -> Expr {
    let (e, errs) = parse_expr_fragment(src, 0);
    assert!(errs.is_empty(), "parse errors for {src:?}: {errs:?}");
    e
}

fn named(ty: &Type) -> &str {
    match ty {
        Type::Named { name, .. } => name.as_str(),
        _ => panic!("expected a named type, got {ty:?}"),
    }
}

#[test]
fn bare_cast_parses_to_a_cast_node() {
    let Expr::Cast {
        expr: inner, ty, ..
    } = expr("x as Circle")
    else {
        panic!("expected a Cast");
    };
    assert!(matches!(inner.as_ref(), Expr::Name(n, _) if n == "x"));
    assert_eq!(named(&ty), "Circle");
}

#[test]
fn cast_to_any_is_a_cast_node() {
    let Expr::Cast { ty, .. } = expr("v as Any") else {
        panic!("expected a Cast");
    };
    assert_eq!(named(&ty), "Any");
}

#[test]
fn cast_binds_tighter_than_binary_operators() {
    // `x as int + 1` is `(x as int) + 1`, not `x as (int + 1)`.
    let Expr::Binary {
        op: BinOp::Add,
        lhs,
        ..
    } = expr("x as int + 1")
    else {
        panic!("expected a top-level Add");
    };
    assert!(
        matches!(lhs.as_ref(), Expr::Cast { .. }),
        "the left operand of + is the cast",
    );
}

#[test]
fn cast_binds_looser_than_unary() {
    // `-x as int` is `(-x) as int`: the cast wraps the unary.
    let Expr::Cast { expr: inner, .. } = expr("-x as int") else {
        panic!("expected a Cast");
    };
    assert!(matches!(inner.as_ref(), Expr::Unary { .. }));
}

#[test]
fn cast_target_may_be_generic() {
    let Expr::Cast { ty, .. } = expr("a as list[int64]") else {
        panic!("expected a Cast");
    };
    let Type::Named { name, args, .. } = ty.as_ref() else {
        panic!("named type");
    };
    assert_eq!(name, "list");
    assert_eq!(args.len(), 1);
}

#[test]
fn chained_casts_nest_left_to_right() {
    // `x as Any as Circle` — box then downcast.
    let Expr::Cast {
        expr: inner, ty, ..
    } = expr("x as Any as Circle")
    else {
        panic!("expected a Cast");
    };
    assert_eq!(named(&ty), "Circle");
    assert!(matches!(inner.as_ref(), Expr::Cast { .. }));
}

// ---- the binding `as` is never stolen by the cast ------------------------

#[test]
fn with_alias_as_is_not_a_cast() {
    // `with f() as g:` must still bind the alias `g`, not parse `f() as g` as a
    // cast (which would make `g` a type and lose the alias).
    let (_m, perrs, lerrs) = parse_str("def main():\n    with f() as g:\n        pass\n");
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
}

#[test]
fn import_alias_as_is_not_a_cast() {
    let (_m, perrs, lerrs) = parse_str("import foo as bar\n");
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
}

#[test]
fn except_binding_as_is_not_a_cast() {
    let (_m, perrs, lerrs) = parse_str(
        "def main():\n    try:\n        pass\n    except TypeError as e:\n        pass\n",
    );
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
}

#[test]
fn a_cast_nested_inside_a_with_head_still_parses() {
    // Inside the `with` subject a parenthesized cast is fine; only the head's
    // own top-level `as` binds the alias.
    let (_m, perrs, lerrs) = parse_str("def main():\n    with (x as Any) as g:\n        pass\n");
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
}
