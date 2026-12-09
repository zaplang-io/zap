//! `HTTPError` — sema acceptance for the #1992 dedicated HTTP protocol error
//! type (decisions/stdlib/1992-http-error-hierarchy.md), a subclass of `OSError`.
//!
//! Host-only (parse + sema, no LLVM): the runtime raise / catch behaviour is
//! pinned by the `http_err_connection_refused` and `http_err_protocol_hierarchy`
//! goldens on the full CI matrix. These checks pin the *compile-time* half — that
//! `HTTPError` is recognized as a built-in exception type (raiseable and nameable
//! in `except`), and that the error types the `http` client now raises
//! (`OSError`, `TimeoutError`, `HTTPError`) are all nameable — which a host
//! `cargo test` verifies without a backend.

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

#[test]
fn http_error_is_raiseable() {
    assert_ok("def f():\n    raise HTTPError(\"bad status line\")\n");
}

#[test]
fn http_error_except_by_name() {
    assert_ok(
        "def f():\n    \
         try:\n        \
         raise HTTPError(\"bad status line\")\n    \
         except HTTPError as e:\n        \
         print(e)\n",
    );
}

#[test]
fn http_client_failures_nameable_as_os_error() {
    // The #1992 repro: connection/protocol/timeout faults from the http client
    // are all catchable as OSError (HTTPError and TimeoutError both ⊂ OSError).
    assert_ok(
        "import http\n\
         def f():\n    \
         try:\n        \
         auto r = http.get(\"http://127.0.0.1:1/\")\n        \
         print(http.status(r))\n    \
         except OSError as e:\n        \
         print(e)\n",
    );
}

#[test]
fn http_error_and_timeout_and_os_error_all_nameable() {
    assert_ok(
        "def f():\n    \
         try:\n        \
         raise HTTPError(\"x\")\n    \
         except HTTPError:\n        \
         pass\n    \
         except TimeoutError:\n        \
         pass\n    \
         except OSError:\n        \
         pass\n",
    );
}
