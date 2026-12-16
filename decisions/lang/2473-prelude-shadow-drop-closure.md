---
title: The prelude shadow-drop closure follows every reference
status: Accepted
issue: 2473
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# The prelude shadow-drop closure follows every reference

**Status:** Accepted. Refines #689 and #2258.

## Decision

When a user type shadows a prelude type, `with_prelude` drops that prelude
type and, to a fixpoint, **every prelude item that references a dropped item**,
whether a type, a free function or a struct or enum method body.

A *reference* is any of these:

- a bare name (`Expr::Name`), which also covers a call or constructor callee and
  a function value;
- a type annotation (`Type::Named`);
- the head of a variant pattern.

An attribute name after a module qualifier (`sync.Condition()`), a field or
keyword name, and string-literal text are not references.

When a stdlib surface is then unavailable because its implementation was
dropped, the checker names the colliding user type:
`concurrent.ThreadPoolExecutor is unavailable: the user type 'FuturesFuture'
shadows a built-in type that 'concurrent.ThreadPoolExecutor' is built on; rename
the user type`. It never names the internal helper the surface desugars to.

## Rationale

Before #2473 the fixpoint grew only through type names, so a prelude function
calling a dropped prelude function survived. It then failed with `ZAP3001:
unknown name '<internal helper>'`. The mention test was a Debug-substring match,
so `sync.Condition()` counted as a reference to a user `struct Condition`. The
structural needles (`Name("X"`, `Named { name: "X", args:`, `path: ["X"`) keep
the cheap Debug scan while matching only real references.

## Consequences

A test shadows every prelude type in turn and asserts that no kept item
references a dropped prelude function, so a future prelude change cannot
reintroduce a dangling helper.
