---
title: None-guard narrows Optional[T] to T (flow typing)
status: Locked
issue: 2175
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# None-guard narrows `Optional[T]` to `T`

**Status:** Locked. Fixes #2175 (part of the None/Optional conformance sweep
#1213 and the parity epic #2171). An `is None` / `is not None` (or `== None` /
`!= None`) guard type-checked and ran, but it only tested the value — it did not
**narrow** the guarded `Optional[T]` to `T`, so any use of the value after the
guard was rejected. The repro

```zap
def main():
    Optional[int64] a = 5
    if a is not None:
        print(a + 1)
```

failed sema with `error[ZAP4012]: cannot add Optional[int64] and int` where
CPython prints `6`.

## Decision

A guard that rules out `None` narrows the guarded name from `Optional[T]` to `T`
for the region in which the guard is known to hold (D-0014 flow typing). The
guard forms recognized are `x is not None` / `x != None` (truthy ⇒ `x: T`) and
`x is None` / `x == None` (falsy ⇒ `x: T`), in either operand order (`None is not
x` too). Narrowing applies at every region where the polarity is statically
known:

- **the guarded branch body** — `if x is not None:` narrows `x` in the body;
- **the `else` of a `None` guard** — `if x is None: … else:` narrows `x` in the
  `else` (reached only when `x` is not None); with `elif` chains every preceding
  condition's false-narrowings hold in the `else`;
- **after a diverging guard (early-return idiom)** — `if x is None: return`
  (or `raise` / `break` / `continue`, or an `if` all of whose arms diverge)
  narrows `x` for the rest of the enclosing block, which is reached only when the
  guard was false;
- **the right operand of a short-circuit `and` / `or`** — in `x is not None and
  <use of x>` the right operand runs only when the left holds, so `x` is narrowed
  while it is checked (and `or` is the dual).

Narrowing is **lexically scoped** to that region: it does not leak past the
branch, and a parameter typed `Optional[T]` narrows exactly like a local.

**Reassignment invalidates the narrowing.** A plain reassignment of a narrowed
name (`x = <expr>`) re-establishes its declared `Optional[T]` type for
subsequent uses — the guard's refinement no longer provably holds, and an
`Optional` value must remain assignable back to the binding. This is
conservative (it un-narrows even when the new value is non-None); flow-narrowing
through an assignment is deliberately out of scope. An augmented assignment
(`x += 1`) reads through the active narrowing and keeps it (it cannot introduce
`None`).

Only the payload-aware `Optional[T]` (the type the checker produces, #1452)
narrows; a payload-less bare `Optional` carries no statically-known `T` and is
left unchanged.

## Mechanism

**sema** (`crates/sema/src/lib.rs`). Narrowing is installed as a scope-shadow:
the guarded region pushes a scope into which the guarded name is re-bound at its
payload type, shadowing the declared `Optional[T]` binding for the extent of the
region (a per-frame `narrowed` marker records that the entry is a refinement, not
a real declaration, so analysis facts are untouched and a reassignment can
distinguish and clear it). Because a `Name` is inferred straight from the scope,
every use site inside the region reads `T` with no per-expression rewrite. The
guard shapes are read off the `is`/`is not`/`==`/`!=` AST and distributed over
`and` / `or`; after-guard narrowing is gated on a conservative
`block_diverges` (only statically obvious terminators).

**lowering** (`crates/ir/src/lower.rs`). sema records the narrowed, non-`Optional`
type for each narrowed occurrence in its span-keyed `TypeMap` (the same table
monomorphization already consumes). A local declared `Optional[T]` is physically
the tagged (or niche) `Optional`, so at a `Name` whose recorded sema type is a
concrete non-`Optional` type while the slot is physically an `Optional`, lowering
unwraps to the payload (`gen_opt_payload`, handling both the tagged `{tag,
payload}` and the niche pointer layouts). No new runtime, no new ZIR `Inst`.

## Consequences

- The None/Optional narrow-then-use gap in #1213 is closed for the guard forms
  above; the value is usable as `T` (arithmetic, methods, indexing, field
  access) with no explicit unwrap or pattern match.
- A guard whose body can fall through does **not** narrow after the `if` (control
  reaches that point whether or not the value was None); only a diverging guard
  body does.
- Narrowing is per-name and conservative: it tracks `x`, not `x.f` or `d[k]`, and
  any reassignment of `x` clears it.
- Covered by the CPython differential fixture
  `tests/diff/optional_none_narrowing.zap` (both Optional layouts across every
  narrowing site) and by sema tests in `crates/sema/src/lib.rs` (`narrow_*`),
  including the regression wall that an un-guarded use is still `ZAP4012` and that
  narrowing neither leaks past the branch nor survives a reassignment.
