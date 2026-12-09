---
title: http server abstraction — what belongs in core http vs fastzap
status: Locked
issue: 2003
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# HTTP server abstraction: core `http` vs `fastzap` (#2003)

**Status:** Locked (split decided; accepted core items filed as sub-issues)

Core `http` exposes only `http.read_request(conn)` and `http.respond(...)`, so
every program writes its own accept loop, error replies, request logging and
shutdown, and the request handle carries no peer address. CPython bundles
`http.server`: `HTTPServer` / `ThreadingHTTPServer`, `BaseHTTPRequestHandler`
(`do_GET` dispatch, `client_address`, `send_error`, `log_message`),
`SimpleHTTPRequestHandler` (static files), `serve_forever` / `shutdown`. This
ADR decides which of that surface belongs in **core `http`**, which stays in the
web framework **`zaplang-io/fastzap`**, and which core gets does not build yet.

## Guiding rule

D-0061 already placed the server *application* model — connection/request
objects with methods, graceful shutdown — in `fastzap`, keeping core `http` a
thin, allocation-honest protocol layer over `net`/`tls` sockets (opaque handles
+ module functions). This ADR follows that line: **core owns protocol-level,
per-connection primitives; fastzap owns the server lifecycle and the application
dispatch model.**

## Split

### Core `http` (protocol primitives)

- **`client_address` / peer address — ACCEPTED, built in this PR.**
  `http.peer_address(conn) -> str` returns the connected peer as `"<ip>:<port>"`
  (`getpeername` + `inet_ntop`, IPv4/IPv6), over either a plaintext or a TLS
  connection (dispatched on the shared connection tag). It is a pure read on a
  socket the caller already holds, clearly protocol-level, and needed for access
  logging and per-client policy regardless of framework. Raises `OSError` if the
  socket has no peer (e.g. a listener).
- **`send_error` helper — ACCEPTED into core, filed as a sub-issue.** A
  `http.send_error(conn, status[, message])` that writes a minimal, correctly
  framed error response (standard reason phrase, short `text/plain` or HTML
  body, `Content-Length`, `Connection: close`) is a thin, universally useful
  wrapper over `respond`; it belongs in core so a bare `net` accept loop can
  answer errors without pulling in a framework. Deferred to a sub-issue only to
  keep this PR's runtime surface focused.

### fastzap (server lifecycle + application model) — per D-0061, NOT in core

- **`serve_forever` / accept loop** and **`ThreadingHTTPServer`**-style
  concurrency policy.
- **Handler interface / dispatch** (`do_GET` / `do_POST` routing,
  `BaseHTTPRequestHandler` equivalent).
- **Graceful shutdown** (explicitly D-0061).
- **Request logging** (`log_message` / common log format).
- **Static file serving** (`SimpleHTTPRequestHandler`, MIME guessing,
  directory listing, range support) — a large application-level surface; belongs
  in fastzap or a dedicated package, never core.

Core already gives fastzap everything it needs to build these: `net.listen` /
`net.accept`, `http.read_request` / `http.read_request_stream`,
`http.respond` (now with repeatable headers, bodiless/HEAD framing, keep-alive
opt-in, Date — #1998), the header accessors (#1999), and now `peer_address`.

## Sub-issues filed into core `http` (under epic #1972)

1. `http.send_error(conn, status[, message])` — standard error-reply helper.
2. Streaming / incremental server responses (chunked + Content-Length) and a
   persistent keep-alive accept loop — from #1998's deferred scope.
3. Client-side repeatable request headers (`list[(str, str)]` request headers) —
   from #1999's deferred scope.
4. `Set-Cookie` builder convenience — from #1998's deferred scope.

`serve_forever`, handler dispatch, graceful shutdown, logging and static file
serving are recorded here as **fastzap-owned**, not filed against core.

## Verification

`peer_address` formatting is exercised by a loopback `.zap` golden (the server
prints the peer it saw) and the `getpeername`/`inet_ntop` path syntax-checks in
`zaprt.c`. No local LLVM this round.
