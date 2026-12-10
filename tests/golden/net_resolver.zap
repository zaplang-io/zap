# Golden fixture: net resolver & host helpers (epic #2000 PR C, #1995).
# Deterministic cases only: gethostname / getfqdn are asserted non-empty (their
# value is host-specific), and getaddrinfo is driven with a NUMERIC address so it
# resolves with no network and yields exactly one ordered (family, host, port)
# tuple. Service-name and reverse lookups depend on /etc/services and DNS, so they
# are covered by the host-only sema tests, not pinned here.

def main():
    print("name=" + str(len(net.gethostname()) > 0))  # name=True
    print("fqdn=" + str(len(net.getfqdn()) > 0))  # fqdn=True
    for fam, host, port in net.getaddrinfo("127.0.0.1", 80):
        print(fam + " " + host + " " + str(port))  # ipv4 127.0.0.1 80
