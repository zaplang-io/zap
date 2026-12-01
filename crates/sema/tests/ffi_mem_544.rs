//! C FFI memory & lifetimes front-end checks (FFI-4 / #544, `docs/design/c-ffi.md`
//! §5). The `ffi` module is the user-facing surface over the FFI-3 pin/root/
//! finalizer runtime:
//!   `ffi.root(obj) -> Handle` / `h.release()`   releasable rooted+pinned handle
//!   `ffi.unroot(id)`                             low-level handle release
//!   `with leaf(n) as b:`                         pointer-free, pinnable buffer (intrinsic)
//!   `ffi.to_cstr(s)` / `ffi.from_cstr(p)`        NUL-terminated C-string marshalling
//!   `ffi.on_finalize(obj, free_fn, raw)`         run a C free fn on collection
//!
//! These are host-only front-end checks (types + the ZAP5147/ZAP5148 diagnostics).
//! The
//! GC-safety behaviour (dynamic + generation-tagged root table, atomic-leaf
//! non-scan, finalizer-fires-once, cstr round-trip) is runtime + codegen, pinned
//! by the immix `gc.rs` self-tests and the `tests/golden/ffi_mem*` goldens on CI.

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

// A small `extern "c"` block used by the finalizer / cstr tests. `pg_new` takes
// no argument so a test can obtain a `cptr[PGconn]` without marshalling a string.
const EXTERN: &str = "@repr(c)\nstruct PGconn:\n    int64 tag\n\
     extern \"c\":\n    def PQfinish(cptr[PGconn] conn) -> cvoid\n    \
     def pg_new() -> cptr[PGconn]\n    \
     def c_strlen(cstr s) -> c_size\n";

// ---- ffi.root / Handle ------------------------------------------------------

#[test]
fn ffi_root_returns_a_handle_with_release() {
    // `ffi.root(obj)` binds a `Handle`, and `Handle` exposes `.release()`.
    assert_ok("def main():\n    auto s = \"keep me\"\n    auto h = ffi.root(s)\n    h.release()\n");
}

#[test]
fn ffi_root_wrong_arity_is_rejected() {
    assert_code("def main():\n    auto h = ffi.root()\n", "ZAP5147");
    assert_code(
        "def main():\n    auto h = ffi.root(\"a\", \"b\")\n",
        "ZAP5147",
    );
}

#[test]
fn ffi_root_rejects_keyword_argument() {
    assert_code("def main():\n    auto h = ffi.root(obj=\"a\")\n", "ZAP5147");
}

// ---- ffi.unroot -------------------------------------------------------------

#[test]
fn ffi_unroot_takes_an_int64_id() {
    assert_ok("def main():\n    int64 id = 5\n    ffi.unroot(id)\n");
}

#[test]
fn ffi_unroot_rejects_non_int() {
    assert_code("def main():\n    ffi.unroot(\"not an id\")\n", "ZAP5147");
}

// ---- with leaf(n) as b: (with-head intrinsic) -------------------------------

#[test]
fn leaf_with_head_binds_a_leaf_handle() {
    // `with leaf(n) as b:` binds a `Leaf` whose `.ptr`/`.len` hand to C.
    assert_ok(
        "extern \"c\":\n    def c_fill(cptr[cvoid] buf, int64 n) -> int64\n\
         def main():\n    with leaf(64) as b:\n        c_fill(b.ptr, b.len)\n",
    );
}

#[test]
fn leaf_rejects_non_int_size() {
    assert_code(
        "def main():\n    with leaf(\"big\") as b:\n        print(b.len)\n",
        "ZAP5148",
    );
}

#[test]
fn leaf_rejects_wrong_arity() {
    assert_code(
        "def main():\n    with leaf(1, 2) as b:\n        print(b.len)\n",
        "ZAP5148",
    );
}

// ---- with pin(bytearray) (FFI-4 extends the FFI-3 str/bytes borrow) ---------

#[test]
fn pin_accepts_bytearray() {
    // `bytearray`'s separate atomic data buffer is a pinnable (ptr, len) borrow.
    assert_ok(
        "extern \"c\":\n    def c_sum(cptr[cvoid] p, int64 n) -> int64\n\
         def main():\n    auto ba = bytearray(b\"abc\")\n    with pin(ba) as p:\n        c_sum(p.ptr, p.len)\n",
    );
}

