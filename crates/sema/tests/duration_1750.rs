//! `Duration` timedelta-parity surface — sema shape/type checks (#1750).
//! Host-only (parse + sema), no LLVM. The runtime values are covered by the
//! `zapdatetime_c` C unit test; this pins the type-level surface: the combined
//! `time.duration(...)` constructor, the normalized accessors, and the new
//! operators (`-d`, `2 * d`, `d % d2`).

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}",
    );
}

fn prog(body: &str) -> String {
    format!("import time\ndef f():\n{body}\n")
}

#[test]
fn duration_constructor_keyword_components() {
    assert_ok(&prog(
        "    auto d = time.duration(days=1, hours=2, minutes=3)\n",
    ));
    assert_ok(&prog(
        "    auto d = time.duration(weeks=1, days=1, hours=1, minutes=1, seconds=1, milliseconds=1, microseconds=1, nanoseconds=1)\n",
    ));
    assert_ok(&prog("    auto d = time.duration()\n")); // all default 0
                                                        // unknown component / positional / non-int rejected
    assert_code(
        &prog("    auto d = time.duration(fortnights=1)\n"),
        "ZAP4023",
    );
    assert_code(&prog("    auto d = time.duration(1)\n"), "ZAP4023");
    assert_code(&prog("    auto d = time.duration(days=\"x\")\n"), "ZAP4024");
    assert_code(
        &prog("    auto d = time.duration(days=1, days=2)\n"),
        "ZAP4023",
    );
}

#[test]
fn duration_accessors_return_types() {
    // Accessors are Duration methods (the module-level time.seconds/micros are
    // the unit constructors), returning the Python-normalized components.
    assert_ok(&prog(
        "    auto d = time.seconds(90061)\n    int64 dd = d.days()\n    int64 ss = d.seconds()\n    int64 us = d.microseconds()\n    float64 t = d.total_seconds()\n",
    ));
}

#[test]
fn duration_operators() {
    // -d, 2 * d (reflected), d * 2, d - d2, d + d2, d % d2.
    assert_ok(&prog(
        "    auto d = time.seconds(5)\n    auto e = time.seconds(2)\n    \
         Duration a = -d\n    Duration b = 2 * d\n    Duration c = d * 2\n    \
         Duration g = d - e\n    Duration h = d + e\n    Duration m = d % e\n",
    ));
}
