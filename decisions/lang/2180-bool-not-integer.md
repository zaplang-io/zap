---
title: bool is not an integer — no bool-as-int arithmetic (CPython divergence)
status: Accepted
issue: 2180
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# `bool` is not an integer — `bool` does not participate in arithmetic

**Status:** Accepted

Governing issue I#2180 (surfaced by the Python-compatibility sweep epic I#2171,
and feeding the normative compatibility spec I#1211). Settles the question the
issue's `design-decision` label held open: does Zap follow CPython, where
`bool` is a *subtype* of `int` (so `True + 1 == 2`, `True * 3 == 3`), or does it
keep `bool` a distinct type that is rejected in arithmetic? The decision is to
**keep `bool` distinct** — this is a deliberate, **documented divergence** from
CPython, with **no implementation change**.

## Decision

`bool` is **not** a numeric type and does **not** participate in arithmetic. An
arithmetic operator (`+`, `-`, `*`, `/`, `//`, `%`, `**`, unary `-`/`+`) applied
to a `bool` operand is a **compile error** (`ZAP4012`), exactly as it is today:

```zap
def main():
    print(True + 1)        # error[ZAP4012]: cannot add bool and int
    print(True * 3)        # error[ZAP4012]: cannot multiply bool and int (...)
    print(True ** 2)       # error[ZAP4012]: arithmetic needs numbers, found bool and int
```

CPython, where `bool ⊂ int`, evaluates these to `2`, `3`, and `1`. Zap does not.
To do integer arithmetic with a boolean, convert it explicitly — e.g. the
idiomatic `int64(flag)` cast (`False → 0`, `True → 1`) — so the `int` enters the
expression by the author's intent, not by an implicit subtype relation.

This is a **no-op on behaviour**: `bool` is already excluded from `Ty::is_numeric`
/ `Ty::is_int` (`crates/sema_types/src/lib.rs`), so every arithmetic arm in
`crates/sema/src/lib.rs` already rejects a `bool` operand at type-check time. This
ADR records the choice and makes the divergence explicit in
`docs/PYTHON_DIFFERENCES.md`; no sema or codegen change accompanies it. `bool`
remains valid everywhere it is meant to be — conditions, logical `and`/`or`/`not`,
`==`/`!=`, and as a distinct value type.

## Rationale

- **Type clarity over CPython's historical accident.** CPython made `bool` a
  subclass of `int` for backward compatibility with pre-`bool` code that used
  `0`/`1` as truth values. In a statically typed language that distinction is a
  footgun, not a convenience: `True + True == 2` and `sum_of_flags = a + b` reading
  as arithmetic hide intent and let a boolean silently flow into a numeric
  computation. Keeping `bool` a separate type surfaces that at the call site.
- **Consistent with Zap's value-type discipline.** Zap already treats scalars as
  distinct value types with explicit conversions (D-0023); a `bool`→`int` *implicit*
  widening would be the only subtype-style coercion in the arithmetic lattice and
  would undercut the "no silent numeric coercion" rule the rest of the operator
  table follows.
- **The explicit cast is short and already available.** `int64(flag)` (or any
  fixed-width int cast) expresses "count this boolean as 0/1" unambiguously, so no
  expressiveness is lost — only the implicit path is removed.
- **Already the shipped behaviour.** The rejection has been in place since the
  numeric lattice was defined; this decision ratifies the status quo rather than
  changing it, so there is no migration and no risk.

### Alternatives rejected

- **Match CPython (`bool ⊂ int`, promote `bool` to `int` in arithmetic).**
  Rejected: reintroduces CPython's subtype footgun into a statically typed
  language for no real gain, and would be a behaviour change (new code paths in
  every arithmetic arm) on a surface the project deliberately wants narrow.
- **Accept `bool` only in `+`/`*` (the "count" operators) but not elsewhere.**
  Rejected: a partial rule is more surprising than either consistent choice and
  still relies on an implicit coercion.

## Consequences

- **No behaviour change.** `True + 1` and friends remain `ZAP4012` compile
  errors; existing programs are unaffected. No sema/codegen/runtime code changes.
- Documented as a deliberate divergence in `docs/PYTHON_DIFFERENCES.md`
  (Part A — intentionally left out), with the `True + 1` example and the Zap
  error, and feeding the normative compatibility spec I#1211.
- The error message is left **as-is** (`cannot add bool and int`, etc.); a
  dedicated "cast the bool with `int64(...)`" hint was considered under I#2180 but
  not adopted here, to keep this a pure documentation change. It can be revisited
  as a separate diagnostics-quality issue if desired.
- `DECISIONS.md` and `CHANGELOG.md` are frozen; this ADR is the going-forward
  record. No `changelog.d/` fragment: the public surface (rejection) does not
  change, so per `changelog.d/README.md` ("only surface-changing PRs need a
  fragment") a documentation-only ratification adds none.

<!-- Related: epic I#2171 (Python-parity sweep); spec I#1211 (compatibility spec);
scalar value-type conversions, D-0023. -->
