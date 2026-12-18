//! `process` module — lowering facet (ticket #97, D-0056; subprocess
//! ergonomics #976, D-0237).
//!
//! The internal `_run` / `_run_shell` primitives (behind the prelude `run` /
//! `check_run` / `run_shell`) lower to `zap_process_exec`, which spawns, feeds
//! optional stdin, captures (pipes drained concurrently on POSIX), waits (parked;
//! an optional timeout SIGKILLs on expiry) and returns a GC `ZapProc` handle;
//! three infallible getters unpack its fields into a `(int64, str, str)` tuple
//! (the same aggregate path as a tuple literal). The spawn may raise (spawn
//! failure, `TimeoutError`, cancellation, and check's non-zero `RuntimeError`),
//! so it is emitted with `throwing_call`.
//!
//! The internal `_popen_*` primitives (prelude `Popen` only) lower to the
//! `zap_popen_*` streaming runtime: non-blocking pipe reads/writes park on the
//! netpoller. The ones that can raise (spawn, write, read, wait, returncode) use
//! `throwing_call`.

use zapc_syntax::ast;

use super::support::{call_ret, call_void, lower_args};
use super::ModuleLower;
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower {
    name: "process",
    lower,
};

/// Unpack a `ZapProc` handle into a `(int64, str, str)` tuple via the three
/// infallible field getters and the tuple aggregate path (intern + StructNew +
/// FieldSet) — shared by `run` / `check_run` / `run_shell`.
fn unpack_proc_tuple(lowerer: &mut FnLower, h: Value) -> (Value, Ty) {
    let code = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(code),
        func: "zap_process_result_code".to_string(),
        args: vec![h],
    });
    let out = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(out),
        func: "zap_process_result_stdout".to_string(),
        args: vec![h],
    });
    let errv = lowerer.new_value(Ty::Ptr);
    lowerer.emit(Inst::Call {
        dest: Some(errv),
        func: "zap_process_result_stderr".to_string(),
        args: vec![h],
    });

    let sid = lowerer
        .ctx
        .tuples
        .borrow_mut()
        .intern(vec![Ty::I64, Ty::Ptr, Ty::Ptr]);
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [code, out, errv].into_iter().enumerate() {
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
/// #2045): `(cmd, env, cwd, timeout, has_timeout, input, has_input, capture,
/// merge, check)` with the shell flag inserted after `cmd`, to the single
/// `zap_process_exec` entry point. The spawn may raise (spawn failure, timeout,
/// cancellation, check's non-zero exit), so it is an invoke.
fn lower_run(
    lowerer: &mut FnLower,
    is_shell: bool,
    args: &[ast::Arg],
) -> Result<(Value, Ty), LowerError> {
    if args.len() != 10 {
        return Err(err("process._run takes 10 arguments"));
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
    Ok(Some(match method {
        "_run" => lower_run(lowerer, false, args)?,
        "_run_shell" => lower_run(lowerer, true, args)?,

        // --- streaming primitives (prelude `Popen`) ------------------------
        // _popen_spawn(argv, env, cwd, flags) -> int64 handle (a stable non-GC
        // address). Raises on spawn failure (and on Windows, unsupported).
        "_popen_spawn" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_spawn", a, Ty::I64, true)
        }
        // _popen_write(h, data) -> int64 bytes written. May raise (broken pipe).
        "_popen_write" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_write", a, Ty::I64, true)
        }
        // _popen_close_stdin(h).
        "_popen_close_stdin" => {
            let a = lower_args(lowerer, args)?;
            call_void(lowerer, "zap_popen_close_stdin", a, false)
        }
        // _popen_read(h, which, maxn) -> bytes. May raise (read error / cancel).
        // Subprocess output is binary `bytes` (sema agrees), so the IR must carry
        // `Ty::Bytes`, not a bare `str` `Ty::Ptr` — otherwise `len()` on the read
        // would count UTF-8 codepoints, not bytes (the #1074 class, D-0241).
        "_popen_read" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_read", a, Ty::Bytes, true)
        }
        // _popen_read_all(h, which) -> bytes. May raise.
        "_popen_read_all" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_read_all", a, Ty::Bytes, true)
        }
        // _popen_poll(h) -> int64 (1 once exited). Infallible.
        "_popen_poll" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_poll", a, Ty::I64, false)
        }
        // _popen_exited(h) -> int64 (1 if already reaped). Infallible.
        "_popen_exited" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_exited", a, Ty::I64, false)
        }
        // _popen_close(h). Infallible.
        "_popen_close" => {
            let a = lower_args(lowerer, args)?;
            call_void(lowerer, "zap_popen_close", a, false)
        }
        // _popen_wait(h) -> int64. May raise (cancellation, wait error).
        "_popen_wait" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_wait", a, Ty::I64, true)
        }
        // _popen_returncode(h) -> int64. Raises RuntimeError if still running.
        "_popen_returncode" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_returncode", a, Ty::I64, true)
        }
        // _popen_pid(h) -> int64. Infallible.
        "_popen_pid" => {
            let a = lower_args(lowerer, args)?;
            call_ret(lowerer, "zap_popen_pid", a, Ty::I64, false)
        }
        // _popen_signal(h, sig) — terminate(15) / kill(9).
        "_popen_signal" => {
            let a = lower_args(lowerer, args)?;
            call_void(lowerer, "zap_popen_signal", a, false)
        }
        _ => return Ok(None),
    }))
}
