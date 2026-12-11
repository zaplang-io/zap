---
title: url build/join/split correctness & memory safety — port range, authority handling, CPython urljoin, input sanitising, UTF-8 query decode
status: Accepted
issue: 1959
pr:
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# `url` build / join / split correctness and memory safety

**Status:** Accepted

Epic #1969 (url Python-parity), correctness & memory-safety cluster: #1959,
#1960, #1961, #1963, and the input-sanitising + bracketed-host part of #1962.
Every behaviour below was verified against CPython 3.13.3 `urllib.parse`.

## Decisions

### #1959 — `url.build` validates the port (memory safety)

`url.build` raises a catchable `ValueError` when `UrlParts.port` is anything
other than `-1` (absent) or `0`–`65535`. Previously a port of seven or more
digits overflowed a fixed `char tmp[6]` stack scratch (a stack-buffer overflow
on attacker-controllable input), and `65536`/`-2` produced a wrong-but-accepted
URL. `url.build` is therefore now a throwing call in lowering. The shared
port-digit emitter assumes the validated `0`–`65535` range, so the six-byte
scratch can never overflow; `url.join`'s port comes from the parser, which caps
it at `65535`.

### #1960 — `url.build` authority / path handling (matches `urlunsplit`)

`url.build` now follows CPython `urlunsplit`, using the explicit `has_authority`
bit (D-0209) in place of Python's `netloc`-truthiness / `uses_netloc` heuristic:

- An authority is emitted when `has_authority` is set **or** any of
  `userinfo` / `host` / `port` is non-empty, so a non-empty host/userinfo/port is
  **never silently dropped** (`has_authority=False` with `host="example.com"` now
  emits `//example.com`, the Python behaviour — **decided by the maintainer this
  session**; the alternative of raising was rejected to stay closest to CPython).
- With an authority and a non-empty path that does not start with `/`, a `/` is
  inserted, so a relative path never fuses into the host (`host="h"`, `path="p"`
  → `http://h/p`, not `http://hp`).
- With **no** authority and a path beginning `//`, a leading `//` is prepended so
  the path cannot re-parse as an authority (`//evil.com/x` → `////evil.com/x`).

### #1961 — `url.join` follows CPython `urljoin` (not the RFC-3986 §5.2 transform)

`url.join` is reimplemented as CPython's `urljoin` segment algorithm. Two classes
of bug are fixed:

1. **Relative / empty base.** A relative base stays relative and excess `..` is
   dropped without anchoring to root (`join("a/b","../c") == "c"`, not `/c`); an
   empty base returns the reference unchanged (`join("","../g") == "../g"`).
2. **Authority rewrite.** A reference (or inherited base) authority is now passed
   through **verbatim as the raw `netloc` slice** instead of being rebuilt from
   the decomposed userinfo/host/port. An invalid/padded port, bracket text or
   empty userinfo is preserved (`join("http://a/","http://h:99999/x")` keeps
   `h:99999`; `h:0080`, `h:`, `@h`, `[v1.abc]` are preserved), where the old code
   dropped an invalid port to the default and stripped brackets.

The RFC-3986 §5.4 reference-resolution vectors (D-0209) are unchanged — CPython
`urljoin` reproduces every one of them. The HTTP client resolves redirect
`Location` headers through `url.join`; it therefore no longer rewrites an
invalid redirect port to the default, and a redirect to a URL with a malformed
bracketed host now raises (see #1962) rather than silently mis-resolving.

### #1962 (part) — `url.split` input sanitising + bracketed-host validation

`url.split` (and `url.join`, which shares the parser) now, like CPython
`urlsplit`:

- strips every leading C0 control or space (bytes `0x00`–`0x20`), then removes
  **all** tab / CR / LF anywhere in the URL (so a hidden scheme is seen and
  embedded CR/LF cannot survive into a host or path); and
- raises a catchable `ValueError` for a malformed bracketed host: an unclosed
  `[`, a `]` without `[`, text after `]` other than `:port`, or bracket content
  that is not an IPvFuture (`v<hex>.…`) or an IPv6 literal (contains `:` and only
  IPv6-literal bytes `[0-9A-Fa-f:.]` plus an optional `%zone-id`). `[::1`,
  `[::1]foo`, `[abc]` are rejected; `[::1]`, `[2001:db8::1]`, `[fe80::1%25eth0]`,
  `[v1.…]` pass.

This bracket check is **structural**, not a full RFC-5952 numeric IPv6 parse
(e.g. `[1:2:3:4:5:6:7:8:9]` is not rejected); exact numeric validation belongs
with the IDNA / host-parser work.

**Deliberately NOT in this change (held by the maintainer):** the NFKC
confusable-netloc check CPython's `urlsplit` performs (rejecting a non-ASCII
netloc that introduces a `/?#@:` delimiter under NFKC normalization). It needs a
full Unicode normalization subsystem that does not yet exist in the runtime;
#1962 stays open for it.

### #1963 — `url.parse_query` / `parse_query_first` decode to valid UTF-8

Both query readers now interpret the percent-decoded octets as UTF-8 with U+FFFD
substituted for each maximal invalid subpart (CPython `parse_qs` default
`errors="replace"`), so a value built from non-UTF-8 percent escapes is always
well-formed UTF-8 (`parse_query("a=%FF")["a"][0] == "�"`), never the raw
bytes. This matches `url.unquote`'s existing default (#1242); the two decoders in
the module no longer disagree. A `strict`/`errors=` option is deferred to the
`parse_qs` parity issue (#1966).

## Alternatives considered

- **#1960 raise instead of emit** when `has_authority=False` but components are
  present — rejected (maintainer) in favour of CPython parity.
- Patching the existing RFC-3986 §5.2 transform for #1961 rather than adopting
  the CPython segment algorithm — rejected: §5.2 cannot produce CPython's
  relative-base results (`"c"` not `"/c"`), which the issue requires.

## Consequences

`url.build` and `url.join` join `url.split` (port getter) as throwing calls.
Lowering emits `invoke` for `zap_url_build`, `zap_url_join` and the new
`zap_url_check` (authority validator, run first in `url.split`).
