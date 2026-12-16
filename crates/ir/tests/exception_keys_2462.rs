//! #2462: an exception value is a `dict` key / `set` member, hashed and
//! compared by **identity** (Python: an exception defines no `__eq__` /
//! `__hash__`), the same rule `==` on two exception values already uses
//! (#2070). One shared synthesized key pair serves every exception class:
//! `$exc$hash` is the runtime's relocation-stable object identity
//! (`zap_object_id`, what `id()` returns) and `$exc$eq` is reference equality.
//! `e in <collection>` tests the value itself; only `e in "text"` reads the
//! exception as its message. Host-only (parse + mono + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Func, Inst, Module, Term};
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

fn func<'m>(m: &'m Module, name: &str) -> Option<&'m Func> {
    m.funcs.iter().find(|f| f.name == name)
}

fn calls(f: &Func, callee: &str) -> usize {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => func == callee,
            _ => false,
        })
        .count()
}

fn calls_prefix(f: &Func, prefix: &str) -> usize {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => func.starts_with(prefix),
            _ => false,
        })
        .count()
}

const DECLS: &str = "\
@exception
struct AppError:
    str message
    int64 code

";

#[test]
fn identity_key_pair_is_synthesized_once() {
    let m = lower_ok(&format!(
        "{DECLS}def main():\n    Exception e = ValueError(\"v\")\n    dict[Exception, int64] d = {{}}\n    d[e] = 1\n    set[Exception] s = set[Exception]()\n    s.add(e)\n    set[ValueError] vs = {{ValueError(\"a\")}}\n    dict[AppError, str] ad = {{}}\n    ad[AppError(\"m\", 1)] = \"x\"\n    print(len(d), len(s), len(vs), len(ad))\n"
    ));
    assert_eq!(m.funcs.iter().filter(|f| f.name == "$exc$hash").count(), 1);
    assert_eq!(m.funcs.iter().filter(|f| f.name == "$exc$eq").count(), 1);
}

#[test]
fn identity_hash_is_the_object_id() {
    let m = lower_ok("def main():\n    set[Exception] s = set[Exception]()\n    s.add(ValueError(\"v\"))\n    print(len(s))\n");
    let h = func(&m, "$exc$hash").expect("$exc$hash");
    assert_eq!(calls(h, "zap_object_id"), 1);
    assert!(matches!(h.blocks.last().unwrap().term, Term::Ret(Some(_))));
}

#[test]
fn identity_eq_is_a_pointer_compare_not_a_message_compare() {
    let m = lower_ok("def main():\n    set[Exception] s = set[Exception]()\n    s.add(ValueError(\"v\"))\n    print(len(s))\n");
    let eq = func(&m, "$exc$eq").expect("$exc$eq");
    assert_eq!(calls(eq, "zap_exception_message"), 0);
    assert_eq!(calls_prefix(eq, "zap_str"), 0);
    assert!(eq
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .any(|i| matches!(i, Inst::ICmp { .. })));
}

#[test]
fn membership_in_a_set_or_dict_tests_the_value() {
    let m = lower_ok("def main():\n    Exception e = ValueError(\"v\")\n    set[Exception] s = {e}\n    dict[Exception, int64] d = {e: 1}\n    print(e in s, e in d)\n");
    let main = func(&m, "main").unwrap();
    // The probes take the identity key functions, never the message.
    assert_eq!(calls(main, "zap_exception_message"), 0);
}

#[test]
fn membership_in_a_list_of_exceptions_lowers() {
    lower_ok("def main():\n    Exception e = ValueError(\"v\")\n    list[Exception] xs = [e]\n    print(e in xs)\n");
}

#[test]
fn membership_in_a_string_still_reads_the_message() {
    let m = lower_ok("def main():\n    Exception e = ValueError(\"v\")\n    print(e in \"v and more\")\n    print(\"v\" in e)\n");
    let main = func(&m, "main").unwrap();
    assert!(calls(main, "zap_exception_message") >= 2);
}

#[test]
fn dict_literal_and_subclass_values_as_keys() {
    lower_ok("def main():\n    ValueError a = ValueError(\"a\")\n    KeyError b = KeyError(\"b\")\n    dict[Exception, str] d = {a: \"a\", b: \"b\"}\n    print(len(d), d[a])\n");
}

#[test]
fn user_exception_class_values_as_keys() {
    lower_ok(&format!(
        "{DECLS}def main():\n    AppError a = AppError(\"m\", 1)\n    set[AppError] s = {{a}}\n    dict[Exception, int64] d = {{a: 1}}\n    print(a in s, d[a])\n"
    ));
}

#[test]
fn a_caught_exception_can_be_a_key() {
    lower_ok("def main():\n    set[Exception] seen = set[Exception]()\n    try:\n        raise ValueError(\"x\")\n    except ValueError as e:\n        seen.add(e)\n        print(e in seen)\n");
}

#[test]
fn subclass_value_reaches_every_base_keyed_operation() {
    // A `ValueError` value probes / stores / deletes in collections keyed by
    // its base class `Exception`, and appends to a `list[Exception]`.
    lower_ok("def main():\n    ValueError v = ValueError(\"v\")\n    dict[Exception, int64] d = {}\n    d[v] = 1\n    print(d[v], v in d, d.get(v))\n    set[Exception] s = set[Exception]()\n    s.add(v)\n    s.add(KeyError(\"k\"))\n    del d[v]\n    list[Exception] xs = []\n    xs.append(v)\n    print(len(d), len(s), len(xs), v in xs)\n");
}
