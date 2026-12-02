//! C FFI callback error-return sentinel front-end checks (FFI-6b / #2260,
//! `docs/design/c-ffi.md` §6): the `ffi.callback(f, on_uncaught=<lit>)` wrapper
//! that makes a `cfn` callback return a chosen sentinel to C on an uncaught Zap
//! exception, instead of aborting (the FFI-6 default). All checks here are the
//! front-end sentinel validation + the ZAP5169 diagnostic; the runtime behaviour
//! (catch at the landing pad, swallow, return the sentinel, program continues)
//! is pinned by the `tests/golden` goldens under both collectors + ASan on CI.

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

#[track_caller]
fn assert_no_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        !errs.iter().any(|(c, _)| c == code),
        "expected NO {code} error, got: {errs:?}"
    );
}

// A C library with an integer-returning callback slot, a pointer-returning one, a
// void-returning one, and an `extern "c"` function. Matching Zap callbacks follow.
const EXTERN: &str = "\
extern \"c\":\n\
\x20   def set_cb(cfn[(c_int) -> c_int] cb) -> cvoid\n\
\x20   def set_pp(cfn[(cptr[cvoid]) -> cptr[cvoid]] cb) -> cvoid\n\
\x20   def set_vv(cfn[(c_int) -> void] cb) -> cvoid\n\
\x20   def c_cb(c_int n) -> c_int\n";

const CBS: &str = "\
def on_tick(c_int n) -> c_int:\n    return n + 1\n\
def passthru(cptr[cvoid] p) -> cptr[cvoid]:\n    return p\n\
def on_void(c_int n):\n    return\n";

// ---- accepted sentinels ----------------------------------------------------

#[test]
fn integer_return_with_an_integer_sentinel_is_accepted() {
    assert_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(on_tick, on_uncaught=-1))\n"
    ));
}

#[test]
fn integer_return_with_a_zero_sentinel_is_accepted() {
    assert_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(on_tick, on_uncaught=0))\n"
    ));
}

#[test]
fn integer_return_with_a_large_sentinel_is_accepted() {
    assert_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(on_tick, on_uncaught=255))\n"
    ));
}

#[test]
fn pointer_return_with_a_null_sentinel_is_accepted() {
    assert_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_pp(ffi.callback(passthru, on_uncaught=0))\n"
    ));
}

#[test]
fn void_return_without_a_sentinel_is_accepted() {
    // A void callback swallows and returns; the wrapper presence alone requests it.
    assert_ok(&format!(
        "{EXTERN}{CBS}def main():\n    set_vv(ffi.callback(on_void))\n"
    ));
}

#[test]
fn a_sentinel_wrapper_still_passes_the_signature_match() {
    // The inner callback is still checked against the `cfn` target exactly as a
    // bare name — a matching one is clean of ZAP5160/ZAP5161.
    let src =
        format!("{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(on_tick, on_uncaught=-1))\n");
    assert_no_code(&src, "ZAP5160");
    assert_no_code(&src, "ZAP5161");
    assert_no_code(&src, "ZAP5169");
}

// ---- rejected sentinels (ZAP5169) ------------------------------------------

#[test]
fn integer_return_without_a_sentinel_is_rejected() {
    // `ffi.callback` means "swallow"; an integer return must say what to return.
    assert_code(
        &format!("{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(on_tick))\n"),
        "ZAP5169",
    );
}

#[test]
fn integer_return_with_a_non_literal_sentinel_is_rejected() {
    assert_code(
        &format!(
            "{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(on_tick, on_uncaught=1 + 1))\n"
        ),
        "ZAP5169",
    );
}

#[test]
fn pointer_return_with_a_non_zero_sentinel_is_rejected() {
    // A pointer-returning callback's only sentinel is NULL (`0`).
    assert_code(
        &format!("{EXTERN}{CBS}def main():\n    set_pp(ffi.callback(passthru, on_uncaught=7))\n"),
        "ZAP5169",
    );
}

#[test]
fn pointer_return_without_a_sentinel_is_rejected() {
    assert_code(
        &format!("{EXTERN}{CBS}def main():\n    set_pp(ffi.callback(passthru))\n"),
        "ZAP5169",
    );
}

#[test]
fn void_return_with_a_surplus_sentinel_is_rejected() {
    // Nothing to return — an `on_uncaught` value on a void callback is a misuse.
    assert_code(
        &format!("{EXTERN}{CBS}def main():\n    set_vv(ffi.callback(on_void, on_uncaught=0))\n"),
        "ZAP5169",
    );
}

#[test]
fn an_extern_function_with_a_sentinel_is_rejected() {
    // An `extern "c"` callback is raw C; it cannot raise a Zap exception, so an
    // `on_uncaught` sentinel is meaningless.
    assert_code(
        &format!("{EXTERN}{CBS}def main():\n    set_cb(ffi.callback(c_cb, on_uncaught=-1))\n"),
        "ZAP5169",
    );
}

#[test]
fn a_sentinel_wrapper_around_a_signature_mismatch_still_reports_5161() {
    // The sentinel is validated AND the inner callback's signature must match.
    assert_code(
        &format!(
            "{EXTERN}def two(c_int a, c_int b) -> c_int:\n    return a\n\
             def main():\n    set_cb(ffi.callback(two, on_uncaught=-1))\n"
        ),
        "ZAP5161",
    );
}
