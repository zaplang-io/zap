---
title: http.set_cookie — Set-Cookie value builder
status: Locked
issue: 2376
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# `http.set_cookie` (#2376)

**Status:** Locked

Deferred from #1998. PR C added `http.parse_cookie` (request `Cookie` header ->
pairs) and made multiple `Set-Cookie` emission possible via the list-of-pairs
`http.respond` form. The remaining gap is a *builder* that formats a single
`Set-Cookie` value with attributes, so callers do not hand-concatenate.

## Decision

```zap
http.set_cookie("sid", "abc", path="/", http_only=True, secure=True,
                max_age=3600, same_site="Lax")
# -> "sid=abc; Path=/; Max-Age=3600; Secure; HttpOnly; SameSite=Lax"
```

A pure formatter (no I/O) returning `str`, to drop into a `Set-Cookie` pair of
`http.respond`'s list form. Signature: `set_cookie(name, value, domain="",
path="", expires="", max_age=<absent>, secure=False, http_only=False,
same_site="")`; `name`/`value` are required, the attributes keyword-bound.

### Attribute order and casing

Fixed canonical order so the output is deterministic and round-trips with
`http.parse_set_cookie` (#1524, whose attribute keys are case-insensitive):
`name=value`, then `Domain`, `Path`, `Expires`, `Max-Age`, `Secure`, `HttpOnly`,
`SameSite`. An empty string attribute is omitted; the two flags
(`Secure`/`HttpOnly`) are emitted only when true.

### `max_age` absence vs 0/negative

`max_age` must distinguish "no Max-Age attribute" from a real `Max-Age=0` /
negative (delete-now, RFC 6265 §5.2.2, #1524 parity). Zap has no clean three-way
optional-int at the seam, so an omitted `max_age` carries the sentinel
`i64::MIN + 1` (`ZAP_HTTP_COOKIE_NO_MAXAGE`, the seam default lexeme
`-9223372036854775807`); any other value — including `0` and negatives — emits
`Max-Age=<n>`. A caller would never set a cookie's Max-Age to the sentinel.

### Injection rejection

`name`/`value` and every value-bearing attribute reject CR/LF/NUL/`;` (a
catchable `ValueError`) before a byte is built, so a cookie cannot inject a
second header or split the `Set-Cookie` line (#1973 discipline). The `name`
additionally rejects `=` and whitespace (a cookie-name is a token).

### Implementation

A runtime seam function (`zap_http_set_cookie`) + the `sema` argument-type row +
`seam_sigs`/`SEAM_METHOD_DEFAULTS` for the keyword attributes (so an interior
hole fills with the attribute's default and a trailing omission is padded in
lowering to the backing runtime's fixed 9-argument shape). Chosen over a
pure-Zap prelude formatter so the exact wire bytes + injection rejection are
verifiable by a standalone ASan/UBSan C harness without LLVM.

## Acceptance

Exact-string goldens per attribute, the flag attributes, `Max-Age` 0/negative,
and injection rejection; `seam_sigs`/`seam_kwargs` for the keyword attributes.
