//! `sys` module — runtime-symbol declarations (ticket #97, D-0056).
//!
//! `sys.argv()` -> list[str], `sys.exit(code)`, `sys.platform()` -> str. The
//! stdio handles (`sys.std{in,out,err}_fd()`) are the constants 0/1/2 emitted
//! inline by the lowerer, so they declare no runtime symbol. See `zaprt.c`.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    cg.declare_rt("zap_sys_argv", &[], Some(p.into()));
    cg.declare_rt("zap_sys_exit", &[i.into()], None);
    cg.declare_rt("zap_sys_exit_message", &[p.into()], None);
    cg.declare_rt("zap_sys_platform", &[], Some(p.into()));
    cg.declare_rt("zap_sys_executable", &[], Some(p.into()));
    // CPU-feature introspection (#943, epic #139). cpu_has takes a str (ptr) and
    // returns an i64 0/1; cpu_source returns a str (ptr); cpu_sve_vl returns i64.
    cg.declare_rt("zap_sys_cpu_has", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_sys_cpu_source", &[], Some(p.into()));
    cg.declare_rt("zap_sys_cpu_sve_vl", &[], Some(i.into()));
    // Standard streams as objects (#1035, D-0217): stdin/stdout/stderr return an
    // opaque handle (ptr); write(stream, data) -> int64 bytes written.
    cg.declare_rt("zap_sys_stdin", &[], Some(p.into()));
    cg.declare_rt("zap_sys_stdout", &[], Some(p.into()));
    cg.declare_rt("zap_sys_stderr", &[], Some(p.into()));
    cg.declare_rt("zap_print_options", &[i.into(), p.into(), i.into()], None);
    // #1801: raise a failed plain-print write (stdout error flag) at the print.
    cg.declare_rt("zap_print_check", &[], None);
    cg.declare_rt("zap_sys_flush", &[p.into()], None);
    cg.declare_rt("zap_sys_write", &[p.into(), p.into()], Some(i.into()));
    // #1811: StdStream.fileno().
    cg.declare_rt("zap_sys_stream_fileno", &[p.into()], Some(i.into()));
    // Hidden line input (#1684): getpass(prompt: str) -> str. Throwing (OSError
    // when stdin is not a terminal, EOFError at end-of-input).
    cg.declare_rt("zap_sys_getpass", &[p.into()], Some(p.into()));
}
