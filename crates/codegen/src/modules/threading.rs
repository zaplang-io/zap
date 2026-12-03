//! `threading` module — runtime-symbol declarations (ticket #175).
//!
//! The Python-`threading`-shaped OS-thread compat surface. `Thread` handles and
//! the sync-primitive handles are opaque GC pointers (`ptr`); a `daemon` flag is
//! an `int64` C boolean; a timeout is an `f64` (seconds) and the timed waits
//! return an `int64` C boolean. The C implementations live in the "threading"
//! section of `zaprt.c`, built on the #172 LockOSThread substrate and the
//! scheduler's shared park/wake primitive. `_unpin` reuses the `runtime`
//! module's `zap_runtime_unlock_os_thread` (declared there, not here).

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let f = cg.ctx.f64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    for name in ["zap_thread_lock_locked", "zap_thread_rlock_locked"] {
        cg.declare_rt(name, &[p.into()], Some(i.into()));
    }
    for name in [
        "zap_rlock_lock_timeout",
        "zap_cond_acquire_timeout",
        "zap_cond_wait_timeout",
    ] {
        cg.declare_rt(name, &[p.into(), f.into()], Some(i.into()));
    }
    cg.declare_rt("zap_cond_with_lock", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_sem_release_n", &[p.into(), i.into()], None);
    cg.declare_rt("zap_threading_validate_timeout", &[f.into()], None);
    // Thread lifecycle.
    cg.declare_rt("zap_thread_lock_release", &[p.into()], None);
    cg.declare_rt("zap_thread_new", &[], Some(p.into()));
    cg.declare_rt("zap_thread_register", &[p.into(), i.into()], None);
    cg.declare_rt("zap_thread_finish", &[p.into(), i.into()], None);
    cg.declare_rt("zap_thread_join", &[p.into()], None);
    cg.declare_rt(
        "zap_thread_join_timeout",
        &[p.into(), f.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_thread_is_alive", &[p.into()], Some(i.into()));
    // Dedicated-OS-thread pin (threading-compat, not counted in the #172 join
    // barrier). Unpin reuses runtime::zap_runtime_unlock_os_thread.
    cg.declare_rt("zap_threading_pin", &[], None);
    cg.declare_rt("zap_thread_enter", &[p.into()], None);
}
