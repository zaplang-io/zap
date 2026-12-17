//! #2513 — a module-level global of tuple type crashed lowering with an index
//! out of bounds: the `@shareable` check of `lower_init_globals` indexed the
//! named-struct table with the tuple's interned sid. A tuple has no nominal
//! name, so it is never `@shareable` and stays race-instrumented.
//!
//! Host-only (no LLVM). The golden `concurrent_pr7_2068` (case
//! `tuple_global_2513`) runs the same shapes end to end.

use zapc_ir::{lower_module, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

#[test]
fn tuple_global_lowers() {
    let m = lower_ok("(int64, int64) g = (7, 7)\n\ndef main():\n    print(g)  # noqa\n");
    assert_eq!(m.globals.len(), 1);
    assert_eq!(m.globals[0].name, "g");
}

#[test]
fn const_tuple_global_lowers() {
    let m = lower_ok("const (int64, str) C = (1, \"a\")\n\ndef main():\n    print(C)\n");
    assert_eq!(m.globals.len(), 1);
}

#[test]
fn nested_and_optional_tuple_globals_lower() {
    let m = lower_ok(
        "((int64, int64), str) n = ((1, 2), \"x\")\nOptional[(int64, int64)] o = None\n\
         list[(int64, int64)] l = [(1, 2)]\n\ndef main():\n    print(n, o, l)  # noqa\n",
    );
    assert_eq!(m.globals.len(), 3);
}

#[test]
fn tuple_global_reassigned_in_function_lowers() {
    lower_ok(
        "(int64, int64) g = (7, 7)\n\ndef kt(int64 v) -> (int64, int64):\n    return (v, v)\n\n\
         def set_g(int64 v):\n    g = kt(v)  # noqa\n\ndef main():\n    set_g(1)\n    print(g)  # noqa\n",
    );
}

#[test]
fn tuple_global_initialized_from_call_lowers() {
    lower_ok(
        "def kt(int64 v) -> (int64, int64):\n    return (v, v)\n\n(int64, int64) g = kt(3)\n\n\
         def main():\n    print(g)  # noqa\n",
    );
}
