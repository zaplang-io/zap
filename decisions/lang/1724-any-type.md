---
title: A universal `Any` type (a type-erased dynamic-boundary value)
status: Accepted
issue: 1724
pr:
date: 2026-11-29
domain: lang
supersedes:
superseded-by:
---

# A universal `Any` type (a type-erased dynamic-boundary value)

**Status:** Accepted — this ADR records the locked *design* of the `Any` type.
The eight hard questions and their rationale live in Discussion #1723; this
file is the normative decision keyed to the tracking epic #1724. It is a
decision record, not an implementation — the implementation lands across the
epic's sub-issues (#1725–#1732), each adding its own changelog fragment and the
runtime behaviour gated by the LLVM-18 CI job.

## Context

Zap is statically typed: every value's type is known at compile time, and it
already has generics (type parameters + constraints) and first-class function
values. What it lacks is a value that carries its type *at run time* — needed at
the genuine dynamic boundary: decoding data of unknown shape, serde, Python/FFI
interop, and the deferred runtime-dynamic half of the introspection builtins
(#1383 — runtime-name `getattr`/`setattr`/`hasattr`, `vars`, a runtime `type(x)`
object).

Zap already has one type-erased runtime value: the interface `{data, itable}`
fat pointer (D-0016). And the precise, *moving* Immix collector already stamps a
`const ZapTypeDesc*` into every heap object's header and traces/relocates
children through it (`crates/codegen/src/zaprt.c` `ZapTypeDesc`; `gc.inc.c`
`zap_trace_children`). So the descriptor substrate an `Any` needs already exists
for anything heap-shaped — the moving-GC story is not the hard part.

The hard part is *policy*: an unconstrained universal type is how Go's
pre-generics `interface{}` spread into every container and every "generic"
helper. Zap gets to introduce `Any` into a language that *already has generics*,
so it adopts the endpoint of Go's journey — `Any` is the dynamic-boundary escape
hatch, never the default.

## Decision

`Any` is a two-word value `{ const ZapTypeDesc* desc, void* data }` — the
interface fat pointer with the `itable` slot repurposed as a **type
descriptor**. The eight locked points:

1. **`Any` is added now.** serde-dynamic and #1383 both already demand it, and
   the GC cost is low given the existing per-object descriptor.

2. **Representation: tagged-inline for word-size scalars.** A scalar whose
   payload fits in `data`'s word (`bool`, `char`, `int8/16/32/64`,
   `float32/64`) is stored **inline** in `data` with no allocation; every other
   (heap-shaped) payload keeps a heap pointer in `data`. The descriptor tells
   the GC tracer and the unbox path which of the two a given `Any` slot is.
   `None` is representable via a none-descriptor, so `Any` spans "no value" and
   `Optional[Any]` is redundant (rejected/linted).

