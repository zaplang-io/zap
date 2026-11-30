# Golden fixture: http.respond rejects CR/LF injection in a caller response
# header before writing a byte (#1973). The server first attempts a respond
# whose header value carries "\r\nSet-Cookie: evil=1" — an extra response
# header if written verbatim — inside a try/except: it must raise ValueError,
# so NOTHING is written on that attempt. The server then responds cleanly with
# a legitimate header. The client sees the clean response: body "clean", the
# good header present, and no injected Set-Cookie (it was never emitted).
#
# Deterministic: the ephemeral port never appears; only the parsed status,
# body, and two header lookups are printed.

def serve(channel[int64] portch):
    auto l = net.listen("127.0.0.1", 0)
    portch <- net.port(l)
    auto c = net.accept(l)
    http.read_request(c)
    auto rejected = "no"
    try:
        http.respond(c, 200, "ok", {"X-A": "1\r\nSet-Cookie: evil=1"})
    except ValueError:
        rejected = "yes"
    # A clean response over the same connection: nothing was written above.
    http.respond(c, 200, "clean", {"X-Good": "yes", "X-Rejected": rejected})
    net.close_conn(c)
    net.close_listener(l)

def main():
    auto portch = channel[int64]()
    spawn serve(portch)
    auto port = <-portch
    auto resp = http.get(http.url("127.0.0.1", port, "/p"))
    print(http.status(resp))
    print(http.body(resp))
    print("rejected=" + http.header(resp, "X-Rejected"))
    print("good=" + http.header(resp, "X-Good"))
    print("setcookie=[" + http.header(resp, "Set-Cookie") + "]")
