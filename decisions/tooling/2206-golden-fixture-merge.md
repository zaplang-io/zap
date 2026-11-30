---
title: Merge same-class positive golden fixtures to cut per-fixture CI link/run overhead
status: Accepted
issue: 2206
pr:
date: 2026-11-30
domain: tooling
supersedes:
superseded-by:
---

# Merge same-class positive golden fixtures to cut per-fixture CI link/run overhead

**Status:** Accepted

## Context

`tests/golden/` pairs each `.zap` fixture 1:1 with a `.expected`, and the
end-to-end harness (`crates/driver/tests/golden.rs`) runs every fixture as an
independent **zapc → LLVM codegen → clang-link-against-runtime → spawn → run**
cycle. The prebuilt-runtime-archive lever and the two-pass worker pool
([tooling/1305](1305-widen-e2e-pool-in-ci.md)) are already in place, so the
residual per-fixture *fixed* cost — the linker invocation, the process spawn,
the LLVM module setup — now dominates, and it is paid once per fixture. For a
~10-line fixture body that fixed cost dwarfs the actual test work, and the
corpus has grown past 900 fixtures.

The one remaining lever is **fewer cycles**: concatenate several same-class
*positive* programs into one `.zap` that compiles, links and runs once.

Two hazards make a naive concatenation wrong:

- **One `main` per program; no within-file namespacing.** Zap has no general
  nested functions (the nested `def` is confined to the decorator-`wrap`
  position, GRAMMAR.ebnf) and module scope rejects executable statements, so
  every fixture's code lives in top-level items plus a single `def main`.
  Concatenating two fixtures collides on `main` and on any shared top-level name
  (`Point`, `worker`, `Box`, …).
- **Sensitivity and failure classification.** The suite contains
  timing-sensitive fixtures that must stay in the conservative lane
  ([1305](1305-widen-e2e-pool-in-ci.md)'s `is_sensitive`), and negative
  fixtures (`.exit`/`.stderr`) whose first case to abort or `SIGSEGV` would kill
  every sibling after it in a shared `main`.

## Decision

Adopt a **merged-fixture convention** and migrate the corpus to it in tiers
(sub-issues #2207/#2208/#2209). The harness needs no new run-path code — a
merged fixture is an ordinary `.zap`+`.expected` — only a host-side guard test
that enforces the convention.

1. **One merged `.zap` per class, one `.expected`.** Same-class *positive*
   fixtures are concatenated. Each case prints a banner

   ```
   == case: <original-stem> ==
   ```

   to stdout before its own output, so a golden diff still localizes to the
   exact case (the walled-garden / intent-documentation property is preserved).
   Cases appear in **sorted stem order** for determinism.

2. **Per-case symbol isolation.** A fixture's top-level symbols that collide
   with another fixture in the same merged file (and `main`, always) are renamed
   to a per-case prefix `c<idx>_<name>`, rewriting only identifier *tokens* (the
   compiler's own lexer spans, descending into f-string `{…}` interpolations) so
   string and comment *text* — including each banner — is never touched. The
   generated `main` prints each banner and calls each case's `c<idx>_main()` in
   order. Because the transform is a uniform, scope-preserving rename, each case
   behaves exactly as its original did; `zapc ir` (front-end + lowering, no LLVM)
   type-checks every merged file locally as an equivalence gate.

3. **Sensitivity is preserved, never demoted.** A class is partitioned into an
   ordinary merged file (`<class>.zap`, wide lane) and, when it has two or more
   sensitive members, a `<class>_sensitive.zap` that carries a `.serial` sidecar
   so [1305](1305-widen-e2e-pool-in-ci.md)'s `is_sensitive` keeps it in the
   conservative lane. A sensitive fixture is never merged into an ordinary file.
   `.skip_arch` quarantine is preserved at the merged-file level (union of
   members); a quarantined member is kept separate rather than dragging its
   siblings off an architecture.

4. **What is *not* merged (stays one-per-file).** Negative fixtures
   (`.exit`/`.stderr`); fixtures with an `.env` sidecar (the env applies to the
   whole process, so merging would change siblings' behavior — e.g.
   `ZAP_ACCEL`, `MAXPROCS`, `TZ`); any `.skip_arch` member; fixtures referenced
   by name outside the harness (`include_str!` examples in
   `crates/{ir,sema,syntax,driver}`, or named in docs) — deleting them breaks the
   build; cases whose output embeds a renamed symbol (reflection/`repr`) or that
   emit output during module-init before any banner; fixtures that define a
   top-level type named like a stdlib generic parameter (`T`/`K`/`V`), which
   cannot share a module with the pervasive `Optional`/collection users until
   zaplang-io/zap#2215 is fixed; and the `tests/race/*` corpus (out of scope).

5. **Correctness bar.** For every merged file the concatenated per-case output
   must be **byte-identical** to the sum of the original per-case outputs. Each
   merged `.expected` is recorded from the merged program's real stdout, and a
   one-off checker splits it on the banners and asserts each segment is
   byte-identical (modulo trailing whitespace, as the harness compares) to the
   corresponding original fixture's output before the originals are deleted.

## Rationale

Merging positives collapses the dominant fixed cost without losing coverage or
localization. Renaming by lexer *token* span (never raw text) means a merge can
never silently corrupt a case's output or a banner, and any reference the rename
misses (e.g. an f-string interpolation) surfaces as a local `zapc ir`
name-resolution error rather than a wrong result. Partitioning by sensitivity
rather than adding ordinary cases to a sensitive file keeps the [1305](1305-widen-e2e-pool-in-ci.md)
guarantees intact. Leaving negatives, `.env` and `.skip_arch` fixtures
one-per-file keeps the merge sound where a shared process or shared environment
would change behavior.

### Alternatives considered

- **Multi-file project fixtures (`tests/golden_projects/`).** One build per
  project would also collapse cycles and needs no symbol rename (module scope
  isolates names), but it is a different corpus and a different convention, and
  the decided surface is a single `.zap` per class.
- **Rename only colliding `main` + resolve rare collisions by hand.** Rejected:
  collisions are common (`Point`, `worker`, `Box`, `churn`, free functions `a`/`b`)
  and hand-resolution does not scale to ~900 fixtures.
- **Build the merged `.expected` from the committed `.expected` files alone.**
  Rejected as the source of truth: 28 `.expected` files do not end in a newline
  and the harness only `trim_end`s the whole output, so a case's exact
  trailing-whitespace at a banner boundary is not recoverable from the file —
  the merged program's real stdout is recorded instead, and the checker proves
  equivalence.

## Consequences

- The positive corpus shrinks from hundreds of fixtures to a few dozen merged
  files, cutting link/spawn/LLVM-setup cycles roughly in proportion; the
  before/after golden-job wall-clock is recorded in each tier's PR.
- A merged `.zap` is generated, not hand-edited; its header says so. A case is
  added or changed by regenerating (or editing the case block and re-recording
  the `.expected`), keeping cases in sorted order.
- The guard test `merged_fixtures_follow_convention` (host-side, no LLVM)
  enforces: banners unique and sorted, a merged fixture is positive, and a
  `*_sensitive` merged file carries a `.serial` sidecar (or a name the policy
  already classifies).
- `tests/race/*`, negatives, `.env` and `.skip_arch` fixtures are untouched.

<!-- Related: [tooling/1305](1305-widen-e2e-pool-in-ci.md) (two-pass sensitivity-aware pool). -->
