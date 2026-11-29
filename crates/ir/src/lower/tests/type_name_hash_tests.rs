//! Host-only tests for `type_name_hash` — the stable runtime type-id name-hash
//! shared by custom exception type-ids and the `Any` descriptor `type_id`
//! widening (epic #1724, #1726, ADR locked #7).
//!
//! These lock the hash CONVENTION (FNV-1a, 61-bit mask, +1024 offset) and the
//! exact values the runtime's static leaf descriptors in
//! `crates/codegen/src/runtime/any.inc.c` bake in as literals. If this test and
//! that fragment ever disagree, one of them drifted: codegen (which calls this
//! function) would emit a `type_id` the runtime leaves do not, breaking the
//! single-source-of-truth guarantee. The standalone C test
//! (`crates/codegen/tests/zapany_test.c`) independently recomputes the same hash
//! and asserts the fragment's literals; this is the Rust half of that pincer.

use crate::lower::type_name_hash;

#[test]
fn convention_basics() {
    // Offset: ids below 1024 are reserved for the built-in exception hierarchy,
    // so every name-hash is >= 1024.
    assert!(type_name_hash("") >= 1024);
    assert!(type_name_hash("int64") >= 1024);
    // Deterministic / stable across calls.
    assert_eq!(type_name_hash("int64"), type_name_hash("int64"));
    // Distinct names → distinct ids (no trivial collisions in this set).
    assert_ne!(type_name_hash("int8"), type_name_hash("int16"));
    assert_ne!(type_name_hash("int32"), type_name_hash("int64"));
    assert_ne!(type_name_hash("float32"), type_name_hash("float64"));
    assert_ne!(type_name_hash("None"), type_name_hash("Any"));
}

#[test]
fn matches_runtime_leaf_literals() {
    // These MUST equal the literals in `runtime/any.inc.c`. Computed from the
    // FNV-1a convention; hard-coded here so the test is an independent oracle
    // rather than a tautology against the function under test.
    let cases: &[(&str, u64)] = &[
        ("bool", 0x0d2fd49bc6b018bd),
        ("char", 0x12a393910b5b42bd),
        ("int8", 0x15a67dc57a8fe632),
        ("int16", 0x19e84c8f42970671),
        ("int32", 0x19e1c08f4291acdf),
        ("int64", 0x19d0c88f42834744),
        ("float32", 0x0d029aa3885d5e30),
        ("float64", 0x0cf8aea388552ba7),
        ("None", 0x069b18c6d2d9cd5b),
        ("Any", 0x1999d4199ff4582d),
    ];
    for (name, want) in cases {
        assert_eq!(
            type_name_hash(name),
            *want,
            "type_name_hash({name:?}) drifted from the runtime leaf literal"
        );
    }
}

#[test]
fn mirrors_custom_exception_type_id() {
    // The ADR says `type_id` mirrors custom exception type-ids. They share this
    // one function, so for any name the two must agree exactly.
    for name in ["MyError", "Widget", "int64", "Any", "坐标"] {
        assert_eq!(
            type_name_hash(name) as i64,
            crate::lower::custom_exception_type_id(name),
            "type_id and custom exception id diverged for {name:?}"
        );
    }
}
