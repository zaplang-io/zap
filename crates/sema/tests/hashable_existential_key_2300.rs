//! `Hashable` as an existential hashed collection key (zaplang-io/zap#2300) — sema.
//!
//! ADR `decisions/lang/2300-hashable-existential-key.md`. A hashed collection —
//! `set[Hashable]` and `dict[Hashable, _]` — may be keyed by the `Hashable`
//! interface (or a user interface that refines it): a single collection then
//! holds keys of *different* concrete hashable types, each dispatching
//! hash/equality through its own itable. Two forks are locked:
//!
//!   1. the bare hashable primitives (`int*`/`bool`/`char`/`str`/`bytes`/`float`)
//!      are admissible conformers of a `Hashable` key, so `{1, "a", 3.0}`
//!      type-checks as `set[Hashable]`;
//!   2. keys stay exact for every *non*-`Hashable` key type — a non-`Hashable`
//!      user interface, `Any`, and a plain covariant mismatch are still rejected
//!      at a key position.
//!
//! SCOPE (this PR): only the bare `$hashbox`-boxable primitives above are
//! admitted as a `Hashable` existential key. A value struct, tuple, or tier-1
//! enum conformer is NOT yet admissible at a key position — its derived
//! `__hash__`/`__eq__` would have to be exposed as interface-dispatchable itable
//! methods, which is a tracked follow-up (ADR
//! `decisions/lang/2300-hashable-existential-key.md`). Such a key is a clean
//! compile error (`ZAP4001`), not a codegen crash.
//!
//! The ordered containers `heap` / `oset` are **not** part of this PR: they have
//! no fn-keyed (interface) runtime slot yet, so an interface element is kept out
//! of them (`heap[Comparable]` / `oset[Hashable]` are a tracked follow-up).
//!
//! Host-only (parse + sema, no LLVM); the runtime key identity (numeric
//! `1 == 1.0 == True`, cross-type distinctness) is pinned by the conformance /
//! golden fixtures.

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
fn rejected(src: &str) {
    let e = errors(src);
    assert!(!e.is_empty(), "expected a sema error, got none");
}

#[track_caller]
fn code(src: &str, want: &str) {
    let e = errors(src);
    assert!(
        e.iter().any(|(c, _)| c == want),
        "expected a {want} error, got: {e:?}",
    );
}

// ---- admit the existential key type ------------------------------------

#[test]
fn set_hashable_declares() {
    ok("def main():\n    set[Hashable] s = set[Hashable]()\n    print(len(s))\n");
}

#[test]
fn dict_hashable_declares() {
    ok("def main():\n    dict[Hashable, int64] d = dict[Hashable, int64]()\n    print(len(d))\n");
}

#[test]
fn dict_value_may_be_hashable_too() {
    // The VALUE position is covariant and unrelated to the key fork; a
    // `dict[str, Hashable]` is a plain interface-valued dict.
    ok("def main():\n    dict[str, Hashable] d = dict[str, Hashable]()\n    print(len(d))\n");
}

// ---- heterogeneous literals against the annotation ---------------------

#[test]
fn set_hashable_heterogeneous_literal() {
    // The first element is an `int`; without the expected-type thread the
    // literal would fix the element kind to `int` and reject `"a"`.
    ok("def main():\n\
        \x20   set[Hashable] s = {1, \"a\", 3.0}\n\
        \x20   print(len(s))\n");
}

#[test]
fn dict_hashable_heterogeneous_literal() {
    ok("def main():\n\
        \x20   dict[Hashable, int64] d = {1: 10, \"a\": 20, True: 30}\n\
        \x20   print(len(d))\n");
}

#[test]
fn set_hashable_bool_char_bytes_members() {
    ok("def main():\n\
        \x20   set[Hashable] s = {True, 'a', b\"x\"}\n\
        \x20   print(len(s))\n");
}

// ---- add / membership / lookup across concrete key types ----------------

#[test]
fn set_hashable_add_and_membership_mixed() {
    ok("def main():\n\
        \x20   set[Hashable] s = set[Hashable]()\n\
        \x20   s.add(1)\n\
        \x20   s.add(\"a\")\n\
        \x20   s.add(3.0)\n\
        \x20   print(1 in s)\n\
        \x20   print(\"a\" in s)\n");
}

#[test]
fn dict_hashable_subscript_mixed() {
    ok("def main():\n\
        \x20   dict[Hashable, int64] d = dict[Hashable, int64]()\n\
        \x20   d[1] = 10\n\
        \x20   d[\"a\"] = 20\n\
        \x20   print(d[1])\n\
        \x20   print(\"a\" in d)\n\
        \x20   del d[1]\n");
}

#[test]
fn dict_hashable_get_with_mixed_keys() {
    ok("def main():\n\
        \x20   dict[Hashable, int64] d = dict[Hashable, int64]()\n\
        \x20   d[\"a\"] = 20\n\
        \x20   Optional[int64] v = d.get(\"a\")\n\
        \x20   print(v.unwrap_or(0))\n");
}

// ---- struct keys are a scoped-out follow-up (primitive keys only) -------

