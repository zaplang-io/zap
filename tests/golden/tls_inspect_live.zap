# Live-TLS golden fixtures (zaplang-io/zap#2206) for epic #2031 PR3: peer
# inspection over a verified loopback handshake (#2019) and a STARTTLS-style
# net.Socket upgrade with tls.wrap_socket / tls.unwrap (#2026). Each case prints a
# `== case: <stem> ==` banner. Only the driver coroutine prints (the serve
# coroutines stay silent and signal completion over a channel), so the output is
# deterministic despite the concurrency. The certificates are the public
# test-only CA + localhost cert/key reused from tls.zap (CN=localhost, SANs
# DNS:localhost + IP:127.0.0.1), so a connect to 127.0.0.1 verifies against the
# IP SAN. The runtime .expected prints stable tokens, never version-specific
# cipher names.


def tiu_write_pem(str data) -> str:
    auto dir = fs.mkdtemp()
    auto path = os.path_join(dir, "pem")
    fs.write_file(path, data)
    return path


def tiu_ca() -> str:
    return """-----BEGIN CERTIFICATE-----
MIIDIzCCAgugAwIBAgIUFi53Mg8T3tIG4uiZGo9oEhhqlJIwDQYJKoZIhvcNAQEL
BQAwGDEWMBQGA1UEAwwNWmFwIFRlc3QgQ0EgYTAgFw0yNjExMTAxMTI5MDdaGA8y
MTI2MTAxNzExMjkwN1owGDEWMBQGA1UEAwwNWmFwIFRlc3QgQ0EgYTCCASIwDQYJ
KoZIhvcNAQEBBQADggEPADCCAQoCggEBAI/36u1q9SlD1GSD2yViMWGkm4IOnvuQ
yWCSRkc1/BdoUUl3aKnxNs0i8piSxINr/F/+kt4ezJzK4sCt9eJBaT0SCHOW0m/P
7H4wJvvC/6iOj73kuGTH37tuKtk6spzv1ftcO+3B4IICn0af+4Y1LhM0w8XV0Jll
1FrzKZvBb8qUCzEv9PRQGSYHw9kSQ+30QXiGOZ/h7q0ovguAznjZGBtLH0iaF9Uk
fqDm4cweIYf9JlrEm2s88aJPAurZi2X8wFls83BFZFjZo7bs14Fd2A6kyS/LFSIM
yZaeBRFjM5wlkkVxu7iKk3Q8rCZx36W00KG1EGFbKP/jfdbG0bHmY1MCAwEAAaNj
MGEwHQYDVR0OBBYEFG162bSashGy1C92qQQbZanDNhSwMB8GA1UdIwQYMBaAFG16
2bSashGy1C92qQQbZanDNhSwMA8GA1UdEwEB/wQFMAMBAf8wDgYDVR0PAQH/BAQD
AgEGMA0GCSqGSIb3DQEBCwUAA4IBAQAFI7ERqMvJirWlWcGh5wlu2hNENoKPSicO
209FnUNfKlQGaN1/D/87OAxriI0e3TrxUtm2VFN1JK3n2GaUf3Mn4UZRqVgn3b4e
ca1DwcBxMv/HnZgAJBlGkbcsm08reYxf16BRhv6Fjuiyiz+T7ROa9XI8n5ool++D
+IF/RTfQjsUQelVSMCjTht5WEd1/M0WYVzD1b2LVf0FDnkOXqCP+B3au3Ts2PpVd
08eXEPCNnSJw0ZDaAVRTMZH8ZxFrIoUfSIYon/4F34cRwTqMBS0sp1CtZo1kkxKg
VyeCXxjGNuU1dLn4GflYhts/FYlJ6D0u7doSWzJtNzsHqnxOaaWJ
-----END CERTIFICATE-----
"""


