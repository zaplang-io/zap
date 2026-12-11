//! Sema acceptance for epic #2031 PR3 — TLS peer/connection inspection (#2019),
//! connection upgrade (#2026 wrap_socket / unwrap / wrap_bio + SSLObject), and
//! client session resumption (#2406).
//! See decisions/stdlib/{2019,2026,2406}-*.md.
//!
//! Host-only (parse + sema, no LLVM): the runtime behaviour (the actual
//! certificate fields, a real STARTTLS upgrade, session reuse observable via
//! SSL_session_reused) is pinned by the `tls` goldens on the full CI matrix.
//! These checks pin the compile-time half — the handle-kind typing of every new
//! call, the aggregate return shapes, the old-handle/new-handle crossover types,
//! and that the new `tls.SSLWantReadError` / `tls.SSLWantWriteError` are
//! recognized built-in exceptions catchable as `tls.SSLError` / `OSError`.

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
        "expected error {code}, got: {errs:?}"
    );
}

fn f(body: &str) -> String {
    format!("def f():\n{body}")
}

// A connected client conn / a server listener+conn, as fixtures.
const CONN: &str = "    auto c = tls.connect(\"example.com\", 443)\n";

// ---------------------------------------------------------------------------
// #2019 inspection — handle kinds + aggregate return shapes.
// ---------------------------------------------------------------------------

#[test]
fn getpeercert_returns_a_seven_tuple() {
    // Destructures into exactly seven names.
    assert_ok(&f(&format!(
        "{CONN}    auto subj, iss, sans, nb, na, ser, ver = tls.getpeercert(c)\n"
    )));
}

#[test]
fn getpeercert_san_is_a_str_list() {
    // The third field is list[str]: len() + indexing + str element use typecheck.
    assert_ok(&f(&format!(
        "{CONN}    auto subj, iss, sans, nb, na, ser, ver = tls.getpeercert(c)\n    int64 n = len(sans)\n    str first = sans[0]\n"
    )));
}

#[test]
fn getpeercert_version_is_int() {
    assert_ok(&f(&format!(
        "{CONN}    auto subj, iss, sans, nb, na, ser, ver = tls.getpeercert(c)\n    int64 v = ver\n"
    )));
}

#[test]
fn cipher_returns_name_protocol_bits() {
    assert_ok(&f(&format!(
        "{CONN}    auto name, proto, bits = tls.cipher(c)\n    str n = name\n    int64 b = bits\n"
    )));
}

#[test]
fn getpeercert_der_is_bytes_version_is_str() {
    assert_ok(&f(&format!(
        "{CONN}    bytes der = tls.getpeercert_der(c)\n    str v = tls.version(c)\n    str h = tls.server_hostname(c)\n"
    )));
}

#[test]
fn session_reused_is_bool() {
    assert_ok(&f(&format!(
        "{CONN}    bool r = tls.session_reused(c)\n    if tls.session_reused(c):\n        pass\n"
    )));
}

#[test]
fn verified_chain_is_a_str_list() {
    assert_ok(&f(&format!(
        "{CONN}    auto chain = tls.get_verified_chain(c)\n    int64 n = len(chain)\n    str leaf = chain[0]\n"
    )));
}

#[test]
fn inspection_rejects_a_context() {
    // Every inspection call takes a tls.Conn, not a tls.Context.
    for call in [
        "tls.getpeercert(ctx)",
        "tls.getpeercert_der(ctx)",
        "tls.version(ctx)",
        "tls.cipher(ctx)",
        "tls.session_reused(ctx)",
        "tls.server_hostname(ctx)",
        "tls.get_verified_chain(ctx)",
    ] {
        assert_code(
            &f(&format!(
                "    auto ctx = tls.create_default_context()\n    auto x = {call}\n"
            )),
            "ZAP4024",
        );
    }
}

#[test]
fn module_cert_helpers_types() {
    assert_ok(&f(
        "    str pem = tls.get_server_certificate(\"h\", 443)\n    bytes der = tls.PEM_cert_to_DER_cert(pem)\n    str pem2 = tls.DER_cert_to_PEM_cert(der)\n    int64 secs = tls.cert_time_to_seconds(\"Jan  1 00:00:00 2025 GMT\")\n",
    ));
}

// ---------------------------------------------------------------------------
// #2026 wrap_socket / unwrap — net.Socket <-> tls.Conn crossover.
// ---------------------------------------------------------------------------

