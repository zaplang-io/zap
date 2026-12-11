---
title: url Python-parity additions — quote/unquote extras, urlencode forms, parse_qsl options, WHATWG accessors, urlparse/urldefrag
status: Accepted
issue: 1964
pr:
date: 2026-12-11
domain: stdlib
supersedes:
superseded-by:
---

# `url` Python-parity additions (PR2 of epic #1969)

Epic #1969 (url Python-parity), the API-additions half: #1964, #1965, #1966,
#1967, #1968. The correctness/memory-safety cluster shipped separately
(decisions/stdlib/1959-url-build-join-split-safety.md). Every behaviour below was
verified against CPython 3.13 `urllib.parse`.

The module stays a **WHATWG-flavoured layer on the existing RFC-3986 core**: the
RFC-3986 parser is unchanged; the additions are WHATWG-style property accessors
and the Python-compatible functions, with the divergences from Python recorded
in `docs/PYTHON_DIFFERENCES.md`. No IDNA / punycode / UTS-46 / Unicode
normalization is in scope.

## Decisions

### #1964 — quote/unquote extras

- `quote(s, safe="")` gains an optional `safe` set of characters to leave
  unescaped. The default stays `safe=""` (D-0056), so `url.quote` is byte-for-byte
  the SigV4 URI-encode and existing callers are unaffected. `url.quote_path` is
  unchanged.
- `quote_plus(s, safe="")` — the `application/x-www-form-urlencoded` form: a space
  becomes `+` (always, even when `' '` is in `safe`, matching CPython's
  `quote(string, safe + ' ')` then replace), other unsafe bytes `%XX`.
- `unquote_to_bytes(s) -> bytes` — `%XX` → raw octets, no UTF-8 interpretation and
  no `+` mapping, so binary percent-decoding is possible.
- `unquote` / `unquote_plus` gain `errors="ignore"` (drop invalid UTF-8 subparts)
  alongside the existing `"strict"` / `"replace"`.

`safe` and `errors` are keyword-capable.

### #1965 — urlencode parity

`encode_query` accepts either a `dict[str,str]` (hash order) or an ordered
`list[(str,str)]` (caller order and interleaved repeats preserved). Two
keyword options: `plus` (space → `+`, the form mode) and `safe`. **The default
stays `%20`, not `+`** (D-0056) — a documented divergence from Python's
`urlencode`, which defaults to `quote_plus`. Form-mode spelling is a boolean
`plus=True`, not Python's `quote_via=` callable (the stdlib seam takes no
first-class function value). `doseq=True` is the existing `encode_query_multi`.

### #1966 — parse_qsl + options

New `parse_qsl(q, keep_blank_values=True, strict_parsing=False,
max_num_fields=-1, separator="&", errors="replace") -> list[(str,str)]`
(CPython's name, kept despite the `parse_query_*` convention). The same options
are added to `parse_query` / `parse_query_first`. **`keep_blank_values` defaults
to `True`** (D-0209: Zap keeps blank values), a documented divergence from
Python's `False`. `max_num_fields=-1` means no limit (Python's `None`);
`encoding=` is omitted (Zap `str` is UTF-8).

### #1967 — WHATWG-style accessors

`UrlParts` gains a trailing `netloc` field (the raw authority) and three derived
methods: `hostname()` (ASCII-lowercases the bracket-stripped `host`; the `host`
field keeps its case), and `username()` / `password()` returning `Optional[str]`
— `None` when absent, `""` when present-but-empty, parsing `netloc` the way
CPython's `SplitResult` properties do. `url.split` gains `scheme=""` (default
scheme when the URL carries none) and `allow_fragments=True`.

### #1968 — urldefrag / urlparse / urlunparse / allow_fragments

- `defrag(s) -> Defrag{url, fragment}` (CPython `urldefrag`).
- `parse(s, scheme="", allow_fragments=True) -> ParseResult` and
  `unparse(parts) -> str` (CPython `urlparse` / `urlunparse`). `ParseResult` is a
  **separate** value struct (mirroring CPython's `SplitResult`-vs-`ParseResult`
  split) carrying the same fields as `UrlParts` plus the legacy `;params`
  component, so `url.split` / `url.build` and their golden are untouched. `params`
  is only extracted for the CPython `uses_params` scheme allowlist.
- `allow_fragments=` is added to `split` / `parse` / `join`.

All new options are keyword-capable (`seam_sigs.rs` rows + `SeamDefault`s for the
interior-hole options; `seam_kwargs.rs` cases).