def tiu_srv_cert() -> str:
    return """-----BEGIN CERTIFICATE-----
MIIDUzCCAjugAwIBAgIUa0q+zPpioN0ciijbbbjGeRb0JI8wDQYJKoZIhvcNAQEL
BQAwGDEWMBQGA1UEAwwNWmFwIFRlc3QgQ0EgYTAgFw0yNjExMTAxMTI5MDdaGA8y
MTI2MTAxNzExMjkwN1owFDESMBAGA1UEAwwJbG9jYWxob3N0MIIBIjANBgkqhkiG
9w0BAQEFAAOCAQ8AMIIBCgKCAQEAnoXjYR/iCPdAt/yuEemPW6OkbWlDVIqsKkYn
6NsrQ7pMWoW6PAy6NkjTdr/nldwDJxaGEir2hQD33I8AFRq84fdwcXaa7R7B2GXK
oPKyYL7/E8/btSiF0CQ1I4IoeO9bdrdd/Gk1s5CIlr/tAVI0dRw0qYlX9cflPF6F
pVnL94AvlwzuhXtloglsPClLsTtZR/9BPM2dvb8CcubWi5TLnuoSezhcf2iyWz5I
ohcF8dL8f4pstwmhjba/pGKaKLpLFiLG+otjJ0tKJEM/LoJYjTHexiqAJsSKD1fi
RJTDZp3Ft98A3PiYKO+Zzs//em5v2w/YWT03+mbyp4joT8HNRQIDAQABo4GWMIGT
MBoGA1UdEQQTMBGCCWxvY2FsaG9zdIcEfwAAATAJBgNVHRMEAjAAMAsGA1UdDwQE
AwIFoDAdBgNVHSUEFjAUBggrBgEFBQcDAQYIKwYBBQUHAwIwHQYDVR0OBBYEFMGL
3lJkoIr4X2oX5d3RpbVeSVhAMB8GA1UdIwQYMBaAFG162bSashGy1C92qQQbZanD
NhSwMA0GCSqGSIb3DQEBCwUAA4IBAQA4px70gZrWX+e+R69lfn5x+qGkYOesJW+d
OfsGPOa+x6Ol6wo7ozT95JYKF3OP4nl/zmyTarMQwGZueRilCfIUYj/7R+o5FxOf
aTWNTVuyE6aZFmfkxHSxMQ+TicSZnPOnP6jLA304HoXuQ0Ha84PhGUy2LYugNis/
cIAVqxLGSB5Lu3Hpj4bh8hG7jA98dmzbHmvAxJ3VG4L1peNI5r9eK4L19dgj7rD3
U26fLCJmH34gVMQve/ydJ6DBj0kkThzKVSmK/dlK0ICNR/h8iNUSOLR+CP+FHoRq
23Wa8CopaWZqqCuR47JIQDxMYfDyoCSdoDuDJuT7pukcT/n9fqXK
-----END CERTIFICATE-----
"""


def tiu_srv_key() -> str:
    return """-----BEGIN PRIVATE KEY-----
MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQCeheNhH+II90C3
/K4R6Y9bo6RtaUNUiqwqRifo2ytDukxahbo8DLo2SNN2v+eV3AMnFoYSKvaFAPfc
jwAVGrzh93BxdprtHsHYZcqg8rJgvv8Tz9u1KIXQJDUjgih471t2t138aTWzkIiW
v+0BUjR1HDSpiVf1x+U8XoWlWcv3gC+XDO6Fe2WiCWw8KUuxO1lH/0E8zZ29vwJy
5taLlMue6hJ7OFx/aLJbPkiiFwXx0vx/imy3CaGNtr+kYpoouksWIsb6i2MnS0ok
Qz8ugliNMd7GKoAmxIoPV+JElMNmncW33wDc+Jgo75nOz/96bm/bD9hZPTf6ZvKn
iOhPwc1FAgMBAAECggEAHKbT7GHUG60+1hJWTvgBOH25EipwqDbhO8nO3FRCu1zQ
gJsDiGd/f6DFkcTJQYmQy0+Tn3SC9pKwef2htO7OfWQY/3UBtwJ0ZF2vlEwRaBGV
bnoG+rUOjIqCzT5w/Ly8chZd5ymH8oLY4TBi0LaQMyuMLCleC9cbrH/kFXkHt927
RMgKBgxVIe6uLw4rX76soajgww+iokHR3/6U4eQqFocNqeA/8DW6vUS73qKHKg56
10E3Z4mgz7goN4VEx+gh52HOG+iLtbNQU7E7D6SDn33mqxuxW352yzTxeRIro5bE
0hwb4SRcezgjjAGJKI/6SMWZMA2iZJAQQKk7fk1DMQKBgQDOP0n1mGBtxSAwjN3a
j2ORDB8sr42ZBrotNJElU7Ay7NMpVwspQEuXfz1I9ct7HH57d7TpXDfrDaZiUoVt
tXThwbSSEOWxpdufU8ynQdEHK5YXXocVPVPSV85Q9xuCxjMXpyACv7SZ7ovwX7E1
zyqym2eoVB4hfq4GuPgXLR3M1QKBgQDEw2jw2ipeSDVEZm1vDGncUKezmfn0EK7N
rChBb6Efxw42kARhCbTrdtgL3BIaE3pRBnMaykx9HkEA+R1LofXd9XfUY4I/QO8/
d5lFGAHHeCY7pR3mMZcuTGrm0NV7kV8PXY0mbRhjXCDlgcqRR/RQG5205JgAwOdH
LE5jlUl2sQKBgD7KJcoPScwhZ1tgh2oynS1bc2I3T/R2h9ebWVTz1YCreN3tEgjM
+jZ1FkNQEVK5qggMuZcR7DQzQ6RLWzO7OopAXqjZXBRpWiN3b6a78tcr/dW/gYCF
2y7+bGFZ2ZZGoOdiiexMUL9MUG4ts9Wd7HHTvgsRENtBpdmGFoF3ysrBAoGADccV
GRBduR5bRH/bl9QJsZigNY5Jl1J3uwUcCID1ilEY6K8q71SLq5U1yZbOWa8VeIj4
FF8n/fbZXGUVLQ+ZNMKUcnXJT/6PAiWwwMrOjRYXr0N/lXfRezd0oNbsq+tg+aV2
VcN72rE/yHJPKd8c92MHpvv+vMbFKxGqJ4TzkPECgYEAsJLFsbIUGb0EMBf24COG
Mc4LvtqWilvlggx3Nc3QF3esv6xf9gpJDWz2D2DfPo7AkAVxHSpsCoERyB91diAx
DZq6tXnu87bDiWQBxd1JjD7yEQu1ddnSS8LR79PLQiQbbBESebMT90DKT9dupLRV
99b+ciJ2L40lIm5OeyyG5LI=
-----END PRIVATE KEY-----
"""


