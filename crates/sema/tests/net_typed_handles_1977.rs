//! Typed `net` socket handles and per-argument type checking (#1977,
//! decisions/stdlib/1977-net-typed-handles.md).
//!
//! Host-only (parse + sema, no LLVM): these pin the *compile-time* contract that
//! a `net` connection is `net.Socket` and a listener is `net.Listener`, that a
//! handle cannot be read as data, and that every `net` argument is checked by
//! kind. The runtime round-trips stay on the full CI matrix (goldens). The tests
//! are intent documentation: every wrong-argument-type and cross-kind shape is
//! enumerated, not a representative sample.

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

/// At least one error carries `code`.
#[track_caller]
fn assert_code(src: &str, code: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, _)| c == code),
        "expected a {code} error, got: {errs:?}"
    );
}

/// At least one error of any kind (used where the exact code is incidental, e.g.
/// an assignment-type mismatch or an operator rejection).
#[track_caller]
fn assert_some_error(src: &str) {
    let errs = sema_errors(src);
    assert!(
        !errs.is_empty(),
        "expected at least one sema error, got none"
    );
}

// ---------------------------------------------------------------------------
// Positive: the ordinary client / server shapes still type-check, with both the
// inferred (`auto`) and the annotated (`net.Socket` / `net.Listener`) spellings.
// ---------------------------------------------------------------------------

#[test]
fn client_round_trip_auto() {
    assert_ok(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto n = net.send(c, \"GET /\")\n    \
         auto r = net.recv(c, 64)\n    \
         net.close_conn(c)\n",
    );
}

#[test]
fn server_loop_annotated() {
    assert_ok(
        "def main():\n    \
         net.Listener l = net.listen(\"127.0.0.1\", 0)\n    \
         auto p = net.port(l)\n    \
         net.Socket c = net.accept(l)\n    \
         auto r = net.recv(c, 64)\n    \
         net.close_conn(c)\n    \
         net.close_listener(l)\n",
    );
}

#[test]
fn socket_options_and_timeouts_ok() {
    assert_ok(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         net.set_nodelay(c, True)\n    \
         net.set_keepalive(c, False)\n    \
         net.set_recv_buffer(c, 8192)\n    \
         net.set_read_timeout(c, 1000)\n    \
         auto on = net.get_nodelay(c)\n    \
         auto sz = net.get_recv_buffer(c)\n",
    );
}

#[test]
fn udp_and_unix_handles_ok() {
    assert_ok(
        "def main():\n    \
         auto s = net.udp_socket()\n    \
         net.udp_bind(s, \"127.0.0.1\", 0)\n    \
         auto n = net.sendto(s, \"hi\", \"127.0.0.1\", 9)\n    \
         auto l = net.listen_unix(\"/tmp/x.sock\")\n    \
         net.Socket u = net.connect_unix(\"/tmp/x.sock\")\n",
    );
}

#[test]
fn handle_flows_through_identity_and_unknown() {
    // `is` is well-formed on handles (GC identity), and a handle flows through an
    // inferred binding.
    assert_ok(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto d = c\n    \
         auto same = c is d\n",
    );
}

// ---------------------------------------------------------------------------
// Negative: a handle is not data (the #1977 "can be printed / indexed / sliced /
// len-ed / concatenated / sent as data" defect list).
// ---------------------------------------------------------------------------

#[test]
fn len_of_handle_is_error() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto n = len(c)\n",
        "ZAP4024",
    );
}

#[test]
fn index_of_handle_is_error() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto b = c[0]\n",
        "ZAP4024",
    );
}

#[test]
fn slice_of_handle_is_error() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto b = c[0:1]\n",
        "ZAP4024",
    );
}

#[test]
fn print_of_handle_is_error() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         print(c)\n",
        "ZAP4024",
    );
}

#[test]
fn handle_is_not_assignable_to_bytes_or_str() {
    assert_some_error(
        "def main():\n    \
         bytes b = net.connect(\"127.0.0.1\", 80)\n",
    );
    assert_some_error(
        "def main():\n    \
         str s = net.accept(net.listen(\"127.0.0.1\", 0))\n",
    );
}

#[test]
fn handle_concatenation_is_error() {
    assert_some_error(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto x = c + c\n",
    );
}

// ---------------------------------------------------------------------------
// Negative: wrong argument TYPES (the #1977 count-only-check defect). ZAP4024.
// ---------------------------------------------------------------------------

