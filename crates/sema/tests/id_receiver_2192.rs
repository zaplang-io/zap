//! Check-time receiver matrix for the `id(x)` builtin (#2192).
//!
//! `id(x)` returns the stable object identity (`int64`) of a heap / reference
//! object. A value type has no per-value heap identity (two equal values are
//! indistinguishable), so it is a compile-time error (ZAP4024). This is the
//! half of #2192 that needs no LLVM — the runtime identity behaviour (stability
//! across collections, `is` agreement, distinctness) is a CI-only golden.
//!
//! The matrix below is exhaustive by design (a walled garden): every reference
//! family that MUST be accepted, and every value-type family that MUST be
//! rejected, so a later change that widens or narrows `id_has_object_identity`
//! trips a test rather than silently shipping.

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

/// Assert exactly one error with the given code, whose message contains each
/// fragment.
#[track_caller]
fn rejects(src: &str, want: &str, fragments: &[&str]) {
    let e = errors(src);
    let hit: Vec<_> = e.iter().filter(|(c, _)| c == want).collect();
    assert_eq!(
        hit.len(),
        1,
        "expected exactly one {want} error, got: {e:?}"
    );
    for frag in fragments {
        assert!(
            hit[0].1.contains(frag),
            "message {:?} is missing fragment {frag:?}",
            hit[0].1,
        );
    }
}

const DEFS: &str = "struct Point:\n    int64 x\n    int64 y\n\n\
                     value struct V:\n    int64 a\n\n\
                     enum Color:\n    Red\n    Green\n\n\
                     enum Shape:\n    Circle(float64 r)\n    Square(float64 s)\n\n";

// ---- accepted: reference / heap objects -> int64 --------------------------

#[test]
fn id_of_a_list_is_int64() {
    ok("def main():\n    auto xs = [1, 2, 3]\n    int64 n = id(xs)\n    print(n)\n");
}

#[test]
fn id_of_a_dict_is_ok() {
    ok("def main():\n    auto d = {\"a\": 1}\n    auto n = id(d)\n    print(n)\n");
}

#[test]
fn id_of_a_set_is_ok() {
    ok("def main():\n    auto s = {1, 2, 3}\n    auto n = id(s)\n    print(n)\n");
}

#[test]
fn id_of_a_str_is_ok() {
    // `str` is a heap reference in Zap, so it has an object identity.
    ok("def main():\n    str s = \"hello\"\n    auto n = id(s)\n    print(n)\n");
}

#[test]
fn id_of_a_reference_struct_is_ok() {
    ok(&format!(
        "{DEFS}def main():\n    auto p = Point(1, 2)\n    auto n = id(p)\n    print(n)\n"
    ));
}

#[test]
fn id_of_a_data_carrying_enum_is_ok() {
    // A tier-3 (data-carrying) enum boxes to a heap object.
    ok(&format!(
        "{DEFS}def main():\n    auto c = Shape.Circle(1.0)\n    auto n = id(c)\n    print(n)\n"
    ));
}

#[test]
fn id_of_an_optional_is_ok() {
    // `Optional[T]` is in the `is` identity domain (`x is None`), so `id` must
    // accept it too — `id`'s domain is a superset of `is`'s, keeping
    // `a is b <=> id(a)==id(b)` expressible wherever `is` type-checks.
    ok("def main():\n    Optional[int64] x = 5\n    auto n = id(x)\n    print(n)\n");
}

#[test]
fn id_of_a_bytes_is_ok() {
    ok("def main():\n    bytes b = b\"abc\"\n    auto n = id(b)\n    print(n)\n");
}

#[test]
fn id_result_type_is_int64_and_comparable() {
    // The result is an `int64`, so it binds to an `int64` slot and the `id`-of-`is`
    // agreement reads naturally as an integer comparison yielding `bool`.
    ok("def main():\n    auto a = [1]\n    auto b = a\n    \
        bool same = id(a) == id(b)\n    print(same)\n");
}

// ---- rejected: value types have no heap identity (ZAP4024) ----------------

#[test]
fn id_of_an_int_is_a_compile_error() {
    rejects(
        "def main():\n    int64 x = 5\n    auto n = id(x)\n",
        "ZAP4024",
        &["reference (heap) objects only", "int64", "value type"],
    );
}

#[test]
fn id_of_a_float_is_a_compile_error() {
    rejects(
        "def main():\n    float64 x = 1.5\n    auto n = id(x)\n",
        "ZAP4024",
        &["reference (heap) objects only", "float64"],
    );
}

#[test]
fn id_of_a_bool_is_a_compile_error() {
    rejects(
        "def main():\n    bool b = True\n    auto n = id(b)\n",
        "ZAP4024",
        &["reference (heap) objects only"],
    );
}

#[test]
fn id_of_a_value_struct_is_a_compile_error() {
    rejects(
        &format!("{DEFS}def main():\n    auto v = V(7)\n    auto n = id(v)\n"),
        "ZAP4024",
        &["reference (heap) objects only", "value type"],
    );
}

#[test]
fn id_of_a_by_value_tuple_is_a_compile_error() {
    rejects(
        "def main():\n    auto t = (1, 2)\n    auto n = id(t)\n",
        "ZAP4024",
        &["reference (heap) objects only"],
    );
}

#[test]
fn id_of_a_tier1_enum_is_a_compile_error() {
    // A tier-1 (fieldless) enum is a scalar discriminant with no heap identity.
    rejects(
        &format!("{DEFS}def main():\n    auto c = Color.Red\n    auto n = id(c)\n"),
        "ZAP4024",
        &["reference (heap) objects only"],
    );
}

// ---- arity -----------------------------------------------------------------

#[test]
fn id_requires_exactly_one_argument_zero() {
    rejects(
        "def main():\n    auto n = id()\n",
        "ZAP4025",
        &["exactly one positional argument"],
    );
}

#[test]
fn id_requires_exactly_one_argument_two() {
    rejects(
        "def main():\n    auto a = [1]\n    auto b = [2]\n    auto n = id(a, b)\n",
        "ZAP4025",
        &["exactly one positional argument"],
    );
}

#[test]
fn id_rejects_a_keyword_argument() {
    rejects(
        "def main():\n    auto a = [1]\n    auto n = id(x=a)\n",
        "ZAP4025",
        &["exactly one positional argument"],
    );
}

// ---- `id` is a SOFT builtin: a user-defined `id` shadows it ----------------

#[test]
fn a_user_defined_generic_id_shadows_the_builtin() {
    // `id` is a very common identity-function name. A user `def id[T]` must keep
    // working (the pre-#2192 behaviour): the call resolves to the user function,
    // returning its own type, NOT the `int64` builtin — and crucially a scalar
    // argument is then NOT a value-type error, because the builtin never fires.
    ok("def id[T](T x) -> T:\n    return x\n\n\
         def main():\n    int64 a = id(7)\n    print(a)\n");
}

#[test]
fn a_user_defined_nongeneric_id_shadows_the_builtin() {
    // The non-generic shadow: `def id(int64) -> int64` takes a scalar the builtin
    // would reject, proving the builtin yields entirely to the user function.
    ok("def id(int64 x) -> int64:\n    return x + 1\n\n\
         def main():\n    int64 a = id(41)\n    print(a)\n");
}
