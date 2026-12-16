---
title: Exceptions are first-class values
status: Accepted
issue: 2070
pr:
date: 2026-12-15
domain: lang
supersedes:
superseded-by:
---

# Exceptions are first-class values

**Status:** Accepted (maintainer choice, option (a) of #2070)

## Decision

`Exception`, every built-in exception class (`ValueError`, `KeyError`,
`OSError`, `statistics.StatisticsError`, `tls.SSLError`, …) and every
`@exception` struct are types. They can be used for variables, struct fields,
parameters, return values, collection and channel elements, `Optional[...]`
payloads and generic type arguments.

- A value of such a type is the runtime exception object itself (type id,
  message, cause, group children, `@exception` payload). It is traced through
  the object's own descriptor, so a stored exception stays alive on both
  collectors and can cross coroutines.
- `ValueError("m")` / `MyErr(...)` in value position builds an exception object
  without raising it. Built-in constructors keep the one-positional-message
  rule.
- `except E as e` binds the caught **object**, typed as `E` (a multi-class
  clause binds `Exception`, a bare `except:` binds `BaseException`, `except* E
  as eg` binds `ExceptionGroup`).
- `raise v` on an exception value raises the **same** object: its type,
  `@exception` fields and cause are unchanged, so the same `except` clauses
  catch it. This also makes the SPEC `retry` shape (`except Exception as e: …
  raise e`) keep the original type. `raise X from v` accepts an exception value
  as the cause.
- A subclass value is usable where its base class is expected (built-in
  hierarchy as in the runtime, user families through `@exception(Parent)`;
  a user exception without a parent is under `Exception`). The reverse needs a
  runtime test: `isinstance(v, Class)` on an exception value checks its
  dynamic class through the runtime hierarchy and is never folded.
- Attributes: `.cause` (the cause's message), `.exceptions` (group members'
  messages), `@exception` payload fields (read and write) and methods, and the
  OS-error (`errno`, `strerror`, `filename`, `filename2`) and TLS-error
  (`verify_code`, `verify_message`, `reason`) metadata on those classes.
- Rendering: `str(e)`, `print(e)` and f-strings give the message (Python's
  `str(exc)`); `repr(e)` gives `Class('message')` naming the **dynamic**
  class (amended by #2463, see
  [2462-2463-exception-identity-keys-and-dynamic-repr](2462-2463-exception-identity-keys-and-dynamic-repr.md)).
- Equality between two exception values is identity; `is` is identity; an
  exception value is always truthy.

### Compatibility with message-only handlers

Before this decision a handler binding was the message `str`. To keep that
code working, an exception value stands for its message wherever text is
expected: assignment or argument to a `str`, `+`, `*`, `%`, `in`, ordering and
`==`/`!=` against a non-exception operand, `len(e)`, and `str` methods that
are not exception attributes or `@exception` methods (`e.startswith("x")`).
The checker treats a handler binding loosely, as it did before, so existing
programs type-check unchanged.

## Rationale

`concurrent.futures` (#2072/#2073) must keep a worker's failure and raise it
again from `Future.result()` in another coroutine, and `Future.exception()`
must return it. Option (b) — a narrow capture facility used only by `Future`
— would have left `raise e` losing its type and `exception()` returning only
a message. First-class values solve both and fix `raise e` generally.

Representation: one opaque, field-less reference layout per exception class
(`$exc:<Class>` in the module's struct table, allocated on first use). The
class is a lowering-time property only; codegen sees a GC pointer, so no new
IR type or runtime entry point is needed. Rejected: a new IR `Ty` variant (a
codegen change with no runtime benefit) and reusing the payload struct as the
value (a built-in exception has no payload, and the cause/type id would be
lost on re-raise).

## Consequences

- ~~`repr` of an exception held as a base class names the static class~~ —
  resolved by #2463: `repr` names the dynamic class.
- ~~An exception value is not yet usable as a dict key or set member~~ —
  resolved by #2462: identity hash and identity equality, as in Python.
- Field reads through a base-class `@exception` value use the base's field
  layout positionally, the boundary already documented in
  [1432](1432-exception-fields.md).
