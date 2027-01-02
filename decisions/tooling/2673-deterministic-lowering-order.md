---
title: Lowering output is deterministic and in source order; no hash-ordered iteration may reach the emitted module
status: Accepted
issue: 2673
pr:
date: 2027-01-02
domain: tooling
supersedes:
superseded-by:
---

# Lowering output is deterministic and in source order; no hash-ordered iteration may reach the emitted module

**Status:** Accepted

## Decision

**Invariant.** The same source, compiled by the same `zapc`, produces the same
ZIR bytes from `zap ir` on every run. Everything the front end, the
monomorphizer and AST→ZIR lowering emit (module items, `Module.funcs`,
`structs`, `globals`, `interfaces`, instruction order) follows source /
declaration order or on-demand request order, never the iteration order of a
std `HashMap` / `HashSet`.

A hash container may be iterated on that path only when the result cannot
depend on the order: a lookup, a commutative reduction (`any`, `all`, a unique
`find`), inserts into another map, a fixpoint, or a result that is sorted before
use. When emission has to walk a keyed collection, use a `BTreeMap` keyed by a
declaration-ordered id (struct ids are assigned in item order), an ordered
`Vec`, or sort the keys first.

The fix for #2673: `StructCtx.field_checks` (the `@validate` / `@range` field
constraints, D-0101) is a `BTreeMap<u32, _>`, so the generated
`{Struct}____validate__` methods come out in struct declaration order.

## Rationale

`zap ir` byte-identity against `origin/main` over the corpus is how refactors of
lowering are verified (every capability-table PR of epic #2645 used it). One
hash-ordered emit loop made `tests/golden/tail_meta_1.zap` differ in about one
run in four, which forced those PRs to exclude the file by hand and could hide a
real diff. Function order also reaches codegen, so it made builds irreproducible.

- **Source order over alphabetical.** A `BTreeMap<String, _>` or a name sort
  would also be deterministic, but it would put the generated methods in an
  order unrelated to the program. Declaration order matches how every other
  item is emitted and how a reader scans `zap ir`.
- **Sweep, not just the one site.** A corpus-wide run of `zap ir` (992 `.zap`
  files under `tests/` and `crates/`, 8 process runs each, fresh hash keys per
  run) found only this site, and a static audit of every `HashMap` / `HashSet`
  iteration in `crates/ir`, `crates/ir_core`, `crates/mono` and the driver front
  end (module linking, decorator desugar, derive synthesis) found no other
  iteration whose order reaches the emitted module.
- **Not a crate-wide switch to `BTreeMap` / `IndexMap`.** Most hash maps on the
  path are lookup-only; replacing them costs speed and churn for no gain. The
  rule targets iteration that reaches output.

## Consequences

- `crates/ir/tests/ir_determinism_2673.rs` lowers programs with several
  validated structs, generic owners, enums, derives, interfaces and generators
  many times in one process (each lowering builds fresh hash maps with fresh
  keys) and requires identical ZIR plus declaration-ordered validators.
- `crates/driver/tests/ir_determinism_2673.rs` runs the real `zap ir` binary
  repeatedly (front end + mono + lowering, fresh process hash keys each run) on
  `tests/golden/tail_meta_1.zap` and on validator, monomorphization and
  mixed-feature programs.
- A new emit loop over a hash container is a bug even if today's corpus does not
  expose it; reviewers should ask for an ordered container or a sort.
