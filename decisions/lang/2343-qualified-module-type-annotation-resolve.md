---
title: Qualified module type in an annotation resolves in IR lowering
status: Proposed
issue: 2343
pr:
date: 2026-12-07
domain: lang
supersedes:
superseded-by:
---

# A qualified module type in an annotation resolves in IR lowering

**Status:** Proposed

## Decision

A **qualified module type** used in a written type annotation — `uuid.Uuid`,
`datetime.Date`, `list[uuid.Uuid]` — resolves in IR lowering to the same struct
type that `auto` inference and sema produce, so the annotated and inferred forms
are interchangeable.

IR lowering's `resolve_ty`, on failing to find the whole dotted name as a type
key, now retries the name's last segment (`uuid.Uuid` → `Uuid`) against the
enum / interface / struct id tables. That segment is the real registered type
name: a builtin module (`uuid`, `datetime`) ships its type as a bare prelude
value struct registered under its bare name, and a *linkable* module's
`alias.Type` is already rewritten to its mangled bare name by the module linker
before lowering — so the only dotted type annotations that reach `resolve_ty`
are builtin-module-qualified prelude types, whose tail is exactly the registered
name. A dotted name whose tail is itself unknown keeps the original
`type '...' is not supported by codegen yet` error, spelled with the full
qualified name the user wrote.

## Rationale

Sema accepts `uuid.Uuid` in an annotation (it resolves loosely to `Unknown`,
which type-checks permissively against the inferred `list[Uuid]`), and `auto`
inference reaches the `Uuid` struct fine, but IR lowering's `resolve_ty` looked
the whole dotted spelling up in its type tables, missed, and raised
`ZAP6001 type 'uuid.Uuid' is not supported by codegen yet`. The inconsistency
was purely in lowering: the struct is registered under its bare prelude name,
not the `module.Type` surface spelling.

This bit #2329 directly — its own reproduction wrote `list[uuid.Uuid]` /
`list[Date]`, and the `list_sort_ord` golden used `list[uuid.Uuid]` as a local
and a parameter annotation; both failed codegen until the golden was rewritten to
`auto` (PR #2337). A user following the documented `sort` example hit the same
hard error. Resolving the qualified annotation the way `auto`/sema already do
removes the asymmetry at its source.

## Alternatives rejected

- **Rewrite qualified type annotations in the module linker (like
  `alias.member` expressions).** The linker already rewrites `alias.Type` for
  *linkable* modules; extending it to builtin modules would mean teaching it the
  prelude-injected bare names, duplicating knowledge the lowering `env` already
  holds. The last-segment retry in `resolve_ty` is a smaller, local fix at the
  exact point the inconsistency lives.
- **Fix it in sema to resolve `uuid.Uuid` to the concrete struct.** Sema's loose
  `Unknown` already type-checks correctly; the gap was only that lowering and
  inference disagreed, so the fix belongs where they diverge.

## Consequences

`list[uuid.Uuid]` / `uuid.Uuid` / `list[datetime.Date]` in any annotation
(local, parameter, return) now lower identically to the `auto`-inferred form. No
language syntax changes; a genuinely unknown dotted type still errors as before.
