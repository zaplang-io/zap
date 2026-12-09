---
title: http client-side repeatable request headers (list of pairs)
status: Locked
issue: 2375
pr:
date: 2026-12-09
domain: stdlib
supersedes:
superseded-by:
---

# Client-side repeatable request headers (#2375)

**Status:** Locked

Deferred from #1999. PR C added repeatable *response* headers (`http.respond`
accepts a `list[(str, str)]` of pairs). The client *request* side still only
took `dict[str, str]`, so a client could not send a repeated request header (two
`Accept`, two `X-Trace`).

## Decision

### Single-chokepoint normalization

The request builder `zap_http_send_req` now works over a flat `(name, value)`
array (`ZapHdrKV[]`), flattened at the top of the function from **either** a
`dict[str, str]` or a `list[(str, str)]` of pairs by `zap_http_kv_flatten`
(order + duplicates preserved for the list form). The dict and list paths share
the one request-emission chokepoint; the dict path's wire output is unchanged.
Validation shares `zap_http_bad_kv` via `zap_http_bad_headers_any`. `ZapHdrKV` +
`zap_http_bad_kv` moved ahead of the request builder so the client request path
and the server response path (`respond`, `begin_response`) share them.

### Top-level verbs

`http.get` / `post` / `request` / `put` / `patch` / `delete` / `head` /
`options` and `http.stream` accept `list[(str, str)]` as well as
`dict[str, str]` for `headers`, via the sema `RepeatableHeaders` argument kind
(extended from `respond` to the client functions). Lowering dispatches on the
headers argument's static type to the repeatable `_hl` / `_htl` runtime entry
(the list form) or the dict `_h` / `_ht` entry — exactly as `respond`
dispatches to `respond_hl` / `respond_h`.

### `http.Client`: the `header_pairs=` keyword

Zap has no union type, and a Client method's `headers` parameter cannot be both
`dict[str, str]` and `list[(str, str)]`. So the Client's repeatable form is a
distinct type-safe keyword: `header_pairs: list[(str, str)] = []`, alongside the
unchanged `headers: dict[str, str] = {}`. When `header_pairs` is non-empty it
wins and routes through `http._pool_do_l` (the list twin of `_pool_do`); else
the dict path is used.

```zap
http.get(url, [("Accept", "text/plain"), ("Accept", "application/json")])
http.Client().get(url, header_pairs=[("X-Trace", "1"), ("X-Trace", "2")])
```

This is a deliberate deviation from the issue's illustrative
`http.Client().get(url, headers=[...])` — recorded here because Zap's type system
does not admit a dict-or-list parameter cleanly, and an `Any`-typed `headers`
with runtime sniffing would be fragile and lose the dict's type-checking.

### Scope

`http.request_from` (the chunked-upload streaming variant) keeps its dict-only
header path for now (a niche surface with a separate head builder); it is not in
this issue's listed surface. Managed/sensitive-header handling, the derived
`Host`, and the cross-origin redirect strip (#1976) apply to the list form
exactly as to the dict form.

## Acceptance

A `list[(str, str)]` request-headers form on the top-level verbs and
`http.Client`, order + duplicates preserved on the wire; goldens; the sema
`RepeatableHeaders` kind extended to the client functions; `seam_sigs` /
`seam_kwargs` updated.
