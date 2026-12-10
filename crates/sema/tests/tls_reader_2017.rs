//! Binary-safe buffered reads over a TLS connection (#2017,
//! decisions/stdlib/2017-tls-recv-reader.md) — the compile-time half.
//!
//! Host-only (parse + sema, no LLVM): `tls.recv` stays `str`, and binary-safe
//! line / exact-length reads go through `tls.reader(conn)`, which returns the
//! SAME `net.Reader` handle as `net.reader`, so `net.readline` / `net.read_exact`
//! (which return `bytes`) read a TLS connection through one reader. The runtime
//! behaviour (decryption through the reader fill, recv(-1) -> ValueError, the
//! unclean-EOF-returns-empty rule) is pinned by the `tls` goldens on the full CI
//! matrix.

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

#[test]
fn reader_returns_net_reader_consumed_by_net_readline() {
    // tls.reader(conn) -> net.Reader; net.readline / net.read_exact read it and
    // return bytes (binary-safe), the "same reader as net".
    assert_ok(
        "def main():\n    \
         auto c = tls.connect(\"example.com\", 443)\n    \
         auto r = tls.reader(c)\n    \
         bytes line = net.readline(r)\n    \
         bytes chunk = net.read_exact(r, 16)\n",
    );
}

#[test]
fn reader_result_is_a_reader_not_bytes() {
    // The reader handle is net.Reader, not a byte buffer: it cannot be sliced.
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"example.com\", 443)\n    \
         auto r = tls.reader(c)\n    \
         auto b = r[0:1]\n",
        "ZAP4024",
    );
}

#[test]
fn reader_rejects_a_context() {
    // tls.reader needs a connection, not a context.
    assert_code(
        "def main():\n    \
         auto ctx = tls.SSLContext()\n    \
         auto r = tls.reader(ctx)\n",
        "ZAP4024",
    );
}

#[test]
fn reader_rejects_a_listener() {
    assert_code(
        "def main():\n    \
         tls.Listener l = tls.listen(\"h\", 8443, \"c.pem\", \"k.pem\")\n    \
         auto r = tls.reader(l)\n",
        "ZAP4024",
    );
}

#[test]
fn recv_still_returns_str() {
    // recv stays str (decided once for net + tls); assigning it to bytes fails.
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"example.com\", 443)\n    \
         bytes data = tls.recv(c, 1024)\n",
        "ZAP4001",
    );
}
