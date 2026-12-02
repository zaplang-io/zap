//! C FFI callback error-return sentinel — lowering (ZIR) shape (FFI-6b / #2260,
//! `docs/design/c-ffi.md` §6).
//!
//! What this file PINS (host, no LLVM): an `ffi.callback(f, on_uncaught=<lit>)`
//! coercion lowers to the address of a DISTINCT per-`(def, sentinel)` trampoline
//! whose landing pad, instead of `zap_ffi_cb_abort` + `unreachable`, balances the
//! catch (`zap_eh_end_catch`), marks GC-safe (`zap_ffi_cb_leave`), and RETURNS the
//! typed sentinel to C (`IConst`/`NullConst`, or nothing for `void`). The
//! reverse-boundary prologue (`zap_ffi_cb_enter` first, the user `Invoke`) is
//! unchanged from FFI-6, and a bare-name coercion keeps the abort trampoline. The
//! runtime half (a callback raises, returns the sentinel, the program continues,
//! under both collectors + ASan) is the `tests/golden` goldens on CI.

use zapc_ir::{lower_module, Block, Inst, Module, Term};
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

/// The landing-pad block of a trampoline (the block whose first inst is a
/// `LandingPad`).
fn landing_pad_block<'a>(m: &'a Module, caller: &str) -> &'a Block {
    let f = func(m, caller).unwrap_or_else(|| panic!("function {caller} not found"));
    f.blocks
        .iter()
        .find(|b| matches!(b.insts.first(), Some(Inst::LandingPad { .. })))
        .unwrap_or_else(|| panic!("no landing-pad block in {caller}"))
}

fn calls_in(block: &Block) -> Vec<&str> {
    block
        .insts
        .iter()
        .filter_map(|i| match i {
            Inst::Call { func, .. } => Some(func.as_str()),
            _ => None,
        })
        .collect()
}

const EXTERN: &str = "\
extern \"c\":\n\
\x20   def set_cb(cfn[(c_int) -> c_int] cb) -> cvoid\n\
\x20   def set_pp(cfn[(cptr[cvoid]) -> cptr[cvoid]] cb) -> cvoid\n\
\x20   def set_vv(cfn[(c_int) -> void] cb) -> cvoid\n\
\x20   def c_cb(c_int n) -> c_int\n";

const CBS: &str = "\
def on_tick(c_int n) -> c_int:\n    return n + 1\n\
def passthru(cptr[cvoid] p) -> cptr[cvoid]:\n    return p\n\
def on_void(c_int n):\n    return\n";

// ---- a sentinel coercion makes a distinct trampoline -----------------------

#[test]
fn integer_sentinel_lowers_to_a_distinct_trampoline_address() {
    let m = lower_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(on_tick, on_uncaught=-1))\n"
    ));
    // The address handed to C is the sentinel trampoline, NOT the abort one.
    assert!(
        has_funcaddr(&m, "main", "on_tick$cfn_im1"),
        "main should take the sentinel trampoline's address; got {:?}",
        call_seq(&m, "main")
    );
    assert!(
        !has_funcaddr(&m, "main", "on_tick$cfn"),
        "the abort trampoline's address must not be used for a sentinel coercion"
    );
    assert!(
        func(&m, "on_tick$cfn").is_none(),
        "no abort trampoline is generated when only a sentinel coercion exists"
    );
}

#[test]
fn integer_sentinel_landing_pad_returns_the_sentinel_not_abort() {
    let m = lower_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(on_tick, on_uncaught=-1))\n"
    ));
    let tramp = "on_tick$cfn_im1";
    // Reverse-boundary prologue is unchanged: cb_enter is still the first call.
    assert_eq!(
        call_seq(&m, tramp).first().map(String::as_str),
        Some("zap_ffi_cb_enter"),
        "the sentinel trampoline must still enter the GC world first"
    );
    // The landing pad balances the catch, marks GC-safe, and does NOT abort.
    let lp = landing_pad_block(&m, tramp);
    let calls = calls_in(lp);
    assert!(
        calls.contains(&"zap_eh_end_catch"),
        "the sentinel landing pad must balance the catch; got {calls:?}"
    );
    assert!(
        calls.contains(&"zap_ffi_cb_leave"),
        "the sentinel landing pad must mark GC-safe before returning; got {calls:?}"
    );
    assert!(
        !calls.contains(&"zap_ffi_cb_abort"),
        "a sentinel callback must NOT abort; got {calls:?}"
    );
    // end_catch precedes cb_leave (balance the catch, then leave).
    let i_end = calls.iter().position(|c| *c == "zap_eh_end_catch");
    let i_leave = calls.iter().position(|c| *c == "zap_ffi_cb_leave");
    assert!(
        i_end < i_leave,
        "end_catch must precede cb_leave; got {calls:?}"
    );
    // The pad returns the integer sentinel -1 (an IConst), not `unreachable`.
    assert!(
        matches!(lp.term, Term::Ret(Some(_))),
        "the sentinel landing pad must RETURN a value, not be unreachable"
    );
    assert!(
        lp.insts
            .iter()
            .any(|i| matches!(i, Inst::IConst { val: -1, .. })),
        "the sentinel landing pad must build the -1 sentinel constant"
    );
}

