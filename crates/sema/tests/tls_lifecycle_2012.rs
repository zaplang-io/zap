//! Safe TLS connection/listener lifecycle (#2012,
//! decisions/stdlib/2012-tls-lifecycle.md) — the compile-time half.
//!
//! Host-only (parse + sema, no LLVM): a `tls.Conn` and a `tls.Listener` are
//! context managers (`with` closes them on every exit path, mirroring net
//! #1989), while a `tls.Context` is NOT (it owns no fd / session, as in Python
//! where SSLContext is not a context manager). The crash-guards (send/recv/port
//! on a closed handle raise instead of dereferencing a NULL SSL*), the GC
//! finalizers and the double-close idempotency are runtime behaviour pinned by
//! the `tls` goldens on the full CI matrix.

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
fn with_connection_is_a_context_manager() {
    assert_ok(
        "def main():\n    \
         with tls.connect(\"example.com\", 443) as c:\n        \
         tls.send(c, \"x\")\n",
    );
}

#[test]
fn with_listener_is_a_context_manager() {
    assert_ok(
        "def main():\n    \
         with tls.listen(\"127.0.0.1\", 8443, \"c.pem\", \"k.pem\") as l:\n        \
         tls.Conn c = tls.accept(l)\n",
    );
}

#[test]
fn with_connection_no_alias() {
    // Python allows a `with` without `as`; the handle is still closed at exit.
    assert_ok(
        "def main():\n    \
         with tls.connect(\"example.com\", 443):\n        \
         auto x = 1\n",
    );
}

// A `tls.Context` is NOT a context manager: it owns no fd / session (mirrors
// Python, where SSLContext is not a context manager). That rejection is a
// LOWERING-level error ("`with` manager must be a value implementing the
// context-manager protocol"), not a sema one — sema binds the alias to Unknown
// and lowering routes only a Conn / Listener to the TlsClose cleanup, leaving a
// Context to hit the generic struct-manager check. It is therefore pinned by the
// lowering / goldens, not reachable through `check_str` here.
#[allow(dead_code)]
const _CONTEXT_REJECTION_IS_A_LOWERING_ERROR: () = ();
