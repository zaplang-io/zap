---
title: Exception values hash by identity and repr their dynamic class
status: Accepted
issue: 2462, 2463
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# Exception values hash by identity and repr their dynamic class

**Status:** Accepted. Follow-ups #2462 and #2463 of
[2070-first-class-exceptions](2070-first-class-exceptions.md).

## Decision

**Keys (#2462).** An exception value is a `dict` key and a `set` member. It is
hashed and compared by **identity**, as in Python (an exception class defines no
`__eq__` or `__hash__`), which is the rule `==` on two exception values already
follows (#2070).

- One shared synthesized key pair serves every exception class: `$exc$hash`
  returns the runtime's relocation-stable object identity (`zap_object_id`, the
  value `id()` returns, never a raw address, because the collector moves
  objects), and `$exc$eq` compares the two references.
- A subclass value is a key or member of a collection keyed by its base class
  (`ValueError` into `set[Exception]`). It is the same runtime object, so no
  conversion happens.
- `e in <collection>` tests the exception value itself. Only `e in "text"` (a
  string on the right) reads the exception as its message, the #2070
  compatibility rule.

**Repr (#2463).** `repr(e)` names the exception's **dynamic** class:
`Exception e = ValueError("bad")` renders `ValueError('bad')`. This also applies
to the element repr of a `list[Exception]`.

- The runtime has a new accessor, `zap_exception_type_name(exc)`. Built-in
  classes take their name from the runtime's existing type-id table. User
  `@exception` classes are registered once at startup with
  `zap_exception_register_name(id, name)`, emitted in `@__zap_init_globals`
  beside the `@exception(Parent)` family edges (#1278).
- The runtime's other renderers use the registry too, so `logging` with
  `exc_info` names a user `@exception` class instead of `Exception`.
- `str(e)`, `print(e)` and f-strings still render the message.

## Rationale

Identity is Python's semantics, and the only meaningful equality for exception
values, which carry mutable payloads and causes. A structural hash over the
message would make two distinct failures with the same text collide. The object
identity hash already exists for `id()` and is stable under the moving collector.

A runtime name accessor is the smallest change that gives the dynamic class:
the type id is already on the object, and only user classes need a name table.
Two alternatives were rejected:

- Storing a name pointer on every exception object, which costs a word per
  exception.
- A compile-time switch over the known classes, which cannot name a class from
  another module linked after the call site.

## Consequences

- The registration table is written only during single-threaded init and holds
  malloc'd copies of the names, so it holds no GC references.
- `oset[Exception]` is still unsupported. It is part of the general "oset of a
  struct element" gap, not an exception-specific boundary.
