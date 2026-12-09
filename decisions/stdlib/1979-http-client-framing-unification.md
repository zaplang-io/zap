---
title: the one-shot http verbs share the pooled client's URL parser, request builder and response framer
status: Locked
issue: 1979
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# One client core for `http.get`/`post`/`request` and `http.Client`

**Status:** Locked

Closes #1979, #1982, #1985, #1987.

## Context

Zap had two client code paths: the pooled `http.Client` (`zap_http_url_parse` +
`zap_http_send_req` + `zap_http_read_one`) and the one-shot verbs
(`zap_http_do_once`, with its own inline URL parser, request builder and
read-to-EOF loop). The one-shot path was inferior:

- **#1979** it did not frame the response — it returned the raw bytes after the
  header block, so a chunked body came back as raw chunk framing, a body was not
  truncated at `Content-Length`, and an empty / non-HTTP / truncated reply
  succeeded with status `0` instead of raising.
- **#1982** `read_one` (the pooled path) did not know that HEAD, 204 and 304 are
  bodiless, so it hung or reported a truncated body; and an interim `1xx` (100
  Continue) was returned as the response.
- **#1985** the two URL parsers both mishandled a query (dropped), a fragment
  (sent), userinfo (sent to DNS), an IPv6 literal (`host` became `[`), a
  case-varying or unknown or missing scheme, and an out-of-range port.
- **#1987** the wire `Host` dropped the port, an empty `POST`/`PUT`/`PATCH` sent
  no `Content-Length`, and a caller-supplied `Host` was ignored.

## Decision

Make the one-shot verbs use the **same** URL parser, request builder and response
framer as the pooled client; delete the inline duplicate. One implementation now
serves both paths.

- **One robust URL parser** (`zap_http_url_parse`, #1985): the scheme is
  case-insensitive and must be `http`/`https` (a missing or unknown scheme is a
  `ValueError` raised before any DNS lookup or dial); userinfo is parsed and
  dropped; an IPv6 literal keeps its inner address and is bracketed in `Host`; the
  port is range-checked (0–65535, digits only); the query is preserved in the
  request-target and the fragment is dropped; a query with no path yields `/?…`.
- **One response framer** (`zap_http_read_one`, #1979/#1982): chunked /
  `Content-Length` / EOF framing with validation (an invalid status line, empty
  reply or truncated body raises); it takes the request method, so HEAD / 204 /
  304 are bodiless (return at once, connection stays reusable) and an interim
  `1xx` other than `101` is skipped and the next response read.
- **One request builder** (`zap_http_send_req`, #1987): `Host` is `host[:port]`
  with the default port omitted and an IPv6 literal bracketed; a caller-supplied
  `Host` overrides the derived one; an empty `POST`/`PUT`/`PATCH` sends
  `Content-Length: 0`. The one-shot path passes `add_close = 1` (it does not pool)
  so the server closes after the single response.

## Divergences (documented, #1987 points 4–5)

A non-empty body still defaults to `Content-Type: text/plain; charset=utf-8`; no
`User-Agent` or `Accept-Encoding` is sent; and `Content-Length`/`Connection` are
transport-managed (a caller cannot override them — only `Host` is honoured).
These match the existing SPEC (#280) and are intentional; richer control belongs
to `zaplang-io/requests`.

## Verification

The fragment compiles clean (`-fsyntax-only`, `-Wall -Wextra`) in its real TU.
The `http_oneshot_*`, `http_client_head_bodiless`, `http_client_204_bodiless`,
`http_url_*` and `http_wire_*` golden cases exercise chunked/Content-Length/EOF
framing, the empty/non-HTTP/truncated rejects, HEAD/204 bodiless framing, 100
Continue skipping, query preservation, fragment stripping, scheme/port rejection,
the `Host: host:port` wire form, a caller `Host` override and empty-POST
`Content-Length: 0`. They run under CI's full and ASan/UBSan legs.