3. **Admissibility: lint-gated.** `Any` is an ordinary type, but a default-on
   lint (`ZAP5141`, a non-fatal warning) fires where a type parameter would serve
   — a **function parameter** type, a **function return** type, or a **struct
   field**, whether the `Any` is bare or nested as a container element
   (`list[Any]`, `dict[str, Any]`) — unless the declaration opts out with the
   no-argument **`@dynamic`** marker (on a `fn`, silencing the whole signature;
   on a single parameter; on a struct field; or on a `struct`, silencing all its
   fields). Local and module-global variable annotations and the boxing
   expressions (`Any(x)`, `x as Any`) are deliberately not linted — the nudge
   targets the reusable API/record surface, where erasure propagates. The warning
   is suppressible per-site with `# noqa` / `# noqa: ZAP5141` and promotable to a
   fatal error with `--warnings-as-errors`. Generics remain the advertised
   default. This mirrors the existing `@shareable` / `@scoped` contagion lints:
   teeth without a hard wall (#1729).

4. **No implicit widening.** `T` → `Any` requires an explicit box (`Any(x)` or
   `x as Any`), so every point where a static type is erased is visible in the
   source.

5. **Unbox failure raises a new `TypeError`.** The checked assertion `x as T`
   yields the unboxed `T` on a descriptor match and raises `TypeError` on a
   mismatch, carrying the actual and expected type names. `TypeError` is a new
   catchable exception, **`⊂ Exception`** (flat, like `NullReferenceError`), in
   the #1566 catchable-error family. It is distinct from `AttributeError`
   (a missing-field failure, #1383/#1731), matching Python where `TypeError`
   and `ValueError` are siblings.

6. **`type(x)` is promoted to a first-class `Type` handle.** The `str` spelling
   that the static-only world settled for (#1383) becomes a lightweight handle
   backed by the descriptor: `name`, descriptor identity/equality, and usability
   as the second operand of `isinstance`.

7. **The shared `ZapTypeDesc` is widened** with a stable `type_id` (a name-hash,
   mirroring custom exception type-ids) and a human `name`. These are per-type
   static costs carried on the descriptor itself (not a side table). The struct
   is shared by both GC builds (Boehm + precise Immix) and by codegen's emitted
   descriptors, so both paths must compile and agree. Within a whole-program AOT
   binary, pointer identity of `desc` *is* type identity (so unbox is a single
   pointer compare, like the itable compare interfaces do today); `type_id` is
   reserved for a future separate-compilation / dynamic-loading need.

8. **Keyword spelling is `Any`** (capitalized), reading as "the universal type"
   and flagging a dynamic boundary at a glance.

### Surface (illustrative)

```zap
Any a = Any(42)               # inline scalar, no allocation
Any b = Any("hello")          # heap-shaped: data is a heap pointer
Any n = Any(None)             # none-descriptor

if isinstance(x, Circle):     # runtime desc-compare for an Any receiver
    Circle c = x as Circle    # known-safe
Circle d = x as Circle        # raises TypeError on mismatch (catchable)

dict[str, Any] obj = {"n": Any(1), "label": Any("x")}   # Any as a value

Type t = type(x)              # first-class handle
str nm = t.name
```

## Rationale

- **Reuse the fat pointer and the GC descriptor.** `Any` is the degenerate
  interface — zero methods — so the `{data, itable}` machinery (synthetic
  `fat_sid` struct, collection boxing, field-inline layout) is reused with
  minimal new codegen, and the moving collector already traces/relocates a
  boxed payload by its header descriptor. The descriptor the header already
  carries *is* the type descriptor `Any` records.
- **Generics first, `Any` as the escape hatch.** `Any` erases and costs a box +
  a runtime check on the way out; `[T]` monomorphizes with zero runtime type
  cost. Having generics from day one lets the lint push every expressible case
  back onto type parameters and keep `Any` confined to genuinely
  runtime-open boundaries.
- **Tagged-inline over always-heap-box.** The common `list[Any]`-of-scalars
  case should not pay an allocation per element. The cost is that the tracer's
  fast path must consult the descriptor for an `Any` slot rather than assuming a
  traced word is always a heap pointer — an accepted, bounded complication of
  the precise collector.
- **Widen the descriptor rather than a side table.** Keeping `type_id` + `name`
  on `ZapTypeDesc` keeps one source of truth for a type's runtime identity and
  avoids a second keyed structure on the lookup path, at a per-type (not
  per-value) static cost; the trade-off against the collector's cache footprint
  was weighed and accepted.
- **`TypeError ⊂ Exception`, not under `ValueError`.** Mirrors Python's
  hierarchy (siblings), and keeps the type-mismatch failure distinct from the
  missing-attribute failure (`AttributeError`) the dynamic-name accessors raise.

## Consequences

- `Any` subsumes nothing of the existing narrow runtime-reflect registry
  (`reflect_has`/`_names`/`_params`/`_sig`, D-0036/D-0089) — that is per-*type*
  annotation metadata; `Any` is per-*value* type carriage. They are orthogonal
  and complementary.
- `Any` unblocks the deferred #1383 runtime-dynamic forms: runtime `type(x)`
  (#1730), runtime-name `getattr`/`setattr`/`hasattr` returning/accepting `Any`
  with `AttributeError` on a miss (#1731), and `vars(obj) -> dict[str, Any]`
  (#1732). Those accessors require a per-type runtime field table emitted only
  for opted-in types (`@reflect`), to stay pay-only-where-used.
- The compile-time reflection subsystem (`reflect.type_info(T)`, #1257) is the
  compile-time dual of `Any` and is unchanged: `type_info(T)` reflects a *type*
  at compile time (driving `@derive`/serde codegen); `Any` carries a *value's*
  type at run time. No implicit coercion between a comptime `TypeInfo` and a
  runtime descriptor in v1.
- **Out of v1** (follow-ups tracked on epic #1724): `match x { T v => … }`
  type-switch over `Any`; and cross-compilation-unit / dynamic-loading identity
  via `type_id`.
- **Explicitly rejected**: `Any` as a general-purpose type or default container
  element (the lint discourages it); implicit upcast to `Any`; `eval`/`exec`
  (runtime execution of code from a string — a separate VM-shaped discussion,
  #1389); and `Any` as a hashable/ordered collection **key** (`set[Any]`,
  `dict[Any, _]`, …). The key rejection — originally deferred here as a
  follow-up (#2159) — is now a settled decision: descriptor-identity key
  equality contradicts the locked cross-type-equality rule
  (`decisions/lang/2179-cross-type-equality.md`: `1 == 1.0` is `True` while
  `int`/`float` have distinct descriptors), and an `Any`-restricted-to-hashable
  key does not compose to user-defined containers. The composable vehicle for a
  heterogeneous hashed key is the `Hashable` interface (`[K: Hashable]`), not
  `Any`. See `decisions/lang/2159-any-not-a-hashable-key.md`.

<!-- Related: design Discussion #1723; tracking epic #1724 (subs #1725–#1732);
introspection builtins #1383; python-builtin parity epic #1387; compile-time
type_info ADR #1257; catchable-error family #1566; D-0016 interface fat pointer;
design/0008-precise-gc.md (ZapTypeDesc). -->
