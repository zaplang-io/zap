//! `process` module — lowering facet (ticket #97, D-0056; subprocess
//! ergonomics #976, D-0237).
//!
//! The internal `_run` / `_run_shell` primitives (behind the prelude run
//! family) lower to `zap_process_exec`, which spawns, feeds optional stdin,
//! captures (pipes drained concurrently on POSIX), waits (parked; an optional
//! timeout SIGKILLs on expiry) and returns a GC `ZapProc` handle; four
//! infallible getters unpack its fields into a `(int64, bytes, bytes, int64)`
//! tuple (the same aggregate path as a tuple literal). The spawn may raise
//! (spawn failure, cancellation), so it is emitted with `throwing_call`; the
//! prelude raises `TimeoutExpired` / `CalledProcessError` itself (#2053).
//!
//! The internal `_popen_*` primitives (prelude `Popen` only) lower to the
//! `zap_popen_*` streaming runtime: non-blocking pipe reads/writes park on the
//! netpoller. The ones that can raise (spawn, write, read, wait, returncode) use
//! `throwing_call`.

use zapc_syntax::ast;

use super::support::{call_ret, call_void, lower_args};
use super::{ModuleConst, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "process",
    lower,
};

pub(super) const MODULE_CONST: ModuleConst = ModuleConst {
    name: "process",
    lower: const_lower,
};

/// `process.PIPE` / `STDOUT` / `DEVNULL` (#2056) are CPython's -1 / -2 / -3;
/// the runtime decodes the same values (`ZAP_PROC_PIPE` & co. in os_fs.inc.c).
fn const_lower(lowerer: &mut FnLower, name: &str) -> Option<(Value, Ty)> {
    let v = match name {
        "PIPE" => -1,
        "STDOUT" => -2,
        "DEVNULL" => -3,
        _ => return None,
    };
    Some((lowerer.iconst(Ty::I64, v), Ty::I64))
}

/// Unpack a `ZapProc` handle into a `(int64, bytes, bytes, int64)` tuple —
/// return code, captured stdout and stderr, timed-out flag — via the four
/// infallible field getters and the tuple aggregate path (intern + StructNew +
/// FieldSet). The captures are `bytes` (#2054), so the IR carries `Ty::Bytes`.
fn unpack_proc_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let mut vals = Vec::new();
    for (func, ty) in [
        ("zap_process_result_code", Ty::I64),
        ("zap_process_result_stdout", Ty::Bytes),
        ("zap_process_result_stderr", Ty::Bytes),
        ("zap_process_result_timed_out", Ty::I64),
    ] {
        let d = lowerer.new_value(ty);
        lowerer.emit(Inst::Call {
            dest: Some(d),
            func: func.to_string(),
            args: vec![h],
        });
        vals.push(d);
    }
    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::I64, Ty::Bytes, Ty::Bytes, Ty::I64]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in vals.into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    (dest, Ty::Struct(sid))
}

/// Lower the internal `_run` / `_run_shell` primitive (the prelude run family,
/// #2045): its 15 positional arguments, with the shell flag inserted after
/// `cmd`, to the single `zap_process_exec` entry point. The spawn may raise
/// (spawn failure, cancellation), so it is an invoke.
fn lower_run(
    lowerer: &mut FnLower,
    is_shell: bool,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    if args.len() != 15 {
        return Err(err("process._run takes 15 arguments"));
    }
    let mut vals = lower_args(lowerer, args)?;
    let flag = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::IConst {
        dest: flag,
        val: i64::from(is_shell),
    });
    vals.insert(1, flag);
    let h = lowerer.new_value(Ty::Ptr);
    lowerer.throwing_call(Some(h), "zap_process_exec", vals);
    Ok(unpack_proc_tuple(lowerer, h))
}

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    // (runtime symbol, return type or None for void, may raise)
    let (func, ret, throwing): (&str, Option<Ty>, bool) = match method {
        "_run" => return Ok(Some(lower_run(lowerer, false, args)?)),
        "_run_shell" => return Ok(Some(lower_run(lowerer, true, args)?)),
        // Streaming primitives (prelude `Popen`). Reads, writes, waits and the
        // spawn park or raise, so they are invokes; output is binary `bytes`,
        // so the IR carries `Ty::Bytes` (the #1074 class, D-0241).
        "_popen_spawn" => ("zap_popen_spawn", Some(Ty::I64), true),
        "_popen_write" => ("zap_popen_write", Some(Ty::I64), true),
        "_popen_close_stream" => ("zap_popen_close_stream_at", None, false),
        "_popen_close" => ("zap_popen_close", None, false),
        "_popen_read" => ("zap_popen_read", Some(Ty::Bytes), true),
        "_popen_read1" => ("zap_popen_read1", Some(Ty::Bytes), true),
        "_popen_readline" => ("zap_popen_readline", Some(Ty::Bytes), true),
        "_popen_fileno" => ("zap_popen_fileno", Some(Ty::I64), true),
        "_popen_piped" => ("zap_popen_piped", Some(Ty::I64), false),
        "_popen_communicate" => ("zap_popen_communicate", Some(Ty::I64), true),
        "_popen_take" => ("zap_popen_take", Some(Ty::Bytes), false),
        "_popen_poll" => ("zap_popen_poll", Some(Ty::I64), false),
        "_popen_exited" => ("zap_popen_exited", Some(Ty::I64), false),
        "_popen_wait" => ("zap_popen_wait", Some(Ty::I64), true),
        "_popen_returncode" => ("zap_popen_returncode", Some(Ty::I64), true),
        "_popen_pid" => ("zap_popen_pid", Some(Ty::I64), false),
        // `sig` is a `Signal` (Zap's portable numbering); the runtime maps it
        // to the native number.
        "_popen_signal" => {
            if args.len() != 2 {
                return Err(err("process._popen_signal takes 2 arguments"));
            }
            let (h, ht) = lowerer.expr(&args[0].value)?;
            let h = lowerer.coerce(h, ht, Ty::I64);
            let (sig, st) = lowerer.expr(&args[1].value)?;
            let sig = lowerer.coerce(sig, st, Ty::I64);
            return Ok(Some(call_void(
                lowerer,
                "zap_popen_signal",
                vec![h, sig],
                true,
            )));
        }
        _ => return Ok(None),
    };
    let a = lower_args(lowerer, args)?;
    Ok(Some(match ret {
        Some(ty) => call_ret(lowerer, func, a, ty, throwing),
        None => call_void(lowerer, func, a, throwing),
    }))
}
