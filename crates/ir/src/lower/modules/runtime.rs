//! `runtime` module — lowering facet (ticket #77, D-0058).

use zapc_syntax::ast;

use super::{call0, ModuleLower};
use crate::ir::*;
use crate::lower::{FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "runtime",
    lower,
};

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    _args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        "coroutine_dump" => Ok(Some(call0(lowerer, "zap_runtime_coroutine_dump", Ty::Void))),
        "num_coroutines" => Ok(Some(call0(lowerer, "zap_runtime_num_coroutines", Ty::I64))),
        "maxprocs" => Ok(Some(call0(lowerer, "zap_runtime_maxprocs", Ty::I64))),
        "lock_os_thread" => Ok(Some(call0(lowerer, "zap_runtime_lock_os_thread", Ty::Void))),
        "unlock_os_thread" => Ok(Some(call0(
            lowerer,
            "zap_runtime_unlock_os_thread",
            Ty::Void,
        ))),
        "profile_start" => Ok(Some(call0(lowerer, "zap_profile_start", Ty::Void))),
        "profile_stop" => Ok(Some(call0(lowerer, "zap_profile_stop", Ty::Void))),
        // FFI-0 P-handoff test hook (#540): runtime._syscall_sleep_ns(ns) — a
        // simulated blocking C call (nanosleep bracketed in the handoff
        // primitive). One positional int64; does not raise, so a plain Call.
        "_syscall_sleep_ns" => {
            let (v, vt) = lowerer.expr(&_args[0].value)?;
            let a = lowerer.coerce(v, vt, Ty::I64);
            lowerer.emit(Inst::Call {
                dest: None,
                func: "zap_runtime_syscall_sleep_ns".to_string(),
                args: vec![a],
            });
            Ok(Some((lowerer.iconst(Ty::I32, 0), Ty::I32)))
        }
        // FFI-3 (#543) GC-contract self-tests (handle survives GC; finalizer-based
        // C-resource release). Plain runtime calls — they drive a collection and
        // so must NOT be wrapped in the extern syscall bracket. Each returns an
        // int64 result code the golden asserts.
        "_ffi_root_selftest" => Ok(Some(call0(lowerer, "zap_ffi_root_selftest", Ty::I64))),
        "_ffi_finalizer_selftest" => {
            Ok(Some(call0(lowerer, "zap_ffi_finalizer_selftest", Ty::I64)))
        }
        // FFI-4 (#544) GC-contract self-tests: ABA safety, atomic-leaf non-scan,
        // cstr round-trip, and `ffi.on_finalize`.
        "_ffi_aba_selftest" => Ok(Some(call0(lowerer, "zap_ffi_aba_selftest", Ty::I64))),
        "_ffi_leaf_selftest" => Ok(Some(call0(lowerer, "zap_ffi_leaf_selftest", Ty::I64))),
        "_ffi_cstr_selftest" => Ok(Some(call0(lowerer, "zap_ffi_cstr_selftest", Ty::I64))),
        "_ffi_onfinalize_selftest" => {
            Ok(Some(call0(lowerer, "zap_ffi_onfinalize_selftest", Ty::I64)))
        }
        // #2237: a pinned numeric-`array` buffer is address-stable + intact across
        // a forced evacuation (with a C write-through visible afterwards).
        "_ffi_array_pin_selftest" => {
            Ok(Some(call0(lowerer, "zap_ffi_array_pin_selftest", Ty::I64)))
        }
        // FFI-5 (#545) no-clobber self-test: a captured errno survives the clobber
        // `zap_exitsyscall` can inflict after the capture point (§8).
        "_ffi_errno_capture_selftest" => Ok(Some(call0(
            lowerer,
            "zap_ffi_errno_capture_selftest",
            Ty::I64,
        ))),
        _ => Ok(None),
    }
}
