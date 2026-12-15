//! #2071: a generic function-typed parameter binds its type parameters from a
//! lambda body, and a callable that returns nothing binds `T` to the unit type
//! `None`.
//!
//! Before #2071 a `lambda` always inferred `Unknown`, so `call(lambda: 5)` with
//! `def call[T](fn() -> T f) -> T` could not bind `T` and the result stayed
//! untyped (a later mismatch such as `str s = call(lambda: 5)` slipped through);
//! and `fn()` never matched `fn() -> T`. Host-only sema checks (no LLVM).

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_error(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}"
    );
}

const PRELUDE: &str = "\
def call[T](fn() -> T f) -> T:
    return f()

def apply[T, U](fn(T) -> U f, T x) -> U:
    return f(x)

def square(int64 x) -> int64:
    return x * x

def side():
    print(\"side\")

def nothing() -> None:
    return None

struct Runner:
    int64 v

    def run[T](self, fn() -> T f) -> T:
        return f()

    def say(self):
        print(self.v)

";

fn prog(body: &str) -> String {
    format!("{PRELUDE}def main():\n{body}")
}

// --- T inferred from a lambda body (free functions) --------------------------

#[test]
fn lambda_body_binds_t_for_each_scalar_kind() {
    for (lam, ty) in [
        ("lambda: square(7)", "int64"),
        ("lambda: 5", "int64"),
        ("lambda: 2.5", "float64"),
        ("lambda: True", "bool"),
        ("lambda: \"s\"", "str"),
    ] {
        assert_ok(&prog(&format!("    {ty} r = call({lam})\n    print(r)\n")));
        assert_ok(&prog(&format!(
            "    auto r = call({lam})\n    {ty} k = r\n"
        )));
    }
}

#[test]
fn lambda_body_result_is_checked_against_the_binding() {
    assert_error(
        &prog("    str s = call(lambda: 5)\n"),
        "ZAP4001",
        "int64 to str",
    );
    assert_error(
        &prog("    int64 k = call(lambda: \"x\")\n"),
        "ZAP4001",
        "str to int64",
    );
    assert_error(
        &prog("    auto r = call(lambda: square(2))\n    str s = r\n"),
        "ZAP4001",
        "int64 to str",
    );
}

#[test]
fn lambda_captures_a_local() {
    assert_ok(&prog(
        "    int64 n = 7\n    int64 r = call(lambda: n)\n    int64 q = call(lambda: square(n))\n",
    ));
    assert_error(
        &prog("    int64 n = 7\n    str s = call(lambda: n)\n"),
        "ZAP4001",
        "int64 to str",
    );
}

#[test]
fn nested_generic_calls_in_a_lambda_body() {
    assert_ok(&prog("    int64 r = call(lambda: call(lambda: 9))\n"));
    assert_error(
        &prog("    str s = call(lambda: call(lambda: 9))\n"),
        "ZAP4001",
        "int64 to str",
    );
}

#[test]
fn lambda_parameter_typed_from_another_argument() {
    assert_ok(&prog("    int64 r = apply(lambda x: x * 2, 21)\n"));
    assert_ok(&prog("    str r = apply(lambda x: str(x), 3)\n"));
    assert_ok(&prog("    int64 r = apply(lambda s: len(s), \"abcd\")\n"));
    assert_error(
        &prog("    int64 r = apply(lambda x: str(x), 3)\n"),
        "ZAP4001",
        "str to int64",
    );
    // A keyword argument works the same way.
    assert_ok(&prog("    int64 r = apply(x=4, f=lambda v: v + 1)\n"));
}

#[test]
fn lambda_parameter_used_with_wrong_type_is_reported() {
    // `x` is typed `int64` from the other argument, so a `str` method on it is
    // a real error once the lambda body is checked.
    let errs = sema_errors(&prog("    auto r = apply(lambda x: x.upper(), 3)\n"));
    assert!(!errs.is_empty(), "expected an error for int64.upper()");
}

#[test]
fn annotated_and_explicit_forms_still_work() {
    assert_ok(&prog("    int64 r = call(lambda: square(7))\n"));
    assert_ok(&prog("    auto r = call[int64](lambda: square(7))\n"));
    assert_ok(&prog("    int64 r = call(square2)\n").replace(
        "def main():",
        "def square2() -> int64:\n    return 4\n\ndef main():",
    ));
    assert_ok(&prog(
        "    fn() -> int64 g = lambda: 5\n    int64 r = call(g)\n",
    ));
}

// --- T = None (unit) ----------------------------------------------------------

#[test]
fn void_function_binds_t_to_none() {
    assert_ok(&prog("    call(side)\n"));
    assert_ok(&prog("    None u = call(side)\n    print(u)\n"));
    assert_ok(&prog("    auto u = call(side)\n    None k = u\n"));
    assert_ok(&prog("    None u = call(nothing)\n"));
    assert_error(
        &prog("    int64 t = call(side)\n"),
        "ZAP4001",
        "None to int64",
    );
}

#[test]
fn void_lambda_binds_t_to_none() {
    assert_ok(&prog("    None u = call(lambda: side())\n"));
    assert_ok(&prog("    None u = call(lambda: print(\"x\"))\n"));
    assert_error(
        &prog("    str s = call(lambda: side())\n"),
        "ZAP4001",
        "None to str",
    );
}

#[test]
fn generic_methods_infer_from_lambdas_and_void_functions() {
    assert_ok(&prog(
        "    Runner r = Runner(v=1)\n    int64 a = r.run(lambda: square(3))\n    None b = r.run(side)\n    None c = r.run(lambda: r.say())\n",
    ));
    assert_error(
        &prog("    Runner r = Runner(v=1)\n    str a = r.run(lambda: square(3))\n"),
        "ZAP4001",
        "int64 to str",
    );
    assert_error(
        &prog("    Runner r = Runner(v=1)\n    int64 b = r.run(side)\n"),
        "ZAP4001",
        "None to int64",
    );
}

// --- the `None` type itself ----------------------------------------------------

#[test]
fn none_is_a_type() {
    assert_ok(&prog("    None x = None\n    print(x)\n"));
    assert_ok(&prog(
        "    None x = nothing()\n    print(f\"{x}\")\n    print(str(x))\n",
    ));
    assert_ok(&prog(
        "    list[None] xs = [None, nothing()]\n    print(xs)\n",
    ));
    assert_ok(&prog(
        "    dict[str, None] d = {\"k\": None}\n    print(d)\n",
    ));
    assert_ok(&prog(
        "    fn() -> None h = side\n    fn() g = h\n    g()\n",
    ));
    assert_error(&prog("    None x = 5\n"), "ZAP4001", "to None");
    assert_error(&prog("    None x = \"s\"\n"), "ZAP4001", "to None");
}

#[test]
fn arrow_none_is_the_same_as_no_annotation() {
    assert_ok(
        "def f() -> None:\n    print(1)\n\ndef g() -> None:\n    return\n\ndef h() -> None:\n    return None\n\ndef main():\n    f()\n    g()\n    h()\n",
    );
}

#[test]
fn void_call_used_as_a_value_is_none_and_renders() {
    assert_ok(&prog(
        "    auto v = side()\n    print(v)\n    print(str(side()))\n",
    ));
}