# === case: tls_inspect_peer ===
# #2019: inspect the negotiated peer certificate / cipher / version over a
# verified loopback handshake; then a DER/PEM round-trip and the closed-handle
# guard. The serve coroutine echoes once and stays silent.
def c0_serve(tls.Listener l, channel[int64] done):
    try:
        auto c = tls.accept(l)
        try:
            auto msg = tls.recv(c, 1024)
            tls.send(c, msg)
        except Exception as inner:
            pass
        tls.close_conn(c)
    except Exception as e:
        pass
    done <- 1


def c0_main():
    auto cert_path = tiu_write_pem(tiu_srv_cert())
    auto key_path = tiu_write_pem(tiu_srv_key())
    auto l = tls.listen("127.0.0.1", 0, cert_path, key_path)
    auto port = tls.port(l)
    auto done = channel[int64]()
    spawn c0_serve(l, done)
    auto ctx = tls.SSLContext()
    auto ca_path = tiu_write_pem(tiu_ca())
    tls.load_verify_locations(ctx, ca_path, "")
    auto c = tls.connect("127.0.0.1", port, ctx)
    auto v = tls.version(c)
    if v.startswith("TLSv1"):
        print("version_ok")
    auto name, proto, bits = tls.cipher(c)
    if bits >= 128:
        print("cipher_ok")
    auto subj, iss, sans, nb, na, ser, ver = tls.getpeercert(c)
    print(subj)
    print(len(sans))
    print(sans[0])
    if len(ser) > 0:
        print("serial_ok")
    if ver == 3:
        print("v3")
    bytes der = tls.getpeercert_der(c)
    if len(der) > 0:
        print("der_ok")
    auto chain = tls.get_verified_chain(c)
    if len(chain) >= 1:
        print("chain_ok")
    if not tls.session_reused(c):
        print("fresh")
    auto pem = tls.DER_cert_to_PEM_cert(der)
    bytes der2 = tls.PEM_cert_to_DER_cert(pem)
    if len(der2) == len(der):
        print("roundtrip_ok")
    tls.send(c, "ping")
    auto echo = tls.recv(c, 1024)
    print(echo)
    tls.close_conn(c)
    try:
        auto x = tls.version(c)
        print("NOFAIL")
    except OSError as e:
        print("closed_raises")
    tls.close_listener(l)
    auto d = <-done
    print("done")


# === case: tls_starttls_wrap ===
# #2026: a plaintext net.Socket negotiates STARTTLS and is upgraded in place with
# tls.wrap_socket (client + server_side), then torn back down with tls.unwrap.
# The old plaintext handle is unusable after the upgrade.
def c1_serve(net.Listener l, tls.Context srvctx, channel[int64] done):
    try:
        auto s = net.accept(l)
        try:
            auto greeting = net.recv(s, 64)
            net.send(s, "OK")
            auto c = tls.wrap_socket(s, ctx=srvctx, server_side=True)
            auto msg = tls.recv(c, 1024)
            tls.send(c, msg)
            auto back = tls.unwrap(c)
            auto bye = net.recv(back, 64)
            net.close_conn(back)
        except Exception as inner:
            pass
    except Exception as e:
        pass
    done <- 1


def c1_main():
    auto cert_path = tiu_write_pem(tiu_srv_cert())
    auto key_path = tiu_write_pem(tiu_srv_key())
    auto ca_path = tiu_write_pem(tiu_ca())
    auto srvctx = tls.create_default_context(tls.PURPOSE_CLIENT_AUTH)
    tls.load_cert_chain(srvctx, cert_path, key_path)
    auto cctx = tls.SSLContext()
    tls.load_verify_locations(cctx, ca_path, "")
    auto l = net.listen("127.0.0.1", 0)
    auto port = net.port(l)
    auto done = channel[int64]()
    spawn c1_serve(l, srvctx, done)
    auto s = net.connect("127.0.0.1", port)
    net.send(s, "STARTTLS")
    auto ok = net.recv(s, 64)
    print(ok)
    auto c = tls.wrap_socket(s, server_hostname="127.0.0.1", ctx=cctx)
    print("upgraded")
    try:
        auto x = net.recv(s, 1)
        print("NOFAIL")
    except Exception as e:
        print("old_handle_dead")
    tls.send(c, "secret")
    auto echo = tls.recv(c, 1024)
    print(echo)
    auto back = tls.unwrap(c)
    print("unwrapped")
    net.send(back, "BYE")
    net.close_conn(back)
    net.close_listener(l)
    auto d = <-done
    print("done")


def main():
    print("== case: tls_inspect_peer ==")
    c0_main()
    print("== case: tls_starttls_wrap ==")
    c1_main()
