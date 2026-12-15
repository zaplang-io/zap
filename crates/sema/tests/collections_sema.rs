//! `collections` module — sema (type-check) behaviour (#972, epic #966).
//!
//! Host-only (parse + sema, no LLVM). Locks the type surface of the Python
//! `collections` conveniences, each a generic prelude struct over the built-in
//! `dict`/`list` reached through the module-qualified seam sugar (D-0202):
//!
//!   * `collections.Counter[K]`        (backing prelude struct `CounterMap`)
//!   * `collections.defaultdict[K, V]` (backing prelude struct `DefaultDict`)
//!   * `collections.OrderedDict[K, V]` (backing prelude struct `OrderedMap`)
//!
//! The backing structs are renamed so the Python name `Counter` does not collide
//! with the already-shipped lock-free `concurrent.Counter` (D-0078); a user never
//! spells the backing name. End-to-end execution + semantics (grouping, counts,
//! ordering) are exercised by the golden `tests/golden/collections_module.zap`.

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
fn code(src: &str, want: &str) {
    let e = errors(src);
    assert!(
        e.iter().any(|(c, _)| c == want),
        "expected a {want} error, got: {e:?}",
    );
}

const IMP: &str = "import collections\n";

// ---------------------------------------------------------------------------
// import recognition
// ---------------------------------------------------------------------------

#[test]
fn import_collections_is_recognized() {
    // A bare `import collections` (no use yet) must resolve to the built-in
    // module, not be treated as an unknown user module.
    ok("import collections\ndef f():\n    pass\n");
}

// ---------------------------------------------------------------------------
// Counter — construction
// ---------------------------------------------------------------------------

#[test]
fn counter_from_iterable_and_empty() {
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] c = collections.Counter([\"a\", \"b\", \"a\"])\n    print(c.total())\n"
    ));
    // Empty form: element type from the annotation.
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] c = collections.Counter()\n    print(len(c))\n"
    ));
    // Explicit type argument on the dotted constructor.
    ok(&format!(
        "{IMP}def f():\n    auto c = collections.Counter[int64]([1, 1, 2])\n    print(c.total())\n"
    ));
}

#[test]
fn counter_keyword_construction() {
    ok(&format!(
        "{IMP}def f():\n    auto c = collections.Counter[str](items=[\"a\", \"a\"])\n    print(c.total())\n"
    ));
}

#[test]
fn counter_int_keys() {
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[int64] c = collections.Counter([10, 10, 20])\n    print(c[10])\n"
    ));
}

#[test]
fn counter_as_param_and_return_type() {
    ok(&format!(
        "{IMP}def tally(list[str] xs) -> collections.Counter[str]:\n    return collections.Counter(xs)\ndef f():\n    auto c = tally([\"a\"])\n    print(c.total())\n"
    ));
}

// ---------------------------------------------------------------------------
// Counter — surface
// ---------------------------------------------------------------------------

#[test]
fn counter_index_and_membership_and_len() {
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] c = collections.Counter()\n    int64 n = c[\"a\"]\n    bool has = \"a\" in c\n    int64 k = len(c)\n    print(n, has, k)\n"
    ));
}

#[test]
fn counter_mutators_and_accessors() {
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] c = collections.Counter()\n    c.add(\"a\")\n    c.add(\"b\", 3)\n    c.subtract(\"a\")\n    c.subtract(\"b\", 2)\n    c.update([\"a\", \"c\"])\n    c[\"d\"] = 9\n    int64 t = c.total()\n    int64 g = c.get(\"a\")\n    list[str] ks = c.keys()\n    print(t, g, len(ks))\n"
    ));
}

#[test]
fn counter_add_subtract_keyword_arg() {
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] c = collections.Counter()\n    c.add(key=\"a\", n=2)\n    c.subtract(key=\"a\", n=1)\n    print(c[\"a\"])\n"
    ));
}

