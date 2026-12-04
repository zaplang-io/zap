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

// ---- FFI-6a (#2259): capturing-closure callbacks ---------------------------

/// Every `ClosureMake` target function in a function's body.
fn closure_makes(m: &Module, name: &str) -> usize {
    func(m, name)
        .unwrap()
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter(|i| matches!(i, Inst::ClosureMake { .. }))
        .count()
}

fn has_callclosure(m: &Module, caller: &str) -> bool {
    func(m, caller)
        .unwrap()
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .any(|i| matches!(i, Inst::CallClosure { .. }))
}

#[test]
fn a_capturing_lambda_cfn_arg_roots_the_closure_and_hands_c_a_thunk_address() {
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    c_int base = 100\n    set_cb(lambda n: n + base)\n"
    ));
    // The site builds a closure record (the lambda + its capture)...
    assert_eq!(
        closure_makes(&m, "main"),
        1,
        "the capturing lambda must be lowered to a closure record at the site"
    );
    // ...roots it BEFORE handing C the address (release-prior then root)...
    let seq = call_seq(&m, "main");
    let root_i = seq.iter().position(|s| s == "zap_ffi_root");
    let unroot_i = seq.iter().position(|s| s == "zap_ffi_unroot");
    assert!(root_i.is_some(), "the closure must be rooted; got {seq:?}");
    assert!(
        unroot_i.is_some() && unroot_i < root_i,
        "the prior handle is released before the new root; got {seq:?}"
    );
    // ...and hands C the per-site thunk's ADDRESS, never a closure record / symbol.
    assert!(
        seq.iter().any(|s| s == "&__zap_cfn_site0"),
        "main must take the address of the per-site thunk; got {seq:?}"
    );
    assert!(
        !has_funcaddr(&m, "main", "set_cb"),
        "the extern symbol's address is never handed to C"
    );
}

#[test]
fn the_closure_thunk_derefs_the_rooted_slot_and_invokes_the_closure() {
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    c_int base = 1\n    set_cb(lambda n: n + base)\n"
    ));
    let seq = call_seq(&m, "__zap_cfn_site0");
    // cb_enter is FIRST (register the possibly-foreign thread before any heap use).
    assert_eq!(
        seq.first().map(String::as_str),
        Some("zap_ffi_cb_enter"),
        "the thunk must enter the GC world first; got {seq:?}"
    );
    // It recovers the live closure from the rooted slot via zap_ffi_deref...
    assert!(
        seq.iter().any(|s| s == "zap_ffi_deref"),
        "the thunk must deref the rooted slot; got {seq:?}"
    );
    // ...invokes it through the closure-call path (an indirect CallClosure)...
    assert!(
        has_callclosure(&m, "__zap_cfn_site0"),
        "the thunk must invoke the closure via CallClosure; got {seq:?}"
    );
    // ...leaves the GC world before returning, and has an abort landing pad.
    assert!(
        seq.iter().any(|s| s == "zap_ffi_cb_leave"),
        "the thunk must leave the GC world; got {seq:?}"
    );
    assert!(
        has_landing_pad(&m, "__zap_cfn_site0"),
        "the thunk must have a landing pad"
    );
    assert!(
        seq.iter().any(|s| s == "zap_ffi_cb_abort"),
        "an uncaught raise aborts at the boundary; got {seq:?}"
    );
}

#[test]
fn the_closure_thunk_invoke_is_on_an_exception_edge() {
    // The closure call must be the CallClosure's own unwind edge (an invoke), so a
    // raise lands at the abort pad instead of unwinding into the C caller.
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    c_int base = 1\n    set_cb(lambda n: n + base)\n"
    ));
    let f = func(&m, "__zap_cfn_site0").unwrap();
    assert!(
        f.blocks.iter().flat_map(|b| &b.insts).any(|i| matches!(
            i,
            Inst::CallClosure {
                unwind: Some(_),
                ..
            }
        )),
        "the thunk's CallClosure must carry an unwind edge"
    );
}

#[test]
fn a_local_fn_value_cfn_arg_roots_and_thunks_without_rebuilding_a_closure() {
    // A local fn value is LOADED and rooted (no new ClosureMake at the site); it
    // still gets its own per-site slot + thunk.
    let m = lower_ok(&format!(
        "{EXTERN}def on_tick(c_int n) -> c_int:\n    return n\n\
         def main():\n    auto f = on_tick\n    set_cb(f)\n"
    ));
    let seq = call_seq(&m, "main");
    assert!(
        seq.iter().any(|s| s == "zap_ffi_root"),
        "the local fn value must be rooted; got {seq:?}"
    );
    assert!(
        seq.iter().any(|s| s == "&__zap_cfn_site0"),
        "main must take the per-site thunk address; got {seq:?}"
    );
    assert!(
        has_callclosure(&m, "__zap_cfn_site0"),
        "the thunk invokes the fn value via CallClosure"
    );
}

#[test]
fn each_closure_cfn_site_gets_its_own_slot_and_thunk() {
    // Two distinct coercion sites are two thunks (and two slots) — no memoization
    // across sites (the per-site rooted-slot mechanism; one live closure per site).
    let m = lower_ok(&format!(
        "{EXTERN}def main():\n    c_int base = 1\n\
         \x20   set_cb(lambda n: n + base)\n    set_cb(lambda n: n - base)\n"
    ));
    assert!(func(&m, "__zap_cfn_site0").is_some(), "first site thunk");
    assert!(func(&m, "__zap_cfn_site1").is_some(), "second site thunk");
    assert_eq!(
        m.globals
            .iter()
            .filter(|g| g.name.starts_with("__zap_cfn_slot"))
            .count(),
        2,
        "each site owns a distinct rooted-handle slot global"
    );
}

#[test]
fn a_closure_capturing_a_heap_object_and_calling_a_top_level_fn_lowers_clean() {
    // The `capture_gc` golden shape: a capturing lambda whose body calls a
    // top-level `def` AND reads a captured heap object (a list). Proves the free-var
    // analysis captures `data` (heap) while leaving `churn` resolved in the lifted
    // body, and that the whole thing lowers without error. `set_cb`'s `cfn` is
    // `(int64)->int64` here so the lambda param / captures line up at int64.
    let m = lower_ok(
        "extern \"c\":\n    def set_cb(cfn[(int64) -> int64] cb) -> cvoid\n\
         def churn(int64 n) -> int64:\n    return n * 2\n\
         def main():\n    auto data = [10, 20, 30]\n\
         \x20   set_cb(lambda n: churn(n) + data[0])\n",
    );
    assert!(
        has_callclosure(&m, "__zap_cfn_site0"),
        "the thunk must invoke the capturing closure"
    );
    assert_eq!(
        closure_makes(&m, "main"),
        1,
        "the capturing lambda is one closure record at the site"
    );
    // The lifted lambda body itself makes the ordinary direct call to `churn`.
    assert!(
        m.funcs.iter().any(|f| f.name.starts_with("$closure$")),
        "the lambda body is lifted to a top-level closure function"
    );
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
