//! C FFI EXPERIMENTAL arena-backed allocator front-end checks (FFI-11 / #551,
//! `docs/design/c-ffi.md` §9 option 3 + Appendix A).
//!
//! `a.c_allocator()` on a `with arena(...) as a:` handle returns a `CArena`, an
//! arena-backed C allocator context. `.opaque()` is the token a trusted leaf
//! library's own allocator-registration API receives (so the library's
//! allocations land in the arena's non-moving, bulk-freed region rather than
//! system `malloc`); `.reserved_bytes()` / `.allocations()` read the accounting.
//! These are host-only front-end checks (the `CArena` surface types + the ZAP5173
//! misuse diagnostic). The @scoped escape rule (a `CArena` may not outlive its
//! arena block, ZAP5129/ZAP5131) is pinned by `crates/driver/tests/error_codes.rs`
//! (`arena_codes`); the runtime behaviour (non-moving, bulk-free at close,
//! leaf-opacity, cap→OOM) is pinned by the `tests/golden_projects/ffi_arena*`
//! end-to-end goldens on CI under both collectors + ASan.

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
        "expected a {code} error, got: {errs:?}"
    );
}

// ---- a.c_allocator() -> CArena ----------------------------------------------

#[test]
fn c_allocator_returns_a_carena_with_the_accounting_surface() {
    // `a.c_allocator()` binds a `CArena` exposing `.opaque()` / `.reserved_bytes()`
    // / `.allocations()`; all type-check inside the arena block.
    assert_ok(
        "def main():\n    with arena(cap=1 << 20) as a:\n        auto ca = a.c_allocator()\n        \
         print(ca.reserved_bytes())\n        print(ca.allocations())\n",
    );
}

#[test]
fn c_allocator_opaque_is_a_c_pointer() {
    // `.opaque()` yields the token to hand a C library's registration API; it is a
    // raw C pointer, so it type-checks against a `cptr[cvoid]` parameter (a borrow
    // out of the arena block, which is allowed).
    assert_ok(
        "extern \"c\":\n    def lib_install(cptr[cvoid] ud) -> cvoid\n\n\
         def main():\n    with arena() as a:\n        auto ca = a.c_allocator()\n        lib_install(ca.opaque())\n",
    );
}

#[test]
fn c_allocator_rejects_arguments() {
    assert_code(
        "def main():\n    with arena() as a:\n        auto ca = a.c_allocator(1)\n",
        "ZAP5173",
    );
    assert_code(
        "def main():\n    with arena() as a:\n        auto ca = a.c_allocator(\"x\")\n",
        "ZAP5173",
    );
}

#[test]
fn c_allocator_no_args_is_accepted() {
    // The well-formed no-argument form must not trip the misuse diagnostic.
    let errs =
        sema_errors("def main():\n    with arena() as a:\n        auto ca = a.c_allocator()\n");
    assert!(
        !errs.iter().any(|(c, _)| c == "ZAP5173"),
        "unexpected ZAP5173 on the well-formed form: {errs:?}"
    );
}

#[test]
fn carena_type_is_referenceable_directly() {
    // Naming `CArena` as a declared type pulls the prelude struct in and checks.
    assert_ok(
        "def take(CArena c) -> int64:\n    return c.allocations()\n\
         def main():\n    with arena() as a:\n        auto n = take(a.c_allocator())\n",
    );
}