#[test]
fn counter_most_common_shape() {
    // most_common(n) and most_common() both yield list[(K, int64)].
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] c = collections.Counter([\"a\", \"a\", \"b\"])\n    list[(str, int64)] top = c.most_common(1)\n    list[(str, int64)] all_ = c.most_common()\n    print(top[0][1], all_[0][1])\n"
    ));
}

#[test]
fn counter_most_common_keyword_arg() {
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] c = collections.Counter([\"a\"])\n    auto top = c.most_common(n=1)\n    print(len(top))\n"
    ));
}

#[test]
fn counter_elements_yields_key_list() {
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] c = collections.Counter([\"a\", \"a\"])\n    list[str] els = c.elements()\n    print(len(els))\n"
    ));
}

#[test]
fn counter_add_sub_operators() {
    ok(&format!(
        "{IMP}def f():\n    collections.Counter[str] a = collections.Counter([\"x\", \"x\"])\n    collections.Counter[str] b = collections.Counter([\"x\", \"y\"])\n    auto s = a + b\n    auto d = a - b\n    print(s[\"x\"], d[\"x\"])\n"
    ));
}

// ---------------------------------------------------------------------------
// defaultdict
// ---------------------------------------------------------------------------

#[test]
fn defaultdict_list_factory_grouping() {
    ok(&format!(
        "{IMP}def mk() -> list[int64]:\n    list[int64] e = []\n    return e\ndef f():\n    collections.defaultdict[str, list[int64]] d = collections.defaultdict(mk)\n    d[\"g\"].append(1)\n    d[\"g\"].append(2)\n    print(len(d[\"g\"]))\n"
    ));
}

#[test]
fn defaultdict_int_factory_accumulate() {
    ok(&format!(
        "{IMP}def zero() -> int64:\n    return 0\ndef f():\n    collections.defaultdict[str, int64] c = collections.defaultdict(zero)\n    c[\"a\"] = c[\"a\"] + 1\n    print(c[\"a\"])\n"
    ));
}

#[test]
fn defaultdict_keyword_factory_and_surface() {
    ok(&format!(
        "{IMP}def zero() -> int64:\n    return 0\ndef f():\n    auto d = collections.defaultdict[str, int64](factory=zero)\n    d[\"a\"] = 5\n    bool has = \"a\" in d\n    int64 n = len(d)\n    int64 g = d.get(\"b\", 0)\n    list[str] ks = d.keys()\n    print(has, n, g, len(ks))\n"
    ));
}

#[test]
fn defaultdict_custom_struct_factory() {
    ok(&format!(
        "{IMP}struct Bag:\n    int64 size\ndef mk() -> Bag:\n    return Bag(size=0)\ndef f():\n    collections.defaultdict[str, Bag] d = collections.defaultdict(mk)\n    auto b = d[\"k\"]\n    print(b.size)\n"
    ));
}

// ---------------------------------------------------------------------------
// OrderedDict
// ---------------------------------------------------------------------------

#[test]
fn ordered_dict_surface() {
    ok(&format!(
        "{IMP}def f():\n    collections.OrderedDict[str, int64] od = collections.OrderedDict()\n    od[\"a\"] = 1\n    od[\"b\"] = 2\n    int64 v = od[\"a\"]\n    bool has = \"a\" in od\n    int64 n = len(od)\n    int64 g = od.get(\"z\", 0)\n    list[str] ks = od.keys()\n    list[int64] vs = od.values()\n    list[(str, int64)] its = od.items()\n    od.move_to_end(\"a\")\n    od.delete(\"b\")\n    print(v, has, n, g, len(ks), len(vs), len(its))\n"
    ));
}

#[test]
fn ordered_dict_explicit_type_args() {
    ok(&format!(
        "{IMP}def f():\n    auto od = collections.OrderedDict[int64, str]()\n    od[1] = \"one\"\n    print(od[1])\n"
    ));
}

// ---------------------------------------------------------------------------
// name-clash isolation: collections.Counter vs concurrent.Counter
// ---------------------------------------------------------------------------

