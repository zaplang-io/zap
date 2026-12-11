# Merged golden fixtures (zaplang-io/zap#2206): deterministic, network-free cases
# for epic #2031 PR3 (#2019 inspection, #2026 wrap_bio / SSLObject, #2406). Each
# case prints a `== case: <stem> ==` banner before its own output. Every case is
# network-free: it exercises a cert-time parse, the in-memory BIO transport, or a
# client-engine handshake step whose output is stable across OpenSSL versions.
# Colliding top-level symbols are per-case prefixed `c<idx>_`. Live-TLS inspection
# (getpeercert / cipher / version over a real handshake) and STARTTLS wrap_socket
# are pinned by the separate live goldens.

# === case: tls_cert_time_to_seconds ===
# #2019: parse a certificate time string to Unix seconds; a bad string raises.
def c0_main():
    print(tls.cert_time_to_seconds("Jan  1 00:00:00 2025 GMT"))
    try:
        auto x = tls.cert_time_to_seconds("not a date")
        print("NOFAIL")
    except ValueError as e:
        print("reject")


# === case: tls_membio_read_negative ===
# #2026: a negative membio_read size is a ValueError.
def c1_main():
    auto b = tls.membio()
    try:
        bytes r = tls.membio_read(b, -1)
        print("NOFAIL")
    except ValueError as e:
        print("reject")


# === case: tls_membio_roundtrip ===
# #2026: write bytes into a memory BIO, observe pending, read them back, then
# write_eof so a drained BIO reports EOF (empty) rather than want.
def c2_main():
    auto b = tls.membio()
    int64 w = tls.membio_write(b, b"hello")
    print(w)
    print(tls.membio_pending(b))
    bytes r = tls.membio_read(b, 16)
    print(len(r))
    print(str(r, "utf-8"))
    print(tls.membio_pending(b))
    tls.membio_write_eof(b)
    bytes r2 = tls.membio_read(b, 16)
    print(len(r2))


# === case: tls_wrap_bio_want_read ===
# #2026: a fresh client engine's first handshake step writes its ClientHello to
# the outgoing BIO and then needs the server's reply, so it raises
# SSLWantReadError with the handshake bytes waiting to be sent.
def c3_main():
    auto inc = tls.membio()
    auto out = tls.membio()
    auto o = tls.wrap_bio(inc, out)
    try:
        tls.obj_do_handshake(o)
        print("NOFAIL")
    except tls.SSLWantReadError as e:
        print("want_read")
    if tls.membio_pending(out) > 0:
        print("has_output")


def main():
    print("== case: tls_cert_time_to_seconds ==")
    c0_main()
    print("== case: tls_membio_read_negative ==")
    c1_main()
    print("== case: tls_membio_roundtrip ==")
    c2_main()
    print("== case: tls_wrap_bio_want_read ==")
    c3_main()
