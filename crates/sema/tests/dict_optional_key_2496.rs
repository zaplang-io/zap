//! #2496: a `dict[Optional[K], V]` display admits a bare `K` key and `None`
//! (`{None: 1, 2: 3}`), and a bare `K` probes it (`k in d`, `d[k]`,
//! `d.get(k)`, `del d[k]`), like `set[Optional[T]]` (#2486). A key that is
//! not a `K` stays rejected. Host-only.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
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
fn assert_code(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}"
    );
}

fn prog(body: &str) -> String {
    format!("def main():\n{body}\n")
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(&prog(
        "    dict[Optional[int64], int64] a = {None: 1, 2: 3}\n    \
         dict[Optional[int64], int64] d = {}\n    d[None] = 1\n    d[2] = 3\n    \
         print(2 in d, d[2], a)",
    ));
}

#[test]
fn none_and_bare_keys_in_any_position() {
    for disp in [
        "{None: 1, 2: 3}",
        "{2: 3, None: 1}",
        "{None: 1}",
        "{2: 3}",
        "{None: 1, None: 2, 3: 4}",
    ] {
        assert_ok(&prog(&format!(
            "    dict[Optional[int64], int64] a = {disp}\n    print(len(a))"
        )));
    }
    assert_ok(&prog(
        "    dict[Optional[str], list[int64]] a = {None: [], \"k\": [1]}\n    print(len(a))",
    ));
}

#[test]
fn every_probe_takes_a_bare_key() {
    assert_ok(&prog(
        "    dict[Optional[int64], int64] d = {None: 1, 2: 3}\n    \
         print(2 in d, 5 not in d, None in d, d[2], d[None], d.get(2), d.get(7, 0))\n    \
         del d[2]\n    d[4] = 5\n    print(d)",
    ));
}

#[test]
fn wrong_key_types_are_rejected() {
    assert_code(
        &prog("    dict[Optional[int64], int64] a = {\"x\": 1}"),
        "ZAP4001",
        "dict[Optional[int64], int64]",
    );
    assert_code(
        &prog("    dict[Optional[int64], int64] d = {}\n    print(d.get(\"x\"))"),
        "ZAP4025",
        "dict.get() key has type str",
    );
}

#[test]
fn an_existing_dict_is_not_reinterpreted() {
    // #2493: a `dict[int64, V]` variable's keys are not stored as Optional.
    assert_code(
        &prog("    dict[int64, int64] k = {1: 2}\n    dict[Optional[int64], int64] a = k"),
        "ZAP4001",
        "#2493",
    );
}
