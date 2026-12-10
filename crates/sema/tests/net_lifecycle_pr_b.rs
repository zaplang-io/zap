//! Lifecycle & stream-I/O surface for `net` (epic #2000 PR B): getpeername /
//! getsockname (#1986), set_timeout / get_timeout / connect timeout_ms (#1984),
//! shutdown + `with` (#1989), and the buffered reader + recv peek (#1991).
//!
//! Host-only (parse + sema, no LLVM): these pin the compile-time contract —
//! argument kinds, the new `net.Reader` typed handle, cross-transport vs
//! plaintext-only calls, and the optional-trailing keyword arities. Runtime
//! behaviour stays on the full CI matrix (goldens). Exhaustive by intent.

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
fn assert_some_error(src: &str) {
    assert!(
        !sema_errors(src).is_empty(),
        "expected at least one sema error"
    );
}

// ---------------------------------------------------------------------------
// #1986 getpeername / getsockname -> (str, int64).
// ---------------------------------------------------------------------------

#[test]
fn getpeername_getsockname_ok() {
    assert_ok(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto ph, pp = net.getpeername(c)\n    \
         auto lh, lp = net.getsockname(c)\n    \
         print(ph + lh)\n    \
         print(pp + lp)\n",
    );
}

#[test]
fn getpeername_on_tls_conn_ok_cross_transport() {
    // A tls connection is still `bytes`; the address query is cross-transport (Conn).
    assert_ok(
        "import tls\ndef main():\n    \
         auto t = tls.connect(\"example.com\", 443)\n    \
         auto h, p = net.getpeername(t)\n",
    );
}

#[test]
fn getpeername_on_nonhandle_is_error() {
    assert_code("def main():\n    auto a = net.getpeername(5)\n", "ZAP4024");
}

// ---------------------------------------------------------------------------
// #1984 set_timeout / get_timeout / connect timeout_ms.
// ---------------------------------------------------------------------------

#[test]
fn set_get_timeout_ok() {
    assert_ok(
        "def main():\n    \
         net.Listener l = net.listen(\"127.0.0.1\", 0)\n    \
         net.set_timeout(l, 50)\n    \
         auto t = net.get_timeout(l)\n    \
         net.Socket c = net.accept(l)\n    \
         net.set_timeout(c, 1000)\n    \
         auto u = net.get_timeout(c)\n    \
         print(t + u)\n",
    );
}

#[test]
fn set_timeout_cross_transport_tls_ok() {
    assert_ok(
        "import tls\ndef main():\n    \
         auto t = tls.connect(\"example.com\", 443)\n    \
         net.set_timeout(t, 100)\n",
    );
}

#[test]
fn connect_timeout_ms_optional_and_typed() {
    assert_ok("def main():\n    auto c = net.connect(\"127.0.0.1\", 80)\n");
    assert_ok("def main():\n    auto c = net.connect(\"127.0.0.1\", 80, 3000)\n");
    assert_ok("def main():\n    auto c = net.connect(\"127.0.0.1\", 80, timeout_ms=3000)\n");
    // timeout_ms must be an int.
    assert_code(
        "def main():\n    auto c = net.connect(\"127.0.0.1\", 80, \"soon\")\n",
        "ZAP4024",
    );
    // still at least two args.
    assert_code(
        "def main():\n    auto c = net.connect(\"127.0.0.1\")\n",
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// #1989 shutdown + with.
// ---------------------------------------------------------------------------

#[test]
fn shutdown_ok_and_bad_direction_type() {
    assert_ok(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         net.shutdown(c, \"write\")\n",
    );
    // `how` must be a str (an unknown string is a runtime ValueError; a non-str is
    // a compile error).
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         net.shutdown(c, 5)\n",
        "ZAP4024",
    );
}

#[test]
fn shutdown_on_tls_handle_is_compile_error() {
    // shutdown is plaintext-only (AnySock rejects a `bytes` tls handle).
    assert_code(
        "import tls\ndef main():\n    \
         auto t = tls.connect(\"example.com\", 443)\n    \
         net.shutdown(t, \"both\")\n",
        "ZAP4024",
    );
}

#[test]
fn with_socket_binds_the_handle() {
    assert_ok(
        "def main():\n    \
         with net.connect(\"127.0.0.1\", 80) as c:\n        \
         auto n = net.send(c, \"x\")\n        \
         auto r = net.recv(c, 16)\n",
    );
}

#[test]
fn with_listener_binds_the_handle() {
    assert_ok(
        "def main():\n    \
         with net.listen(\"127.0.0.1\", 0) as l:\n        \
         auto p = net.port(l)\n        \
         auto c = net.accept(l)\n",
    );
}

// ---------------------------------------------------------------------------
// #1991 reader / readline / read_exact (net.Reader typed handle) + recv peek.
// ---------------------------------------------------------------------------

#[test]
fn reader_round_trip_ok() {
    assert_ok(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         net.Reader r = net.reader(c)\n    \
         auto line = net.readline(r)\n    \
         auto head = net.read_exact(r, 4)\n    \
         print(len(line) + len(head))\n",
    );
}

#[test]
fn readline_on_a_socket_is_error() {
    // net.readline wants a net.Reader, not a net.Socket connection.
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto line = net.readline(c)\n",
        "ZAP4024",
    );
}

#[test]
fn reader_on_a_listener_is_error() {
    // net.reader wants a connection (net.Socket), not a listener.
    assert_code(
        "def main():\n    \
         net.Listener l = net.listen(\"127.0.0.1\", 0)\n    \
         auto r = net.reader(l)\n",
        "ZAP4024",
    );
}

#[test]
fn bytes_is_not_a_reader() {
    // A plain bytes value cannot be read as a net.Reader (the #1977 safety, kept
    // for the reader handle rather than io.reader's untyped-bytes approach).
    assert_code(
        "def main():\n    auto line = net.readline(b\"not a reader\")\n",
        "ZAP4024",
    );
}

#[test]
fn reader_is_not_assignable_to_socket() {
    assert_some_error(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         net.Socket s = net.reader(c)\n",
    );
}

#[test]
fn read_exact_arity() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto r = net.reader(c)\n    \
         auto head = net.read_exact(r)\n",
        "ZAP4025",
    );
}

#[test]
fn recv_peek_optional_and_typed() {
    assert_ok(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto a = net.recv(c, 4, peek=True)\n    \
         auto b = net.recv(c, 4, True)\n    \
         auto d = net.recv(c, 4)\n",
    );
    // peek must be a bool.
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto a = net.recv(c, 4, 5)\n",
        "ZAP4024",
    );
}
