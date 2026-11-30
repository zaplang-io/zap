//! `gc` module — lowering facet (ticket #77, D-0058).

use zapc_syntax::ast;

use super::{call0, ModuleLower};
use crate::ir::*;
use crate::lower::{err, FnLower, LowerError};

pub(super) const MODULE: ModuleLower = ModuleLower { name: "gc", lower };

fn lower(
    lowerer: &mut FnLower,
    method: &str,
    _args: &[ast::Arg],
) -> Result<Option<(Value, Ty)>, LowerError> {
    match method {
        "collect" => Ok(Some(call0(lowerer, "zap_gc_collect", Ty::Void))),
        "stats" => Ok(Some(lower_gc_stats(lowerer)?)),
        // Automatic-collection control (#2082). All zero-argument; the setters
        // are void, isenabled is a 0/1 word compared to 0 for an i1, get_count
        // returns the i64 bytes-since-last-collection.
        "disable" => Ok(Some(call0(lowerer, "zap_gc_disable", Ty::Void))),
        "enable" => Ok(Some(call0(lowerer, "zap_gc_enable", Ty::Void))),
        "isenabled" => Ok(Some(super::support::call_bool(
            lowerer,
            "zap_gc_is_enabled",
            vec![],
        ))),
        "get_count" => Ok(Some(call0(lowerer, "zap_gc_bytes_since", Ty::I64))),
        _ => Ok(None),
    }
}

/// Build a `MemStats` value struct from a single consistent runtime snapshot
/// (ticket #77, #2080). Field order matches the prelude's `MemStats`:
/// `heap_bytes, live_bytes, free_bytes, gc_count, coroutines`.
///
/// The four byte/count fields are filled by ONE call to `zap_gc_mem_stats`,
/// which reads `heap`, `live`, `free` and `gc_count` under a single heap-lock
/// acquisition into four stack slots. Reading them through four separate
/// getters (the pre-#2080 shape) re-snapshotted the heap on each call, so with
/// a concurrent allocation or a collection in between `live + free` need not
/// equal `heap` and `gc_count` could belong to a different cycle. `coroutines`
/// is a scheduler count independent of the heap snapshot, so it stays its own
/// call.
fn lower_gc_stats(lowerer: &mut FnLower) -> Result<(Value, Ty), LowerError> {
    let sid = *lowerer
        .ctx
        .ids
        .get("MemStats")
        .ok_or_else(|| err("MemStats struct unavailable (built-in prelude missing)"))?;
    // Four i64 out-param slots, hoisted to the entry block so they dominate the
    // loads below. The slots hold plain i64s (no GC pointers), so no rooting.
    let heap_slot = lowerer.entry_alloca(Ty::I64);
    let live_slot = lowerer.entry_alloca(Ty::I64);
    let free_slot = lowerer.entry_alloca(Ty::I64);
    let count_slot = lowerer.entry_alloca(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: None,
        func: "zap_gc_mem_stats".to_string(),
        args: vec![heap_slot, live_slot, free_slot, count_slot],
    });
    let heap = lowerer.load(heap_slot, Ty::I64);
    let live = lowerer.load(live_slot, Ty::I64);
    let free = lowerer.load(free_slot, Ty::I64);
    let count = lowerer.load(count_slot, Ty::I64);
    let coros = lowerer.new_value(Ty::I64);
    lowerer.emit(Inst::Call {
        dest: Some(coros),
        func: "zap_runtime_num_coroutines".to_string(),
        args: vec![],
    });
    let dest = lowerer.new_value(Ty::Struct(sid));
    lowerer.emit(Inst::StructNew { dest, sid });
    for (idx, val) in [heap, live, free, count, coros].into_iter().enumerate() {
        lowerer.emit(Inst::FieldSet {
            base: dest,
            sid,
            idx: idx as u32,
            val,
        });
    }
    Ok((dest, Ty::Struct(sid)))
}
