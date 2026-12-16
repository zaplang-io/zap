//! `gc` module — sema facet (ticket #77, D-0058).

use zapc_syntax::ast::Arg;
use zapc_syntax::span::Span;

use super::{expect_argc, ModuleCheck};
use crate::{Checker, Ty};

pub(super) const MODULE: ModuleCheck = ModuleCheck { name: "gc", check };

fn check(checker: &mut Checker, method: &str, args: &[Arg], span: Span) -> Option<Ty> {
    match method {
        // gc.collect(): force a full collection.
        "collect" => {
            expect_argc(checker, "gc", "collect", args, 0, span);
            Some(Ty::Unit)
        }
        // gc.stats() -> MemStats: heap/live/free bytes, GC count, #coroutines.
        "stats" => {
            expect_argc(checker, "gc", "stats", args, 0, span);
            Some(Ty::Named("MemStats".to_string(), vec![]))
        }
        // gc.disable(): turn OFF automatic collection process-wide (#2082). An
        // explicit gc.collect() still collects; a hard memory limit still aborts.
        "disable" => {
            expect_argc(checker, "gc", "disable", args, 0, span);
            Some(Ty::Unit)
        }
        // gc.enable(): turn automatic collection back on (#2082).
        "enable" => {
            expect_argc(checker, "gc", "enable", args, 0, span);
            Some(Ty::Unit)
        }
        // gc.isenabled() -> bool: whether automatic collection is on (#2082).
        "isenabled" => {
            expect_argc(checker, "gc", "isenabled", args, 0, span);
            Some(Ty::Bool)
        }
        // gc.get_count() -> int64: bytes allocated since the last collection
        // (the Zap analogue of Python's per-generation allocation counts; #2082).
        "get_count" => {
            expect_argc(checker, "gc", "get_count", args, 0, span);
            Some(Ty::Int64)
        }
        _ => None,
    }
}
