//! #2601 / #2615 / #2617 (lowering half): the argument forms sema now admits
//! all lower.
//!
//! - `dict.get(k, default)` lowers its default exactly as `setdefault` does:
//!   a bare `None` builds the `Optional[V]` empty case, a bare payload is
//!   wrapped in `Some`, an int widens into a float value, and a lambda is
//!   typed by the `fn` value type (#2601). Before, a `None` default failed
//!   with "not supported by codegen yet" and a lambda could not be typed.
//! - `list.count / index / remove` (and the deque forms) probe a
//!   `list[Optional[T]]` with `None` or a bare payload (#2615).
//! - `list[tuple[A, B]]()` builds a list of the fixed tuple `(A, B)`, not
//!   the variadic `tuple[A]` (#2618).
//!
//! Host-only (parse + lower, no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{CastKind, Func, Inst, Module};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors for {src:?}: {errs:?}");
    module
}

fn main_fn(m: &Module) -> &Func {
    m.funcs.iter().find(|f| f.name == "main").expect("main")
}

fn insts(f: &Func) -> impl Iterator<Item = &Inst> {
    f.blocks.iter().flat_map(|b| b.insts.iter())
}

fn int_to_float(f: &Func) -> usize {
    insts(f)
        .filter(|i| {
            matches!(
                i,
                Inst::Cast {
                    kind: CastKind::SIToFP,
                    ..
                }
            )
        })
        .count()
}

const FNS: &str = "def inc(int64 x) -> int64:
    return x + 1

";

#[test]
fn get_default_none_into_an_optional_value_lowers() {
    lower_ok(
        "def main():
    dict[str, Optional[int64]] o = {}
    auto v = o.get(\"k\", None)
    print(v)
",
    );
}

#[test]
fn get_default_payload_into_an_optional_value_lowers() {
    lower_ok(
        "def main():
    dict[str, Optional[int64]] o = {}
    int64 n = 3
    auto a = o.get(\"k\", 1)
    auto b = o.get(\"k\", n)
    print(a)
    print(b)
",
    );
}

#[test]
fn get_default_none_and_payload_into_an_optional_str_value_lower() {
    lower_ok(
        "def main():
    dict[str, Optional[str]] o = {}
    auto a = o.get(\"k\", None)
    auto b = o.get(\"k\", \"d\")
    print(a)
    print(b)
",
    );
}

#[test]
fn get_default_int_into_a_float_value_widens() {
    let m = lower_ok(
        "def main():
    dict[str, float64] d = {}
    int64 n = 3
    auto a = d.get(\"k\", 1)
    auto b = d.get(\"k\", n)
    print(a + b)
",
    );
    assert!(
        int_to_float(main_fn(&m)) >= 1,
        "the int default is not widened"
    );
}

#[test]
fn get_default_callable_and_lambda_lower() {
    lower_ok(&format!(
        "{FNS}def main():
    dict[str, fn(int64) -> int64] d = {{}}
    int64 k = 2
    auto f = d.get(\"k\", inc)
    auto g = d.get(\"k\", lambda x: x * k)
    print(f(1) + g(1))
    dict[str, Optional[fn(int64) -> int64]] o = {{}}
    auto h = o.get(\"k\", inc)
    auto i = o.get(\"k\", None)
"
    ));
}

#[test]
fn get_default_rejects_a_mismatched_callable_at_the_default_without_sema() {
    // Lowered without sema, the lowering backstop names the default.
    let src = "def fneg(float64 x) -> float64:
    return 0.0 - x

def main():
    dict[str, fn(int64) -> int64] d = {}
    auto f = d.get(\"k\", fneg)
";
    let (ast, _, _) = parse_str(src);
    let (_, errs) = lower_module(&ast);
    assert_eq!(errs.len(), 1, "{errs:?}");
    let span = errs[0].span.expect("located");
    assert_eq!(&src[span.start as usize..span.end as usize], "fneg");
}

#[test]
fn list_probes_of_an_optional_list_lower() {
    lower_ok(
        "def main():
    list[Optional[int64]] l = [1, None]
    int64 n = 1
    print(l.count(None))
    print(l.count(1))
    print(l.count(n))
    print(l.index(None))
    print(l.index(1))
    l.remove(None)
    l.remove(n)
    print(len(l))
",
    );
}

#[test]
fn deque_probes_of_an_optional_deque_lower() {
    lower_ok(
        "def main():
    auto q = deque[Optional[int64]]()
    q.append(None)
    q.append(2)
    print(q.count(None))
    print(q.count(2))
    print(q.index(None))
    q.remove(None)
    q.remove(2)
    print(len(q))
",
    );
}

#[test]
fn list_probes_of_an_optional_str_list_lower() {
    lower_ok(
        "def main():
    list[Optional[str]] l = [\"a\", None]
    print(l.count(None))
    print(l.index(\"a\"))
    l.remove(None)
",
    );
}

#[test]
fn scalar_list_probes_are_unchanged() {
    lower_ok(
        "def main():
    list[int64] l = [1, 2, 2]
    print(l.count(2))
    print(l.index(2))
    l.remove(1)
    list[float64] f = [1.0, 2.0]
    print(f.count(1))
    print(f.index(2))
    list[str] s = [\"a\"]
    print(s.count(\"a\"))
",
    );
}

#[test]
fn constructor_tuple_of_two_is_the_fixed_tuple() {
    lower_ok(
        "def main():
    auto l = list[tuple[str, int64]]()
    l.append((\"a\", 1))
    print(l[0][1])
    auto s = set[tuple[str, int64]]()
    s.add((\"a\", 1))
    print(len(s))
    auto d = dict[str, tuple[int64, int64]]()
    d[\"k\"] = (1, 2)
    print(d[\"k\"][1])
",
    );
}

#[test]
fn a_function_key_is_refused_by_lowering_without_sema() {
    // #2635: `set[fn]` / `dict[fn, V]` hashed the closure record as a `str`
    // (a run-time SIGSEGV). Sema rejects the type; lowering refuses the key
    // kind as a backstop instead of taking the `str` key path.
    for body in [
        "    auto s = set[fn(int64) -> int64]()\n    s.add(inc)",
        "    dict[fn(int64) -> int64, int64] d = {}\n    d[inc] = 1",
        "    auto d = dict[fn(int64) -> int64, int64]()\n    print(inc in d)",
    ] {
        let src = format!("{FNS}def main():\n{body}\n");
        let (ast, perrs, lerrs) = parse_str(&src);
        assert!(perrs.is_empty() && lerrs.is_empty());
        let (_, errs) = lower_module(&ast);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("a function value is not hashable")),
            "{body:?}: {errs:?}"
        );
    }
}
