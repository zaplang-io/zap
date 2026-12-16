//! #2478: the prelude's internal synchronization handle types are unspellable
//! `$Sync*` names. The prelude source spells them `SyncMutex`, … and the
//! identifier tokens are renamed before the prelude is parsed, so a user type
//! named `SyncMutex` (or any of the others) is an ordinary user type: it shadows
//! nothing and drops no prelude item, and every `sync.X` annotation inside the
//! prelude keeps resolving to the internal handle.

use std::collections::HashSet;

use zapc_syntax::ast::{Item, Module};
use zapc_syntax::parser::{parse_str, prelude_items, prelude_type_names, with_prelude};
use zapc_syntax::seam::{is_sync_type, prelude_internal_type, sync_source_name, sync_type};

const OLD_NAMES: &[&str] = &[
    "SyncMutex",
    "SyncRWMutex",
    "SyncWaitGroup",
    "SyncOnce",
    "SyncRLock",
    "SyncEvent",
    "SyncSemaphore",
    "SyncCondition",
    "SyncReadGuard",
    "SyncWriteGuard",
];

const SURFACE: &[(&str, &str)] = &[
    ("sync.Mutex", "$SyncMutex"),
    ("sync.RWMutex", "$SyncRWMutex"),
    ("sync.WaitGroup", "$SyncWaitGroup"),
    ("sync.Once", "$SyncOnce"),
    ("sync.RLock", "$SyncRLock"),
    ("sync.Event", "$SyncEvent"),
    ("sync.Semaphore", "$SyncSemaphore"),
    ("sync.Condition", "$SyncCondition"),
];

fn parse(src: &str) -> Module {
    let (m, perrs, lerrs) = parse_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    m
}

fn type_names(m: &Module) -> Vec<String> {
    m.items
        .iter()
        .filter_map(|it| match it {
            Item::Struct(s) => Some(s.name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn surface_names_map_to_unspellable_internal_names() {
    for (surface, internal) in SURFACE {
        assert_eq!(sync_type(surface), Some(*internal), "{surface}");
        assert!(is_sync_type(internal), "{internal}");
        assert_eq!(sync_source_name(internal), Some(*surface), "{internal}");
        assert!(internal.starts_with('$'));
    }
}

#[test]
fn the_old_spellings_are_no_longer_sync_types() {
    for old in OLD_NAMES {
        assert!(!is_sync_type(old), "{old}");
        assert_eq!(sync_source_name(old), None, "{old}");
        assert_eq!(
            prelude_internal_type(old),
            Some(format!("${old}").as_str()),
            "{old}"
        );
    }
    assert_eq!(prelude_internal_type("Mutex"), None);
    assert_eq!(prelude_internal_type("$SyncMutex"), None);
    assert_eq!(sync_type("Mutex"), None);
    assert_eq!(sync_type("SyncMutex"), None);
}

#[test]
fn the_prelude_declares_only_the_internal_names() {
    let names: HashSet<String> = prelude_type_names().iter().cloned().collect();
    for old in OLD_NAMES {
        assert!(!names.contains(*old), "prelude still declares {old}");
        assert!(names.contains(&format!("${old}")), "prelude lacks ${old}");
    }
    // No prelude item mentions an old spelling anywhere (types, annotations,
    // constructor calls, return types).
    let dbg = format!("{:?}", prelude_items());
    for old in OLD_NAMES {
        assert!(
            !dbg.contains(&format!("\"{old}\"")),
            "prelude still references {old}"
        );
    }
}

#[test]
fn a_user_type_named_like_an_internal_sync_type_drops_nothing() {
    let base_src = "def main():\n    auto m = sync.Mutex()\n    auto l = threading.Lock()\n    print(l)\n    print(m)\n";
    let base: HashSet<String> = type_names(&with_prelude(&parse(base_src)))
        .into_iter()
        .collect();
    assert!(base.contains("$SyncMutex"), "{base:?}");
    for old in OLD_NAMES {
        let src = format!("struct {old}:\n    int64 z\n\n{base_src}");
        let m = with_prelude(&parse(&src));
        let names = type_names(&m);
        // The user's own type is kept (exactly once) ...
        assert_eq!(
            names.iter().filter(|n| n.as_str() == *old).count(),
            1,
            "{old}: {names:?}"
        );
        // ... and every prelude type of the collision-free program survives.
        for b in &base {
            assert!(names.contains(b), "user `{old}` dropped prelude type {b}");
        }
    }
}

#[test]
fn a_user_source_cannot_spell_an_internal_name() {
    let (_, _, lerrs) = parse_str("struct $SyncMutex:\n    int64 z\n");
    assert!(
        !lerrs.is_empty(),
        "`$SyncMutex` must not lex as an identifier"
    );
}