const POINT: &str = "struct Point:\n    int64 x\n    int64 y\n\n";

#[test]
fn set_hashable_literal_rejects_struct_member_for_now() {
    // SCOPE: a value struct auto-derives `Equatable`+`Hashable` and *conforms*
    // to `Hashable`, but this PR implements only the bare `$hashbox`-boxable
    // primitive keys. A struct key would need its derived `__hash__`/`__eq__`
    // dispatched through the fat-pointer itable (a tracked follow-up). The
    // heterogeneous-literal key recheck routes a `set` member through
    // `coercible_key` (primitive-only), so a struct member in a `set[Hashable]`
    // literal is a clean `ZAP4001` at its own span — admitted-then-crash in
    // codegen (`'Point____hash__' not implemented`) is thereby avoided.
    code(
        &format!(
            "{POINT}def main():\n\
        \x20   set[Hashable] s = {{Point(1, 2), 7}}\n\
        \x20   print(len(s))\n"
        ),
        "ZAP4001",
    );
}

#[test]
fn dict_hashable_literal_rejects_struct_key_for_now() {
    // The `dict` key position of a heterogeneous literal is rechecked through
    // `coercible_key` too, so an auto-`Hashable` struct key is the same clean
    // `ZAP4001` (while a non-interface `dict` key stays exact).
    code(
        &format!(
            "{POINT}def main():\n\
        \x20   dict[Hashable, int64] d = {{Point(1, 2): 1, 7: 2}}\n\
        \x20   print(len(d))\n"
        ),
        "ZAP4001",
    );
}

#[test]
fn set_user_interface_refining_hashable_is_a_key() {
    // A user interface that *refines* `Hashable` is itself admissible at a key
    // position (`is_hashable_key_iface`).
    ok("interface Keyed: Hashable\n    def tag(self) -> int64\n\n\
        def main():\n\
        \x20   set[Keyed] s = set[Keyed]()\n\
        \x20   print(len(s))\n");
}

// ---- keys stay exact: a non-conforming element is rejected --------------

#[test]
fn set_hashable_rejects_unhashable_member() {
    // A `list` is unhashable, so it does not conform to the `Hashable` key. The
    // heterogeneous-literal path checks each element against the key via
    // `coercible`, so a non-conforming member is a sema type error (not an
    // admit-then-fail-in-lowering). `coercible(list, Hashable)` is false — a
    // list is neither a hashable primitive nor an auto-`Hashable` aggregate.
    rejected(
        "def main():\n\
        \x20   set[Hashable] s = {1, [2, 3]}\n\
        \x20   print(len(s))\n",
    );
}

#[test]
fn dict_hashable_rejects_unhashable_key_member() {
    rejected(
        "def main():\n\
        \x20   dict[Hashable, int64] d = {1: 10, [2, 3]: 20}\n\
        \x20   print(len(d))\n",
    );
}

#[test]
fn any_key_still_rejected() {
    // `Any` as a key stays a clean `ZAP4094` (#1728); the `Hashable` existential
    // key is the supported alternative. The two features are deliberately
    // distinct — `Any` carries no hash/eq contract, `Hashable` does.
    code(
        "def main():\n\
        \x20   set[Any] s = set[Any]()\n\
        \x20   print(len(s))\n",
        "ZAP4094",
    );
}

// ---- ordered containers do not admit an interface-key *coercion* ---------
//
// `heap` / `oset` keep exact keys in this PR (no fn-keyed runtime slot yet):
// `coercible` does not let a conforming element coerce into an ordered
// container's key the way it now does for `set` / `dict`. (The bare type
// `oset[Hashable]` / `heap[Hashable]` is still admitted by sema — sema does not
// gate declared element hashability for any container — but it is rejected
// cleanly in lowering, and `heap[Comparable]` / `oset[Hashable]` support is a
// tracked follow-up.)

#[test]
fn oset_does_not_admit_hashable_key_coercion() {
    // `oset[int64]` is NOT coercion-compatible with `oset[Hashable]` (an ordered
    // container keeps exact keys); the reverse holds for `set` (next test).
    rejected(
        "def use(oset[Hashable] s) -> int64:\n    return len(s)\n\n\
        def main():\n\
        \x20   oset[int64] s = oset[int64]()\n\
        \x20   print(use(s))\n",
    );
}

#[test]
fn set_admits_hashable_key_coercion_at_call_boundary() {
    // A set DISPLAY argument builds a `set[Hashable]` member by member, boxing
    // each key (#2300). An existing `set[int64]` VARIABLE is not one: its
    // members are stored as raw `int64` words, not `$hashbox` pointers, so
    // passing it is rejected (#2493, collection element invariance) instead
    // of being reinterpreted.
    ok("def use(set[Hashable] s) -> int64:\n    return len(s)\n\n\
        def main():\n\
        \x20   print(use({1, 2, 3}))\n");
    rejected(
        "def use(set[Hashable] s) -> int64:\n    return len(s)\n\n\
        def main():\n\
        \x20   set[int64] s = {1, 2, 3}\n\
        \x20   print(use(s))\n",
    );
}
