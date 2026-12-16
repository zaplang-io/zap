//! #2070 lowering: exception values are the runtime exception object. A
//! handler binding holds the caught object (not just its message), `raise e`
//! re-raises that same object, a constructor in value position builds an
//! object without raising, and an exception value read as text is its message.
//! Host-only (no LLVM).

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

fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs.iter().find(|f| f.name == name).expect("function")
}

fn calls(f: &Func, callee: &str) -> usize {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter(|i| match i {
            Inst::Call { func, .. } => func == callee,
            Inst::Invoke { func, .. } => func == callee,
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
fn constructor_in_value_position_builds_without_raising() {
    let m = lower_ok(&format!(
        "{DECLS}def main():\n    Exception e = ValueError(\"x\")\n    AppError a = AppError(\"a\", 1)\n    print(e, a)\n"
    ));
    let main = func(&m, "main");
    assert_eq!(calls(main, "zap_exception_new"), 2);
    assert_eq!(calls(main, "zap_exception_set_payload"), 1);
    assert_eq!(calls(main, "zap_raise"), 0);
}

#[test]
fn exception_value_types_are_opaque_layouts() {
    let m = lower_ok(&format!(
        "{DECLS}def main():\n    Exception e = ValueError(\"x\")\n    list[ValueError] vs = [ValueError(\"y\")]\n    print(e, vs)\n"
    ));
    let views: Vec<_> = m
        .structs
        .iter()
        .filter(|s| s.name.starts_with("$exc:"))
        .collect();
    assert!(!views.is_empty());
    for v in views {
        assert!(v.fields.is_empty(), "{v:?}");
        assert!(!v.inline && !v.is_value, "{v:?}");
    }
}

#[test]
fn raise_of_a_stored_value_reraises_the_same_object() {
    let m = lower_ok(
        "def main():\n    Exception saved = Exception(\"none\")\n    try:\n        raise ValueError(\"bad\")\n    except Exception as e:\n        saved = e\n    raise saved\n",
    );
    let main = func(&m, "main");
    // Two raises: the original ValueError and the stored object. Neither goes
    // through the str `zap_panic` path that would re-wrap it as `Exception`.
    assert!(calls(main, "zap_raise") >= 2);
    assert_eq!(calls(main, "zap_panic"), 0);
}

#[test]
fn reraise_of_a_binding_keeps_the_object() {
    let m = lower_ok(
        "def main():\n    try:\n        raise KeyError(\"k\")\n    except Exception as e:\n        raise e\n",
    );
    let main = func(&m, "main");
    assert_eq!(calls(main, "zap_panic"), 0);
    assert!(calls(main, "zap_raise") >= 2);
}

#[test]
fn binding_used_as_text_reads_the_message() {
    let m = lower_ok(
        "def main():\n    try:\n        raise ValueError(\"bad\")\n    except Exception as e:\n        str s = e\n        print(\"ba\" in e, e.startswith(\"b\"), len(e), e == \"bad\", \"m: \" + e, s)\n",
    );
    let main = func(&m, "main");
    assert!(calls(main, "zap_exception_message") >= 6);
}

#[test]
fn exception_value_through_a_channel_is_not_stringified() {
    let m = lower_ok(
        "def send(channel[Exception] c, Exception e):\n    c <- e\n\ndef main():\n    channel[Exception] ch = channel[Exception](1)\n    send(ch, ValueError(\"x\"))\n    Exception got = <-ch\n    raise got\n",
    );
    assert_eq!(calls(func(&m, "send"), "zap_exception_message"), 0);
    assert_eq!(calls(func(&m, "main"), "zap_raise"), 1);
}

#[test]
fn payload_fields_and_methods_on_exception_values() {
    let m = lower_ok(&format!(
        "{DECLS}def bump(AppError a) -> int64:\n    a.code += 1\n    return a.code\n\ndef main():\n    print(bump(AppError(\"a\", 1)))\n"
    ));
    assert!(calls(func(&m, "bump"), "zap_exception_payload") >= 2);
}

#[test]
fn isinstance_on_exception_values_is_a_runtime_test() {
    let m = lower_ok(&format!(
        "{DECLS}def main():\n    Exception e = AppError(\"a\", 1)\n    print(isinstance(e, AppError), isinstance(e, ValueError))\n"
    ));
    assert_eq!(calls(func(&m, "main"), "zap_exception_is_a"), 2);
}

#[test]
fn exception_values_are_truthy_and_compare_by_identity() {
    let m = lower_ok(
        "def main():\n    Exception e = ValueError(\"x\")\n    Exception f = e\n    if e:\n        print(e == f, e is f, e != f)\n",
    );
    assert_eq!(calls(func(&m, "main"), "zap_exception_message"), 0);
}

#[test]
fn exception_value_as_a_dict_key_lowers() {
    // The #2070 boundary is lifted by #2462: an exception value is a dict key,
    // hashed and compared by identity (see `exception_keys_2462.rs`).
    let m = lower_ok(
        "def main():\n    Exception e = ValueError(\"v\")\n    dict[Exception, int64] d = {}\n    d[e] = 1\n    print(d[e])\n",
    );
    assert!(m.funcs.iter().any(|f| f.name == "$exc$hash"));
}

#[test]
fn cause_may_be_an_exception_value() {
    let m = lower_ok(
        "def main():\n    Exception c = KeyError(\"k\")\n    raise ValueError(\"v\") from c\n",
    );
    let main = func(&m, "main");
    assert_eq!(calls(main, "zap_exception_set_cause"), 1);
    let _ = Term::Unreachable;
}
