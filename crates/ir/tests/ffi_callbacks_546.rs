//! C FFI callbacks — lowering (ZIR) shape (FFI-6 / #546, `docs/design/c-ffi.md`
//! §6).
//!
//! The crux this file PINS (host, no LLVM): a bare top-level `def` coerced to a
//! `cfn` lowers to the ADDRESS of a synthesized C-ABI reverse-boundary trampoline
//! `<f>$cfn` — NOT a closure record (`ClosureMake`) and NOT the fn's own symbol.
//! The trampoline brackets the user call with `zap_ffi_cb_enter` (first) and
//! `zap_ffi_cb_leave` (before every return), calls the user `def` on an exception
//! edge (an uncaught raise lands at `zap_ffi_cb_abort`, never unwinding into C),
//! and an `extern "c"` function used as a `cfn` takes its raw symbol with NO
//! trampoline. `ffi.from_handle(ud)` lowers to `zap_ffi_deref`. The runtime half
//! (a C-spawned thread registers/unregisters around the callback, under both
//! collectors + ASan) is the `tests/golden/ffi_cb*` goldens on CI.

use zapc_ir::{lower_module, Inst, Module};
use zapc_syntax::parser::parse_str;

fn lower_ok(src: &str) -> Module {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    module
}

fn func<'a>(m: &'a Module, name: &str) -> Option<&'a zapc_ir::Func> {
    m.funcs.iter().find(|f| f.name == name)
}

/// Every `Call`/`Invoke`/`FuncAddr` target in a function, in block-then-inst order.
fn call_seq(m: &Module, name: &str) -> Vec<String> {
    let f = func(m, name).unwrap_or_else(|| panic!("function {name} not found"));
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                Inst::Call { func, .. } | Inst::Invoke { func, .. } => out.push(func.clone()),
                Inst::FuncAddr { func, .. } => out.push(format!("&{func}")),
                _ => {}
            }
        }
    }
    out
}

fn has_funcaddr(m: &Module, caller: &str, target: &str) -> bool {
    call_seq(m, caller)
        .iter()
        .any(|s| s == &format!("&{target}"))
}

fn has_invoke(m: &Module, caller: &str, target: &str) -> bool {
    let f = func(m, caller).unwrap();
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i, Inst::Invoke { func, .. } if func == target))
}

fn has_landing_pad(m: &Module, caller: &str) -> bool {
    let f = func(m, caller).unwrap();
    f.blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i, Inst::LandingPad { .. }))
}

const EXTERN: &str = "\
extern \"c\":\n\
\x20   def set_cb(cfn[(c_int) -> c_int] cb) -> cvoid\n\
\x20   def install(cfn[(c_int, cptr[cvoid]) -> c_int] cb, cptr[cvoid] ud) -> cvoid\n\
\x20   def c_cb(c_int n) -> c_int\n";

#[test]
fn bare_def_cfn_arg_lowers_to_a_trampoline_address_not_a_closure() {
    let m = lower_ok(&format!(
        "{EXTERN}def on_tick(c_int n) -> c_int:\n    return n + 1\n\
         def main():\n    set_cb(on_tick)\n"
    ));
    // main hands C the trampoline's ADDRESS, then makes the extern call.
    assert!(
        has_funcaddr(&m, "main", "on_tick$cfn"),
        "main should take the address of the `on_tick$cfn` trampoline; got {:?}",
        call_seq(&m, "main")
    );
    // It is NOT a closure record and NOT the raw fn symbol address.
    let main_f = func(&m, "main").unwrap();
    assert!(
        !main_f
            .blocks
            .iter()
            .flat_map(|b| &b.insts)
            .any(|i| matches!(i, Inst::ClosureMake { .. })),
        "a cfn coercion must not build a closure record"
    );
    assert!(
        !has_funcaddr(&m, "main", "on_tick"),
        "the raw `def` symbol address is never handed to C — only the trampoline's"
    );
}

#[test]
fn the_trampoline_brackets_the_user_call_with_the_reverse_boundary() {
    let m = lower_ok(&format!(
        "{EXTERN}def on_tick(c_int n) -> c_int:\n    return n + 1\n\
         def main():\n    set_cb(on_tick)\n"
    ));
    let seq = call_seq(&m, "on_tick$cfn");
    // cb_enter is first; the user call and cb_leave follow.
    assert_eq!(
        seq.first().map(String::as_str),
        Some("zap_ffi_cb_enter"),
        "the trampoline must enter the GC world first; got {seq:?}"
    );
    assert!(
        seq.iter().any(|s| s == "zap_ffi_cb_leave"),
        "the trampoline must leave the GC world before returning; got {seq:?}"
    );
    // The user callback is invoked on an exception edge (so a raise lands at the
    // abort pad, never unwinding into C).
    assert!(
        has_invoke(&m, "on_tick$cfn", "on_tick"),
        "the user callback must be an Invoke (exception edge); got {seq:?}"
    );
    assert!(
        has_landing_pad(&m, "on_tick$cfn"),
        "the trampoline must have a landing pad"
    );
    assert!(
        seq.iter().any(|s| s == "zap_ffi_cb_abort"),
        "the landing pad must abort on an uncaught exception; got {seq:?}"
    );
}

#[test]
fn an_extern_name_cfn_takes_the_raw_symbol_with_no_trampoline() {
    let m = lower_ok(&format!("{EXTERN}def main():\n    set_cb(c_cb)\n"));
    assert!(
        has_funcaddr(&m, "main", "c_cb"),
        "an extern fn used as a cfn hands C its raw symbol address; got {:?}",
        call_seq(&m, "main")
    );
    assert!(
        func(&m, "c_cb$cfn").is_none(),
        "an extern fn needs NO trampoline (its address is already C-ABI)"
    );
}

#[test]
fn the_trampoline_is_emitted_once_per_def() {
    // Two coercions of the same `def` reuse one `$cfn` trampoline.
    let m = lower_ok(&format!(
        "{EXTERN}def on_tick(c_int n) -> c_int:\n    return n\n\
         def main():\n    set_cb(on_tick)\n    set_cb(on_tick)\n"
    ));
    let n = m.funcs.iter().filter(|f| f.name == "on_tick$cfn").count();
    assert_eq!(n, 1, "the trampoline must be memoized once per source def");
}

#[test]
fn from_handle_lowers_to_zap_ffi_deref() {
    let m = lower_ok(&format!(
        "{EXTERN}struct Box:\n    int64 v\n\
         def on_event(int64 tok) -> c_int:\n\
         \x20   Box b = ffi.from_handle(tok)\n    return b.v\n\
         def main():\n    return\n"
    ));
    assert!(
        call_seq(&m, "on_event")
            .iter()
            .any(|s| s == "zap_ffi_deref"),
        "ffi.from_handle must lower to zap_ffi_deref; got {:?}",
        call_seq(&m, "on_event")
    );
}
