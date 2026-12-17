//! #2516: an unhashable `dict` key / `set` / `oset` element is a located
//! ZAP4024 in sema, as CPython raises `TypeError: unhashable type`. Before,
//! `dict[list[T], V]` compiled (the list was hashed as a `str`) and the other
//! shapes failed in lowering with no position. Host-only.

use zapc_sema::check_str;

fn errors(src: &str) -> Vec<(String, String, u32)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty() && perrs.is_empty(), "{lerrs:?} {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message, e.span.start))
        .collect()
}

const DECLS: &str =
    "import collections\n\nstruct P:\n    int64 x\n\n@derive(Hash, Eq)\nstruct Q:\n    int64 x\n\n\
value struct V:\n    int64 x\n\nvalue struct W:\n    list[int64] x\n\nenum E:\n    A\n    B\n\n";

fn prog(body: &str) -> String {
    format!("{DECLS}def main():\n{body}\n    print(0)\n")
}

#[track_caller]
fn rejected(body: &str, needle: &str) {
    let src = prog(body);
    let e = errors(&src);
    assert!(
        e.iter().any(|(c, m, _)| c == "ZAP4024"
            && m.contains("cannot be a dict key or a set / oset element")
            && m.contains(needle)),
        "{body}: expected an unhashable-key ZAP4024 naming {needle:?}, got {e:?}"
    );
}

#[track_caller]
fn accepted(body: &str) {
    let e = errors(&prog(body));
    assert!(
        !e.iter().any(|(_, m, _)| m.contains("cannot be a dict key")),
        "{body}: expected no unhashable-key error, got {e:?}"
    );
}

#[test]
fn mutable_collections_are_unhashable_keys() {
    rejected(
        "    dict[list[int64], int64] d = {}",
        "list[int64] is mutable",
    );
    rejected(
        "    auto d = dict[list[int64], int64]()",
        "list[int64] is mutable",
    );
    rejected(
        "    auto d = dict[dict[str, int64], int64]()",
        "dict[str, int64] is mutable",
    );
    rejected("    auto s = set[set[int64]]()", "set[int64] is mutable");
    rejected("    auto s = set[list[int64]]()", "list[int64] is mutable");
    rejected("    auto s = oset[list[int64]]()", "list[int64] is mutable");
    rejected(
        "    auto s = set[deque[int64]]()",
        "deque[int64] is mutable",
    );
    rejected("    auto s = set[bytearray]()", "bytearray is mutable");
}

#[test]
fn displays_with_unhashable_keys_are_rejected() {
    rejected("    auto d = {[1]: 2}", "is mutable");
    rejected("    auto s = {[1], [2]}", "is mutable");
}

#[test]
fn tuples_and_optionals_holding_a_mutable_collection_are_unhashable() {
    rejected(
        "    auto s = set[(int64, list[int64])]()",
        "list[int64] is mutable",
    );
    rejected(
        "    auto s = set[Optional[list[int64]]]()",
        "list[int64] is mutable",
    );
    rejected(
        "    dict[(str, set[int64]), int64] d = {}",
        "set[int64] is mutable",
    );
}

#[test]
fn a_struct_without_hash_and_eq_is_unhashable() {
    rejected("    auto s = set[P]()", "'P' needs '__hash__' and '__eq__'");
    rejected(
        "    dict[P, int64] d = {}",
        "'P' needs '__hash__' and '__eq__'",
    );
}

#[test]
fn a_value_struct_with_an_unhashable_field_names_the_field() {
    rejected("    auto s = set[W]()", "value struct 'W' field 'x'");
}

#[test]
fn collections_constructors_check_their_key() {
    rejected(
        "    auto c = collections.Counter[list[int64]]()",
        "list[int64] is mutable",
    );
    rejected("    auto c = collections.Counter[P]()", "'P' needs");
    rejected(
        "    auto c = collections.OrderedDict[list[int64], int64]()",
        "list[int64] is mutable",
    );
}

#[test]
fn a_parameter_annotation_is_checked() {
    let src = format!("{DECLS}def f(dict[list[int64], int64] d) -> int64:\n    return len(d)\n\ndef main():\n    print(0)\n");
    let e = errors(&src);
    assert!(
        e.iter()
            .any(|(c, m, _)| c == "ZAP4024" && m.contains("list[int64] is mutable")),
        "{e:?}"
    );
}

#[test]
fn hashable_keys_stay_accepted() {
    for body in [
        "    auto s = set[Q]()",
        "    auto s = set[V]()",
        "    auto s = set[E]()",
        "    auto s = set[ValueError]()",
        "    auto s = set[(int64, str)]()",
        "    auto s = set[Optional[int64]]()",
        "    auto d = dict[(int64, str), list[int64]]()",
        "    dict[str, list[int64]] d = {}",
        "    auto c = collections.Counter[str]()",
        "    auto c = collections.Counter[Q]()",
        "    auto o = oset[(int64, Q)]()",
        "    auto f = set[float64]()",
        "    list[list[int64]] l = [[1]]",
    ] {
        accepted(body);
    }
}
