# Merged golden fixtures (zaplang-io/zap#2206): deterministic context-configuration
# cases for epic #2031 PR2 (#2020/#2022/#2024), concatenated into one
# compile+link+run cycle. Each case prints a `== case: <stem> ==` banner before
# its own output. Every case is network-free: it exercises a configuration setter
# or an error guard that resolves without a TLS peer, so the output is stable
# across OpenSSL versions. Colliding top-level symbols are per-case prefixed
# `c<idx>_`.

# === case: tls_cfg_bad_cipher ===
# #2020: an empty cipher match set raises a catchable tls.SSLError.
def c0_main():
    auto ctx = tls.create_default_context()
    try:
        tls.set_ciphers(ctx, "ZAP-NO-SUCH-CIPHER")
        print("NOFAIL")
    except Exception as e:
        print("reject")


# === case: tls_cfg_build_ok ===
# #2020: the configuration setters succeed and get_verify_mode reads the mode back.
def c1_main():
    auto ctx = tls.create_default_context()
    tls.set_minimum_version(ctx, tls.TLS1_2)
    tls.set_maximum_version(ctx, tls.TLS1_3)
    tls.set_alpn_protocols(ctx, ["h2", "http/1.1"])
    tls.set_verify_flags(ctx, tls.VERIFY_CRL_CHECK_LEAF)
    tls.set_options(ctx, tls.OP_NO_COMPRESSION)
    tls.set_verify_mode(ctx, tls.CERT_REQUIRED)
    print(tls.get_verify_mode(ctx))
    print("ok")


# === case: tls_cfg_hostname_guard ===
# #2020: setting CERT_NONE while check_hostname is on raises (Python's guard).
def c2_main():
    auto ctx = tls.create_default_context()
    try:
        tls.set_verify_mode(ctx, tls.CERT_NONE)
        print("NOFAIL")
    except Exception as e:
        print("reject")


# === case: tls_cfg_missing_cert ===
# #2022: a nonexistent certificate path is a catchable error (no prompt, no hang).
def c3_main():
    auto ctx = tls.SSLContext()
    try:
        tls.load_cert_chain(ctx, "/zap/no/such/cert.pem")
        print("NOFAIL")
    except Exception as e:
        print("reject")


# === case: tls_cfg_role_client_listen ===
# #2024: a client context passed to tls.listen raises (role mismatch).
def c4_main():
    auto ctx = tls.create_default_context()
    try:
        tls.Listener l = tls.listen("127.0.0.1", 0, ctx)
        print("NOFAIL")
    except Exception as e:
        print("reject")


# === case: tls_cfg_role_server_connect ===
# #2024: a server context passed to tls.connect raises (role mismatch).
def c5_main():
    auto ctx = tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)
    try:
        auto c = tls.connect("127.0.0.1", 1, ctx)
        print("NOFAIL")
    except Exception as e:
        print("reject")


def main():
    print("== case: tls_cfg_bad_cipher ==")
    c0_main()
    print("== case: tls_cfg_build_ok ==")
    c1_main()
    print("== case: tls_cfg_hostname_guard ==")
    c2_main()
    print("== case: tls_cfg_missing_cert ==")
    c3_main()
    print("== case: tls_cfg_role_client_listen ==")
    c4_main()
    print("== case: tls_cfg_role_server_connect ==")
    c5_main()
