//! `runtime` module — runtime-symbol declarations (ticket #77, D-0058).
//!
//! Scheduler/runtime diagnostics: `zap_runtime_coroutine_dump()` dumps coroutine
//! stacks + a scheduler summary; `zap_runtime_num_coroutines()` returns the live
//! coroutine count. See `zaprt.c`.

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    cg.declare_rt("zap_runtime_coroutine_dump", &[], None);
    cg.declare_rt("zap_runtime_num_coroutines", &[], Some(i.into()));
    // Scheduler controls (ticket #172): the parallelism knob `MAXPROCS` and the
    // LockOSThread (dedicated-OS-thread) pin/unpin pair.
    cg.declare_rt("zap_runtime_maxprocs", &[], Some(i.into()));
    cg.declare_rt("zap_runtime_lock_os_thread", &[], None);
    cg.declare_rt("zap_runtime_unlock_os_thread", &[], None);
    // FFI-0 P-handoff test hook (#540): a simulated blocking C call (nanosleep
    // bracketed in zap_entersyscall/zap_exitsyscall) that drives the scheduler
    // P-handoff from the stress goldens. Underscore-internal; the primitive's
    // only caller until the FFI-3 extern-call boundary wires it for real.
    cg.declare_rt("zap_runtime_syscall_sleep_ns", &[i.into()], None);
    // FFI-3 (#543) GC-contract self-tests, run as plain (non-bracketed) runtime
    // builtins because they drive a collection and so must run ACTIVE. The root
    // self-test (handle survives GC, pinned in place) is deterministic under both
    // collectors; the finalizer self-test (one-shot C-resource release) is
    // deterministic under precise Immix. Both return an int64 result code.
    cg.declare_rt("zap_ffi_root_selftest", &[], Some(i.into()));
    cg.declare_rt("zap_ffi_finalizer_selftest", &[], Some(i.into()));
    // FFI-4 (#544) GC-contract self-tests: generation-tag / ABA safety (a stale
    // or double `unroot` never frees a reused slot's later occupant); atomic-leaf
    // non-scan (a pointer-shaped word in a leaf is not followed); cstr round-trip;
    // and `ffi.on_finalize` (a C free fn runs once on collection). Each returns an
    // int64 result code.
    cg.declare_rt("zap_ffi_aba_selftest", &[], Some(i.into()));
    cg.declare_rt("zap_ffi_leaf_selftest", &[], Some(i.into()));
    cg.declare_rt("zap_ffi_cstr_selftest", &[], Some(i.into()));
    cg.declare_rt("zap_ffi_onfinalize_selftest", &[], Some(i.into()));
    // #2237: a pinned numeric-`array` element buffer stays at a stable address and
    // intact (with a C write-through visible) across a forced Immix evacuation.
    cg.declare_rt("zap_ffi_array_pin_selftest", &[], Some(i.into()));
    // FFI-5 (#545): a captured errno survives the clobber `zap_exitsyscall` can
    // inflict after the capture point (the no-clobber invariant, §8).
    cg.declare_rt("zap_ffi_errno_capture_selftest", &[], Some(i.into()));
    // CPU profiler controls (ticket #78, D-0058): start/stop sampling; folded
    // output is written at stop. The SIGUSR2 signal toggles the same machinery.
    cg.declare_rt("zap_profile_start", &[], None);
    cg.declare_rt("zap_profile_stop", &[], None);
}
