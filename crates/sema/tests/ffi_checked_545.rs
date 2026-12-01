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
     def c_void_fn(int32 x) -> cvoid\n    \
     def c_strerr(int32 code) -> cstr\n    \
     def c_strerr_bad_ret(int32 code) -> int32\n";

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

// ===========================================================================
// FFI-5 follow-ups (#2241): errcheck predicate + strerror hook
// ===========================================================================

// ---- ffi.checked(..., errcheck=<def>) happy paths --------------------------

#[test]
fn errcheck_predicate_ok() {
    // A top-level `def` taking the return type and returning bool.
    assert_ok(&prog(
        "def failed(int32 rc) -> bool:\n    return rc < 0 or rc == 42\n\
         def f() -> int32:\n    return ffi.checked(c_open(0), errcheck=failed)\n",
    ));
}

#[test]
fn errcheck_on_pointer_return_ok() {
    // errcheck supplies the whole test, so it is valid on a pointer return too
    // (the predicate takes the pointer and decides).
    assert_ok(&prog(
        "def bad(cptr[cvoid] p) -> bool:\n    return False\n\
         def g() -> cptr[cvoid]:\n    return ffi.checked(c_fopen(0), errcheck=bad)\n",
    ));
}

// ---- ZAP5153: invalid errcheck predicate -----------------------------------

#[test]
fn errcheck_rejects_extern_function() {
    // An `extern "c"` function is not a Zap `(…) -> bool` predicate.
    assert_code(
        &prog("def f() -> int32:\n    return ffi.checked(c_open(0), errcheck=c_rc)\n"),
        "ZAP5153",
    );
}

#[test]
fn errcheck_rejects_non_bool_return() {
    assert_code(
        &prog(
            "def notbool(int32 rc) -> int32:\n    return rc\n\
             def f() -> int32:\n    return ffi.checked(c_open(0), errcheck=notbool)\n",
        ),
        "ZAP5153",
    );
}

#[test]
fn errcheck_rejects_wrong_arity() {
    assert_code(
        &prog(
            "def two(int32 a, int32 b) -> bool:\n    return a == b\n\
             def f() -> int32:\n    return ffi.checked(c_open(0), errcheck=two)\n",
        ),
        "ZAP5153",
    );
}

#[test]
fn errcheck_rejects_incompatible_param_type() {
    // The predicate's parameter must accept the wrapped call's return type; a
    // `str` parameter does not accept an `int32` return.
    assert_code(
        &prog(
            "def wants_str(str s) -> bool:\n    return True\n\
             def f() -> int32:\n    return ffi.checked(c_open(0), errcheck=wants_str)\n",
        ),
        "ZAP5153",
    );
}

#[test]
fn errcheck_rejects_non_name() {
    // A lambda / expression is not a bare top-level `def` reference.
    assert_code(
        &prog("def f() -> int32:\n    return ffi.checked(c_open(0), errcheck=lambda rc: rc < 0)\n"),
        "ZAP5153",
    );
}

// ---- ZAP5154: errcheck conflicts with a built-in sentinel ------------------

#[test]
fn errcheck_rejects_combined_with_fails() {
    assert_code(
        &prog(
            "def failed(int32 rc) -> bool:\n    return rc < 0\n\
             def f() -> int32:\n    return ffi.checked(c_open(0), fails=0, errcheck=failed)\n",
        ),
        "ZAP5154",
    );
}

#[test]
fn errcheck_rejects_combined_with_fails_negative() {
    assert_code(
        &prog(
            "def failed(int32 rc) -> bool:\n    return rc < 0\n\
             def f() -> int32:\n    return ffi.checked(c_open(0), fails_negative=true, errcheck=failed)\n",
        ),
        "ZAP5154",
    );
}

// ---- ffi.checked_code(..., strerror=<extern>) happy path -------------------

#[test]
fn strerror_hook_ok() {
    assert_ok(&prog(
        "def f() -> int32:\n    return ffi.checked_code(c_rc(1), ok=0, strerror=c_strerr)\n",
    ));
}

// ---- ZAP5155: invalid strerror hook ----------------------------------------

#[test]
fn strerror_rejects_non_extern_function() {
    // A Zap function is not an `extern "c"` strerror mapper.
    assert_code(
        &prog(
            "def my_str(int32 c) -> cstr:\n    return c_strerr(c)\n\
             def f() -> int32:\n    return ffi.checked_code(c_rc(1), strerror=my_str)\n",
        ),
        "ZAP5155",
    );
}

#[test]
fn strerror_rejects_non_cstr_return() {
    assert_code(
        &prog(
            "def f() -> int32:\n    return ffi.checked_code(c_rc(1), strerror=c_strerr_bad_ret)\n",
        ),
        "ZAP5155",
    );
}

#[test]
fn strerror_rejects_non_name() {
    assert_code(
        &prog("def f() -> int32:\n    return ffi.checked_code(c_rc(1), strerror=lambda c: c)\n"),
        "ZAP5155",
    );
}

// ---- the raw -sys path remains unwrapped (opt-in) --------------------------

#[test]
fn errcheck_and_strerror_do_not_leak_onto_raw_calls() {
    // A bare extern call takes no checked kwargs; `errcheck=`/`strerror=` are only
    // meaningful on the wrappers. (Compiles with no checked wrapper at all.)
    assert_ok(&prog(
        "def f():\n    int32 fd = c_open(0)\n    print(int64(fd))\n",
    ));
}
