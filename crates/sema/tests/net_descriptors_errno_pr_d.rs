//! Descriptors + buffer I/O + connection-error hierarchy for `net` (epic #2000
//! PR D, the final PR): socketpair / fileno / adopt-from-fd / fd passing (#1996),
//! recv_into / recvfrom_into / sendfile (#2395), and the CPython-faithful
//! ConnectionError subtree + gaierror + errno (#2394).
//!
//! Host-only (parse + sema, no LLVM): these pin the compile-time contract —
//! argument kinds, optional-trailing arities, cross-kind misuse, the result
//! types, and that every new builtin exception is nameable / raiseable and
//! exposes `errno`. Runtime behaviour stays on the full CI matrix (goldens).
//! Exhaustive by intent — a walled garden so a later change cannot silently
//! loosen an argument kind, drop a keyword, or lose a connection-error subclass.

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

/// A body with a connected socket `c`, a listener `l`, a UDP socket `u`, a
/// connected AF_UNIX pair `pa`/`pb`, and a writable `buf` bytearray in scope.
fn prog(body: &str) -> String {
    format!(
        "def main():\n    \
         auto l = net.listen(\"127.0.0.1\", 0)\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto u = net.udp_socket()\n    \
         auto pa, pb = net.socketpair()\n    \
         auto buf = bytearray(64)\n{body}"
    )
}

// ---------------------------------------------------------------------------
// #1996 socketpair — a connected AF_UNIX (Socket, Socket) pair.
// ---------------------------------------------------------------------------

#[test]
fn socketpair_ok_and_destructures_to_two_sockets() {
    assert_ok("def main():\n    auto a, b = net.socketpair()\n");
    // Each half is a net.Socket: usable where a Socket is required.
    assert_ok(&prog(
        "    auto n = net.send(pa, \"x\")\n    auto d = net.recv(pb, 4)\n",
    ));
}