#[test]
fn collections_counter_distinct_from_concurrent_counter() {
    // Both modules expose a `Counter`; they are different types and coexist.
    // `concurrent.Counter` is the lock-free integer counter (has `.incr()`),
    // `collections.Counter` is the multiset (has `.total()`); each only answers
    // its own surface. (That `concurrent.Counter` has NO multiset methods is
    // pinned at compile time by the `collections_concurrent_counter_distinct`
    // negative golden, since the method-not-found diagnostic is a lowering-stage
    // check beyond this sema-only harness.)
    ok("import collections\nimport concurrent\ndef f():\n    auto lock = concurrent.Counter()\n    print(lock.incr())\n    collections.Counter[str] multi = collections.Counter([\"a\"])\n    print(multi.total())\n");
}

// ---------------------------------------------------------------------------
// negative — argument types and unknown surface (sema-stage)
//
// Cross-stage negatives — an unknown keyword on a constructor (a mono-stage
// `ZAP6001` on the mangled `new_counter$str`) and `concurrent.Counter` lacking
// the multiset surface (a lowering-stage `ZAP6001`) — are pinned by the negative
// goldens `collections_counter_bad_keyword` / `collections_concurrent_counter_distinct`,
// which run the full compile pipeline. This sema-only harness asserts the
// negatives the type checker itself raises.
// ---------------------------------------------------------------------------

#[test]
fn counter_rejects_non_iterable_argument() {
    code(
        &format!("{IMP}def f():\n    collections.Counter[str] c = collections.Counter(123)\n"),
        "ZAP4021",
    );
}

#[test]
fn collections_unknown_function_is_an_error() {
    // A `collections.foo(...)` that is not one of the seam-sugared constructors
    // is an unknown module function.
    code(
        &format!("{IMP}def f():\n    auto x = collections.frobnicate()\n"),
        "ZAP3003",
    );
}

#[test]
fn bool_accepts_user_structs_and_deques() {
    ok("struct Bag:\n    def __len__(self) -> int64:\n        return 0\ndef f():\n    bool empty = bool(Bag())\n    bool queued = bool(deque[str]())\n");
    code("def f():\n    bool invalid = bool(1, 2)\n", "ZAP4025");
}

// ---------------------------------------------------------------------------
// #1753 review follow-ups: the shapes sema can check without the receiver's
// type arguments (generic struct instances are `Named` without arguments, so a
// wrong KEY type is rejected — located — by lowering instead).
// ---------------------------------------------------------------------------

/// A program prefix with one value of every collections mapping, so each case
/// below exercises exactly one call.
fn with_mappings(body: &str) -> String {
    format!(
        "import collections\n\n\
         def zero() -> int64:\n    return 0\n\n\
         def main():\n\
         \x20   collections.Counter[str] c = collections.Counter([\"a\"])\n\
         \x20   collections.Counter[str] other = collections.Counter([\"b\"])\n\
         \x20   collections.defaultdict[str, int64] d = collections.defaultdict(zero)\n\
         \x20   collections.OrderedDict[str, int64] o = collections.OrderedDict([(\"a\", 1)])\n\
         \x20   dict[str, int64] plain = {{\"a\": 1}}\n\
         \x20   auto chain = collections.ChainMap(plain)\n\
         {body}"
    )
}

#[test]
fn counter_constructor_rejects_every_mapping_instead_of_tallying_its_keys() {
    // Python would read these as counts; tallying their keys would silently
    // give every key a count of one, so each is a compile error (#972, #1753).
    for arg in ["other", "d", "o", "chain", "plain", "{\"a\": 2}"] {
        let src = with_mappings(&format!("    auto bad = collections.Counter({arg})\n"));
        let e = errors(&src);
        assert!(
            e.iter()
                .any(|(c, m)| c == "ZAP4021" && m.contains("Counter() of a mapping")),
            "Counter({arg}): {e:?}"
        );
    }
    // Iterables (including a key snapshot of a mapping) still tally.
    for arg in [
        "[\"a\", \"a\"]",
        "o.keys()",
        "list(chain)",
        "{\"x\", \"y\"}",
    ] {
        ok(&with_mappings(&format!(
            "    auto good = collections.Counter({arg})\n"
        )));
    }
    ok(&with_mappings("    auto copied = c.copy()\n"));
}