#[test]
fn connect_int_host_str_port_is_error() {
    // net.connect(123, "80"): int host, str port.
    assert_code(
        "def main():\n    auto c = net.connect(123, \"80\")\n",
        "ZAP4024",
    );
}

#[test]
fn listen_keyword_wrong_types_is_error() {
    // net.listen(host=1, port="x"): keyword-bound, int host + str port.
    assert_code(
        "def main():\n    auto l = net.listen(host=1, port=\"x\")\n",
        "ZAP4024",
    );
}

#[test]
fn send_int_payload_is_error() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto n = net.send(c, 5)\n",
        "ZAP4024",
    );
}

#[test]
fn set_nodelay_int_where_bool_is_error() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         net.set_nodelay(c, 5)\n",
        "ZAP4024",
    );
}

#[test]
fn recv_str_size_is_error() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto r = net.recv(c, \"lots\")\n",
        "ZAP4024",
    );
}

#[test]
fn set_recv_buffer_str_is_error() {
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         net.set_recv_buffer(c, \"big\")\n",
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// Negative: a non-handle value where a handle is expected.
// ---------------------------------------------------------------------------

#[test]
fn accept_str_as_listener_is_error() {
    assert_code("def main():\n    auto c = net.accept(\"x\")\n", "ZAP4024");
}

#[test]
fn close_bytes_as_socket_is_error() {
    assert_code("def main():\n    net.close_conn(b\"abc\")\n", "ZAP4024");
}

#[test]
fn send_int_handle_is_error() {
    assert_code(
        "def main():\n    auto n = net.send(42, \"data\")\n",
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// Negative: CROSS-KIND misuse — a Socket where a Listener is expected, and the
// reverse. These are the heart of the two-distinct-types design.
// ---------------------------------------------------------------------------

#[test]
fn accept_a_connection_is_error() {
    // net.accept wants a net.Listener; a net.Socket connection is rejected.
    assert_code(
        "def main():\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto c2 = net.accept(c)\n",
        "ZAP4024",
    );
}

#[test]
fn recv_on_a_listener_is_error() {
    // net.recv wants a net.Socket connection; a net.Listener is rejected.
    assert_code(
        "def main():\n    \
         net.Listener l = net.listen(\"127.0.0.1\", 0)\n    \
         auto r = net.recv(l, 10)\n",
        "ZAP4024",
    );
}

#[test]
fn send_on_a_listener_is_error() {
    assert_code(
        "def main():\n    \
         net.Listener l = net.listen(\"127.0.0.1\", 0)\n    \
         auto n = net.send(l, \"x\")\n",
        "ZAP4024",
    );
}

#[test]
fn listener_not_assignable_to_socket_annotation() {
    // net.connect returns a net.Socket; annotating it net.Listener is an error.
    assert_some_error("def main():\n    net.Listener l = net.connect(\"127.0.0.1\", 80)\n");
}

#[test]
fn socket_not_assignable_to_listener_annotation() {
    assert_some_error("def main():\n    net.Socket s = net.listen(\"127.0.0.1\", 0)\n");
}

// ---------------------------------------------------------------------------
// Negative: arity still checked (ZAP4025).
// ---------------------------------------------------------------------------

#[test]
fn connect_missing_port_is_arity_error() {
    assert_code(
        "def main():\n    auto c = net.connect(\"127.0.0.1\")\n",
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// Negative: the #1978 forward transport guard is promoted to a COMPILE error by
// the typed handles — a `tls` connection (untyped `bytes`) cannot flow into a
// net.* call that now requires a net.Socket.
// ---------------------------------------------------------------------------

#[test]
fn net_send_on_tls_handle_is_compile_error() {
    assert_code(
        "import tls\ndef main():\n    \
         auto t = tls.connect(\"example.com\", 443)\n    \
         auto n = net.send(t, \"secret\")\n",
        "ZAP4024",
    );
}

#[test]
fn net_close_on_tls_handle_is_compile_error() {
    assert_code(
        "import tls\ndef main():\n    \
         auto t = tls.connect(\"example.com\", 443)\n    \
         net.close_conn(t)\n",
        "ZAP4024",
    );
}

#[test]
fn accept_extra_arg_is_arity_error() {
    assert_code(
        "def main():\n    \
         net.Listener l = net.listen(\"127.0.0.1\", 0)\n    \
         auto c = net.accept(l, l)\n",
        "ZAP4025",
    );
}
