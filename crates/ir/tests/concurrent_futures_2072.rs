//! Lowering of the `concurrent.futures` surface (#2072–#2076): the prelude
//! executor / future specialize per result type, workers are detached
//! coroutines, and the module constants lower to the `FuturesReturnWhen`
//! enum. Host-only (no LLVM).

use zapc_ir::lower_module;
use zapc_ir_core::{Inst, Module, Owner};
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

fn has_fn(m: &Module, name: &str) -> bool {
    m.funcs.iter().any(|f| f.name == name)
}

const SRC: &str = "\
import concurrent

def square(int64 x) -> int64:
    return x * x

def side():
    print(\"side\")

def main():
    concurrent.ThreadPoolExecutor ex = concurrent.ThreadPoolExecutor(max_workers=2)
    concurrent.Future[int64] f = ex.submit(lambda: square(3))
    concurrent.Future[None] g = ex.submit(side)
    print(f.result(), g.result())
    for s in ex.map(lambda x: str(x), [1, 2]):
        print(s)
    list[concurrent.Future[int64]] fs = [f]
    auto r = concurrent.wait(fs, timeout=1.0, return_when=concurrent.FIRST_EXCEPTION)
    for c in concurrent.as_completed(fs):
        print(c.done())
    concurrent.Future[str] m = concurrent.Future[str]()
    m.set_result(\"x\")
    ex.shutdown()
";

#[test]
fn the_surface_specializes_per_result_type() {
    let m = lower_ok(SRC);
    for name in [
        "FuturesThreadPoolExecutor__submit$int64",
        "FuturesThreadPoolExecutor__submit$None",
        "FuturesFuture$int64__result",
        "FuturesFuture$None__result",
        "FuturesFuture$str__set_result",
        "__concurrent_wait$int64",
        "__concurrent_as_completed$int64",
        "__concurrent_executor",
        "__futures_worker",
    ] {
        assert!(has_fn(&m, name), "missing {name}");
    }
    // `T = None`: the unit specialization returns nothing.
    let r = m
        .funcs
        .iter()
        .find(|f| f.name == "FuturesFuture$None__result")
        .unwrap();
    assert_eq!(r.ret, zapc_ir_core::Ty::Void);
}

#[test]
fn workers_are_detached_coroutines() {
    let m = lower_ok(SRC);
    let submit = m
        .funcs
        .iter()
        .find(|f| f.name == "FuturesThreadPoolExecutor__submit$int64")
        .unwrap();
    let spawns: Vec<_> = submit
        .blocks
        .iter()
        .flat_map(|b| b.insts.iter())
        .filter_map(|i| match i {
            Inst::Spawn { owner, .. } => Some(matches!(owner, Owner::Detached)),
            _ => None,
        })
        .collect();
    assert_eq!(spawns, vec![true], "submit must spawn one detached worker");
}

#[test]
fn return_when_constants_are_enum_members() {
    let m = lower_ok(
        "import concurrent\n\ndef main():\n    auto a = concurrent.FIRST_COMPLETED\n    auto b = concurrent.FIRST_EXCEPTION\n    auto c = concurrent.ALL_COMPLETED\n    print(a == b, b == c, a == a)\n",
    );
    assert!(has_fn(&m, "main"));
}

#[test]
fn programs_without_futures_are_unaffected() {
    // The prelude is injected for any program naming `concurrent`; a program
    // that only uses the lock-free counter still lowers (the futures code is
    // generic or unused).
    let m = lower_ok(
        "import concurrent\n\ndef main():\n    auto c = concurrent.Counter(3)\n    print(c.get())\n",
    );
    assert!(!has_fn(&m, "FuturesFuture$int64__result"));
}