#[test]
fn socketpair_takes_no_arguments() {
    assert_code(
        "def main():\n    auto a, b = net.socketpair(1)\n",
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// #1996 fileno — the raw fd of a socket/listener (plaintext, AnySock).
// ---------------------------------------------------------------------------

#[test]
fn fileno_ok_on_socket_and_listener() {
    assert_ok(&prog(
        "    auto f = net.fileno(c)\n    auto g = net.fileno(l)\n",
    ));
}

#[test]
fn fileno_rejects_non_handle_and_bad_arity() {
    assert_code(&prog("    auto f = net.fileno(\"c\")\n"), "ZAP4024");
    assert_code(&prog("    auto f = net.fileno(3)\n"), "ZAP4024");
    assert_code(&prog("    auto f = net.fileno()\n"), "ZAP4025");
    assert_code(&prog("    auto f = net.fileno(c, c)\n"), "ZAP4025");
}

// ---------------------------------------------------------------------------
// #1996 socket_from_fd / listener_from_fd — adopt an inherited fd.
// ---------------------------------------------------------------------------

#[test]
fn from_fd_ok_and_result_types() {
    // socket_from_fd yields a Socket; listener_from_fd yields a Listener.
    assert_ok("def main():\n    auto s = net.socket_from_fd(4)\n    auto d = net.recv(s, 8)\n");
    assert_ok("def main():\n    auto l = net.listener_from_fd(3)\n    auto c = net.accept(l)\n");
}

#[test]
fn from_fd_rejects_non_int_and_bad_arity() {
    assert_code(
        "def main():\n    auto s = net.socket_from_fd(\"3\")\n",
        "ZAP4024",
    );
    assert_code(
        "def main():\n    auto l = net.listener_from_fd(\"3\")\n",
        "ZAP4024",
    );
    assert_code(
        "def main():\n    auto s = net.socket_from_fd()\n",
        "ZAP4025",
    );
    assert_code(
        "def main():\n    auto s = net.socket_from_fd(3, 4)\n",
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// #1996 send_fds / recv_fds — SCM_RIGHTS descriptor passing.
// ---------------------------------------------------------------------------

#[test]
fn send_fds_ok() {
    assert_ok(&prog("    auto n = net.send_fds(pa, \"x\", [0, 1])\n"));
    // A bytes payload is also accepted (Data = str | bytes | bytearray).
    assert_ok(&prog("    auto n = net.send_fds(pa, bytes(\"x\"), [0])\n"));
}

#[test]
fn send_fds_rejects_wrong_kinds_and_arity() {
    // A listener is not a Socket.
    assert_code(
        &prog("    auto n = net.send_fds(l, \"x\", [0])\n"),
        "ZAP4024",
    );
    // The fds argument must be a list[int], not a bare int.
    assert_code(
        &prog("    auto n = net.send_fds(pa, \"x\", 0)\n"),
        "ZAP4024",
    );
    // ... nor a list[str].
    assert_code(
        &prog("    auto n = net.send_fds(pa, \"x\", [\"0\"])\n"),
        "ZAP4024",
    );
    // The data must be a str/bytes payload, not an int.
    assert_code(&prog("    auto n = net.send_fds(pa, 1, [0])\n"), "ZAP4024");
    assert_code(&prog("    auto n = net.send_fds(pa, \"x\")\n"), "ZAP4025");
    assert_code(
        &prog("    auto n = net.send_fds(pa, \"x\", [0], 1)\n"),
        "ZAP4025",
    );
}

#[test]
fn recv_fds_ok_and_destructures() {
    assert_ok(&prog(
        "    auto data, fds = net.recv_fds(pb, 64, 2)\n    print(len(data))\n    print(len(fds))\n",
    ));
}

#[test]
fn recv_fds_rejects_wrong_kinds_and_arity() {
    assert_code(
        &prog("    auto x = net.recv_fds(\"s\", 64, 1)\n"),
        "ZAP4024",
    );
    assert_code(
        &prog("    auto x = net.recv_fds(pb, \"64\", 1)\n"),
        "ZAP4024",
    );
    assert_code(&prog("    auto x = net.recv_fds(pb, 64)\n"), "ZAP4025");
    assert_code(
        &prog("    auto x = net.recv_fds(pb, 64, 1, 0)\n"),
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// #2395 recv_into / recvfrom_into — fill a caller bytearray.
// ---------------------------------------------------------------------------

#[test]
fn recv_into_ok_with_and_without_nbytes() {
    assert_ok(&prog("    auto n = net.recv_into(c, buf)\n"));
    assert_ok(&prog("    auto n = net.recv_into(c, buf, 32)\n"));
    assert_ok(&prog("    auto n = net.recv_into(c, buf, nbytes=32)\n"));
}

#[test]
fn recv_into_requires_a_bytearray_not_bytes_or_str() {
    // An immutable bytes / str cannot be written into — only a bytearray.
    assert_code(&prog("    auto n = net.recv_into(c, \"x\")\n"), "ZAP4024");
    assert_code(
        &prog("    auto n = net.recv_into(c, bytes(\"x\"))\n"),
        "ZAP4024",
    );
    // A non-socket first argument is rejected.
    assert_code(&prog("    auto n = net.recv_into(\"c\", buf)\n"), "ZAP4024");
}

#[test]
fn recv_into_arity() {
    assert_code(&prog("    auto n = net.recv_into(c)\n"), "ZAP4025");
    assert_code(
        &prog("    auto n = net.recv_into(c, buf, 1, 2)\n"),
        "ZAP4025",
    );
}

#[test]
fn recvfrom_into_ok_and_destructures() {
    assert_ok(&prog(
        "    auto cnt, host, port = net.recvfrom_into(u, buf)\n    print(host)\n    print(port)\n",
    ));
}

#[test]
fn recvfrom_into_rejects_wrong_buffer_and_arity() {
    assert_code(
        &prog("    auto x = net.recvfrom_into(u, \"x\")\n"),
        "ZAP4024",
    );
    assert_code(&prog("    auto x = net.recvfrom_into(u)\n"), "ZAP4025");
    assert_code(
        &prog("    auto x = net.recvfrom_into(u, buf, 1)\n"),
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// #2395 sendfile — stream a file path to the socket.
// ---------------------------------------------------------------------------

#[test]
fn sendfile_ok_and_rejects_wrong_kinds() {
    assert_ok(&prog("    auto n = net.sendfile(c, \"/etc/hostname\")\n"));
    assert_code(
        &prog("    auto n = net.sendfile(\"c\", \"/p\")\n"),
        "ZAP4024",
    );
    assert_code(&prog("    auto n = net.sendfile(c, 3)\n"), "ZAP4024");
    assert_code(&prog("    auto n = net.sendfile(c)\n"), "ZAP4025");
}

// ---------------------------------------------------------------------------
// #2394 connection-error hierarchy — every new builtin is nameable / raiseable.
// ---------------------------------------------------------------------------

#[test]
fn connection_error_subtree_is_nameable_in_except() {
    // None of these may be a ZAP3001 "unknown exception type" any more.
    assert_ok(
        "def f():\n    try:\n        auto c = net.connect(\"127.0.0.1\", 1)\n    \
         except ConnectionRefusedError:\n        print(\"refused\")\n    \
         except ConnectionResetError:\n        print(\"reset\")\n    \
         except ConnectionAbortedError:\n        print(\"aborted\")\n    \
         except BrokenPipeError:\n        print(\"broken\")\n    \
         except ConnectionError:\n        print(\"conn\")\n    \
         except gaierror:\n        print(\"resolve\")\n",
    );
}

#[test]
fn connection_errors_catchable_as_oserror_and_exception() {
    assert_ok(
        "def f():\n    try:\n        auto c = net.connect(\"127.0.0.1\", 1)\n    \
         except OSError:\n        print(\"os\")\n",
    );
    assert_ok(
        "def f():\n    try:\n        auto c = net.connect(\"127.0.0.1\", 1)\n    \
         except Exception:\n        print(\"generic\")\n",
    );
}

#[test]
fn connection_error_exposes_errno() {
    // `e.errno` is an Optional[int] on the caught subclass, exactly like OSError.
    assert_ok(
        "def f():\n    try:\n        auto c = net.connect(\"127.0.0.1\", 1)\n    \
         except ConnectionRefusedError as e:\n        print(e.errno)\n",
    );
    assert_ok(
        "def f():\n    try:\n        auto a = net.lookup_host(\"no.such.host\")\n    \
         except gaierror as e:\n        print(e.errno)\n        print(e.strerror)\n",
    );
}

#[test]
fn connection_errors_are_raiseable() {
    assert_ok("def f():\n    raise ConnectionRefusedError(\"nope\")\n");
    assert_ok("def f():\n    raise gaierror(\"bad name\")\n");
    assert_ok("def f():\n    raise ConnectionError(\"generic\")\n");
}
