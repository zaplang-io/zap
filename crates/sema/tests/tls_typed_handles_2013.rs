//! Typed `tls` handles and per-argument type checking (#2013,
//! decisions/stdlib/2013-tls-typed-handles.md).
//!
//! Host-only (parse + sema, no LLVM): these pin the *compile-time* contract that
//! a TLS connection is `tls.Conn`, a configuration context is `tls.Context` and
//! a listener is `tls.Listener`, that a handle cannot be read as data, and that
//! every `tls` argument is checked by kind (modelled on the `net` typed handles,
//! #1977). The runtime round-trips stay on the full CI matrix (goldens). The
//! tests are intent documentation: every wrong-argument-type and cross-kind
//! shape is enumerated, not a representative sample.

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
    let errs = sema_errors(src);
    assert!(
        !errs.is_empty(),
        "expected at least one sema error, got none"
    );
}

// ---------------------------------------------------------------------------
// Positive: the ordinary client / server shapes type-check, both inferred
// (`auto`) and annotated (`tls.Conn` / `tls.Context` / `tls.Listener`).
// ---------------------------------------------------------------------------

#[test]
fn client_round_trip_auto() {
    assert_ok(
        "def main():\n    \
         auto c = tls.connect(\"example.com\", 443)\n    \
         auto n = tls.send(c, \"GET /\")\n    \
         auto r = tls.recv(c, 64)\n    \
         tls.close_conn(c)\n",
    );
}

#[test]
fn client_round_trip_annotated() {
    assert_ok(
        "def main():\n    \
         tls.Conn c = tls.connect(\"example.com\", 443)\n    \
         tls.send(c, \"x\")\n    \
         tls.recv(c, 64)\n    \
         tls.close_conn(c)\n",
    );
}

#[test]
fn connect_insecure_ok() {
    assert_ok(
        "def main():\n    \
         auto c = tls.connect_insecure(\"example.com\", 443)\n    \
         tls.close_conn(c)\n",
    );
}

#[test]
fn context_build_and_load_ok() {
    assert_ok(
        "def main():\n    \
         tls.Context ctx = tls.create_default_context()\n    \
         tls.load_verify_locations(ctx, \"ca.pem\")\n    \
         tls.load_verify_locations(ctx, \"ca.pem\", \"/etc/certs\")\n    \
         tls.load_cert_chain(ctx, \"cert.pem\")\n    \
         tls.load_cert_chain(ctx, \"cert.pem\", \"key.pem\")\n    \
         auto c = tls.connect(\"example.com\", 443, ctx)\n    \
         tls.close_conn(c)\n",
    );
}

#[test]
fn ssl_context_empty_trust_ok() {
    assert_ok(
        "def main():\n    \
         auto ctx = tls.SSLContext()\n    \
         tls.load_verify_locations(ctx, \"ca.pem\")\n",
    );
}

#[test]
fn server_loop_annotated() {
    assert_ok(
        "def main():\n    \
         tls.Listener l = tls.listen(\"127.0.0.1\", 8443, \"cert.pem\", \"key.pem\")\n    \
         auto p = tls.port(l)\n    \
         tls.Conn c = tls.accept(l)\n    \
         tls.send(c, \"hi\")\n    \
         tls.close_conn(c)\n    \
         tls.close_listener(l)\n",
    );
}

#[test]
fn conn_flows_through_net_transport_seam() {
    // A `tls.Conn` is accepted by the `net` cross-transport timeout/deadline and
    // address-query calls (they dispatch on the shared `kind` tag at runtime).
    // Closes the net/tls typing asymmetry flagged by the net epic (#2000).
    assert_ok(
        "def main():\n    \
         auto c = tls.connect(\"example.com\", 443)\n    \
         net.set_read_timeout(c, 1000)\n    \
         net.set_read_deadline(c, 0)\n    \
         net.set_deadline_ns(c, 0)\n    \
         net.set_timeout(c, 500)\n    \
         auto t = net.get_timeout(c)\n    \
         auto peer = net.getpeername(c)\n",
    );
}

#[test]
fn conn_flows_through_http_client() {
    // http accepts a connection of either transport through one handle argument.
    assert_ok(
        "def main():\n    \
         auto c = tls.connect(\"example.com\", 443)\n    \
         auto req = http.read_request(c)\n",
    );
}

// A payload that is bytes is accepted by send (the Data kind).
#[test]
fn send_accepts_bytes_payload() {
    assert_ok(
        "def main():\n    \
         auto c = tls.connect(\"example.com\", 443)\n    \
         tls.send(c, b\"x\")\n",
    );
}

// ---------------------------------------------------------------------------
// Negative: wrong primitive argument types (ZAP4024). From the #2013 repro.
// ---------------------------------------------------------------------------

#[test]
fn connect_int_host_str_port() {
    assert_code(
        "def main():\n    auto a = tls.connect(123, \"443\")\n",
        "ZAP4024",
    );
}

#[test]
fn load_verify_locations_bytes_ctx_int_path() {
    // bytes as context, int as path — two ZAP4024s.
    assert_code(
        "def main():\n    tls.load_verify_locations(b\"abc\", 5)\n",
        "ZAP4024",
    );
}

#[test]
fn send_int_conn_int_payload() {
    assert_code("def main():\n    tls.send(7, 5)\n", "ZAP4024");
}

#[test]
fn close_conn_str() {
    assert_code("def main():\n    tls.close_conn(\"x\")\n", "ZAP4024");
}

#[test]
fn listen_int_host() {
    assert_code(
        "def main():\n    auto l = tls.listen(1, \"x\", 2, 3)\n",
        "ZAP4024",
    );
}