#[test]
fn counter_update_and_subtract_accept_every_python_shape() {
    for call in [
        "c.update()",
        "c.update([\"a\", \"b\"])",
        "c.update({\"a\", \"b\"})",
        "c.update((k for k in [\"a\"]))",
        "c.update(other)",
        "c.update(plain)",
        "c.update(d)",
        "c.update(o)",
        "c.update(chain)",
        "c.subtract()",
        "c.subtract(\"a\")",
        "c.subtract(\"a\", 2)",
        "c.subtract(key=\"a\", n=2)",
        "c.subtract(\"a\", n=2)",
        "c.subtract([\"a\", \"b\"])",
        "c.subtract(other)",
        "c.subtract(plain)",
        "c.subtract(o)",
    ] {
        ok(&with_mappings(&format!("    {call}\n")));
    }
}

#[test]
fn counter_update_and_subtract_reject_malformed_calls_at_the_argument() {
    for (call, want, needle) in [
        ("c.update(5)", "ZAP4021", "expects an iterable or a mapping"),
        (
            "c.update(True)",
            "ZAP4021",
            "expects an iterable or a mapping",
        ),
        ("c.update([\"a\"], [\"b\"])", "ZAP4025", "at most one"),
        (
            "c.update(iterable=[\"a\"])",
            "ZAP4023",
            "no parameter named 'iterable'",
        ),
        ("c.update(n=1)", "ZAP4023", "no parameter named 'n'"),
        (
            "c.subtract(\"a\", \"b\")",
            "ZAP4021",
            "count must be an integer",
        ),
        (
            "c.subtract(\"a\", n=1.5)",
            "ZAP4021",
            "count must be an integer",
        ),
        ("c.subtract(\"a\", 1, 2)", "ZAP4025", "a key and a count"),
        (
            "c.subtract(count=1)",
            "ZAP4023",
            "no parameter named 'count'",
        ),
    ] {
        let e = errors(&with_mappings(&format!("    {call}\n")));
        assert!(
            e.iter().any(|(c, m)| c == want && m.contains(needle)),
            "{call}: expected {want} containing {needle:?}, got {e:?}"
        );
    }
}

#[test]
fn mapping_equality_is_accepted_between_like_mappings_only() {
    for (l, r) in [("d", "d"), ("o", "o"), ("chain", "chain"), ("c", "other")] {
        ok(&with_mappings(&format!(
            "    bool same = {l} == {r}\n    bool differ = {l} != {r}\n"
        )));
    }
    // Different mapping kinds never compare (no implicit dict view).
    for (l, r) in [("d", "o"), ("o", "chain"), ("chain", "d")] {
        let e = errors(&with_mappings(&format!("    bool mixed = {l} == {r}\n")));
        assert!(!e.is_empty(), "{l} == {r} should be rejected");
    }
    // A value type without `__eq__` still instantiates every mapping (#1753):
    // equality is expanded only where it is used.
    ok(
        "import collections\n\nstruct P:\n    int64 v\n\ndef mk() -> P:\n    return P(v=0)\n\n\
        def main():\n\
        \x20   collections.OrderedDict[str, P] o = collections.OrderedDict()\n\
        \x20   collections.defaultdict[str, P] d = collections.defaultdict(mk)\n\
        \x20   dict[str, P] base = {}\n\
        \x20   auto chain = collections.ChainMap(base)\n",
    );
}