#[test]
fn pointer_sentinel_landing_pad_returns_null() {
    let m = lower_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_pp(ffi.callback(passthru, on_uncaught=0))\n"
    ));
    let lp = landing_pad_block(&m, "passthru$cfn_null");
    assert!(
        matches!(lp.term, Term::Ret(Some(_))),
        "a pointer sentinel pad returns NULL"
    );
    assert!(
        lp.insts.iter().any(|i| matches!(i, Inst::NullConst { .. })),
        "the pointer sentinel pad must build a NULL constant"
    );
    assert!(
        !calls_in(lp).contains(&"zap_ffi_cb_abort"),
        "a pointer sentinel callback must not abort"
    );
}

#[test]
fn void_sentinel_landing_pad_returns_nothing() {
    let m = lower_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_vv(ffi.callback(on_void))\n"
    ));
    let lp = landing_pad_block(&m, "on_void$cfn_void");
    assert!(
        matches!(lp.term, Term::Ret(None)),
        "a void sentinel pad swallows and returns nothing"
    );
    let calls = calls_in(lp);
    assert!(
        calls.contains(&"zap_eh_end_catch") && calls.contains(&"zap_ffi_cb_leave"),
        "the void sentinel pad still balances the catch and marks GC-safe; got {calls:?}"
    );
    assert!(
        !calls.contains(&"zap_ffi_cb_abort"),
        "a void sentinel callback must not abort"
    );
}

// ---- the abort default and memoization -------------------------------------

#[test]
fn a_bare_name_still_lowers_to_the_abort_trampoline() {
    let m = lower_ok(&format!("{EXTERN}{CBS}def main():\n    set_cb(on_tick)\n"));
    // The bare-name coercion is byte-identical to FFI-6: the abort trampoline.
    let lp = landing_pad_block(&m, "on_tick$cfn");
    assert!(
        calls_in(lp).contains(&"zap_ffi_cb_abort"),
        "the bare-name trampoline keeps the FFI-6 abort landing pad"
    );
    assert!(matches!(lp.term, Term::Unreachable));
}

#[test]
fn the_abort_and_sentinel_trampolines_coexist_for_one_def() {
    // The same `def` used bare AND with a sentinel yields two distinct trampolines.
    let m = lower_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_cb(on_tick)\n    \
         set_cb(ffi.callback(on_tick, on_uncaught=-1))\n"
    ));
    assert!(
        func(&m, "on_tick$cfn").is_some(),
        "the abort trampoline exists"
    );
    assert!(
        func(&m, "on_tick$cfn_im1").is_some(),
        "the sentinel trampoline exists"
    );
}

#[test]
fn the_sentinel_trampoline_is_memoized_once_per_sentinel() {
    let m = lower_ok(&format!(
        "{EXTERN}{CBS}def main():\n    \
         set_cb(ffi.callback(on_tick, on_uncaught=-1))\n    \
         set_cb(ffi.callback(on_tick, on_uncaught=-1))\n"
    ));
    let n = m
        .funcs
        .iter()
        .filter(|f| f.name == "on_tick$cfn_im1")
        .count();
    assert_eq!(n, 1, "one trampoline per (def, sentinel)");
}

#[test]
fn distinct_integer_sentinels_make_distinct_trampolines() {
    let m = lower_ok(&format!(
        "{EXTERN}{CBS}def main():\n    \
         set_cb(ffi.callback(on_tick, on_uncaught=-1))\n    \
         set_cb(ffi.callback(on_tick, on_uncaught=0))\n"
    ));
    assert!(
        func(&m, "on_tick$cfn_im1").is_some(),
        "the -1 trampoline exists"
    );
    assert!(
        func(&m, "on_tick$cfn_i0").is_some(),
        "the 0 trampoline exists"
    );
}
