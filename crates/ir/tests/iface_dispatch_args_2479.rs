//! #2479 (lowering side): a call through an interface value binds keyword
//! arguments by name and fills omitted defaults, like a direct method call.
//! Before, the dynamic dispatch passed the written arguments positionally:
//! `s.sh(1, b="B", a="A")` swapped `a` and `b` at run time, and an omitted
//! defaulted parameter emitted a call with too few arguments (an invalid LLVM
//! module). Host-only (parse + mono + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Func, Inst, Module, Value};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn func<'m>(m: &'m Module, name: &str) -> &'m Func {
    m.funcs.iter().find(|f| f.name == name).expect("function")
}

/// The argument lists of every interface dispatch in `f`.
fn iface_calls(f: &Func) -> Vec<Vec<Value>> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::IfaceCall { args, .. } | Inst::IfaceInvoke { args, .. } => Some(args.clone()),
            _ => None,
        })
        .collect()
}

/// The string constant a value was defined from, if any.
fn str_of(f: &Func, v: Value) -> Option<String> {
    f.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .find_map(|i| match i {
            Inst::StrConst { dest, bytes } if *dest == v => {
                Some(String::from_utf8_lossy(bytes).into_owned())
            }
            _ => None,
        })
}

const LIB: &str = "\
interface Sh:
    def sh(self, int64 n, str a = \"da\", str b = \"db\") -> str

struct S:
    int64 k

    def sh(self, int64 n, str a = \"da\", str b = \"db\") -> str:
        return f\"{n}:{a}:{b}\"
";

#[test]
fn keywords_bind_by_name_through_dispatch() {
    let m = lower_ok(&format!(
        "{LIB}\ndef via(Sh s) -> str:\n    return s.sh(1, b=\"B\", a=\"A\")\n\n\
         def main():\n    print(via(S(10)))\n"
    ));
    let f = func(&m, "via");
    let calls = iface_calls(f);
    assert_eq!(calls.len(), 1);
    let args = &calls[0];
    assert_eq!(args.len(), 3, "n, a, b");
    assert_eq!(str_of(f, args[1]).as_deref(), Some("A"));
    assert_eq!(str_of(f, args[2]).as_deref(), Some("B"));
}

#[test]
fn omitted_defaults_are_filled_through_dispatch() {
    let m = lower_ok(&format!(
        "{LIB}\ndef via(Sh s) -> str:\n    return s.sh(2) + s.sh(3, \"x\") + s.sh(4, b=\"y\")\n\n\
         def main():\n    print(via(S(10)))\n"
    ));
    let f = func(&m, "via");
    let calls = iface_calls(f);
    assert_eq!(calls.len(), 3);
    for args in &calls {
        assert_eq!(args.len(), 3, "every dispatch passes n, a, b: {calls:?}");
    }
    assert_eq!(str_of(f, calls[0][1]).as_deref(), Some("da"));
    assert_eq!(str_of(f, calls[0][2]).as_deref(), Some("db"));
    assert_eq!(str_of(f, calls[1][1]).as_deref(), Some("x"));
    assert_eq!(str_of(f, calls[1][2]).as_deref(), Some("db"));
    assert_eq!(str_of(f, calls[2][1]).as_deref(), Some("da"));
    assert_eq!(str_of(f, calls[2][2]).as_deref(), Some("y"));
}

#[test]
fn all_positional_dispatch_is_unchanged() {
    let m = lower_ok(&format!(
        "{LIB}\ndef via(Sh s) -> str:\n    return s.sh(1, \"p\", \"q\")\n\n\
         def main():\n    print(via(S(10)))\n"
    ));
    let f = func(&m, "via");
    let args = &iface_calls(f)[0];
    assert_eq!(str_of(f, args[1]).as_deref(), Some("p"));
    assert_eq!(str_of(f, args[2]).as_deref(), Some("q"));
}

#[test]
fn keyword_only_default_through_dispatch() {
    let m = lower_ok(
        "interface K:\n    def k(self, int64 n, *, str tag = \"t\") -> str\n\n\
         struct S:\n    int64 z\n\n    def k(self, int64 n, *, str tag = \"t\") -> str:\n        return tag\n\n\
         def via(K s) -> str:\n    return s.k(1) + s.k(2, tag=\"u\")\n\n\
         def main():\n    print(via(S(0)))\n",
    );
    let f = func(&m, "via");
    let calls = iface_calls(f);
    assert_eq!(calls.len(), 2);
    assert_eq!(str_of(f, calls[0][1]).as_deref(), Some("t"));
    assert_eq!(str_of(f, calls[1][1]).as_deref(), Some("u"));
}
