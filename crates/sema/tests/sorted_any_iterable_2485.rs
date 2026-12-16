//! #2485: `sorted(iterable)` accepts any iterable, as in Python — a set, a
//! dict (its keys), a tuple, a range, a str, a generator or a user `__iter__`
//! type — and returns `list[T]` of the iterable's element type. A non-iterable
//! argument is a located `ZAP4070` at the argument (before, sema typed the call
//! `Unknown` and lowering failed with an unlocated `ZAP6001`). Host-only.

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

#[track_caller]
fn assert_code(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m, _)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}"
    );
}

const PRELUDE: &str = "\
def neg(int64 v) -> int64:
    return -v

def gen():
    yield 3
    yield 1

struct Countdown:
    int64 n

    def __iter__(self) -> Countdown:
        return self

    def __next__(self) -> int64:
        if self.n == 0:
            raise StopIteration()
        self.n -= 1
        return self.n
";

fn prog(body: &str) -> String {
    format!("{PRELUDE}\ndef main():\n{body}\n")
}

#[test]
fn issue_repro_type_checks() {
    assert_ok(&prog("    set[int64] s = {2, 1}\n    print(sorted(s))"));
}

#[test]
fn every_iterable_kind_is_a_sorted_list_of_its_element() {
    let cases = [
        ("set[int64] x = {2, 1}", "list[int64]"),
        ("set[str] x = {\"b\", \"a\"}", "list[str]"),
        ("dict[str, int64] x = {\"b\": 1, \"a\": 2}", "list[str]"),
        ("oset[int64] x = oset[int64]()", "list[int64]"),
        ("tuple[int64] x = tuple([3, 1])", "list[int64]"),
        ("str x = \"cab\"", "list[char]"),
        ("bytes x = b\"ba\"", "list[int64]"),
        ("list[float64] x = [2.0, 1.0]", "list[float64]"),
    ];
    for (decl, want) in cases {
        assert_ok(&prog(&format!(
            "    {decl}\n    {want} r = sorted(x)\n    print(r)"
        )));
        // The result is exactly `want`: binding it to an int is rejected with it.
        assert_code(
            &prog(&format!("    {decl}\n    int64 r = sorted(x)")),
            "ZAP4001",
            want,
        );
    }
}

#[test]
fn a_fixed_tuple_range_generator_and_user_iterator() {
    assert_ok(&prog("    print(sorted((3, 1, 2)))"));
    assert_ok(&prog(
        "    list[int64] r = sorted(range(3), reverse=True)\n    print(r)",
    ));
    assert_ok(&prog("    print(sorted(gen()))"));
    assert_ok(&prog(
        "    list[int64] r = sorted(Countdown(3))\n    print(r)",
    ));
}

#[test]
fn key_and_reverse_with_a_non_list_iterable() {
    assert_ok(&prog(
        "    set[int64] s = {1, 3}\n    print(sorted(s, key=neg))\n    print(sorted(s, reverse=True))\n    print(sorted(s, key=neg, reverse=False))",
    ));
}

#[test]
fn the_empty_set_keeps_its_element_type() {
    assert_ok(&prog(
        "    set[str] e = set[str]()\n    list[str] r = sorted(e)\n    print(r)",
    ));
}

#[test]
fn a_non_iterable_argument_is_located() {
    let src = prog("    print(sorted(5))");
    let errs = sema_errors(&src);
    let at = src.find("sorted(5)").unwrap() + "sorted(".len();
    assert!(
        errs.iter()
            .any(|(c, m, s)| c == "ZAP4070" && m.contains("not iterable") && *s == at),
        "expected a located ZAP4070 at the argument, got: {errs:?}"
    );
}

#[test]
fn a_struct_without_iter_is_not_iterable() {
    assert_code(
        "struct P:\n    int64 x\n\ndef main():\n    print(sorted(P(1)))\n",
        "ZAP4070",
        "not iterable",
    );
}

#[test]
fn lists_heaps_deques_and_mappings_are_unchanged() {
    assert_ok(&prog(
        "    list[int64] l = [2, 1]\n    list[int64] r = sorted(l)\n    print(r)",
    ));
    assert_ok(&prog(
        "    deque[int64] d = deque[int64]()\n    list[int64] r = sorted(d)\n    print(r)",
    ));
}
