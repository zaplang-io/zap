//! C FFI error-translation front-end checks (FFI-5 / #545, `docs/design/c-ffi.md`
//! §8). `ffi.checked` / `ffi.checked_code` are the opt-in safe-wrapper surface
//! that turns a C failure signal (errno / NULL / a returned error code) into a
//! Zap typed exception; the raw `extern "c"` call stays unchecked. These are
//! host-only front-end checks (result typing + the ZAP5149–5152 diagnostics); the
//! boundary errno-capture + raise behaviour is runtime/codegen, pinned by the
//! `ffi_errno` golden and the immix `gc.rs` no-clobber self-test on CI.
//!
//! The exact spelling (`checked`/`checked_code`, `fails=`/`fails_negative=`/`ok=`)
//! is Experimental surface the maintainer may finalize at review; these tests
//! document the proposed v1 shape.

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

// Externs with one of each failure-convention return shape. Integer args keep the
// inner calls simple (no cstr marshalling): the point under test is the WRAPPER,
// not argument passing.
const EXTERN: &str = "extern \"c\":\n    \
     def c_open(int32 flags) -> int32\n    \
     def c_fopen(int32 x) -> cptr[cvoid]\n    \
     def c_rc(int32 x) -> int32\n    \
     def c_void_fn(int32 x) -> cvoid\n";

fn prog(body: &str) -> String {
    format!("{EXTERN}{body}")
}

// ---- ffi.checked happy paths ------------------------------------------------

#[test]
fn checked_int_return_default_sentinel_ok() {
    // An int return: the default sentinel is -1, result type is the raw int32.
    assert_ok(&prog(
        "def f() -> int32:\n    return ffi.checked(c_open(0))\n",
    ));
}

#[test]
fn checked_pointer_return_default_null_ok() {
    // A pointer return: the default sentinel is NULL; result is the raw cptr.
    assert_ok(&prog(
        "def g() -> cptr[cvoid]:\n    return ffi.checked(c_fopen(0))\n",
    ));
}

#[test]
fn checked_explicit_int_sentinel_ok() {
    assert_ok(&prog(
        "def f() -> int32:\n    return ffi.checked(c_open(0), fails=0)\n",
    ));
}

#[test]
fn checked_fails_negative_ok() {
    assert_ok(&prog(
        "def f() -> int32:\n    return ffi.checked(c_open(0), fails_negative=true)\n",
    ));
}

#[test]
fn checked_code_default_ok() {
    assert_ok(&prog(
        "def f() -> int32:\n    return ffi.checked_code(c_rc(1))\n",
    ));
}

#[test]
fn checked_code_explicit_ok_value() {
    assert_ok(&prog(
        "def f() -> int32:\n    return ffi.checked_code(c_rc(1), ok=0)\n",
    ));
}

#[test]
fn checked_result_is_the_raw_return_type() {
    // The checked call yields the extern's own return type, so it binds and flows
    // like the raw value — here an int32 assigned to an int32-typed `let`.
    assert_ok(&prog(
        "def f():\n    int32 fd = ffi.checked(c_open(0))\n    print(int64(fd))\n",
    ));
}

// ---- ZAP5149: argument is not a direct extern call -------------------------

#[test]
fn checked_rejects_non_call_argument() {
    assert_code(
        &prog("def f(int32 fd):\n    print(int64(ffi.checked(fd)))\n"),
        "ZAP5149",
    );
}

#[test]
fn checked_rejects_non_extern_call() {
    assert_code(
        &prog(
            "def helper() -> int32:\n    return 0\n\
               def f():\n    print(int64(ffi.checked(helper())))\n",
        ),
        "ZAP5149",
    );
}

#[test]
fn checked_code_rejects_non_extern_call() {
    assert_code(
        &prog("def f(int32 x):\n    print(int64(ffi.checked_code(x)))\n"),
        "ZAP5149",
    );
}

// ---- ZAP5150: invalid ffi.checked sentinel ---------------------------------

#[test]
fn checked_rejects_void_return() {
    // `cvoid` return has no failure sentinel.
    assert_code(
        &prog("def f():\n    ffi.checked(c_void_fn(0))\n"),
        "ZAP5150",
    );
}

#[test]
fn checked_rejects_int_sentinel_on_pointer_return() {
    assert_code(
        &prog("def g() -> cptr[cvoid]:\n    return ffi.checked(c_fopen(0), fails=0)\n"),
        "ZAP5150",
    );
}

#[test]
fn checked_rejects_non_literal_fails() {
    assert_code(
        &prog("def f(int32 s) -> int32:\n    return ffi.checked(c_open(0), fails=s)\n"),
        "ZAP5150",
    );
}

#[test]
fn checked_rejects_unknown_kwarg() {
    assert_code(
        &prog("def f() -> int32:\n    return ffi.checked(c_open(0), when=0)\n"),
        "ZAP5150",
    );
}

// ---- ZAP5151: invalid ffi.checked_code call --------------------------------

#[test]
fn checked_code_rejects_pointer_return() {
    assert_code(
        &prog("def f():\n    ffi.checked_code(c_fopen(0), ok=0)\n"),
        "ZAP5151",
    );
}

#[test]
fn checked_code_rejects_non_literal_ok() {
    assert_code(
        &prog("def f(int32 s) -> int32:\n    return ffi.checked_code(c_rc(1), ok=s)\n"),
        "ZAP5151",
    );
}

#[test]
fn checked_code_rejects_unknown_kwarg() {
    assert_code(
        &prog("def f() -> int32:\n    return ffi.checked_code(c_rc(1), bad=0)\n"),
        "ZAP5151",
    );
}

// ---- ZAP5152: conflicting sentinel options ---------------------------------

#[test]
fn checked_rejects_fails_and_fails_negative_together() {
    assert_code(
        &prog(
            "def f() -> int32:\n    return ffi.checked(c_open(0), fails=0, fails_negative=true)\n",
        ),
        "ZAP5152",
    );
}
