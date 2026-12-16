//! #2473: when a user type shadows a prelude type, `with_prelude` drops the
//! shadowed prelude type and — to a fixpoint — every prelude item that depends
//! on a dropped item, **functions included**. Before #2473 the fixpoint only
//! propagated through type names, so a prelude function or method that called a
//! dropped prelude function survived and failed with `ZAP3001: unknown name
//! '<internal helper>'`; and the dependency test was a Debug-substring match,
//! so an attribute name after a module qualifier (`sync.Condition()`) counted
//! as a mention of a user type named `Condition`.
//!
//! The invariant pinned here, for EVERY prelude type: after shadowing it, no
//! kept item references a prelude function that was dropped.

use std::collections::HashSet;

use zapc_syntax::ast::{Item, Module};
use zapc_syntax::parser::{parse_str, prelude_items, prelude_type_names, with_prelude};

fn parse(src: &str) -> Module {
    let (m, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    m
}

fn prelude_fn_names() -> HashSet<String> {
    prelude_items()
        .into_iter()
        .filter_map(|it| match it {
            Item::Function(f) => Some(f.name),
            _ => None,
        })
        .collect()
}

fn defined_fns(m: &Module) -> HashSet<String> {
    m.items
        .iter()
        .filter_map(|it| match it {
            Item::Function(f) => Some(f.name.clone()),
            _ => None,
        })
        .collect()
}

/// The prelude functions referenced (as a bare name: a call or a function
/// value) by any item of `m` but not defined in `m`.
fn dangling(m: &Module, prelude_fns: &HashSet<String>) -> Vec<String> {
    let defined = defined_fns(m);
    let dbg = format!("{:?}", m.items);
    let mut out: Vec<String> = prelude_fns
        .iter()
        .filter(|f| !defined.contains(*f))
        .filter(|f| dbg.contains(&format!("Name(\"{f}\"")))
        .cloned()
        .collect();
    out.sort();
    out
}

/// A user program shadowing `ty` that pulls in the full prelude.
fn shadowing_program(ty: &str) -> String {
    format!(
        "import concurrent\n\nstruct {ty}:\n    int64 zzq\n\ndef main():\n    print({ty}(1).zzq)\n    auto ex = concurrent.ThreadPoolExecutor()\n    print(ex)\n"
    )
}

#[test]
fn shadowing_any_prelude_type_leaves_no_dangling_prelude_function() {
    let prelude_fns = prelude_fn_names();
    // An internal `$Name` (#2478) is unspellable, so no user type can shadow it.
    let mut types: Vec<&String> = prelude_type_names()
        .iter()
        .filter(|n| !n.starts_with('$'))
        .collect();
    types.sort();
    assert!(types.len() > 20, "prelude type set looks empty: {types:?}");
    let mut failures = Vec::new();
    for ty in types {
        let m = with_prelude(&parse(&shadowing_program(ty)));
        let d = dangling(&m, &prelude_fns);
        if !d.is_empty() {
            failures.push(format!("{ty}: {d:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "dangling prelude helpers:\n{}",
        failures.join("\n")
    );
}

#[test]
fn shadowing_a_futures_type_drops_the_executor_factory_chain() {
    // The executor factory builds a `FuturesFuture`; shadowing that type must
    // drop the factory AND everything that calls it.
    let m = with_prelude(&parse(&shadowing_program("FuturesFuture")));
    let defined = defined_fns(&m);
    assert!(!defined.contains("__concurrent_executor"), "factory kept");
    assert!(dangling(&m, &prelude_fn_names()).is_empty());
}

/// The prelude functions the same program injects with no collision.
fn baseline_fns() -> HashSet<String> {
    defined_fns(&with_prelude(&parse(
        "import concurrent\n\ndef main():\n    auto ex = concurrent.ThreadPoolExecutor()\n    print(ex)\n",
    )))
}

#[test]
fn no_collision_keeps_every_injected_prelude_function() {
    let base = baseline_fns();
    assert!(base.contains("__concurrent_executor"), "{base:?}");
    let m = with_prelude(&parse(&shadowing_program("NotAPreludeType")));
    let defined = defined_fns(&m);
    for f in &base {
        assert!(
            defined.contains(f),
            "prelude function {f} dropped without a collision"
        );
    }
}

#[test]
fn a_user_type_named_like_a_module_attribute_drops_nothing() {
    // `Condition`/`Event`/`Lock` appear in the prelude only as module
    // attributes (`sync.Condition()`) or string text, never as a prelude type
    // name, so a user type of that name drops no prelude function.
    let base = baseline_fns();
    for ty in ["Condition", "Event", "Lock", "Semaphore", "Thread"] {
        if prelude_type_names().contains(ty) {
            continue;
        }
        let m = with_prelude(&parse(&shadowing_program(ty)));
        let defined = defined_fns(&m);
        for f in &base {
            assert!(
                defined.contains(f),
                "user `{ty}` dropped prelude function {f}"
            );
        }
    }
}
