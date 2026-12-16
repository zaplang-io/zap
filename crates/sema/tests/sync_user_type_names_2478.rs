//! #2478: a user type named like an internal sync handle type (`SyncMutex`,
//! `SyncCondition`, …) is an ordinary user type. Before #2478 it hijacked every
//! `sync.Mutex` / `sync.Condition` / … annotation inside the prelude, so the
//! program got spurious errors located in prelude code (a bogus `7:1` span in
//! the user's file) next to a "builtin sync.Mutex type is shadowed" error. The
//! internal names are now unspellable (`$SyncMutex`), and diagnostics name the
//! source spelling (`sync.Mutex`). Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String, usize)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start as usize))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

const NAMES: &[&str] = &[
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

#[test]
fn issue_repro_compiles_cleanly() {
    assert_ok(
        "struct SyncMutex:\n    int64 z\n\ndef main():\n    auto m = sync.Mutex()\n    print(SyncMutex(1).z)\n",
    );
}

#[test]
fn every_internal_name_is_a_free_user_type_name() {
    // The whole sync / threading surface keeps working next to the user type.
    for name in NAMES {
        let src = format!(
            "struct {name}:\n    int64 z\n\n    def get(self) -> int64:\n        return self.z\n\n\
             def main():\n    print({name}(4).get())\n    auto m = sync.Mutex()\n    with m:\n        print(1)\n\
             \x20   auto rw = sync.RWMutex()\n    auto wg = sync.WaitGroup()\n    wg.add(1)\n    wg.done()\n\
             \x20   auto o = sync.Once()\n    auto rl = sync.RLock()\n    auto ev = sync.Event()\n    ev.set()\n\
             \x20   auto se = sync.Semaphore(2)\n    auto c = sync.Condition()\n    auto lk = threading.Lock()\n\
             \x20   print(lk.acquire())\n    lk.release()\n    print(rw)\n    print(o)\n    print(rl)\n    print(se)\n    print(c)\n"
        );
        let errs = sema_errors(&src);
        assert!(errs.is_empty(), "user type {name}: {errs:?}");
    }
}

#[test]
fn sync_annotations_in_user_code_still_resolve_with_a_colliding_user_type() {
    assert_ok(
        "struct SyncCondition:\n    str tag\n\n\
         def wait_on(sync.Condition c) -> bool:\n    return True\n\n\
         def main():\n    sync.Condition c = sync.Condition()\n    print(wait_on(c))\n    print(SyncCondition(\"t\").tag)\n",
    );
}

#[test]
fn the_user_type_is_not_a_sync_handle() {
    // Passing the user's `SyncMutex` where a `sync.Mutex` is expected is an
    // ordinary type error naming both types by their source spelling.
    let src = "struct SyncMutex:\n    int64 z\n\n\
               def take(sync.Mutex m):\n    print(1)\n\n\
               def main():\n    take(SyncMutex(1))\n";
    let errs = sema_errors(src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    let (code, msg, at) = &errs[0];
    assert_eq!(code, "ZAP4021", "{errs:?}");
    assert!(
        msg.contains("SyncMutex") && msg.contains("sync.Mutex"),
        "{msg}"
    );
    assert_eq!(*at, src.find("SyncMutex(1)").unwrap());
}

#[test]
fn a_sync_handle_is_not_the_user_type() {
    let src = "struct SyncEvent:\n    int64 z\n\n\
               def take(SyncEvent e):\n    print(e.z)\n\n\
               def main():\n    take(sync.Event())\n";
    let errs = sema_errors(src);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].1.contains("sync.Event"), "{errs:?}");
    assert!(!errs[0].1.contains('$'), "internal name leaked: {errs:?}");
}

#[test]
fn diagnostics_never_show_the_internal_dollar_name() {
    let src = "def main():\n    int64 x = sync.Mutex()\n";
    let errs = sema_errors(src);
    assert!(!errs.is_empty());
    for (_, msg, _) in &errs {
        assert!(!msg.contains('$'), "internal name leaked: {msg}");
    }
    assert!(
        errs.iter().any(|(_, m, _)| m.contains("sync.Mutex")),
        "{errs:?}"
    );
}
