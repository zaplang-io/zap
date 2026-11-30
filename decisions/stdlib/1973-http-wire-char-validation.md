---
title: http — reject CR/LF/NUL and other illegal characters before the wire
status: Locked
issue: 1973
pr:
date: 2026-11-30
domain: stdlib
supersedes:
superseded-by:
---

# `http` — reject CR/LF/NUL and other illegal characters before the wire

**Status:** Locked

## Decision

Every `http` client and server write path validates the method, the request
URL and all caller header names and values **before a single byte is written**,
and raises a catchable `ValueError` on a violation. No attacker-influenced
string is copied onto the wire unchecked, so a CR/LF in a header value can no
longer inject an extra header line or split the message, and a crafted URL or
method can no longer rewrite the request line (CWE-93 / CWE-113, HTTP request
and response splitting).

The rules, matching CPython `http.client`'s pre-send checks:

- **Method** — a non-empty RFC 9110 §9 token. Any character outside the token
  set (so CR, LF, NUL, space, control characters and separators such as `:`)
  is rejected.
- **Header name** — a non-empty RFC 9110 §5.6.2 token (same set as the method),
  which also rejects an embedded `:`.
- **Header value** — must not contain CR, LF or NUL.
- **URL** — non-empty, and must not contain a space or any control character
  (bytes `< 0x20` or `0x7f`), including NUL.

Validation runs on the length-carrying `ZapStr` inputs rather than on a
NUL-terminated C copy, so an **embedded NUL** is caught and rejected instead of
silently truncating the method, URL or host.

Scope of enforcement:

- the one-shot client (`http.get` / `post` / `request`, with or without
  headers or a timeout);
- the pooled client (`http.Client` and its `get` / `post` / `request`);
- **redirect targets** — a `Location` resolved from an untrusted server
  response is re-validated as a URL before it is dialed;
- the server `http.respond` (and its headers-bearing form) — caller response
  header names/values are validated, which is deliberate hardening beyond
  CPython's `BaseHTTPRequestHandler.send_header` (it does not validate).

A violation raises `ValueError` before any connection is dialed or any byte is
sent, so a rejected request never reaches the network. Managed headers
(`Host` / `Content-Length` / `Connection`) are validated as well, so a bad
character is rejected even when the header would later be dropped and
recomputed.

## Rationale

- **Fix at the one chokepoint each path already has.** Both clients build the
  request buffer in one place and the server builds the response in one place;
  a small validator in front of each is cheaper and harder to get wrong than
  escaping at every `snprintf`.
- **Reject, don't strip.** Silently stripping CR/LF would hide a caller bug and
  still allow a confusing partial header; a `ValueError` is the behaviour
  CPython programmers already expect and is unambiguous.
- **Validate the `ZapStr`, not the C string.** The host/method/URL otherwise go
  through `zap_net_dupz` and C string functions, where an embedded NUL
  truncates the value — checking the length-carrying string closes that gap.

## Consequences

- A program that relied on sending a header value with an embedded CR/LF (there
  is no legitimate reason to) now gets a catchable `ValueError`.
- The checks are pure CPU work over already-resident bytes, run once per
  request (headers) / once per hop (redirect URL), so the cost is negligible
  next to the dial and round-trip.

See also decisions/stdlib/1976-redirect-credential-scoping.md (sensitive-header
scoping on cross-origin redirects), filed together as the same client surface.
