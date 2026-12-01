//! C FFI memory & lifetimes — lowering (ZIR) shape for FFI-4 (#544,
//! `docs/design/c-ffi.md` §5).
//!
//! Host-only (parse + lower, no LLVM): pins the lowered IR of the `ffi.*` surface.
//! `ffi.root(obj)` roots the object (`zap_ffi_root`), wraps the id in the prelude
//! `Handle` (`StructNew` + `FieldSet`), and arms the auto-unroot finalizer
//! (`zap_ffi_handle_arm`). `ffi.leaf`/`ffi.cstr`/`ffi.from_cstr` lower to their
//! backing runtime calls (the last two via `throwing_call`, i.e. an `Invoke`
//! under a `try`, since they can raise). `ffi.on_finalize(obj, FREE, raw)` takes
//! the ADDRESS of the bare `extern "c"` finalizer (`Inst::FuncAddr`) and registers
//! it (`zap_ffi_on_finalize`). The end-to-end GC behaviour is pinned by the
//! immix-only `gc.rs` self-tests and the `ffi_mem` golden on CI.

use zapc_ir::{lower_module, Inst};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_main_insts(src: &str) -> Vec<Inst> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
    // Flatten `main` plus every helper so a call emitted in a `def` is seen too.
    module
        .funcs
        .iter()
        .flat_map(|f| f.blocks.iter().flat_map(|b| b.insts.clone()))
        .collect()
}

fn calls_to(insts: &[Inst], func: &str) -> usize {
    insts
        .iter()
        .filter(
            |i| matches!(i, Inst::Call { func: f, .. } | Inst::Invoke { func: f, .. } if f == func),
        )
        .count()
}

#[test]
fn ffi_root_roots_wraps_and_arms() {
    let insts = lower_main_insts(
        "def main():\n    auto s = \"keep\"\n    auto h = ffi.root(s)\n    h.release()\n",
    );
    assert_eq!(calls_to(&insts, "zap_ffi_root"), 1, "roots the object once");
    assert_eq!(
        calls_to(&insts, "zap_ffi_handle_arm"),
        1,
        "arms the auto-unroot finalizer on the Handle"
    );
    assert!(
        insts.iter().any(|i| matches!(i, Inst::StructNew { .. })),
        "wraps the id in a Handle struct"
    );
    // `h.release()` (a prelude method) unroots.
    assert!(
        calls_to(&insts, "zap_ffi_unroot") >= 1,
        "release() lowers to zap_ffi_unroot"
    );
}

#[test]
fn leaf_with_head_allocs_and_pins() {
    // `with leaf(n) as b:` allocates a pointer-free atomic buffer and pins it.
    let insts = lower_main_insts(
        "extern \"c\":\n    def c_fill(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    with leaf(32) as b:\n        c_fill(b.ptr, b.len)\n",
    );
    assert_eq!(
        calls_to(&insts, "zap_ffi_leaf_alloc"),
        1,
        "allocates the leaf"
    );
    assert!(
        calls_to(&insts, "zap_ffi_pin") >= 1,
        "pins the leaf for the block"
    );
    assert!(
        calls_to(&insts, "zap_ffi_unpin") >= 1,
        "unpins the leaf at block exit"
    );
}

#[test]
fn pin_bytearray_pins_the_data_buffer() {
    // `with pin(bytearray)` pins the SEPARATE data buffer and reads its length via
    // the bytearray-specific accessors (not the `{len;data}` buf_ptr/buf_len path).
    let insts = lower_main_insts(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    auto ba = bytearray(b\"abc\")\n    with pin(ba) as p:\n        c_sum(p.ptr, p.len)\n",
    );
    assert_eq!(
        calls_to(&insts, "zap_ffi_pin_bytearray"),
        1,
        "pins the data buffer"
    );
    assert_eq!(
        calls_to(&insts, "zap_ffi_bytearray_len"),
        1,
        "reads the live length"
    );
    assert!(
        calls_to(&insts, "zap_ffi_unpin") >= 1,
        "unpins the data buffer at block exit"
    );
    // The inline-buffer accessors are NOT used for a bytearray.
    assert_eq!(calls_to(&insts, "zap_ffi_buf_ptr"), 0);
}

#[test]
fn ffi_to_cstr_and_from_cstr_are_throwing_calls() {
    // `ffi.to_cstr` can raise ValueError (embedded NUL), `ffi.from_cstr` on NULL,
    // so both lower to an `Invoke` inside the `try` (catchable).
    let insts = lower_main_insts(
        "extern \"c\":\n    def c_name() -> cstr\n\
         def main():\n    try:\n        auto cs = ffi.to_cstr(\"hi\")\n        \
         auto s = ffi.from_cstr(c_name())\n        print(s)\n    except ValueError:\n        print(\"x\")\n",
    );
    assert!(
        insts
            .iter()
            .any(|i| matches!(i, Inst::Invoke { func, .. } if func == "zap_ffi_to_cstr")),
        "ffi.to_cstr lowers to a throwing call"
    );
    assert!(
        insts
            .iter()
            .any(|i| matches!(i, Inst::Invoke { func, .. } if func == "zap_ffi_from_cstr")),
        "ffi.from_cstr lowers to a throwing call"
    );
}

#[test]
fn ffi_on_finalize_takes_the_free_fn_address() {
    let insts = lower_main_insts(
        "@repr(c)\nstruct PGconn:\n    int64 tag\n\
         extern \"c\":\n    def PQfinish(cptr[PGconn] conn) -> cvoid\n    def pg_new() -> cptr[PGconn]\n\
         struct Conn:\n    cptr[PGconn] raw\n\
         def main():\n    auto c = Conn(pg_new())\n    ffi.on_finalize(c, PQfinish, c.raw)\n",
    );
    assert!(
        insts
            .iter()
            .any(|i| matches!(i, Inst::FuncAddr { func, .. } if func == "PQfinish")),
        "the finalizer's address is materialized with FuncAddr"
    );
    assert_eq!(
        calls_to(&insts, "zap_ffi_on_finalize"),
        1,
        "registers the C free fn as obj's finalizer"
    );
}
