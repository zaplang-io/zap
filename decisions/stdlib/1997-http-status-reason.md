---
title: http.respond uses the full IANA reason-phrase table and range-checks the status code
status: Locked
issue: 1997
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# Correct reason phrases and a status-code range check on `http.respond`

**Status:** Locked

## Context

`zap_http_respond_do` wrote the reason phrase from `zap_http_reason`, a
16-entry table that returned `"OK"` for every code it did not know — so
`http.respond(conn, 429, …)` emitted `HTTP/1.1 429 OK`, and 303, 422, 502, 307,
410, 415, 504, every 1xx, etc. were all `OK` on the wire
(zaplang-io/zap#1997). The status code was also written unchecked, so `-1` or
`99999` produced a nonsensical status line.

CPython exposes `http.HTTPStatus` (the full IANA registry with `.phrase`),
`http.client.responses`, and `BaseHTTPRequestHandler.send_response(code,
message=None)`, which uses the registered phrase or an empty message for an
unknown code — never a wrong one.

## Decision

1. **One full IANA phrase table.** `zap_http_reason` now carries the complete
   registered HTTP status set (RFC 9110 + the IANA registry), with phrases
   matching CPython 3.13's `http.HTTPStatus`. An **unregistered** code returns
   the empty string — never a bogus `"OK"`. This is the single phrase source,
   shared by `respond` today and by the received-reason lookup when that
   accessor lands (below).

2. **`respond` range-checks the status code.** A code outside `100..=999` is a
   caller error, raised as `ValueError` **before** any byte is written, rather
   than emitting `HTTP/1.1 -1 …`.

## Scope and follow-up

This decision covers the two reported *bugs* (wrong phrase, unchecked code). The
remaining #1997 surface is additive and lands as a later slice in this epic,
built on this same phrase table:

- `http.reason(resp)` / `http.version(resp)` accessors (the received status line
  is currently discarded; exposing them needs the response handle to retain it);
- an `http.HTTPStatus` constant/enum surface and `http.HTTPMethod`;
- a custom reason-phrase argument on `respond`.

Each of those adds public functions and therefore `seam_sigs.rs` rows plus
`seam_kwargs` cases and a table-driven test; they do not change the decision
recorded here.

## Verification

The runtime fragment compiles clean (`-fsyntax-only`, `-Wall -Wextra`) in its
real translation unit. The `http_respond_reason_phrases` golden reads the status
line `respond` emits for a range of codes over loopback (including the four the
old table got wrong and an unregistered `599`, which must carry an empty phrase),
and `http_respond_status_range` asserts an out-of-range code raises `ValueError`
before any output. Both run under CI's full leg.
