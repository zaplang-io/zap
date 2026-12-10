//! `tls.SSLError` / `tls.SSLCertVerificationError` / `tls.SSLEOFError` — sema
//! acceptance for the #2014 TLS error hierarchy
//! (decisions/stdlib/2014-tls-ssl-error.md), modelled on the module-qualified
//! `zlib.error` / `linalg.LinAlgError` precedent.
//!
//! Host-only (parse + sema, no LLVM): the runtime catch behaviour (the right
//! type is raised on a handshake / verify / EOF failure, and `except OSError`
//! catches it) is pinned by the `tls` goldens on the full CI matrix. These
//! checks pin the compile-time half — that the module-qualified names are
//! recognized built-in exception types, nameable in `except`, catchable as their
//! `OSError` / `Exception` ancestors (so existing handlers keep working), and
//! that the ssl-specific accessors (`verify_code` / `verify_message` / `reason`)
//! are typed on a TLS binding and rejected elsewhere.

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
fn assert_some_error(src: &str) {
    let errs = sema_errors(src);
    assert!(
        !errs.is_empty(),
        "expected at least one sema error, got none"
    );
}

const TRY: &str = "def f():\n    try:\n        auto c = tls.connect(\"example.com\", 443)\n";

// ---------------------------------------------------------------------------
// Nameable in `except`, and catchable by every ancestor.
// ---------------------------------------------------------------------------

#[test]
fn ssl_error_except_by_name() {
    assert_ok(&format!(
        "{TRY}    except tls.SSLError:\n        print(\"tls\")\n"
    ));
}

#[test]
fn cert_verification_error_except_by_name() {
    assert_ok(&format!(
        "{TRY}    except tls.SSLCertVerificationError:\n        print(\"cert\")\n"
    ));
}

#[test]
fn ssl_eof_error_except_by_name() {
    assert_ok(&format!(
        "{TRY}    except tls.SSLEOFError:\n        print(\"eof\")\n"
    ));
}

#[test]
fn ssl_error_catchable_as_os_error() {
    // The point of #2014: SSLError ⊂ OSError (CPython ssl model), so an
    // `except OSError` keeps catching TLS failures.
    assert_ok(&format!(
        "{TRY}    except OSError:\n        print(\"os\")\n"
    ));
}

#[test]
fn ssl_error_catchable_as_exception() {
    assert_ok(&format!(
        "{TRY}    except Exception:\n        print(\"exc\")\n"
    ));
}

#[test]
fn ordered_child_then_parents() {
    assert_ok(&format!(
        "{TRY}    except tls.SSLCertVerificationError:\n        print(\"cert\")\n    \
         except tls.SSLError:\n        print(\"tls\")\n    \
         except OSError:\n        print(\"os\")\n"
    ));
}

// ---------------------------------------------------------------------------
// The ssl-specific accessors are typed on a TLS binding (#2014). verify_code is
// an Optional[int64]; verify_message / reason are Optional[str]. errno /
// strerror are also available since the subtree is ⊂ OSError.
// ---------------------------------------------------------------------------

#[test]
fn cert_verification_accessors_typed() {
    assert_ok(&format!(
        "{TRY}    except tls.SSLCertVerificationError as e:\n        \
         auto code = e.verify_code\n        \
         auto msg = e.verify_message\n        \
         auto n = e.errno\n"
    ));
}

#[test]
fn ssl_error_reason_typed() {
    assert_ok(&format!(
        "{TRY}    except tls.SSLError as e:\n        auto r = e.reason\n"
    ));
}

#[test]
fn verify_code_is_optional_int() {
    // Assigning the Optional[int64] accessor to a bare int64 is a type error:
    // it confirms the payload type without a runtime.
    assert_some_error(&format!(
        "{TRY}    except tls.SSLCertVerificationError as e:\n        int64 code = e.verify_code\n"
    ));
}

// ---------------------------------------------------------------------------
// The ssl-specific accessors are NOT typed on a non-TLS binding: they fall
// through to the permissive `Unknown`, so the `$ssl_error$` gate is what turns
// `verify_code` into an `Optional[int64]`. The contrast: on a TLS binding
// `int64 code = e.verify_code` is a type error (Optional != int64,
// `verify_code_is_optional_int` above); on a non-TLS binding the same assignment
// type-checks because the accessor is `Unknown` there.
// ---------------------------------------------------------------------------

#[test]
fn verify_code_untyped_on_os_error_binding() {
    // A plain OSError binding has errno/strerror but NOT the ssl accessors, so
    // `e.verify_code` is `Unknown` (assignable to int64), unlike the SSL binding.
    assert_ok(
        "def f():\n    try:\n        auto x = 1\n    \
         except OSError as e:\n        int64 c = e.verify_code\n",
    );
}

#[test]
fn reason_untyped_on_value_error_binding() {
    assert_ok(
        "def f():\n    try:\n        auto x = 1\n    \
         except ValueError as e:\n        int64 r = e.reason\n",
    );
}
