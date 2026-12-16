---
title: Lowering never reinterprets a value's representation
status: Accepted
issue: 2467
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# Lowering never reinterprets a value's representation

**Status:** Accepted

## Decision

A value is never stored into, or passed as, a slot of a different machine
representation without a real conversion. Lowering enforces this in three
layers:

1. **Typed coercion sites.** Bindings, arguments, returns, fields and
   collection elements reject a *representation change* with a located
   ZAP4001 / ZAP4021 / ZAP4022 that names both types in source spelling
   (`Box[int64]`, `concurrent.Future[str]`). A representation change is:
   - a scalar (an integer, float, bool or tier-1 enum tag) into a pointer slot
     (`str`, a struct, a collection), or the reverse;
   - one instance of a generic struct into a slot for another instance
     (`Box[int64]` into `Box[str]`).

   The FFI `cptr` boundary is exempt.
2. **Generic-instance results.** A field read of a generic struct instance is
   checked like a specialized method result (#1753). A `Box[str]` field read
   into a `list[int64]` slot is rejected even though both sides are pointers.
3. **Backstop.** `coerce`, which is infallible, records any pass-through that
   changes the representation, including a float read as an integer. The
   enclosing statement reports it as a located ZAP4001.

In addition, a bare generic constructor takes its type arguments from the
annotation it flows into. `Box[float64] c = Box(1)` builds a `Box[float64]`,
exactly like `Box[float64](1)`, instead of a `Box[int64]` (from the literal's
default type) stored into the `Box[float64]` slot.

## Rationale

Sema types `Box[int64]` as the erased `Box`, so a generic struct's method
results and fields reach lowering untyped. Before #2467 lowering's `coerce`
passed any such value through unchanged. `str s = b.get()` stored an `i64`
into a `str` slot, and `concurrent.Future[str] f = ex.submit(lambda: 7)` stored
a `Future[int64]`. Both were silent miscompiles that read an integer as a
pointer at run time.

Lowering sees exact, monomorphized representations, so it is the one place
that can close the hole completely, whatever sema could or could not see.
Making `coerce` itself report also covers sites that do not go through a typed
coercion, such as the arms of a conditional expression.

Rejected alternatives:

- Making every `Ptr` → specific-pointer coercion strict. Collection elements
  read back as a uniform reference word legitimately re-attach their type
  (D-0067), so only the generic-instance results above are held to the strict
  rule.
- Fixing only sema. Sema cannot see representations, so a gap in its typing
  would reopen the miscompile.

## Consequences

- This surfaced and fixed latent defects:
  - the `http.Client(source_address=...)` prelude signature
    (`Optional[tuple[str, int64]]`, which resolved to the variadic
    `tuple[str]`; the language gap is #2477);
  - a bare `Atomic(1)` bound to an `Atomic[int32]`;
  - a user function named like a built-in (`len`), which still lowers to the
    built-in call (#2458).
- Sema still types a generic struct instance's methods and fields through the
  erased type parameter. Check-time precision (editor diagnostics, the
  instance type in messages) needs sema to carry generic struct type
  arguments, a separate sema change tracked as #2476 (a sub-issue of #2068). Every
  program that sema would mis-accept is now a located lowering error, never a
  miscompile.
