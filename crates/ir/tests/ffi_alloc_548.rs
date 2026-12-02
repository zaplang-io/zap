//! C FFI per-library allocator hooks — lowering (ZIR) shape for FFI-8 (#548,
//! `docs/design/c-ffi.md` §9 option 1, the default allocator strategy).
//!
//! Host-only (parse + lower, no LLVM): pins the lowered IR of the `ffi.allocator`
//! surface. `ffi.allocator()` creates an accounted context (`zap_ffi_allocator_new`)
//! and wraps its opaque pointer in the prelude `Allocator` struct (`StructNew` +
//! `FieldSet`); no finalizer is armed (the context is process-lifetime). The
//! `Allocator` accounting methods lower to the non-raising runtime readers
//! `zap_ffi_alloc_live` / `_bytes` / `_count` and the setter `zap_ffi_alloc_set_limit`.
//! The end-to-end runtime behaviour (accounting, 16-byte alignment, realloc content
//! preservation, the soft-limit NULL OOM path) is pinned by the
//! `tests/golden_projects/ffi_alloc_*` goldens on CI (both collectors + ASan).

use zapc_ir::{lower_module, Inst};
use zapc_syntax::parser::parse_str;

#[track_caller]
fn lower_main_insts(src: &str) -> Vec<Inst> {
    let (ast, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty(), "lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "parse errors: {perrs:?}");
    let (module, errs) = lower_module(&ast);
    assert!(errs.is_empty(), "lower errors: {errs:?}");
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
fn ffi_allocator_creates_context_and_wraps_it() {
    let insts = lower_main_insts("def main():\n    auto a = ffi.allocator()\n");
    assert_eq!(
        calls_to(&insts, "zap_ffi_allocator_new"),
        1,
        "creates one accounting context"
    );
    assert!(
        insts.iter().any(|i| matches!(i, Inst::StructNew { .. })),
        "wraps the opaque pointer in an Allocator struct"
    );
    // The context is process-lifetime: NO finalizer is armed (unlike a Handle).
    assert_eq!(
        calls_to(&insts, "zap_ffi_handle_arm"),
        0,
        "no auto-free finalizer is armed on an Allocator"
    );
}

#[test]
fn allocator_methods_lower_to_accounting_readers() {
    let insts = lower_main_insts(
        "def main():\n    auto a = ffi.allocator()\n    print(a.live_bytes())\n    \
         print(a.total_bytes())\n    print(a.allocations())\n    a.set_limit(1024)\n",
    );
    assert_eq!(calls_to(&insts, "zap_ffi_alloc_live"), 1, "live_bytes()");
    assert_eq!(calls_to(&insts, "zap_ffi_alloc_bytes"), 1, "total_bytes()");
    assert_eq!(calls_to(&insts, "zap_ffi_alloc_count"), 1, "allocations()");
    assert_eq!(
        calls_to(&insts, "zap_ffi_alloc_set_limit"),
        1,
        "set_limit() lowers to the runtime setter"
    );
}

#[test]
fn tier1_canonical_shim_is_a_bare_symbol_address_not_a_closure() {
    // Passing the runtime canonical shim (declared `extern "c"`) by bare name to a
    // plain-shape hook API lowers to its C symbol ADDRESS (`Inst::FuncAddr`), never
    // a closure record — the FFI-6 extern-name -> `cfn` path (no trampoline).
    let insts = lower_main_insts(
        "extern \"c\":\n\
         \x20   def zap_ffi_c_malloc(c_size n) -> cptr[cvoid]\n\
         \x20   def zap_ffi_c_free(cptr[cvoid] p) -> cvoid\n\
         \x20   def lib_set_alloc(cfn[(c_size) -> cptr[cvoid]] m, cfn[(cptr[cvoid]) -> cvoid] f) -> cvoid\n\n\
         def main():\n\
         \x20   lib_set_alloc(zap_ffi_c_malloc, zap_ffi_c_free)\n",
    );
    let func_addrs = insts
        .iter()
        .filter(|i| matches!(i, Inst::FuncAddr { .. }))
        .count();
    assert!(
        func_addrs >= 2,
        "both canonical shims lower to a bare FuncAddr, got {func_addrs}"
    );
}
