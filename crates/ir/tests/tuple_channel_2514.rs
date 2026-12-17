//! #2514 — `channel[(A, B)]` passed sema, then failed in lowering with an
//! unlocated ZAP6001 ("channels of tuple elements are not supported yet"). A
//! tuple element interns as `Elem::Struct(tuple_sid)` like a value struct; the
//! send boxes it onto the heap (#2508), so the word outlives the sender frame.
//!
//! Host-only (no LLVM). The golden `concurrent_pr7_2068` (case
//! `tuple_channel_2514`) proves send / receive / `select` end to end.

use zapc_ir::{lower_module, Inst, Module, Ty};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn calls(m: &Module, fname: &str) -> Vec<String> {
    let f = m.funcs.iter().find(|f| f.name == fname).expect("fn");
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|i| match i {
            Inst::Call { func, .. } | Inst::Invoke { func, .. } => Some(func.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn tuple_channel_send_and_receive_lower() {
    let m = lower_ok(
        "def main():\n    auto ch = channel[(int64, str)](2)\n    ch <- (1, \"a\")\n    \
         (int64, str) p = <-ch\n    print(p, p[1])\n",
    );
    let c = calls(&m, "main");
    assert!(c.iter().any(|f| f == "zap_chan_send_ptr"), "{c:?}");
    assert!(c.iter().any(|f| f.starts_with("zap_chan_recv")), "{c:?}");
}

#[test]
fn unbuffered_tuple_channel_from_coroutine_lowers() {
    lower_ok(
        "def kt(int64 v) -> (int64, int64):\n    return (v, v)\n\n\
         def w(channel[(int64, int64)] ch, int64 v):\n    ch <- kt(v)\n\n\
         def main():\n    auto ch = channel[(int64, int64)]()\n    spawn w(ch, 1)\n    \
         print(<-ch)\n",
    );
}

#[test]
fn tuple_channel_select_receive_lowers() {
    lower_ok(
        "def main():\n    auto ch = channel[(int64, int64)](1)\n    ch <- (1, 2)\n    \
         select:\n        case p = <-ch:\n            print(p[0] + p[1])\n",
    );
}

#[test]
fn nested_tuple_channel_lowers() {
    lower_ok(
        "def main():\n    auto ch = channel[((int64, int64), str)](1)\n    \
         ch <- ((1, 2), \"x\")\n    print(<-ch)\n",
    );
}

#[test]
fn tuple_channel_send_of_call_result_is_boxed() {
    let m = lower_ok(
        "def kt(int64 v) -> (int64, int64):\n    return (v, v)\n\n\
         def f():\n    auto ch = channel[(int64, int64)](1)\n    ch <- kt(1)\n\n\
         def main():\n    f()\n",
    );
    let sid = m
        .structs
        .iter()
        .position(|s| !s.is_value && s.inline && s.fields == vec![Ty::I64, Ty::I64])
        .unwrap() as u32;
    let f = m.funcs.iter().find(|f| f.name == "f").unwrap();
    let n = f
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i, Inst::StructNew { sid: s, .. } if *s == sid))
        .count();
    assert_eq!(n, 1, "the sent call result is a heap copy");
}
