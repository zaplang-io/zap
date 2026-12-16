//! #2477: `tuple[A, B, ...]` with two or more type arguments lowers as the
//! fixed tuple `(A, B, ...)` — the same ZIR type as the parenthesized form —
//! instead of the variadic `tuple[A]` it silently collapsed to before. The
//! one-argument `tuple[T]` and `tuple[T, ...]` stay the variadic tuple.
//! Host-only (parse + mono + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Module, Ty};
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

fn param0(m: &Module, name: &str) -> Ty {
    m.funcs
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no function {name}"))
        .params[0]
}

#[test]
fn issue_repro_lowers() {
    lower_ok(
        "def f(tuple[str, int64] t) -> int64:\n    return t[1]\n\n\
         def main():\n    print(f((\"a\", 2)))\n    tuple[str, int64] u = (\"a\", 2)\n    print(u[1] + 1)\n",
    );
}

#[test]
fn multi_argument_form_is_the_paren_tuple_type() {
    let m = lower_ok(
        "def f(tuple[str, int64] t) -> int64:\n    return t[1]\n\n\
         def g((str, int64) t) -> int64:\n    return t[1]\n\n\
         def main():\n    print(f((\"a\", 2)) + g((\"b\", 3)))\n",
    );
    let f = param0(&m, "f");
    assert_eq!(f, param0(&m, "g"), "tuple[str, int64] must be (str, int64)");
    assert!(!matches!(f, Ty::VarTuple(_)), "{f:?}");
}

#[test]
fn one_argument_forms_stay_variadic() {
    let m = lower_ok(
        "def f(tuple[int64] t) -> int64:\n    return len(t)\n\n\
         def g(tuple[int64, ...] t) -> int64:\n    return len(t)\n\n\
         def main():\n    tuple[int64] a = tuple([1, 2])\n    print(f(a) + g(a))\n",
    );
    assert!(
        matches!(param0(&m, "f"), Ty::VarTuple(_)),
        "{:?}",
        param0(&m, "f")
    );
    assert_eq!(param0(&m, "f"), param0(&m, "g"));
}

#[test]
fn three_element_and_nested_forms_lower() {
    lower_ok(
        "def f(tuple[str, tuple[int64, bool], float64] t) -> float64:\n    return t[2]\n\n\
         def main():\n    print(f((\"a\", (1, True), 2.5)))\n",
    );
}
