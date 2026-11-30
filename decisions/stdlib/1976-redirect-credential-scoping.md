---
title: http — drop sensitive headers on a cross-origin redirect
status: Locked
issue: 1976
pr:
date: 2026-11-30
domain: stdlib
supersedes:
superseded-by:
---

# `http` — drop sensitive headers on a cross-origin redirect

**Status:** Locked

## Decision

When the `http` client follows a redirect whose target is a **different
origin** from the current URL, it drops the sensitive request headers
`Authorization`, `Proxy-Authorization` and `Cookie` for the remainder of the
redirect chain. Caller headers were previously replayed unchanged on every hop,
so a redirect to another host leaked the caller's credentials to that host
(including an `https` → `http` downgrade, which leaked them in clear text).

**Origin** is the triple (scheme, host, port):

- **scheme** — `http` vs `https` (a downgrade or upgrade is a change);
- **host** — compared ASCII case-insensitively;
- **port** — the effective port, with the scheme default applied (`80` for
  `http`, `443` for `https`) when none is given.

If any of the three differs between the current URL and the resolved redirect
target, the headers are dropped. The drop is **sticky**: once a chain has left
the original origin the sensitive headers stay dropped for every later hop,
even one that returns to the original origin — matching requests/urllib3, where
`Authorization` removed on a cross-host redirect is not restored. A same-origin
redirect (same scheme, host and port, including a bare path `Location`) keeps
all headers. The origin test is **fail-closed**: a redirect target that fails
to parse is treated as cross-origin, so credentials are dropped rather than
forwarded to an unknown target.

Only `Authorization`, `Proxy-Authorization` and `Cookie` are scoped. All other
caller headers continue to be replayed on every hop (Zap does not yet rebuild a
cookie jar per target; `Cookie` is dropped wholesale on a cross-origin hop,
which is the safe behaviour). This applies to both the one-shot client
(`http.get` / `post` / `request`) and the pooled `http.Client`.

## Rationale

- **Match the ecosystem the redirect rules already follow.** The method/body
  redirect rules follow requests (see the #987 redirect decision); requests and
  urllib3 both strip `Authorization` on a host change, so adopting their
  sensitive-header rule keeps one coherent model rather than inventing a third.
- **Fail-closed on the origin test.** A URL the client cannot parse is exactly
  the case where forwarding credentials is most dangerous, so an unparseable
  target drops them.
- **Scope by origin, not host alone.** A scheme downgrade (`https` → `http`)
  and a port change are both credential-exposure boundaries, so the port and
  scheme are part of the comparison, not just the host.

## Consequences

- A caller that passed `Authorization`/`Cookie` and depended on it surviving a
  cross-origin redirect no longer sees it on the later hops. This is the
  intended, safer behaviour; a caller that must authenticate to the redirect
  target should issue a fresh request to it.
- Same-origin redirects (the common relative-`Location` case) are unaffected.

See also decisions/stdlib/1973-http-wire-char-validation.md (rejecting
CR/LF/NUL injection), filed together as the same client surface.
