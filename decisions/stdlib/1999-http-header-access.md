---
title: http header access — multi-value join, absent-vs-empty, all-values, folded lines
status: Locked
issue: 1999
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http` header access parity (#1999)

**Status:** Locked

`http.header(resp, name)` / `http.req_header(req, name)` returned the **first**
matching value only and `""` for both an absent and an empty header, so a caller
could neither read a repeated field in full nor tell absent from empty. CPython
`HTTPResponse.getheader(name, default=None)` joins repeats with `", "` and
returns `None` when absent; `get_all(name)` lists every value. This ADR closes
the gap without silently breaking existing callers.

## Decisions

1. **`header` / `req_header` join repeats** with `", "` (RFC 9110 §5.2 /
   `getheader` parity), instead of returning the first value only. Absent still
   returns `""` (unchanged, so the non-optional return type is kept). A caller
   that specifically wanted the first value uses `header_all(name)[0]` (3). No
   golden relied on first-only for a repeated field, so this is a strict parity
   fix.

2. **Absent vs empty** via an Optional-returning accessor:
   `http.header_opt(resp, name) -> str?` and
   `http.req_header_opt(req, name) -> str?` return `None` when the field is
   absent and `Some(<joined value>)` when present (including an empty value), so
   the two cases are finally distinguishable. (Chosen over a `default=` keyword:
   an `Optional` return is the idiomatic Zap shape and needs no new keyword.)

3. **All values** (get_all parity): `http.header_all(resp, name) -> list[str]`
   and `http.req_header_all(req, name) -> list[str]` return every value of that
   name, in wire order, duplicates preserved; the empty list when absent.

4. **Folded (obs-fold) continuation lines** are **joined to the preceding field
   value**, the leading whitespace of the continuation replaced by a single
   space (RFC 7230 §3.2.4's permitted "replace obs-fold with SP" interpretation;
   `email.message` parity). This is applied in the value accessors
   (`header` / `req_header` / `*_opt` / `*_all`). The raw enumerators
   (`http.headers` / `http.req_headers`) keep the **wire view** — a folded
   continuation is a non-field line and is not emitted as its own pair — because
   those accessors exist precisely to expose the header block as received; this
   is a documented, deliberate divergence from the value accessors.

5. **Repeatable request headers (client side)** — accepting a `list[(str, str)]`
   for a client request's headers, mirroring #1998's response side — is
   **deferred to a sub-issue**. It touches a wide set of client entry points
   (`get_h` / `post_h` / `request_h` / `_pool_do` / `stream_h`) for comparatively
   little gain; the duplicate-header motivator (multiple `Set-Cookie`) is on the
   **response** side, which #1998 delivers. Server request headers are already
   received and enumerated with duplicates preserved (`req_headers`), so reading
   repeated request headers works today.

## Surface / seam

New module functions, all **positional** (a handle and, for the by-name
accessors, a `name` string) — no new keyword arguments, so `seam_sigs.rs` gains
rows but `seam_kwargs.rs` needs no case:

- `http.header_opt(resp, name) -> str?`, `http.header_all(resp, name) -> list[str]`
- `http.req_header_opt(req, name) -> str?`, `http.req_header_all(req, name) -> list[str]`

`header` / `req_header` keep their signatures; only their runtime behaviour
(join + fold) changes.

## Verification

The join, absent/empty, all-values and fold logic is pure header-block scanning,
checked by a standalone ASan/UBSan C harness plus `.zap` goldens. No local LLVM
this round.
