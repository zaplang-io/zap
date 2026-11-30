# Golden fixture: sensitive request headers (Authorization / Cookie) are dropped
# when a redirect crosses origins, and kept when it does not (#1976).
#
# Cross-origin: two servers on two ephemeral ports (same host 127.0.0.1,
# different port = different origin). The first observes the request headers
# (the caller's Authorization/Cookie are present on the first hop) and replies
# 302 with an ABSOLUTE Location to the second port; the second observes its
# request headers — Authorization/Cookie must be GONE, because the hop left the
# origin.
#
# Same-origin: one server on one port serves both hops; the relative "/final2"
# Location stays on the same origin, so Authorization/Cookie survive to the
# second hop.
#
# Each server captures what it saw BEFORE responding and sends it on a channel
# only AFTER it has responded and closed, so the client's http.get completes
# first and the unbuffered handshakes never deadlock. The ephemeral ports never
# appear in the output.

def serve_origin(channel[int64] portch, channel[str] obsch, str loc):
    auto l = net.listen("127.0.0.1", 0)
    portch <- net.port(l)
    auto c = net.accept(l)
    auto req = http.read_request(c)
    auto obs = "auth=[" + http.req_header(req, "Authorization") + "] cookie=[" + http.req_header(req, "Cookie") + "]"
    http.respond(c, 302, "", {"Location": loc})
    net.close_conn(c)
    net.close_listener(l)
    obsch <- obs

def serve_final(channel[int64] portch, channel[str] obsch):
    auto l = net.listen("127.0.0.1", 0)
    portch <- net.port(l)
    auto c = net.accept(l)
    auto req = http.read_request(c)
    auto obs = "auth=[" + http.req_header(req, "Authorization") + "] cookie=[" + http.req_header(req, "Cookie") + "]"
    http.respond(c, 200, "done")
    net.close_conn(c)
    net.close_listener(l)
    obsch <- obs

def serve_same(channel[int64] portch, channel[str] obs1, channel[str] obs2):
    auto l = net.listen("127.0.0.1", 0)
    portch <- net.port(l)
    auto c1 = net.accept(l)
    auto r1 = http.read_request(c1)
    auto o1 = "auth=[" + http.req_header(r1, "Authorization") + "] cookie=[" + http.req_header(r1, "Cookie") + "]"
    http.respond(c1, 302, "", {"Location": "/final2"})
    net.close_conn(c1)
    auto c2 = net.accept(l)
    auto r2 = http.read_request(c2)
    auto o2 = "auth=[" + http.req_header(r2, "Authorization") + "] cookie=[" + http.req_header(r2, "Cookie") + "]"
    http.respond(c2, 200, "done2")
    net.close_conn(c2)
    net.close_listener(l)
    obs1 <- o1
    obs2 <- o2

def main():
    # ---- cross-origin: Authorization/Cookie dropped at the redirect target ----
    auto fportch = channel[int64]()
    auto fobs = channel[str]()
    spawn serve_final(fportch, fobs)
    auto fport = <-fportch
    auto floc = http.url("127.0.0.1", fport, "/final")

    auto oportch = channel[int64]()
    auto oobs = channel[str]()
    spawn serve_origin(oportch, oobs, floc)
    auto oport = <-oportch

    auto resp = http.get(
        http.url("127.0.0.1", oport, "/start"),
        {"Authorization": "Bearer SECRET", "Cookie": "sid=1"},
    )
    auto first_hop = <-oobs
    auto second_hop = <-fobs
    print("cross-origin")
    print("first-hop " + first_hop)
    print("second-hop " + second_hop)
    print(http.status(resp))
    print(http.body(resp))

    # ---- same-origin: Authorization/Cookie preserved across the hop ----
    auto sportch = channel[int64]()
    auto sobs1 = channel[str]()
    auto sobs2 = channel[str]()
    spawn serve_same(sportch, sobs1, sobs2)
    auto sport = <-sportch
    auto resp2 = http.get(
        http.url("127.0.0.1", sport, "/start"),
        {"Authorization": "Bearer SECRET", "Cookie": "sid=1"},
    )
    print("same-origin")
    print("first-hop " + <-sobs1)
    print("second-hop " + <-sobs2)
    print(http.status(resp2))
    print(http.body(resp2))
