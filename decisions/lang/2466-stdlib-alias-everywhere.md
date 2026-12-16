---
title: A stdlib import alias is the module name everywhere
status: Accepted
issue: 2466
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# A stdlib import alias is the module name everywhere

**Status:** Accepted

## Decision

`import <stdlib> as <alias>` (#2078) makes `<alias>` a full synonym of the
module name. Every `<alias>.X` that is not shadowed by a local binding is
rewritten to `<module>.X` by the module linker, in every position:

- module function calls and constants;
- seam constructors: `c.Queue()`, `col.Counter(...)`, `http.Client(...)`;
- seam annotation types: `c.Queue[int64]`, `c.Future[int64]`, in bindings,
  parameters and returns;
- qualified exception types: `except st.StatisticsError`.

`import concurrent.futures as cf` aliases the flat `concurrent` surface
(#2072). Only a single-segment built-in module path is rewritten. An alias of a
user module keeps the user-module qualification (I#283).

## Rationale

Before #2466 the alias was resolved only at the module-call and module-constant
dispatch sites in the checker. The seam sugar matches the literal module name
before any alias is seen, so `c.Queue()` was `ZAP3003: module 'concurrent' has
no function 'Queue'`. Resolving the alias once, in the linker's
scope-aware rewriter (the same mechanism #2072 used for `concurrent.futures`),
covers every present and future module-qualified spelling at once. The
alternative, teaching each seam site about the alias map, would have to be
repeated in the checker, the monomorphizer and lowering, and would drift.

## Consequences

- The checker's and lowering's own alias maps stay as defense in depth. After
  the rewrite they only see canonical names.
- A local binding named like the alias is never rewritten (the rewriter's
  per-callable local set, I#283 Stage A).
