//! C FFI call boundary + `pin` region — lowering (ZIR) shape (FFI-3 / #543,
//! `docs/design/c-ffi.md` §2/§7).
//!
//! These host checks pin the LOWERING (no LLVM): an `extern "c"` call lowers to a
//! direct C `call` wrapped in the FFI-0 GC-safe boundary bracket
//! (`zap_entersyscall` … `zap_exitsyscall`), and `with pin(buf) as p:` lowers to
//! `zap_ffi_pin` + the `p.ptr`/`p.len` accessors with a deterministic
//! `zap_ffi_unpin` on exit. The GC-safe behaviour of the boundary, the pin
//! table's move-exclusion and the handle self-tests are codegen + runtime, pinned
//! by the `tests/golden/ffi_boundary` golden (both collectors) and the immix
//! `gc.rs` self-tests on CI.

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

/// Every `Call` target symbol in `main`, in block-then-instruction order.
fn main_call_seq(m: &Module) -> Vec<String> {
    let f = m
        .funcs
        .iter()
        .find(|f| f.name == "main")
        .expect("main function");
    let mut out = Vec::new();
    for b in &f.blocks {
        for inst in &b.insts {
            if let Inst::Call { func, .. } = inst {
                out.push(func.clone());
            }
        }
    }
    out
}

/// Is `needle` a contiguous subsequence of `hay`?
fn contains_window(hay: &[String], needle: &[&str]) -> bool {
    hay.windows(needle.len())
        .any(|w| w.iter().zip(needle).all(|(a, b)| a == b))
}

#[test]
fn extern_sig_is_carried_to_codegen() {
    // The bodyless C symbol is recorded in `Module::extern_fns` so codegen can
    // declare an external LLVM function for it.
    let m = lower_ok(
        "extern \"c\":\n    def c_add(int64 a, int64 b) -> int64\n\
         def main():\n    int64 r = c_add(2, 40)\n    print(r)\n",
    );
    assert!(
        m.extern_fns.iter().any(|e| e.name == "c_add"),
        "extern_fns should carry c_add; got {:?}",
        m.extern_fns.iter().map(|e| &e.name).collect::<Vec<_>>()
    );
}

#[test]
fn extern_call_is_wrapped_in_the_syscall_bracket() {
    // The direct C call sits between entersyscall and exitsyscall — the FFI-0
    // GC-safe boundary (Rule 3): the blocked thread is a safepoint, C frames
    // opaque. Arguments are evaluated BEFORE the bracket, so no Zap work (hence no
    // object move) happens between enter and the C call.
    let m = lower_ok(
        "extern \"c\":\n    def c_add(int64 a, int64 b) -> int64\n\
         def main():\n    int64 r = c_add(2, 40)\n    print(r)\n",
    );
    let seq = main_call_seq(&m);
    assert!(
        contains_window(&seq, &["zap_entersyscall", "c_add", "zap_exitsyscall"]),
        "expected entersyscall;c_add;exitsyscall contiguous, got {seq:?}"
    );
}

#[test]
fn pin_region_lowers_to_pin_accessors_and_unpin() {
    // `with pin(buf) as p:` opens the region (`zap_ffi_pin`), reads `p.ptr`/`p.len`
    // from the pinned buffer (`zap_ffi_buf_ptr`/`zap_ffi_buf_len`), and unpins on
    // exit (`zap_ffi_unpin`). The inner extern call is itself bracketed.
    let m = lower_ok(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    bytes b = b\"hi\"\n    with pin(b) as p:\n        \
         int64 s = c_sum(p.ptr, p.len)\n        print(s)\n",
    );
    let seq = main_call_seq(&m);
    for want in [
        "zap_ffi_pin",
        "zap_ffi_buf_ptr",
        "zap_ffi_buf_len",
        "zap_ffi_unpin",
        "zap_entersyscall",
        "c_sum",
        "zap_exitsyscall",
    ] {
        assert!(seq.iter().any(|s| s == want), "missing {want} in {seq:?}");
    }
    // pin opens before the C call; unpin closes after it.
    let pin_at = seq.iter().position(|s| s == "zap_ffi_pin").unwrap();
    let call_at = seq.iter().position(|s| s == "c_sum").unwrap();
    let unpin_at = seq.iter().rposition(|s| s == "zap_ffi_unpin").unwrap();
    assert!(
        pin_at < call_at && call_at < unpin_at,
        "pin must open before and unpin after the C call: {seq:?}"
    );
}

