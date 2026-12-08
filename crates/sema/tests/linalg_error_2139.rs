//! `linalg.LinAlgError` — sema acceptance for the #2139 dedicated linear-algebra
//! error type (decisions/stdlib/2139-linalg-error.md), a subclass of
//! `ValueError` (mirroring numpy.linalg.LinAlgError).
//!
//! Host-only (parse + sema, no LLVM): the runtime hierarchy / catch behaviour
//! and the non-finite rejection are pinned by the `array_linalg` golden on the
//! full CI matrix. These checks pin the compile-time half — that the
//! module-qualified `linalg.LinAlgError` is recognized as a built-in exception
//! type, nameable in an `except` clause, and catchable as its `ValueError`
//! parent (so existing `except ValueError` handlers keep working), exactly like
//! the `zlib.error` precedent.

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

const TRY: &str = "import linalg\ndef f():\n    auto a = array[f64]([[1.0, 2.0], [2.0, 4.0]])\n    try:\n        auto x = linalg.inv(a)\n";

#[test]
fn linalg_error_except_by_name() {
    assert_ok(&format!(
        "{TRY}    except linalg.LinAlgError:\n        print(\"singular\")\n"
    ));
}

#[test]
fn linalg_error_catchable_as_value_error() {
    // The point of #2139: LinAlgError ⊂ ValueError, so an `except ValueError`
    // keeps catching linalg failures — no migration from the #926 behaviour.
    assert_ok(&format!(
        "{TRY}    except ValueError:\n        print(\"val\")\n"
    ));
}

#[test]
fn linalg_error_catchable_as_exception() {
    assert_ok(&format!(
        "{TRY}    except Exception:\n        print(\"exc\")\n"
    ));
}

#[test]
fn linalg_error_ordered_child_then_parents() {
    assert_ok(&format!(
        "{TRY}    except linalg.LinAlgError:\n        print(\"la\")\n    \
         except ValueError:\n        print(\"val\")\n    \
         except Exception:\n        print(\"exc\")\n"
    ));
}
