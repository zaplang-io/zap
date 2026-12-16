//! #2473: a stdlib surface whose prelude implementation was dropped because a
//! user type shadows a prelude type it is built on names the colliding user
//! type — never an internal helper (`call to unknown function
//! '__concurrent_executor'`). The direct collision (a user type taking the
//! surface's own backing name) keeps naming that type. Host-only sema checks.

use zapc_sema::check_str;

#[track_caller]
fn errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{perrs:?} {lerrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

fn program(ty: &str) -> String {
    format!(
        "import concurrent\n\nstruct {ty}:\n    int64 zzq\n\ndef main():\n    print({ty}(1).zzq)\n    auto ex = concurrent.ThreadPoolExecutor()\n    print(ex)\n"
    )
}

#[test]
fn indirect_collision_names_the_user_type() {
    for ty in ["FuturesFuture", "FuturesWaiter", "FuturesMapIterator"] {
        let errs = errors(&program(ty));
        assert!(
            errs.iter().any(|(c, m)| c == "ZAP3003"
                && m.contains("concurrent.ThreadPoolExecutor is unavailable")
                && m.contains(&format!("'{ty}'"))),
            "{ty}: {errs:?}"
        );
        assert!(
            !errs.iter().any(|(_, m)| m.contains("__concurrent")),
            "{ty}: internal helper leaked: {errs:?}"
        );
    }
}

#[test]
fn direct_collision_names_the_shadowing_type() {
    let errs = errors(&program("FuturesThreadPoolExecutor"));
    assert!(
        errs.iter()
            .any(|(c, m)| c == "ZAP3003"
                && m.contains("a user type named 'FuturesThreadPoolExecutor'")),
        "{errs:?}"
    );
}

#[test]
fn no_collision_is_clean() {
    let errs = errors(&program("Unrelated"));
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn direct_queue_collision_is_unchanged() {
    let errs = errors(
        "import concurrent\n\nstruct Queue:\n    int64 n\n\ndef main():\n    concurrent.Queue[int64] q = concurrent.Queue()\n    print(Queue(1).n)\n",
    );
    assert!(
        errs.iter()
            .any(|(c, m)| c == "ZAP3003" && m.contains("a user type named 'Queue'")),
        "{errs:?}"
    );
}