#[test]
fn mapping_arguments_follow_cpython_positional_and_keyword_names() {
    for (call, want) in [
        ("auto x = collections.defaultdict(factory=zero)", "ZAP4034"),
        (
            "auto x = collections.defaultdict(zero, base={\"a\": 1})",
            "ZAP4034",
        ),
        (
            "auto x = collections.OrderedDict(items=[(\"a\", 1)])",
            "ZAP4034",
        ),
        ("int64 x = c.get(\"a\", fallback=1)", "ZAP4034"),
        ("int64 x = o.get(\"a\", fallback=1)", "ZAP4034"),
        ("int64 x = chain.get(\"a\", fallback=1)", "ZAP4034"),
        ("auto x = chain.new_child(first={\"b\": 2})", "ZAP4023"),
    ] {
        code(&with_mappings(&format!("    {call}\n")), want);
    }
    for call in [
        "auto x = collections.defaultdict(zero, {\"a\": 1})",
        "auto x = collections.OrderedDict([(\"a\", 1)])",
        "int64 x = c.get(\"a\", 1)",
        "int64 x = o.get(\"a\", 1)",
        "auto x = chain.new_child(m={\"b\": 2})",
        "auto x = chain.new_child({\"b\": 2})",
        "auto x = chain.new_child()",
        "auto x = c.most_common(None)",
        "auto x = c.most_common(2)",
        "auto x = c.most_common()",
        "auto x = c.most_common(n=1)",
    ] {
        ok(&with_mappings(&format!("    {call}\n")));
    }
}

#[test]
fn chain_map_exposes_the_mutable_mapping_surface() {
    ok(&with_mappings(
        "    list[int64] vs = chain.values()\n\
         \x20   int64 popped = chain.pop(\"a\")\n\
         \x20   (str, int64) item = chain.popitem()\n\
         \x20   chain.clear()\n\
         \x20   int64 kept = chain.setdefault(\"z\", 3)\n\
         \x20   chain.update({\"y\": 4})\n\
         \x20   auto copy = chain.copy()\n\
         \x20   str shown = repr(chain)\n\
         \x20   bool empty = not chain\n",
    ));
}

#[test]
fn get_redirect_to_optional_is_limited_to_collections_mappings() {
    // A user struct that happens to define both `get` and `get_optional` keeps
    // its own one-argument `get` (#1753): only the collections mappings map
    // `get(key)` to the Optional-returning read.
    ok("struct Store:\n    dict[str, int64] d\n\n\
        \x20   def get(self, str k) -> int64:\n        return self.d.get(k, 7)\n\n\
        \x20   def get_optional(self, str k) -> Optional[int64]:\n        return None\n\n\
        def main():\n    Store s = Store(d={})\n    int64 v = s.get(\"a\")\n");
    ok(&with_mappings(
        "    Optional[int64] a = d.get(\"a\")\n\
         \x20   Optional[int64] b = o.get(\"a\")\n\
         \x20   Optional[int64] e = chain.get(\"a\")\n\
         \x20   int64 n = c.get(\"a\")\n",
    ));
}

#[test]
fn rich_comparisons_reflect_onto_the_right_operand() {
    let structs = "struct P:\n    int64 v\n\n\
                   \x20   def __lt__(self, P o) -> bool:\n        return self.v < o.v\n\n\
                   \x20   def __le__(self, P o) -> bool:\n        return self.v <= o.v\n\n\
                   struct Q:\n    int64 v\n\n\
                   \x20   def __gt__(self, P o) -> bool:\n        return self.v > o.v\n\n";
    // `a > b` reflects to `b.__lt__(a)`, `a >= b` to `b.__le__(a)`.
    ok(&format!(
        "{structs}def main():\n    P a = P(v=1)\n    P b = P(v=2)\n\
         \x20   bool x = b > a\n    bool y = b >= a\n    bool z = a < b\n    bool w = a <= b\n"
    ));
    // `p < q`: P.__lt__ rejects a Q, so Q's mirror `__gt__(P)` handles it.
    ok(&format!(
        "{structs}def main():\n    P p = P(v=1)\n    Q q = Q(v=2)\n    bool x = p < q\n"
    ));
    // No forward and no applicable mirror: still an error.
    code(
        &format!("{structs}def main():\n    P p = P(v=1)\n    Q q = Q(v=2)\n    bool x = q < p\n"),
        "ZAP4071",
    );
}