#[test]
fn wrap_socket_takes_a_net_socket_returns_a_tls_conn() {
    assert_ok(&f(
        "    auto s = net.connect(\"h\", 25)\n    auto c = tls.wrap_socket(s, \"h\")\n    int64 n = tls.send(c, \"EHLO\")\n",
    ));
}

#[test]
fn wrap_socket_rejects_a_tls_conn() {
    // wrap_socket upgrades a plaintext net.Socket, not an existing tls.Conn.
    assert_code(
        &f(&format!("{CONN}    auto c2 = tls.wrap_socket(c, \"h\")\n")),
        "ZAP4024",
    );
}

#[test]
fn unwrap_returns_a_net_socket() {
    // The result flows into net.* (it is a net.Socket), not tls.*.
    assert_ok(&f(&format!(
        "{CONN}    auto back = tls.unwrap(c)\n    int64 n = net.send(back, \"X\")\n"
    )));
}

#[test]
fn unwrap_result_is_not_a_tls_conn() {
    // tls.* on the unwrapped plaintext socket is a compile error.
    assert_code(
        &f(&format!(
            "{CONN}    auto back = tls.unwrap(c)\n    auto n = tls.send(back, \"X\")\n"
        )),
        "ZAP4024",
    );
}

#[test]
fn unwrap_rejects_a_net_socket() {
    assert_code(
        &f("    auto s = net.connect(\"h\", 25)\n    auto x = tls.unwrap(s)\n"),
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// #2026 wrap_bio / SSLObject / MemBio — new handle kinds.
// ---------------------------------------------------------------------------

#[test]
fn wrap_bio_builds_an_sslobject_from_membios() {
    assert_ok(&f(
        "    auto inc = tls.membio()\n    auto out = tls.membio()\n    auto o = tls.wrap_bio(inc, out, server_hostname=\"h\")\n    tls.obj_do_handshake(o)\n    bytes d = tls.obj_read(o, 1024)\n    int64 n = tls.obj_write(o, \"hi\")\n    tls.obj_unwrap(o)\n",
    ));
}

#[test]
fn membio_ops_type() {
    assert_ok(&f(
        "    auto b = tls.membio()\n    int64 w = tls.membio_write(b, b\"ct\")\n    bytes r = tls.membio_read(b, 16)\n    int64 p = tls.membio_pending(b)\n    tls.membio_write_eof(b)\n",
    ));
}

#[test]
fn obj_ops_reject_a_membio() {
    // obj_* want a tls.SSLObject, not a tls.MemBio.
    assert_code(
        &f("    auto b = tls.membio()\n    tls.obj_do_handshake(b)\n"),
        "ZAP4024",
    );
}

#[test]
fn wrap_bio_rejects_a_non_membio() {
    assert_code(
        &f("    auto ctx = tls.create_default_context()\n    auto o = tls.wrap_bio(ctx, ctx)\n"),
        "ZAP4024",
    );
}

#[test]
fn membio_read_cannot_be_read_as_a_conn() {
    // A MemBio is not a tls.Conn: tls.recv rejects it.
    assert_code(
        &f("    auto b = tls.membio()\n    auto x = tls.recv(b, 16)\n"),
        "ZAP4024",
    );
}

// ---------------------------------------------------------------------------
// #2406 session resumption + the new want-more exceptions.
// ---------------------------------------------------------------------------

#[test]
fn set_session_reuse_takes_a_context() {
    assert_ok(&f(
        "    auto ctx = tls.create_default_context()\n    tls.set_session_reuse(ctx, True)\n",
    ));
    assert_code(
        &f(&format!("{CONN}    tls.set_session_reuse(c, True)\n")),
        "ZAP4024",
    );
}

#[test]
fn want_errors_are_nameable_in_except() {
    let try_head = "def f():\n    try:\n        auto inc = tls.membio()\n";
    assert_ok(&format!(
        "{try_head}    except tls.SSLWantReadError:\n        print(\"r\")\n"
    ));
    assert_ok(&format!(
        "{try_head}    except tls.SSLWantWriteError:\n        print(\"w\")\n"
    ));
}

#[test]
fn want_errors_catchable_as_ssl_error_and_os_error() {
    let try_head = "def f():\n    try:\n        auto inc = tls.membio()\n";
    // ⊂ tls.SSLError (so an `except tls.SSLError` handler catches a want signal)
    assert_ok(&format!(
        "{try_head}    except tls.SSLError:\n        print(\"ssl\")\n"
    ));
    // ⊂ OSError (the whole TLS subtree sits under OSError).
    assert_ok(&format!(
        "{try_head}    except OSError:\n        print(\"os\")\n"
    ));
}
