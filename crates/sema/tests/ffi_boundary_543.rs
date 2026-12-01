//! C FFI call boundary + `pin` front-end checks (FFI-3 / #543,
//! `docs/design/c-ffi.md` §2). FFI-2 (#542) gave the FFI type vocabulary meaning
//! but left `extern "c"` blocks non-callable; FFI-3 makes the functions callable
//! (bound under their bare C name in `collect_sigs`), type-checks calls against
//! the C signature, validates the signature vocabulary (ZAP5145), and adds the
//! `with pin(buf) as p:` region head (ZAP5146 for a non-pinnable operand). These
//! are host-only front-end checks; the GC-safe call boundary, the pin table and
//! the move-stress behaviour are codegen + runtime, pinned by the
//! `tests/golden/ffi_boundary` golden and the immix `gc.rs` self-tests on CI.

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

// ---- an extern "c" function is callable and type-checks its arguments -------

#[test]
fn extern_c_scalar_fn_is_callable() {
    // The bare C name resolves as a free function; a matching-arity scalar call
    // type-checks and its declared return flows into an `int64` binding.
    assert_ok(
        "extern \"c\":\n    def c_add(int64 a, int64 b) -> int64\n\
         def main():\n    int64 r = c_add(2, 40)\n    print(r)\n",
    );
}

#[test]
fn extern_c_pointer_and_cstr_params_resolve() {
    // `cptr[T]`, `cstr`, `cvoid` (return) and the `c_*` aliases are all valid
    // boundary types in a signature.
    assert_ok(
        "@repr(c)\nstruct PGconn:\n    int64 tag\n\
         extern \"c\":\n    def PQconnectdb(cstr dsn) -> cptr[PGconn]\n    \
         def PQfinish(cptr[PGconn] conn) -> cvoid\n    \
         def c_strlen(cstr s) -> c_size\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn extern_c_void_and_cvoid_returns_are_allowed() {
    // A no-value C function may be written `-> void` or `-> cvoid` (both the C
    // `void`); neither is a GC value, so the boundary accepts them. This pins the
    // grammar-coverage `extern_fn` example (`-> void`) against the FFI-3 gate.
    assert_ok(
        "@repr(c)\nstruct PGconn:\n    int64 tag\n\
         extern \"c\":\n    def PQfinish(cptr[PGconn] conn) -> void\n    \
         def c_free(cptr[cvoid] p) -> cvoid\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn extern_c_call_arity_is_checked() {
    // Too few / too many arguments to an extern function are a call error, just
    // like any free function (the sig is in the ordinary name-dispatch table).
    assert_code(
        "extern \"c\":\n    def c_add(int64 a, int64 b) -> int64\n\
         def main():\n    int64 r = c_add(1)\n    print(r)\n",
        "ZAP4020",
    );
}

// ---- ZAP5145: only C-boundary types may cross an extern signature ----------

#[test]
fn extern_c_rejects_gc_ref_param() {
    // A Zap `str` cannot be passed to C directly — it is a GC object, not a C
    // string; cross the boundary with `cstr`/`cptr` or pin it (FFI-4).
    assert_code(
        "extern \"c\":\n    def takes_str(str s) -> int64\n\
         def main():\n    print(0)\n",
        "ZAP5145",
    );
}

#[test]
fn extern_c_rejects_list_return() {
    assert_code(
        "extern \"c\":\n    def makes_list() -> list[int64]\n\
         def main():\n    print(0)\n",
        "ZAP5145",
    );
}

#[test]
fn extern_c_allows_repr_c_struct_by_value() {
    // A `@repr(c)` aggregate may cross the boundary BY VALUE (#2225): codegen
    // classifies it per the platform C ABI. Both as a parameter and as a return.
    assert_ok(
        "@repr(c)\nstruct Point:\n    int64 x\n    int64 y\n\
         extern \"c\":\n    def dist(Point p) -> float64\n    \
         def origin() -> Point\n\
         def main():\n    print(0)\n",
    );
}

#[test]
fn extern_c_still_rejects_non_repr_c_struct_and_gc_value() {
    // By-value is only for `@repr(c)`: a plain struct (unspecified layout) and a
    // GC value (`str`) are still rejected (ZAP5145).
    assert_code(
        "struct Plain:\n    int64 x\n\
         extern \"c\":\n    def f(Plain p) -> void\n\
         def main():\n    print(0)\n",
        "ZAP5145",
    );
    assert_code(
        "extern \"c\":\n    def g(str s) -> void\n\
         def main():\n    print(0)\n",
        "ZAP5145",
    );
}

#[test]
fn extern_c_allows_repr_c_struct_by_pointer() {
    // The same aggregate behind a `cptr[...]` is fine.
    assert_ok(
        "@repr(c)\nstruct Point:\n    int64 x\n    int64 y\n\
         extern \"c\":\n    def dist(cptr[Point] p) -> float64\n\
         def main():\n    print(0)\n",
    );
}

// ---- `with pin(buf) as p:` : handle type + ZAP5146 for a bad operand -------

#[test]
fn pin_region_binds_pin_handle_with_ptr_and_len() {
    // `pin(bytes)` yields a `Pin` handle exposing `p.ptr` (a `cptr`) and `p.len`
    // (an `int64`), which flow into an extern call.
    assert_ok(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    bytes b = b\"hi\"\n    with pin(b) as p:\n        \
         int64 s = c_sum(p.ptr, p.len)\n        print(s)\n",
    );
}

#[test]
fn pin_region_accepts_str() {
    assert_ok("def main():\n    str s = \"hi\"\n    with pin(s) as p:\n        print(p.len)\n");
}

#[test]
fn pin_rejects_non_buffer_operand() {
    // A scalar is not a pinnable buffer.
    assert_code(
        "def main():\n    int64 n = 5\n    with pin(n) as p:\n        print(p.len)\n",
        "ZAP5146",
    );
}

#[test]
fn pin_rejects_list_operand() {
    // `bytearray`/`array` marshalling is FFI-4; a `list` is never a flat buffer.
    assert_code(
        "def main():\n    list[int64] xs = [1, 2]\n    with pin(xs) as p:\n        print(p.len)\n",
        "ZAP5146",
    );
}
