//! `process` module — runtime-symbol declarations (ticket #97, D-0056;
//! subprocess ergonomics #976, D-0237).
//!
//! Blocking capture: `zap_process_exec` backs the prelude run family; four
//! getters unpack the handle into the `(int64, bytes, bytes, int64)` tuple.
//! The `process` failure types (#2053) are built by
//! `zap_called_process_error_new` / `zap_timeout_expired_new` and read back
//! through the `zap_subprocess_error_*` getters. See `os_fs.inc.c`.
//!
//! Streaming: `zap_popen_*` over the opaque `ZapPopen` handle (returned as
//! `bytes`). The reads/writes park on the netpoller (POSIX).

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let f = cg.ctx.f64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());

    // _run / _run_shell: (cmd, is_shell, env, has_env, cwd, timeout_s,
    // has_timeout, input, has_input, stdin, stdout, stderr, executable,
    // pass_fds, sflags, pgid) -> ZapProc*.
    cg.declare_rt(
        "zap_process_exec",
        &[
            p.into(),
            i.into(),
            p.into(),
            i.into(),
            p.into(),
            f.into(),
            i.into(),
            p.into(),
            i.into(),
            i.into(),
            i.into(),
            i.into(),
            p.into(),
            p.into(),
            i.into(),
            i.into(),
        ],
        Some(p.into()),
    );
    cg.declare_rt("zap_process_result_code", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_process_result_timed_out", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_process_result_stdout", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_process_result_stderr", &[p.into()], Some(p.into()));

    // #2053: the structured failures and their payload getters.
    cg.declare_rt(
        "zap_called_process_error_new",
        &[i.into(), p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_timeout_expired_new",
        &[p.into(), f.into(), p.into(), p.into()],
        Some(p.into()),
    );
    for name in [
        "zap_subprocess_error_cmd",
        "zap_subprocess_error_output",
        "zap_subprocess_error_stderr",
    ] {
        cg.declare_rt(name, &[p.into()], Some(p.into()));
    }
    cg.declare_rt(
        "zap_subprocess_error_returncode",
        &[p.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_subprocess_error_timeout", &[p.into()], Some(f.into()));

    // Streaming Popen handle: a stable non-GC int64 address (not a GC pointer),
    // so every entry point takes/returns the handle as `i64`.
    // (argv, env, has_env, cwd, stdin, stdout, stderr, executable, pass_fds,
    // sflags, pgid, text) -> handle.
    cg.declare_rt(
        "zap_popen_spawn",
        &[
            p.into(),
            p.into(),
            i.into(),
            p.into(),
            i.into(),
            i.into(),
            i.into(),
            p.into(),
            p.into(),
            i.into(),
            i.into(),
            i.into(),
        ],
        Some(i.into()),
    );
    cg.declare_rt("zap_popen_write", &[i.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_popen_close_stream_at", &[i.into(), i.into()], None);
    cg.declare_rt("zap_popen_close", &[i.into()], None);
    for name in ["zap_popen_read", "zap_popen_read1", "zap_popen_readline"] {
        cg.declare_rt(name, &[i.into(), i.into(), i.into()], Some(p.into()));
    }
    cg.declare_rt("zap_popen_fileno", &[i.into(), i.into()], Some(i.into()));
    cg.declare_rt("zap_popen_piped", &[i.into(), i.into()], Some(i.into()));
    cg.declare_rt(
        "zap_popen_communicate",
        &[i.into(), p.into(), i.into(), f.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_popen_take", &[i.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_popen_poll", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_popen_exited", &[i.into()], Some(i.into()));
    cg.declare_rt(
        "zap_popen_wait",
        &[i.into(), f.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_popen_returncode", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_popen_pid", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_popen_signal", &[i.into(), i.into()], None);
}