#[test]
fn pin_rejects_a_list() {
    // A non-byte-buffer (a list) is still rejected; numeric `array` stays a
    // tracked follow-up, not silently accepted.
    assert_code(
        "def main():\n    auto xs = [1, 2, 3]\n    with pin(xs) as p:\n        print(p.len)\n",
        "ZAP5146",
    );
}

// ---- ffi.to_cstr / ffi.from_cstr -------------------------------------------

#[test]
fn ffi_to_cstr_accepts_str_and_bytes() {
    assert_ok(
        "def main():\n    auto a = ffi.to_cstr(\"hello\")\n    auto b = ffi.to_cstr(b\"bytes\")\n",
    );
}

#[test]
fn ffi_to_cstr_rejects_non_string() {
    assert_code("def main():\n    auto a = ffi.to_cstr(42)\n", "ZAP5147");
}

#[test]
fn ffi_from_cstr_accepts_a_c_pointer_and_returns_str() {
    // A `cstr`/`cptr` coming back from C marshals into a Zap `str`.
    assert_ok(
        "extern \"c\":\n    def c_name() -> cstr\n\
         def main():\n    str s = ffi.from_cstr(c_name())\n    print(s)\n",
    );
}

#[test]
fn ffi_from_cstr_rejects_a_zap_value() {
    assert_code(
        "def main():\n    str s = ffi.from_cstr(\"already a zap str\")\n",
        "ZAP5147",
    );
}

#[test]
fn ffi_to_cstr_roundtrip_to_extern_cstr_param() {
    // A cstr-marshalled buffer, pinned, is handed to a `cstr` C parameter.
    assert_ok(
        "extern \"c\":\n    def c_strlen(cstr s) -> c_size\n\
         def main():\n    auto cs = ffi.to_cstr(\"hi\")\n    with pin(cs) as p:\n        c_strlen(p.ptr)\n",
    );
}

// ---- ffi.on_finalize --------------------------------------------------------

#[test]
fn ffi_on_finalize_with_extern_free_fn_is_ok() {
    // The wrapper's finalizer is a declared `extern "c"` free function applied to
    // the wrapped `cptr`.
    let src = format!(
        "{EXTERN}struct Conn:\n    cptr[PGconn] raw\n\
         def conn_open() -> Conn:\n    auto c = Conn(pg_new())\n    \
         ffi.on_finalize(c, PQfinish, c.raw)\n    return c\n\
         def main():\n    auto c = conn_open()\n    print(0)\n"
    );
    assert_ok(&src);
}

#[test]
fn ffi_on_finalize_rejects_non_extern_finalizer() {
    // `free_me` is an ordinary Zap function, not an `extern "c"` symbol.
    let src = format!(
        "{EXTERN}struct Conn:\n    cptr[PGconn] raw\n\
         def free_me(cptr[PGconn] c) -> cvoid:\n    pass\n\
         def main():\n    auto c = Conn(pg_new())\n    \
         ffi.on_finalize(c, free_me, c.raw)\n"
    );
    assert_code(&src, "ZAP5147");
}

#[test]
fn ffi_on_finalize_rejects_wrong_arity() {
    let src = format!(
        "{EXTERN}struct Conn:\n    cptr[PGconn] raw\n\
         def main():\n    auto c = Conn(pg_new())\n    \
         ffi.on_finalize(c, PQfinish)\n"
    );
    assert_code(&src, "ZAP5147");
}

#[test]
fn ffi_on_finalize_rejects_non_pointer_raw() {
    // The third argument must be the C resource pointer, not a scalar.
    let src = format!(
        "{EXTERN}struct Conn:\n    cptr[PGconn] raw\n\
         def main():\n    auto c = Conn(pg_new())\n    \
         ffi.on_finalize(c, PQfinish, 123)\n"
    );
    assert_code(&src, "ZAP5147");
}

// ---- unknown method ---------------------------------------------------------

#[test]
fn ffi_unknown_method_is_an_error() {
    // An unregistered `ffi.*` method raises the uniform "no function" diagnostic.
    assert_code("def main():\n    ffi.nonexistent(1)\n", "ZAP3003");
}
