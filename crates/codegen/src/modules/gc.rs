//! `gc` module — runtime-symbol declarations (ticket #77, D-0058).
//!
//! The `gc` module entry points over the collector: `zap_gc_collect()` forces a
//! collection; `zap_gc_mem_stats(heap, live, free, gc_count)` fills `gc.stats()`'s
//! `MemStats` byte/count fields from one consistent snapshot (#2080), and
//! `zap_gc_stats(heap, live)` is the two-field backend-agnostic form the SIGUSR1
//! handler and coroutine dump use. `zap_gc_finalizer_selftest` is a
//! finalizer integration-test hook (ticket #92, gc-immix): it exercises the
//! precise collector's register + post-mark finalizer queue and returns the
//! number of finalizers that ran. See `zaprt.c` / `zapgc.inc.c`.

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(inkwell::AddressSpace::default());
    cg.declare_rt("zap_gc_collect", &[], None);
    cg.declare_rt("zap_gc_stats", &[p.into(), p.into()], None);
    cg.declare_rt(
        "zap_gc_mem_stats",
        &[p.into(), p.into(), p.into(), p.into()],
        None,
    );
    cg.declare_rt("zap_gc_count", &[], Some(i.into()));
    // Automatic-collection control (#2082): disable/enable are void, is_enabled
    // and bytes_since return an i64 word.
    cg.declare_rt("zap_gc_disable", &[], None);
    cg.declare_rt("zap_gc_enable", &[], None);
    cg.declare_rt("zap_gc_is_enabled", &[], Some(i.into()));
    cg.declare_rt("zap_gc_bytes_since", &[], Some(i.into()));
    cg.declare_rt("zap_gc_finalizer_selftest", &[], Some(i.into()));
}
