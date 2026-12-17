//! #2492: `min` / `max` / `any` / `all` / `enumerate` / `zip` / `map` /
//! `filter` / `str.join` accept any iterable, as in Python (a set, a dict's
//! keys, a tuple, a range, a str, a generator, a user `__iter__` type), not
//! only a list. `any` / `all` test any element's truthiness; `filter(None, xs)`
//! keeps the truthy elements; `map` / `filter` take a lambda or a builtin
//! such as `str` (#2491). A non-iterable is a located ZAP4070. Host-only.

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
fn assert_one(src: &str, code: &str, needle: &str, at: &str) {
    let errs = sema_errors(src);
    let hits: Vec<_> = errs
        .iter()
        .filter(|(c, m, _)| c == code && m.contains(needle))
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "expected one {code} {needle:?}, got: {errs:?}"
    );
    assert_eq!(
        hits[0].2,
        src.find(at).expect("anchor"),
        "location: {errs:?}"
    );
}

const PRELUDE: &str = "struct Count:
    int64 n

    def __iter__(self) -> Count:
        return self

    def __next__(self) -> (int64, bool):
        if self.n == 0:
            return 0, False
        self.n -= 1
        return self.n, True

def gen(int64 n):
    for i in range(n):
        yield i

def dbl(int64 v) -> int64:
    return v * 2

";

fn prog(body: &str) -> String {
    format!(
        "{PRELUDE}def main():\n    set[int64] s = {{3, 1, 2}}\n    set[str] t = {{\"a\", \"b\"}}\n    \
         dict[str, int64] d = {{\"k\": 1}}\n    list[int64] l = [3, 1]\n{body}\n"
    )
}

/// One iterable expression of each kind, with its element type.
const ITERABLES: &[(&str, &str)] = &[
    ("l", "int64"),
    ("s", "int64"),
    ("d", "str"),
    ("(4, 7, 2)", "int64"),
    ("range(5)", "int64"),
    ("\"abc\"", "char"),
    ("gen(3)", "int64"),
    ("Count(3)", "int64"),
    ("tuple[int64](l)", "int64"),
];

#[test]
fn issue_repro_type_checks() {
    assert_ok(&prog(
        "    print(min(s), max(range(5)))\n    print(any(s), all(s))\n    \
         print(list(enumerate(s)), list(zip(s, s)))\n    \
         print(list(map(str, s)), list(filter(None, s)))\n    print(\",\".join(t))",
    ));
}

#[test]
fn min_max_over_every_iterable_kind() {
    for (it, _) in ITERABLES {
        assert_ok(&prog(&format!(
            "    print(min({it}), max({it}), min({it}, default=min({it})))"
        )));
    }
}

#[test]
fn min_max_result_is_the_element_type() {
    assert_ok(&prog(
        "    int64 a = min(s)\n    str b = max(d)\n    char c = min(\"zy\")\n    print(a, b, c)",
    ));
    let errs = sema_errors(&prog("    str a = min(s)\n    print(a)"));
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4001"), "{errs:?}");
}

#[test]
fn any_all_over_every_iterable_and_element_type() {
    for (it, _) in ITERABLES {
        assert_ok(&prog(&format!("    print(any({it}), all({it}))")));
    }
    assert_ok(&prog(
        "    print(any([\"\", \"a\"]), all([[1], []]), any([0.0]), all([None, 1]))",
    ));
}

#[test]
fn enumerate_zip_over_every_iterable_kind() {
    for (it, _) in ITERABLES {
        assert_ok(&prog(&format!(
            "    print(list(enumerate({it})), list(enumerate({it}, 1)), list(zip({it}, l)), \
             list(zip(l, {it}, s)))\n    for i, x in enumerate({it}):\n        print(i, x)\n    \
             for a, b in zip({it}, s):\n        print(a, b)"
        )));
    }
}

#[test]
fn enumerate_zip_element_types() {
    assert_ok(&prog(
        "    list[(int64, str)] e = list(enumerate(d))\n    \
         list[(int64, str, int64)] z = list(zip(l, d, s))\n    print(len(e), len(z))",
    ));
}

#[test]
fn map_filter_over_every_iterable_kind() {
    for (it, elem) in ITERABLES {
        let f = if *elem == "char" { "ord" } else { "str" };
        assert_ok(&prog(&format!(
            "    print(list(map({f}, {it})), list(filter(None, {it})), \
             list(filter(lambda v: v == v, {it})), list(map(lambda v: [v], {it})))"
        )));
    }
}

#[test]
fn map_result_type_comes_from_the_function() {
    assert_ok(&prog(
        "    list[str] a = map(str, s)\n    list[int64] b = map(lambda v: v + 1, s)\n    \
         list[int64] c = map(dbl, s)\n    list[int64] e = map(len, t)\n    \
         list[int64] f = map(lambda a, b: a * b, l, s)\n    print(a, b, c, e, f)",
    ));
    let errs = sema_errors(&prog("    list[int64] a = map(str, s)\n    print(a)"));
    assert!(errs.iter().any(|(c, _, _)| c == "ZAP4001"), "{errs:?}");
}

#[test]
fn filter_keeps_the_element_type() {
    assert_ok(&prog(
        "    list[int64] a = filter(None, s)\n    list[str] b = filter(lambda v: len(v) > 0, t)\n    \
         print(a, b)",
    ));
}

#[test]
fn join_over_every_iterable_of_str() {
    for it in [
        "t",
        "d",
        "(\"x\", \"y\")",
        "[\"x\"]",
        "\"abc\"",
        "map(str, s)",
    ] {
        assert_ok(&prog(&format!("    print(\",\".join({it}))")));
    }
    let src = prog("    print(\",\".join(s))");
    assert_one(
        &src,
        "ZAP4024",
        "expects an iterable of str, found set[int64]",
        "s))",
    );
    let src = prog("    print(\",\".join(5))");
    assert_one(
        &src,
        "ZAP4024",
        "expects an iterable of str, found int",
        "5))",
    );
}

#[test]
fn non_iterables_are_located() {
    for call in [
        "min(5)",
        "max(5)",
        "any(5)",
        "all(5)",
        "enumerate(5)",
        "zip(l, 5)",
        "map(str, 5)",
        "filter(None, 5)",
    ] {
        let src = prog(&format!("    print({call})"));
        assert_one(&src, "ZAP4070", "is not iterable", "5)");
    }
}

#[test]
fn map_filter_function_shape_errors() {
    let src = prog("    print(map(lambda a, b: a, s))");
    assert_one(&src, "ZAP4024", "this lambda takes 2", "lambda a");
    let src = prog("    print(filter(dbl, t))");
    assert_one(&src, "ZAP4024", "must accept the element type str", "dbl,");
}
