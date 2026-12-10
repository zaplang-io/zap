//! Options & resolution surface for `net` (epic #2000 PR C): listen/connect
//! options (#1988), the additional socket options (#1993), and the resolver /
//! host helpers (#1995).
//!
//! Host-only (parse + sema, no LLVM): these pin the compile-time contract —
//! argument kinds, the optional-trailing keyword arities, cross-kind misuse, and
//! the result types of the new functions. Runtime behaviour stays on the full CI
//! matrix (goldens). Exhaustive by intent — a walled garden so a later change
//! cannot silently loosen an argument kind or drop a keyword.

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

/// Wrap a body that already has a connected socket `c`, a listener `l`, and a UDP
/// socket `u` in scope.
fn prog(body: &str) -> String {
    format!(
        "def main():\n    \
         auto l = net.listen(\"127.0.0.1\", 0)\n    \
         auto c = net.connect(\"127.0.0.1\", 80)\n    \
         auto u = net.udp_socket()\n{body}"
    )
}

// ---------------------------------------------------------------------------
// #1988 listen options: backlog / reuse_port / dualstack.
// ---------------------------------------------------------------------------

#[test]
fn listen_options_ok() {
    // All omitted, by position, and by keyword (any subset, any order).
    assert_ok("def main():\n    auto a = net.listen(\"127.0.0.1\", 0)\n");
    assert_ok("def main():\n    auto a = net.listen(\"::\", 0, 512, True, True)\n");
    assert_ok("def main():\n    auto a = net.listen(\"::\", 0, backlog=512)\n");
    assert_ok("def main():\n    auto a = net.listen(\"::\", 0, reuse_port=True)\n");
    assert_ok("def main():\n    auto a = net.listen(\"::\", 0, dualstack=True)\n");
    assert_ok("def main():\n    auto a = net.listen(\"::\", 0, dualstack=True, reuse_port=True)\n");
    assert_ok("def main():\n    auto a = net.listen(host=\"::\", port=0, backlog=16)\n");
}

#[test]
fn listen_option_type_errors() {
    // backlog must be an int.
    assert_code(
        "def main():\n    auto a = net.listen(\"::\", 0, backlog=\"big\")\n",
        "ZAP4024",
    );
    // reuse_port / dualstack must be bools (an int is not a bool in Zap).
    assert_code(
        "def main():\n    auto a = net.listen(\"::\", 0, reuse_port=1)\n",
        "ZAP4024",
    );
    assert_code(
        "def main():\n    auto a = net.listen(\"::\", 0, dualstack=1)\n",
        "ZAP4024",
    );
}

