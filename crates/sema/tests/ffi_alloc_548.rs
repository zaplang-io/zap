//! C FFI per-library allocator-hook front-end checks (FFI-8 / #548,
//! `docs/design/c-ffi.md` §9 option 1 — the default allocator strategy).
//!
//! `ffi.allocator() -> Allocator` creates an accounted system-`malloc`-backed
//! passthrough context; `.opaque()` is handed to a C library's own allocator
//! hook API, and `.live_bytes()` / `.bytes()` / `.allocations()` / `.set_limit(n)`
//! read/limit the accounting. These are host-only front-end checks (the
//! `Allocator` surface types + the ZAP5167/ZAP5168 diagnostics). The runtime
//! behaviour (accounting, 16-byte alignment, realloc content preservation, the
//! soft limit's NULL OOM path) is pinned by the `tests/golden_projects/ffi_alloc*`
//! end-to-end goldens on CI.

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

// ---- ffi.allocator() -> Allocator -------------------------------------------

#[test]
fn ffi_allocator_returns_an_allocator() {
    // `ffi.allocator()` binds an `Allocator` exposing the accounting surface.
    assert_ok(
        "def main():\n    auto a = ffi.allocator()\n    print(a.live_bytes())\n    \
         print(a.total_bytes())\n    print(a.allocations())\n    a.set_limit(1024)\n",
    );
}

#[test]
fn ffi_allocator_opaque_is_a_c_pointer() {
    // `.opaque()` yields the token to hand a C library's registration API; it is
    // a raw C pointer, so it type-checks against a `cptr[cvoid]` parameter.
    assert_ok(
        "extern \"c\":\n    def lib_install(cptr[cvoid] ud) -> cvoid\n\n\
         def main():\n    auto a = ffi.allocator()\n    lib_install(a.opaque())\n",
    );
}

#[test]
fn ffi_allocator_rejects_arguments() {
    assert_code("def main():\n    auto a = ffi.allocator(1)\n", "ZAP5167");
    assert_code(
        "def main():\n    auto a = ffi.allocator(\"x\")\n",
        "ZAP5167",
    );
}

#[test]
fn ffi_set_limit_takes_an_int() {
    assert_ok("def main():\n    auto a = ffi.allocator()\n    a.set_limit(0)\n");
    // A non-int limit is rejected by the ordinary `Allocator.set_limit(int64 n)`
    // method-argument type check (ZAP4021) — the user never reaches the internal
    // `ffi._alloc_set_limit` accessor (whose own misuse guard is ZAP5168).
    assert_code(
        "def main():\n    auto a = ffi.allocator()\n    a.set_limit(\"big\")\n",
        "ZAP4021",
    );
}

// ---- tier-1 canonical shims pass to a plain-shape hook API as `cfn`s ---------

#[test]
fn tier1_canonical_shims_coerce_to_cfn_by_bare_name() {
    // The runtime canonical allocator shims, declared `extern "c"`, pass by bare
    // name to a plain-shape allocator hook API — FFI-6's extern-name -> `cfn`
    // coercion (no trampoline, no GC entry). This is the zero-C-glue tier-1 path.
    assert_ok(
        "extern \"c\":\n\
         \x20   def zap_ffi_c_malloc(c_size n) -> cptr[cvoid]\n\
         \x20   def zap_ffi_c_free(cptr[cvoid] p) -> cvoid\n\
         \x20   def lib_set_alloc(cfn[(c_size) -> cptr[cvoid]] m, cfn[(cptr[cvoid]) -> cvoid] f) -> cvoid\n\n\
         def main():\n\
         \x20   lib_set_alloc(zap_ffi_c_malloc, zap_ffi_c_free)\n",
    );
}

// ---- the Allocator type is nameable directly --------------------------------

#[test]
fn allocator_type_annotation_is_accepted() {
    assert_ok("def main():\n    Allocator a = ffi.allocator()\n    print(a.live_bytes())\n");
}
