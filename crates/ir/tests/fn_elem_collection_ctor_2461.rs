//! #2461: a collection constructor whose element (or key/value) type is a
//! function type — `deque[fn(int64)]()`, `list[fn(int64)]()`,
//! `set[fn(int64)]()`, `dict[str, fn(int64)]()` — lowers like any other element
//! type, and an un-subscripted `deque()` takes a function element type from its
//! annotation. Before #2461 the expression-position element type (an
//! `Expr::TypeArg`, #1488) was rejected with `ZAP6001: not a valid collection
//! element type`, and `deque[fn(int64)] d = deque()` with `call to unknown
//! function 'deque'`. Host-only (parse + mono + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Module, Ty};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower(src: &str) -> (Module, Vec<String>) {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    (module, errs.into_iter().map(|e| e.message).collect())
}

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (m, errs) = lower(src);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    m
}

/// The IR types of `main`'s allocas, to see the declared local types.
fn main_local_tys(m: &Module) -> Vec<Ty> {
    let main = m.funcs.iter().find(|f| f.name == "main").expect("main");
    main.blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            zapc_ir_core::Inst::Alloca { pointee, .. } => Some(*pointee),
            _ => None,
        })
        .collect()
}

#[track_caller]
fn assert_has_local(m: &Module, pred: impl Fn(Ty) -> bool, what: &str) {
    let tys = main_local_tys(m);
    assert!(tys.iter().any(|t| pred(*t)), "no {what} local in {tys:?}");
}

#[test]
fn deque_of_fn_with_explicit_element_type() {
    let m =
        lower_ok("def main():\n    deque[fn(int64)] d = deque[fn(int64)]()\n    print(len(d))\n");
    assert_has_local(&m, |t| matches!(t, Ty::Deque(_)), "deque");
}

#[test]
fn deque_of_fn_from_the_annotation() {
    let m = lower_ok("def main():\n    deque[fn(int64)] d = deque()\n    print(len(d))\n");
    assert_has_local(&m, |t| matches!(t, Ty::Deque(_)), "deque");
}

#[test]
fn deque_of_fn_with_maxlen_and_initial_items() {
    lower_ok("def main():\n    deque[fn(int64)] d = deque(maxlen=3)\n    print(len(d))\n");
    lower_ok(
        "def show(int64 x):\n    print(x)\n\ndef main():\n    deque[fn(int64)] d = deque([show])\n    d.append(show)\n    for f in d:\n        f(1)\n",
    );
}

#[test]
fn deque_of_fn_with_a_return_type() {
    lower_ok("def main():\n    deque[fn() -> int64] d = deque[fn() -> int64]()\n    d.append(lambda: 7)\n    print(d.popleft()())\n");
}

#[test]
fn list_set_and_dict_of_fn_constructors() {
    lower_ok("def main():\n    list[fn(int64)] a = list[fn(int64)]()\n    print(len(a))\n");
    lower_ok(
        "def main():\n    dict[str, fn(int64)] d = dict[str, fn(int64)]()\n    print(len(d))\n",
    );
    lower_ok(
        "def main():\n    list[(fn(int64), str)] t = list[(fn(int64), str)]()\n    print(len(t))\n",
    );
}

#[test]
fn fn_element_naming_a_generic_struct_is_monomorphized() {
    // The element function type mentions a user generic; mono must request and
    // mangle `Box[int64]` inside the `fn(...)` element type.
    lower_ok(
        "struct Box[T]:\n    T v\n\ndef main():\n    deque[fn() -> Box[int64]] d = deque[fn() -> Box[int64]]()\n    d.append(lambda: Box[int64](v=1))\n    print(d.popleft()().v)\n",
    );
}

#[test]
fn fn_element_inside_a_generic_function_is_substituted() {
    lower_ok(
        "def make[T](T x) -> int64:\n    deque[fn(T)] d = deque[fn(T)]()\n    return len(d)\n\ndef main():\n    print(make(1))\n    print(make(\"s\"))\n",
    );
}

#[test]
fn plain_deque_constructors_are_unchanged() {
    lower_ok("def main():\n    deque[int64] q = deque[int64]()\n    deque[int64] r = deque()\n    deque[(int64, str)] t = deque[(int64, str)]()\n    print(len(q), len(r), len(t))\n");
}
