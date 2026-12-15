//! #2071 lowering: generic type arguments inferred from lambda bodies, `T`
//! bound to the unit type `None` from a callable that returns nothing, and the
//! `None` type lowered as a value. Host-only (parse + mono + lower, no LLVM).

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

#[track_caller]
fn func<'m>(m: &'m Module, name: &str) -> &'m zapc_ir_core::Func {
    m.funcs.iter().find(|f| f.name == name).unwrap_or_else(|| {
        let names: Vec<&str> = m.funcs.iter().map(|f| f.name.as_str()).collect();
        panic!("no function {name}; have {names:?}")
    })
}

const LIB: &str = "\
def call[T](fn() -> T f) -> T:
    return f()

def apply[T, U](fn(T) -> U f, T x) -> U:
    return f(x)

def twice[T](fn() -> T f) -> list[T]:
    return [f(), f()]

def square(int64 x) -> int64:
    return x * x

def side():
    print(\"side\")

struct Runner:
    int64 v

    def run[T](self, fn() -> T f) -> T:
        return f()

    def say(self):
        print(self.v)

";

fn prog(body: &str) -> String {
    format!("{LIB}def main():\n{body}")
}

#[test]
fn lambda_body_selects_the_specialization() {
    let m = lower_ok(&prog(
        "    int64 n = 7\n    auto a = call(lambda: square(n))\n    auto b = call(lambda: 2.5)\n    auto c = call(lambda: \"s\")\n    auto d = call(lambda: True)\n    print(a, b, c, d)\n",
    ));
    assert_eq!(func(&m, "call$int64").ret, Ty::I64);
    assert_eq!(func(&m, "call$float64").ret, Ty::F64);
    assert_eq!(func(&m, "call$str").ret, Ty::Ptr);
    assert_eq!(func(&m, "call$bool").ret, Ty::I1);
}

#[test]
fn second_type_parameter_from_lambda_after_first_from_argument() {
    let m = lower_ok(&prog(
        "    auto a = apply(lambda x: x * 2, 21)\n    auto b = apply(lambda x: str(x), 3)\n    auto c = apply(lambda s: len(s), \"ab\")\n    print(a, b, c)\n",
    ));
    assert_eq!(func(&m, "apply$int64$int64").ret, Ty::I64);
    assert_eq!(func(&m, "apply$int64$str").ret, Ty::Ptr);
    assert_eq!(func(&m, "apply$str$int64").ret, Ty::I64);
}

#[test]
fn nested_lambdas_infer() {
    let m = lower_ok(&prog(
        "    auto a = call(lambda: call(lambda: 9))\n    print(a)\n",
    ));
    assert_eq!(func(&m, "call$int64").ret, Ty::I64);
}

#[test]
fn void_function_and_void_lambda_bind_none() {
    let m = lower_ok(&prog(
        "    auto a = call(side)\n    auto b = call(lambda: side())\n    auto c = call(lambda: print(1))\n    print(a, b, c)\n",
    ));
    // `-> T` with `T = None` is a function that returns nothing.
    assert_eq!(func(&m, "call$None").ret, Ty::Void);
}

#[test]
fn unit_specialization_returns_no_value() {
    // `return f()` in the `T = None` specialization must not return a value
    // from a void function (an invalid `ret` in codegen).
    let m = lower_ok(&prog("    call(side)\n"));
    let f = func(&m, "call$None");
    for b in &f.blocks {
        if let zapc_ir_core::Term::Ret(v) = &b.term {
            assert!(
                v.is_none(),
                "void unit specialization returns a value: {b:?}"
            );
        }
    }
}

#[test]
fn unit_elements_are_stored_as_values() {
    let m = lower_ok(&prog("    list[None] xs = twice(side)\n    print(xs)\n"));
    assert!(m.funcs.iter().any(|f| f.name == "twice$None"));
}

#[test]
fn generic_method_from_lambda_and_void_function() {
    let m = lower_ok(&prog(
        "    Runner r = Runner(v=1)\n    auto a = r.run(lambda: square(3))\n    auto b = r.run(side)\n    auto c = r.run(lambda: r.say())\n    print(a, b, c)\n",
    ));
    assert_eq!(func(&m, "Runner__run$int64").ret, Ty::I64);
    assert_eq!(func(&m, "Runner__run$None").ret, Ty::Void);
}

#[test]
fn arrow_none_and_fn_none_lower_as_void() {
    let m = lower_ok(
        "def f() -> None:\n    return None\n\ndef take(fn() -> None g):\n    g()\n\ndef plain():\n    pass\n\ndef main():\n    f()\n    take(plain)\n    fn() h = plain\n    take(h)\n",
    );
    assert_eq!(func(&m, "f").ret, Ty::Void);
    for b in &func(&m, "f").blocks {
        if let zapc_ir_core::Term::Ret(v) = &b.term {
            assert!(v.is_none());
        }
    }
    // `fn() -> None` and `fn()` are one signature.
    let sigs: Vec<_> = m.fn_sigs.iter().filter(|s| s.params.is_empty()).collect();
    assert_eq!(
        sigs.len(),
        1,
        "fn() and fn() -> None interned twice: {sigs:?}"
    );
}

#[test]
fn none_values_render_as_none() {
    let m = lower_ok(&prog(
        "    None x = None\n    print(x)\n    print(f\"{x}\")\n    print(str(x))\n    auto v = side()\n    print(v)\n",
    ));
    let main = func(&m, "main");
    let text = format!("{main:?}");
    assert!(
        text.matches("\"None\"").count() >= 4 || text.matches("[78, 111, 110, 101]").count() >= 4,
        "expected the None rendering for every print: {text}"
    );
}

#[test]
fn uninferable_lambda_still_reports() {
    // A lambda whose parameter type is unknown cannot type its body, so `U`
    // stays unbound and lowering asks for an explicit type argument.
    let (ast, perrs, _) = parse_str(
        "def mk[T, U](fn(T) -> U f) -> U:\n    return f(1)\n\ndef main():\n    auto r = mk(lambda x: x)\n    print(r)\n",
    );
    assert!(perrs.is_empty());
    let (_m, errs) = lower_module(&ast);
    let joined = format!("{errs:?}");
    assert!(
        joined.contains("cannot infer type argument"),
        "expected an inference error, got {joined}"
    );
}
