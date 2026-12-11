//! `tls` module — runtime-symbol declarations (tickets #147, #488; D-0062, D-0093).
//!
//! The TLS client over the netpoller (#80): `connect`/`connect_insecure` return
//! opaque `ZapTls` handles (flowing as `ptr`), `send`/`recv` carry plaintext as
//! `str`/`bytes` (the same `ZapStr` object) and byte counts as `int64`, and
//! `close` shuts a connection down. The TLS server (#488): `listen` returns an
//! opaque `ZapTlsListener` handle built from a cert+key on disk, `accept` runs
//! the server-side handshake and returns a `ZapTls` conn (the client's handle,
//! unified), `port` reads the bound port and `close_listener` closes it.
//! `zap_tls_test_server` is the internal self-signed loopback echo server behind
//! `tls._test_server()`. See the "tls" sections of `zaprt.c`.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    // #2010: connect/connect_ctx take a trailing timeout_ms (0 = none).
    cg.declare_rt(
        "zap_tls_connect",
        &[p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_tls_connect_resolved",
        &[p.into(), p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_tls_connect_insecure",
        &[p.into(), i.into()],
        Some(p.into()),
    );
    // TLS contexts (#560, D-0143): ssl-style per-connection trust config. The
    // context-configuration surface (#2020/#2022/#2024, epic #2031) extends the
    // constructors with a leading `purpose` (role) int and the trust loaders with
    // in-memory PEM (`cadata`) and a key `password`.
    cg.declare_rt(
        "zap_tls_create_default_context",
        &[i.into(), p.into(), p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_tls_ssl_context", &[i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_tls_load_verify_locations",
        &[p.into(), p.into(), p.into(), p.into()],
        None,
    );
    cg.declare_rt(
        "zap_tls_load_cert_chain",
        &[p.into(), p.into(), p.into(), p.into()],
        None,
    );
    // #2020: context-configuration setters/getters.
    cg.declare_rt("zap_tls_set_min_version", &[p.into(), i.into()], None);
    cg.declare_rt("zap_tls_set_max_version", &[p.into(), i.into()], None);
    cg.declare_rt("zap_tls_set_ciphers", &[p.into(), p.into()], None);
    cg.declare_rt("zap_tls_set_ciphersuites", &[p.into(), p.into()], None);
    cg.declare_rt("zap_tls_get_ciphers", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_tls_set_alpn_protocols", &[p.into(), p.into()], None);
    cg.declare_rt("zap_tls_set_check_hostname", &[p.into(), i.into()], None);
    cg.declare_rt("zap_tls_set_verify_mode", &[p.into(), i.into()], None);
    cg.declare_rt("zap_tls_get_verify_mode", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_tls_set_verify_flags", &[p.into(), i.into()], None);
    cg.declare_rt("zap_tls_set_options", &[p.into(), i.into()], None);
    cg.declare_rt(
        "zap_tls_selected_alpn_protocol",
        &[p.into()],
        Some(p.into()),
    );
    // #2022: default trust + trust-store introspection.
    cg.declare_rt("zap_tls_set_default_verify_paths", &[p.into()], None);
    cg.declare_rt("zap_tls_get_ca_certs", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_tls_cert_store_stats", &[p.into()], Some(p.into()));
    // #2024: per-name SNI certificate table.
    cg.declare_rt(
        "zap_tls_set_sni_cert",
        &[p.into(), p.into(), p.into(), p.into()],
        None,
    );
    cg.declare_rt(
        "zap_tls_connect_ctx",
        &[p.into(), p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_tls_listen",
        &[p.into(), i.into(), p.into(), p.into()],
        Some(p.into()),
    );
    // #2024: listen over a prebuilt server context (host, port, ctx).
    cg.declare_rt(
        "zap_tls_listen_ctx",
        &[p.into(), i.into(), p.into()],
        Some(p.into()),
    );
    // #2010: accept takes a trailing handshake_timeout_ms (0 = safe default).
    cg.declare_rt("zap_tls_accept", &[p.into(), i.into()], Some(p.into()));
    cg.declare_rt("zap_tls_port", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_tls_recv", &[p.into(), i.into()], Some(p.into()));
    // tls.reader(conn) -> net.Reader handle (#2017).
    cg.declare_rt("zap_tls_reader", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_tls_send", &[p.into(), p.into()], Some(i.into()));
    cg.declare_rt("zap_tls_close", &[p.into()], None);
    cg.declare_rt("zap_tls_close_listener", &[p.into()], None);
    cg.declare_rt("zap_tls_test_server", &[], Some(i.into()));
    cg.declare_rt(
        "zap_tls_test_mtls_server",
        &[p.into(), p.into(), p.into()],
        Some(i.into()),
    );
}
