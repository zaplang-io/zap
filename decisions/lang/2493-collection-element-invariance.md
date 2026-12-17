---
title: A built collection's element type is fixed; widening needs a fresh build
status: Accepted
issue: 2493
pr:
date: 2026-12-16
domain: lang
supersedes:
superseded-by:
---

# A built collection's element type is fixed; widening needs a fresh build

**Status:** Accepted.

## Decision

An existing collection value (a variable, a parameter, a call result, a field)
of type `list[T]` / `set[T]` / `oset[T]` / `heap[T]` / `deque[T]` / `tuple[T]`
/ `dict[K, V]` is accepted where a collection of a *different* element type is
expected only when every element is stored the same way in both:

| Element change | Existing collection | Fresh build (display, comprehension, `*spread`) |
|---|---|---|
| same type, `Unknown`, `py` | accepted | accepted |
| `intN` → wider `intM` (same signedness) | accepted (one word) | accepted |
| exception subclass → base class | accepted (same object) | accepted |
| `T` → `Optional[T]` | **ZAP4001** | accepted (`Some` per element) |
| int → `float64` | **ZAP4001** | accepted (converted per element) |
| struct / enum → interface | **ZAP4001** | accepted (boxed per element) |
| primitive → `Hashable` / capability interface | **ZAP4001** | accepted |
| tuple `(int32, int32)` → `(int64, int64)` | **ZAP4001** (different layout) | accepted |

The rejection is a located `ZAP4001` at the expression, naming both element
types and suggesting a new collection (`[x for x in a]`). It applies at every
binding site: annotated and plain assignment, `return`, positional and keyword
arguments, struct construction and field stores, and nested inside a display
(`[a]` where `a: list[int64]` and the element must be `list[Optional[int64]]`).
A dict `**spread` copies stored entries as they are, so it must match too.

A list or set `*spread` is a fresh build: each spread element is converted
(`[*a, None]` into `list[Optional[int64]]`, `[*a, 0.5]` into `list[float64]`,
`[*shapes]` into `list[Shape]`), as a comprehension does.

## Rationale

`coercible` recursed element-wise for collections, which is right for a
display (lowered element by element against the expected type) and wrong for
an object that already exists: lowering only re-typed the pointer, so
`list[Optional[int64]] b = a` read the raw `1` word of `a` as an `Optional`
pointer (a wild read), `list[float64] f = a` read `int64` bits as doubles, and
`list[Shape] s = squares` treated a struct pointer as an interface fat pointer.

Options considered:

- **Convert by copying** at every coercion site. Rejected: the copy silently
  breaks aliasing (`b.append(None)` would not be seen through `a`), which is
  exactly the observable difference Python's typing rules out by making
  `list` invariant (`list[int]` is not a `list[int | None]` for mypy/pyright).
  It also hides an O(n) allocation in an assignment.
- **Reject every element change**, including the display. Rejected: `[None, 1]`
  and `[1, 2]` into `list[float64]` are the common Python spellings and are
  sound because they are built fresh.
- **Reject only representation changes for non-display sources** (chosen). It
  closes the hole without rejecting any program whose meaning was defined, and
  it keeps the representation-preserving widenings (integer widths share one
  word in every collection; an exception subclass is the same object).

## Consequences

- Code that relied on the reinterpretation now fails to compile; there was no
  correct runtime behaviour to preserve.
- The remedy is a comprehension or a spread display; both are now accepted for
  `Optional`, float and interface elements (the spread conversion is new).
- `list.extend` / `+` between collections keep their existing (exact) element
  checks; any future covariant collection API must go through the same rule.