#[test]
fn pin_region_unpins_on_both_normal_and_unwind_paths() {
    // A raise inside the region routes through the landing pad; `zap_ffi_unpin`
    // therefore appears on BOTH the normal fall-through and the unwind path (the
    // `Cleanup::PinRelease` on every exit), so an exception never leaks a pin.
    let m = lower_ok(
        "def main():\n    bytes b = b\"x\"\n    try:\n        with pin(b) as p:\n            \
         if p.len > 0:\n                raise ValueError(\"boom\")\n    \
         except ValueError:\n        print(\"caught\")\n",
    );
    let seq = main_call_seq(&m);
    let unpins = seq.iter().filter(|s| s.as_str() == "zap_ffi_unpin").count();
    assert!(
        unpins >= 2,
        "expected zap_ffi_unpin on both the normal and unwind exit paths, got \
         {unpins} in {seq:?}"
    );
}

// ---- #2225: by-value @repr(c) aggregate argument spilled to stack ----------

#[test]
fn byval_repr_c_arg_spills_to_stack_before_the_bracket() {
    // A by-value `@repr(c)` aggregate argument is copied into a `StackStruct`
    // (stack) in the GC-ACTIVE region, BEFORE `zap_entersyscall` — so codegen's
    // C-ABI coercion reads a non-moving copy while the thread is BLOCKED (a
    // concurrent moving collection may relocate the source heap object).
    let m = lower_ok(
        "@repr(c)\nstruct Point:\n    int64 x\n    int64 y\n\
         extern \"c\":\n    def dist(Point p) -> int64\n\
         def main():\n    auto q = Point(x=3, y=4)\n    int64 d = dist(q)\n    print(d)\n",
    );
    let f = m.funcs.iter().find(|f| f.name == "main").expect("main");
    // Positions (block-flattened) of the first StackStruct and of entersyscall.
    let mut pos = 0usize;
    let mut stack_at: Option<usize> = None;
    let mut enter_at: Option<usize> = None;
    for b in &f.blocks {
        for inst in &b.insts {
            match inst {
                Inst::StackStruct { .. } if stack_at.is_none() => stack_at = Some(pos),
                Inst::Call { func, .. } if func == "zap_entersyscall" => {
                    enter_at = Some(pos);
                }
                _ => {}
            }
            pos += 1;
        }
    }
    let stack_at = stack_at.expect("a StackStruct spill of the by-value aggregate arg");
    let enter_at = enter_at.expect("a zap_entersyscall bracket");
    assert!(
        stack_at < enter_at,
        "the by-value aggregate must be spilled to stack BEFORE entersyscall \
         (stack at {stack_at}, entersyscall at {enter_at})"
    );
    // The extern signature still carries the struct param by value.
    assert!(m.extern_fns.iter().any(|e| e.name == "dist"));
}

#[test]
fn scalar_extern_args_are_not_spilled() {
    // A scalar/pointer extern argument needs no stack spill (it is already a
    // register value): no StackStruct is emitted for a purely scalar signature.
    let m = lower_ok(
        "extern \"c\":\n    def c_add(int64 a, int64 b) -> int64\n\
         def main():\n    int64 r = c_add(2, 40)\n    print(r)\n",
    );
    let f = m.funcs.iter().find(|f| f.name == "main").expect("main");
    assert!(
        !f.blocks
            .iter()
            .flat_map(|b| &b.insts)
            .any(|i| matches!(i, Inst::StackStruct { .. })),
        "a scalar extern call must not spill a StackStruct"
    );
}
