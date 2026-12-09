---
title: http server responses — repeatable headers, bodiless statuses, HEAD, keep-alive, Date, cookies
status: Locked
issue: 1998
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http.respond` server-response correctness and surface (#1998)

**Status:** Locked

`http.respond(conn, status, body[, headers])` wrote one fixed shape:
`Content-Length` always computed from `body`, `Content-Type: text/plain` unless
overridden, `Connection: close` forced, no `Date`, and a `dict[str, str]` of
headers (so at most one of any name). Measured against CPython
`BaseHTTPRequestHandler`, that mis-framed several responses. This ADR fixes the
framing bugs, makes the managed headers caller-overridable, and adds the small
missing surface; the larger streaming / persistent-connection server loop is
designed here and filed as a sub-issue.

## Decisions

1. **Bodiless statuses.** `1xx`, `204` and `304` responses send **no body bytes,
   no auto `Content-Length`, and no auto `Content-Type`** (RFC 9110 §6.4.1 — a
   `204`/`304`/`1xx` must not carry a body). `http.respond(conn, 204, "x")` now
   writes `HTTP/1.1 204 No Content\r\n` + `Date` + `Connection` only — the body
   argument is ignored for these codes. A caller may still supply a
   `Content-Length` header on a `304` (legitimate: the length the resource would
   have had); it is passed through, but no body follows it.

2. **`Content-Length` is caller-overridable.** The server computes
   `Content-Length: <len(body)>` **only** when the caller did not supply one and
   the status is not bodiless. A caller that supplies `Content-Length` with an
   empty body gets a headers-only response of the stated length — which is how a
   **HEAD** request is answered (the resource's real length, no body). (#1998.3)

3. **`Connection` is caller-overridable.** `Connection: close` is emitted only
   when the caller did not set `Connection`. A caller `Connection: keep-alive`
   now reaches the wire, so an HTTP/1.1 keep-alive response is expressible.
   **Default stays `close`** because core `http` has no persistent-connection
   accept loop yet (that is the server-lifecycle surface filed under #2003 /
   D-0061 fastzap); a caller that opts into keep-alive owns the framing and the
   read loop. (#1998.4)

4. **`Transfer-Encoding` and `Content-Length` never both appear.** A caller
   `Transfer-Encoding` suppresses the auto `Content-Length` (the caller frames
   the body — e.g. chunked — itself). A caller that sets **both**
   `Transfer-Encoding` and `Content-Length` explicitly is a framing error and
   raises `ValueError` before a byte is written. (#1998.5, reproduced)

5. **`Date` is added automatically** (RFC 7231 §7.1.1.2 IMF-fixdate, e.g.
   `Sun, 06 Nov 1994 08:49:37 GMT`, always GMT) unless the caller supplied a
   `Date` header, as an origin server with a clock must. (#1998.6)

6. **Repeatable response headers.** `http.respond`'s `headers` argument accepts a
   **`list[(str, str)]` of pairs** as well as a `dict[str, str]`. The list form
   preserves order and duplicates, so multiple `Set-Cookie` lines are
   expressible:
   `http.respond(c, 200, "", [("Set-Cookie", "a=1"), ("Set-Cookie", "b=2")])`.
   The dict form is unchanged (one value per name). Sema's headers argument kind
   accepts both for `respond`; lowering dispatches on the argument's static type
   to the dict (`zap_http_respond_h`) or list (`zap_http_respond_hl`) runtime
   entry, both over a shared `zap_http_respond_core` taking a flat
   `(name, value)` array. (#1998.1)

7. **Server cookie helper.** `http.parse_cookie(value) -> list[(str, str)]`
   parses a request `Cookie` header (RFC 6265 §4.2 cookie-string: `k=v`
   pairs separated by `; `) into its name/value pairs, order preserved,
   duplicates kept. The existing `http.parse_set_cookie` (the *response*
   `Set-Cookie` parser, locked by #1524) is **kept as is** — its `Max-Age`
   semantics are load-bearing and it is a different grammar. A `Set-Cookie`
   *builder* is not added: the gap that mattered — emitting more than one
   `Set-Cookie` — is solved by the list-of-pairs `respond` form (6), and building
   one `Set-Cookie` value is ordinary string composition; a convenience builder
   is filed as a follow-up. (#1998.7)

## Scope / deferred (filed as sub-issues)

- **Streaming / incremental server responses** (chunked or Content-Length body
  written in pieces, for SSE / large files), composing with the #2366 `io`
  writer, and a **persistent keep-alive accept loop**: designed here, filed as a
  core sub-issue under #1972. The framing invariant (4) is fixed now, so a caller
  can already frame a chunked response by hand with
  `Transfer-Encoding: chunked`.
- **`Set-Cookie` builder** convenience: follow-up.

## Verification

Pure wire-formatting logic (status line, bodiless suppression, Date format,
TE/CL invariant, dict-vs-list header emission) checked by a standalone
AddressSanitizer/UBSan C harness over the unmodified runtime functions, plus
exact-wire-byte `.zap` goldens (`tests/golden/http.zap`) that read the response
back over a loopback socket and normalise the variable `Date` value. No local
LLVM this round; the goldens are the CI runtime gate.