#[test]
fn recv_str_size() {
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"h\", 443)\n    \
         auto r = tls.recv(c, \"n\")\n",
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// Negative: cross-kind handle misuse (ZAP4024). The whole point of #2013.
// ---------------------------------------------------------------------------

#[test]
fn connect_bytes_as_context() {
    // tls.connect("h", 443, b"abc") — a bytes where a tls.Context is expected
    // (this segfaulted inside SSL_CTX_up_ref at runtime before #2013).
    assert_code(
        "def main():\n    auto c = tls.connect(\"h\", 443, b\"abc\")\n",
        "ZAP4024",
    );
}

#[test]
fn conn_used_as_context() {
    // load_verify_locations(conn, "ca.pem") — a tls.Conn where a tls.Context is
    // expected.
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"h\", 443)\n    \
         tls.load_verify_locations(c, \"ca.pem\")\n",
        "ZAP4024",
    );
}

#[test]
fn conn_used_as_listener() {
    // accept(conn) — a tls.Conn where a tls.Listener is expected.
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"h\", 443)\n    \
         auto q = tls.accept(c)\n",
        "ZAP4024",
    );
}

#[test]
fn context_used_as_conn() {
    // recv(ctx, 10) — a tls.Context where a tls.Conn is expected.
    assert_code(
        "def main():\n    \
         auto ctx = tls.create_default_context()\n    \
         tls.recv(ctx, 10)\n",
        "ZAP4024",
    );
}

#[test]
fn listener_used_as_conn() {
    assert_code(
        "def main():\n    \
         tls.Listener l = tls.listen(\"h\", 8443, \"c.pem\", \"k.pem\")\n    \
         tls.send(l, \"x\")\n",
        "ZAP4024",
    );
}

#[test]
fn context_used_as_listener() {
    assert_code(
        "def main():\n    \
         auto ctx = tls.SSLContext()\n    \
         tls.port(ctx)\n",
        "ZAP4024",
    );
}

// A net.Socket is NOT a tls.Conn: a plaintext socket cannot be passed to tls.send.
#[test]
fn net_socket_not_a_tls_conn() {
    assert_code(
        "def main():\n    \
         auto s = net.connect(\"h\", 80)\n    \
         tls.send(s, \"x\")\n",
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// Negative: a handle cannot be read as data (index / slice / len / print).
// ---------------------------------------------------------------------------

#[test]
fn conn_cannot_be_indexed() {
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"h\", 443)\n    \
         auto b = c[0]\n",
        "ZAP4024",
    );
}

#[test]
fn conn_cannot_be_sliced() {
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"h\", 443)\n    \
         auto b = c[0:1]\n",
        "ZAP4024",
    );
}

#[test]
fn conn_cannot_be_len() {
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"h\", 443)\n    \
         auto n = len(c)\n",
        "ZAP4024",
    );
}

#[test]
fn conn_cannot_be_printed() {
    assert_code(
        "def main():\n    \
         auto c = tls.connect(\"h\", 443)\n    \
         print(c)\n",
        "ZAP4024",
    );
}

#[test]
fn context_cannot_be_indexed() {
    assert_code(
        "def main():\n    \
         auto ctx = tls.SSLContext()\n    \
         auto b = ctx[0]\n",
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// Negative: a handle is not assignable to a concrete type, nor across kinds.
// ---------------------------------------------------------------------------

#[test]
fn conn_not_assignable_to_bytes() {
    assert_some_error("def main():\n    bytes b = tls.connect(\"h\", 443)\n");
}

#[test]
fn conn_not_assignable_to_listener() {
    assert_some_error("def main():\n    tls.Listener l = tls.connect(\"h\", 443)\n");
}

#[test]
fn context_not_assignable_to_conn() {
    assert_some_error("def main():\n    tls.Conn c = tls.SSLContext()\n");
}

// ---------------------------------------------------------------------------
// Arity (ZAP4025): same wording path as the shared expect_argc.
// ---------------------------------------------------------------------------

#[test]
fn connect_too_few_args() {
    assert_code("def main():\n    auto c = tls.connect(\"h\")\n", "ZAP4025");
}

#[test]
fn listen_too_few_args() {
    assert_code(
        "def main():\n    auto l = tls.listen(\"h\", 8443)\n",
        "ZAP4025",
    );
}

#[test]
fn create_default_context_purpose_is_int() {
    // #2022/#2024: create_default_context now takes an optional leading `purpose`
    // (int) and optional CA sources. A str as the first positional binds to
    // `purpose` and is a type error, not an arity error.
    assert_code(
        "def main():\n    auto ctx = tls.create_default_context(\"ca.pem\")\n",
        "ZAP4024",
    );
    // More than the four optional arguments is still an arity error.
    assert_code(
        "def main():\n    auto ctx = tls.create_default_context(0, \"a\", \"b\", \"c\", \"d\")\n",
        "ZAP4025",
    );
}

#[test]
fn load_cert_chain_password_arg_accepted() {
    // #2022: load_cert_chain gains a 4th argument, `password`.
    assert_ok(
        "def main():\n    \
         auto ctx = tls.SSLContext()\n    \
         tls.load_cert_chain(ctx, \"c.pem\", \"k.pem\", \"pw\")\n",
    );
    // A fifth argument is still an arity error.
    assert_code(
        "def main():\n    \
         auto ctx = tls.SSLContext()\n    \
         tls.load_cert_chain(ctx, \"c.pem\", \"k.pem\", \"pw\", \"x\")\n",
        "ZAP4025",
    );
}
