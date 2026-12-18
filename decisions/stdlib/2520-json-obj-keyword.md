---
title: json.dump and json.dumps name their value obj
status: Accepted
issue: 2520
pr: 2521
date: 2026-12-17
domain: stdlib
---

# `json.dump` and `json.dumps` name their value `obj`

The value parameter of `json.dump` and `json.dumps` was named `v`. CPython
names it `obj`, so `json.dumps(obj=value)` did not compile and
`json.dumps(v=value)` compiled where Python raises `TypeError`.

The parameter is now `obj` in the seam signatures, and the monomorphizer
reads the name from those signatures when it rewrites a native value into
its encoded form. `v=` is removed rather than kept as an alias: it shipped
with #2501 on the same day and no first-party package uses it, so an alias
would only preserve a spelling that Python rejects.