#[test]
fn listen_option_arity_and_keyword_errors() {
    // A sixth positional overflows the signature.
    assert_code(
        "def main():\n    auto a = net.listen(\"::\", 0, 1, True, True, 9)\n",
        "ZAP4025",
    );
    // A misspelled keyword is rejected.
    assert_code(
        "def main():\n    auto a = net.listen(\"::\", 0, backlg=5)\n",
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// #1988 connect options: timeout_ms / source_host / source_port.
// ---------------------------------------------------------------------------

#[test]
fn connect_source_options_ok() {
    assert_ok("def main():\n    auto a = net.connect(\"h\", 80)\n");
    assert_ok("def main():\n    auto a = net.connect(\"h\", 80, 1000, \"10.0.0.2\", 0)\n");
    assert_ok("def main():\n    auto a = net.connect(\"h\", 80, source_host=\"10.0.0.2\")\n");
    assert_ok("def main():\n    auto a = net.connect(\"h\", 80, source_port=5000)\n");
    assert_ok(
        "def main():\n    auto a = net.connect(\"h\", 80, timeout_ms=5, source_host=\"::1\", source_port=1)\n",
    );
}

#[test]
fn connect_source_type_errors() {
    // source_host must be a str.
    assert_code(
        "def main():\n    auto a = net.connect(\"h\", 80, source_host=10)\n",
        "ZAP4024",
    );
    // source_port must be an int.
    assert_code(
        "def main():\n    auto a = net.connect(\"h\", 80, source_port=\"x\")\n",
        "ZAP4024",
    );
    // Unknown keyword.
    assert_code(
        "def main():\n    auto a = net.connect(\"h\", 80, src=\"x\")\n",
        "ZAP4023",
    );
}

// ---------------------------------------------------------------------------
// #1993 socket options: broadcast / linger / v6only / ttl + reuse/multicast
// getters. All take a net.Socket; a listener is a cross-kind compile error.
// ---------------------------------------------------------------------------

#[test]
fn socket_options_ok() {
    assert_ok(&prog(
        "    net.set_broadcast(c, True)\n    \
         auto b = net.get_broadcast(c)\n    \
         net.set_linger(c, 0)\n    \
         auto lg = net.get_linger(c)\n    \
         net.set_v6only(c, False)\n    \
         auto v = net.get_v6only(c)\n    \
         net.set_ttl(c, 4)\n    \
         auto t = net.get_ttl(c)\n    \
         auto ra = net.get_reuseaddr(c)\n    \
         auto rp = net.get_reuseport(c)\n    \
         print(lg + t)\n    \
         print(b or v or ra or rp)\n",
    ));
}

#[test]
fn socket_option_result_types() {
    // get_linger / get_ttl are int64 (usable in int arithmetic); the bool getters
    // are bools (usable in a boolean context). A type mismatch would surface as a
    // separate diagnostic — assert_ok proves the declared result types.
    assert_ok(&prog(
        "    auto n = net.get_ttl(c) + net.get_linger(c) + 1\n    \
         if net.get_broadcast(c) and net.get_v6only(c):\n        \
         print(n)\n",
    ));
}

#[test]
fn socket_option_value_type_errors() {
    // The boolean options reject a non-bool value.
    assert_code(&prog("    net.set_broadcast(c, 1)\n"), "ZAP4024");
    assert_code(&prog("    net.set_v6only(c, 1)\n"), "ZAP4024");
    // The integer options reject a non-int value.
    assert_code(&prog("    net.set_linger(c, \"x\")\n"), "ZAP4024");
    assert_code(&prog("    net.set_ttl(c, True)\n"), "ZAP4024");
}

#[test]
fn socket_option_cross_kind_errors() {
    // A listener where a net.Socket is expected is a compile error (#1977 typing).
    assert_code(&prog("    net.set_broadcast(l, True)\n"), "ZAP4024");
    assert_code(&prog("    auto t = net.get_ttl(l)\n"), "ZAP4024");
    assert_code(&prog("    auto r = net.get_reuseaddr(l)\n"), "ZAP4024");
    // A raw str/int is not a socket handle.
    assert_code(&prog("    net.set_ttl(\"c\", 4)\n"), "ZAP4024");
}

// ---------------------------------------------------------------------------
// #1993 multicast interface + getters.
// ---------------------------------------------------------------------------

#[test]
fn multicast_interface_ok() {
    assert_ok(&prog(
        "    net.join_multicast(u, \"239.1.2.3\")\n    \
         net.join_multicast(u, \"239.1.2.3\", \"10.0.0.2\")\n    \
         net.join_multicast(u, \"239.1.2.3\", iface=\"10.0.0.2\")\n    \
         net.leave_multicast(u, \"239.1.2.3\")\n    \
         net.set_multicast_if(u, \"10.0.0.2\")\n    \
         auto mt = net.get_multicast_ttl(u)\n    \
         auto ml = net.get_multicast_loopback(u)\n    \
         print(mt)\n    \
         print(ml)\n",
    ));
}

#[test]
fn multicast_interface_errors() {
    // iface must be a str.
    assert_code(
        &prog("    net.join_multicast(u, \"239.1.2.3\", iface=5)\n"),
        "ZAP4024",
    );
    assert_code(&prog("    net.set_multicast_if(u, 5)\n"), "ZAP4024");
    // Unknown keyword.
    assert_code(
        &prog("    net.join_multicast(u, \"239.1.2.3\", interfce=\"x\")\n"),
        "ZAP4023",
    );
    // Too many args.
    assert_code(
        &prog("    net.join_multicast(u, \"239.1.2.3\", \"x\", \"y\")\n"),
        "ZAP4025",
    );
}

// ---------------------------------------------------------------------------
// #1995 resolver & host helpers.
// ---------------------------------------------------------------------------

#[test]
fn host_name_helpers_ok() {
    assert_ok(
        "def main():\n    \
         auto h = net.gethostname()\n    \
         auto f = net.getfqdn()\n    \
         print(h + f)\n",
    );
}

#[test]
fn host_name_helpers_take_no_args() {
    assert_code(
        "def main():\n    auto h = net.gethostname(\"x\")\n",
        "ZAP4025",
    );
    assert_code("def main():\n    auto f = net.getfqdn(1)\n", "ZAP4025");
}

#[test]
fn getaddrinfo_ok_and_unpacks() {
    // Returns an ordered list[(str, str, int64)] — destructure in a for loop.
    assert_ok(
        "def main():\n    \
         for fam, host, port in net.getaddrinfo(\"localhost\", 80):\n        \
         print(fam + host)\n        \
         print(port)\n",
    );
    assert_ok("def main():\n    auto ai = net.getaddrinfo(host=\"localhost\", port=0)\n");
}

#[test]
fn getaddrinfo_type_errors() {
    // host is a str, port is an int.
    assert_code(
        "def main():\n    auto a = net.getaddrinfo(10, 80)\n",
        "ZAP4024",
    );
    assert_code(
        "def main():\n    auto a = net.getaddrinfo(\"h\", \"80\")\n",
        "ZAP4024",
    );
    // Arity.
    assert_code(
        "def main():\n    auto a = net.getaddrinfo(\"h\")\n",
        "ZAP4025",
    );
}

#[test]
fn getnameinfo_ok_and_unpacks() {
    assert_ok(
        "def main():\n    \
         auto host, service = net.getnameinfo(\"127.0.0.1\", 80)\n    \
         print(host + service)\n",
    );
    assert_code(
        "def main():\n    auto x = net.getnameinfo(\"127.0.0.1\", \"80\")\n",
        "ZAP4024",
    );
}

#[test]
fn getserv_helpers_ok_and_typed() {
    // getservbyname(name) -> int64, getservbyport(port) -> str.
    assert_ok(
        "def main():\n    \
         auto p = net.getservbyname(\"https\") + 1\n    \
         auto s = net.getservbyport(443)\n    \
         print(s)\n    \
         print(p)\n",
    );
    // getservbyname takes a str, getservbyport an int.
    assert_code(
        "def main():\n    auto p = net.getservbyname(443)\n",
        "ZAP4024",
    );
    assert_code(
        "def main():\n    auto s = net.getservbyport(\"https\")\n",
        "ZAP4024",
    );
}
