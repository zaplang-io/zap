//! Parser shape of the `Any` type-switch arm `case T binding:` (#2158, ADR
//! `decisions/lang/2158-any-type-switch.md`).
//!
//! The two-identifier form (`Circle c`) is a `Pattern::Type`; it must never
//! collide with a bare capture (`Circle`), a struct/variant pattern
//! (`Circle(r)`), or an `as`-capture. `_` as the binding parses to
//! `binding: None`.

use zapc_syntax::ast::{Pattern, Stmt, Type};
use zapc_syntax::parser::parse_str;

/// Parse `src` (asserting it is clean) and return the arms of the single
/// `match` statement in `main`.
#[track_caller]
fn match_arms(src: &str) -> Vec<Pattern> {
    let (module, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors for {src:?}: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors for {src:?}: {perrs:?}");
    for item in &module.items {
        if let zapc_syntax::ast::Item::Function(f) = item {
            for st in &f.body.stmts {
                if let Stmt::Match { arms, .. } = st {
                    return arms.iter().map(|a| a.pattern.clone()).collect();
                }
            }
        }
    }
    panic!("no match statement found in {src:?}");
}

fn named(ty: &Type) -> &str {
    match ty {
        Type::Named { name, .. } => name.as_str(),
        _ => panic!("expected a named type, got {ty:?}"),
    }
}

const PRELUDE: &str = "struct Circle:\n    int64 r\n\n";

fn in_main(body: &str) -> String {
    format!("{PRELUDE}def main():\n    Any x = Any(Circle(1))\n{body}")
}

#[test]
fn type_pattern_with_binding_parses() {
    let arms = match_arms(&in_main(
        "    match x:\n        case Circle c:\n            pass\n",
    ));
    let Pattern::Type { ty, binding, .. } = &arms[0] else {
        panic!("expected a Type pattern, got {:?}", arms[0]);
    };
    assert_eq!(named(ty), "Circle");
    assert_eq!(binding.as_deref(), Some("c"));
}

#[test]
fn scalar_type_pattern_parses() {
    let arms = match_arms(&in_main(
        "    match x:\n        case int64 n:\n            pass\n",
    ));
    let Pattern::Type { ty, binding, .. } = &arms[0] else {
        panic!("expected a Type pattern, got {:?}", arms[0]);
    };
    assert_eq!(named(ty), "int64");
    assert_eq!(binding.as_deref(), Some("n"));
}

#[test]
fn underscore_binding_parses_to_none() {
    let arms = match_arms(&in_main(
        "    match x:\n        case str _:\n            pass\n",
    ));
    let Pattern::Type { ty, binding, .. } = &arms[0] else {
        panic!("expected a Type pattern, got {:?}", arms[0]);
    };
    assert_eq!(named(ty), "str");
    assert_eq!(*binding, None, "`_` binds nothing");
}

#[test]
fn type_switch_with_default_arm() {
    let arms = match_arms(&in_main(
        "    match x:\n        case Circle c:\n            pass\n        case _:\n            pass\n",
    ));
    assert!(matches!(arms[0], Pattern::Type { .. }));
    assert!(
        matches!(arms[1], Pattern::Wildcard(_)),
        "the trailing `case _:` is a wildcard, not a type pattern"
    );
}

#[test]
fn bare_name_is_still_a_capture_not_a_type_pattern() {
    // `case Circle:` (no second identifier) stays a Python capture binding a
    // variable named `Circle` — the new form needs two identifiers.
    let arms = match_arms(&in_main(
        "    match x:\n        case Circle:\n            pass\n",
    ));
    assert!(
        matches!(&arms[0], Pattern::Capture { name, .. } if name == "Circle"),
        "a bare name is a capture, got {:?}",
        arms[0]
    );
}

#[test]
fn struct_pattern_with_parens_is_still_a_struct_pattern() {
    // `case Circle(r):` stays a struct/variant pattern, not a type pattern.
    let arms = match_arms(&in_main(
        "    match x:\n        case Circle(r):\n            pass\n",
    ));
    assert!(
        matches!(&arms[0], Pattern::Struct { path, args: Some(_), .. } if path == &["Circle"]),
        "a parenthesized form is a struct pattern, got {:?}",
        arms[0]
    );
}

#[test]
fn as_capture_is_not_a_type_pattern() {
    // `case [a, b] as pair:` keeps the `as`-capture semantics (#603), unaffected
    // by the new two-identifier type pattern.
    let arms = match_arms(
        "def main():\n    Any x = Any([1, 2])\n    match x:\n        case [a, b] as pair:\n            pass\n",
    );
    assert!(
        matches!(&arms[0], Pattern::As { name, .. } if name == "pair"),
        "expected an As pattern, got {:?}",
        arms[0]
    );
}
