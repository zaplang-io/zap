---
title: tls connection upgrade — wrap_socket / unwrap / wrap_bio (SSLObject)
status: Locked
issue: 2026
pr:
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# tls connection upgrade

**Status:** Locked

## Context

TLS could only be established by `tls.connect` (which does its own TCP connect),
so there was no way to upgrade an already-connected plaintext `net.Socket` to TLS
(zaplang-io/zap#2026). That blocks STARTTLS (SMTP/IMAP/LDAP), the Postgres (#515)
and MySQL (#516) TLS upgrades, HTTP `CONNECT` tunnels, and connecting to one
address while verifying another name. CPython covers this with
`ssl.SSLContext.wrap_socket` / `SSLSocket.unwrap` and, for non-socket transports,
`wrap_bio` + `SSLObject` over `MemoryBIO`s.

## Decision

- `tls.wrap_socket(sock, server_hostname="", ctx=, server_side=False, timeout=0)
  -> tls.Conn`: upgrade a connected `net.Socket` in place. A client upgrade needs
  a `server_hostname` or a `ctx`; `server_side=True` needs a server `ctx`. Reuses
  the proxy-tunnel handshake-over-fd path (client) and the server handshake helper
  (server, eager).
- `tls.unwrap(conn) -> net.Socket`: send a best-effort `close_notify` and hand the
  plaintext socket back.
- `tls.wrap_bio(incoming, outgoing, server_side=False, server_hostname="", ctx=)
  -> tls.SSLObject`, with `tls.membio()` / `membio_write` / `membio_read` /
  `membio_pending` / `membio_write_eof`, and `obj_do_handshake` / `obj_read` /
  `obj_write` / `obj_unwrap`: TLS over a caller-driven memory transport.

### The old handle becomes unusable

After `wrap_socket` the old `net.Socket` is **poisoned** — its kind tag is flipped
to the TLS tag, so any later `net.*` on it raises via the #1978 guard, and its fd
is invalidated so the #2397 finalizer never closes the live descriptor. After
`unwrap` the `tls.Conn` is likewise poisoned (fd handed off, SSL freed) so any
later `tls.*` raises the #2012 closed-handle `OSError(EBADF)`. The socket's
read/write/operation timeouts carry across both directions.

### No carried plaintext

`wrap_socket` takes a **raw** `net.Socket` (not a `net.Reader`), so there is no
Zap-level plaintext buffer to carry into the TLS session — the handshake starts
from the current wire position, which is exactly the STARTTLS contract. A caller
must not wrap a socket whose `net.reader` has already buffered unconsumed bytes
(those bytes would be stranded). Recorded in `PYTHON_DIFFERENCES.md`.

### wrap_bio signals with exceptions

The memory-BIO engine never blocks; it raises `tls.SSLWantReadError` /
`tls.SSLWantWriteError` (both ⊂ `tls.SSLError`, new ids 43/44) when it needs more
incoming ciphertext / its outgoing ciphertext drained, mirroring CPython's
`ssl.SSLWantReadError` / `SSLWantWriteError`. `tls.SSLObject` and `tls.MemBio` are
new sema-only opaque handle kinds (like the other `tls` handles, lowered to the
one GC pointer word).

### Scope / session-reuse interaction

Session resumption (#2406) applies to `tls.connect(ctx)`, not to `wrap_socket`
(v1). Peer inspection on a `tls.SSLObject` is a documented follow-up (the #2019
getters take a `tls.Conn`). The server-side `wrap_socket` handshake is eager and
not bounded by `timeout` (that bounds the client handshake); a server upgrade is
driven by a caller that already controls the accepted socket.

## Consequences

- STARTTLS / proxy-CONNECT / connect-one-verify-another and TLS-over-non-socket
  are all expressible. Divergences recorded in `PYTHON_DIFFERENCES.md`.
