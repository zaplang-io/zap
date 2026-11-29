//! `Any` as a container element/value — sema (type-check) behaviour for #1728
//! (ADR `decisions/lang/1724-any-type.md`).
//!
//! Host-only (parse + sema, no LLVM). Pins the type rules for `Any` in a
//! container: it is admitted in every **value** position (`list[Any]`,
//! `dict[str, Any]` / `channel[Any]` / `deque[Any]` values, a tuple field) and
//! rejected in every hashed/ordered **key** position (`set[Any]`,
//! `dict[Any, _]`, `heap[Any]`, `oset[Any]`, and a key tuple holding `Any`)
//! with the dedicated `ZAP4094`. `Any` as a key needs
//! hash/compare-through-descriptor dispatch — a deferred follow-up on epic
//! #1724. The lowered element box / read-back / GC tracing is pinned by
//! `crates/ir/tests/any_containers_1728.rs`; end-to-end build/read/iterate and
//! moving-GC survival are the `any_*_1728` goldens (both GC builds) on CI.

use zapc_sema::check_str;

#[track_caller]
fn errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn ok(src: &str) {
    let e = errors(src);
    assert!(e.is_empty(), "expected no sema errors, got: {e:?}");
}

#[track_caller]
fn count_code(src: &str, want: &str) -> usize {
    errors(src).iter().filter(|(c, _)| c == want).count()
}

#[track_caller]
fn rejects_key(src: &str) {
    assert_eq!(
        count_code(src, "ZAP4094"),
        1,
        "expected exactly one ZAP4094 for {src:?}, got: {:?}",
        errors(src)
    );
}

// ---- `Any` as a container VALUE is admitted ------------------------------

#[test]
fn list_of_any_is_admitted() {
    ok("def main():\n    list[Any] xs = [Any(1), Any(\"two\"), Any(3.5)]\n");
}

#[test]
fn dict_with_any_values_is_admitted() {
    // The decoded-JSON-shaped case: a `str`-keyed dict of `Any` values.
    ok("def main():\n    dict[str, Any] obj = {\"n\": Any(1), \"label\": Any(\"x\")}\n");
    // A non-str concrete key with an `Any` value is equally fine.
    ok("def main():\n    dict[int64, Any] m = {1: Any(\"a\"), 2: Any(2)}\n");
}

#[test]
fn channel_and_deque_of_any_are_admitted() {
    // A channel element and a deque element are value positions.
    ok("def f(channel[Any] c):\n    pass\n");
    ok("def f(deque[Any] d):\n    pass\n");
}

#[test]
fn tuple_with_any_fields_is_admitted() {
    ok("def main():\n    auto t = (Any(1), Any(\"two\"))\n    auto a = t[0] as int64\n");
    // A mixed tuple (an `Any` field beside a concrete field).
    ok("def main():\n    auto u = (Any(3.5), 99)\n    auto f = u[0] as float64\n");
    // A tuple with an `Any` field used as a list *value* is fine (not a key).
    ok("def f(list[(Any, int64)] rows):\n    pass\n");
}

#[test]
fn any_value_in_a_struct_field_and_return_is_admitted() {
    ok("struct Box:\n    list[Any] items\n\ndef main():\n    pass\n");
    ok("def f() -> dict[str, Any]:\n    return {\"n\": Any(1)}\n");
}

#[test]
fn nested_container_under_any_is_admitted() {
    // `list[Any]` whose elements are themselves a list / dict / struct payload.
    ok(concat!(
        "struct Point:\n    int64 x\n    int64 y\n\n",
        "def main():\n    list[Any] xs = [Any([1, 2, 3]), Any({\"k\": 10}), Any(Point(1, 2))]\n",
    ));
    // A `dict[str, Any]` as a value element of an outer `list`.
    ok("def main():\n    list[dict[str, Any]] rows = [{\"n\": Any(1)}]\n");
}

// ---- `Any` as a hashed/ordered KEY is rejected (ZAP4094) -----------------

#[test]
fn set_of_any_is_rejected() {
    rejects_key("def f(set[Any] s):\n    pass\n");
}

#[test]
fn dict_with_any_key_is_rejected() {
    rejects_key("def f(dict[Any, int64] m):\n    pass\n");
}

#[test]
fn heap_and_oset_of_any_are_rejected() {
    rejects_key("def f(heap[Any] h):\n    pass\n");
    rejects_key("def f(oset[Any] s):\n    pass\n");
}

#[test]
fn any_key_in_a_struct_field_is_rejected() {
    rejects_key("struct S:\n    set[Any] s\n\ndef main():\n    pass\n");
    rejects_key("struct S:\n    dict[Any, int64] d\n\ndef main():\n    pass\n");
}

#[test]
fn a_key_tuple_holding_any_is_rejected() {
    // A tuple is only hashable when its fields are: a tuple carrying `Any` used
    // as a `dict`/`set` key carries the `Any` into a key position.
    rejects_key("def f(set[(Any, int64)] s):\n    pass\n");
    rejects_key("def f(dict[(int64, Any), str] m):\n    pass\n");
}

#[test]
fn nested_any_key_under_a_value_container_is_rejected() {
    // The key position is detected even nested under a value container:
    // `list[set[Any]]` still has `Any` in a set-member (key) slot.
    rejects_key("def f(list[set[Any]] xs):\n    pass\n");
    rejects_key("def f(dict[str, dict[Any, int64]] m):\n    pass\n");
}

#[test]
fn an_any_value_is_not_flagged_as_a_key() {
    // A `dict` VALUE that happens to be a key container of a *concrete* type is
    // fine, and must not spuriously fire on the `Any` value.
    ok("def f(dict[str, Any] m):\n    pass\n");
    // A value tuple holding `Any` inside a list is a value position, not a key.
    ok("def f(list[(int64, Any)] rows):\n    pass\n");
}
