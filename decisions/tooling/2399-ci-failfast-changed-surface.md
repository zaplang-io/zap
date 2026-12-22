---
title: Fail-fast CI — a changed-surface pre-flight that gates the expensive matrix
status: Accepted
issue: 2399
pr:
date: 2026-12-10
domain: tooling
supersedes:
superseded-by:
---

# Fail-fast CI — a changed-surface pre-flight that gates the expensive matrix

**Status:** Accepted

> **Amended by [2564](2564-merge-queue-speedup.md):** the pre-flight no longer
> runs on `merge_group` (every queued PR already passed it on `pull_request`).
> It still runs on `pull_request` and gates the heavy legs on `push` to `main`.

## Context

CI failures cluster in the code a PR actually changes and rarely in unrelated
parts of the tree. Yet the expensive half of the matrix in
`.github/workflows/ci.yml` — `full` (gc-immix + gc-boehm), `arm64`, `ffi-asan`
and the four `windows-*` jobs — spins up on every `merge_group` candidate
regardless, each leg carrying an LLVM-18 container (or a native Windows runner +
MSYS2 toolchain) before it runs a single changed test. A typo in a `tests/golden`
fixture, or a lowering bug in `crates/ir`, costs the *whole* matrix to discover.

This is exactly the pain the inverse of which bit us with the intermittent
Windows PocketFFT unwind flake (#2383): an unrelated test wedging the entire
merge queue for every PR. We cannot make every leg immune to its own flakes here,
but we *can* stop paying for the whole matrix just to learn that the PR's own
changed surface is broken.

The workflow already has the pieces this builds on:

- a `changes` job that does git-based change detection (merge-base diff per
  event) and fail-safes to "run everything" on any ambiguity (#1088);
- an always-on, no-LLVM `host` leg that runs the full front-end `cargo test` +
  `zap fmt --check` on a bare runner;
- the fast-PR / full-queue split, so the heavy legs already only run on
  `merge_group` / `push`.

What was missing was an early, cheap gate keyed on the *changed surface*.

## Decision

Add a **changed-surface pre-flight** job (`preflight`) on the no-LLVM `host`
runner, and **gate the expensive legs on it**.

1. **Change detection by git, not mtime.** A fresh CI checkout stamps every file
   with the checkout time, so mtime is uniform and useless. `scripts/ci-preflight.sh`
   resolves the changed set from the merge-base diff, per event, mirroring the
   `changes` job:
   - `pull_request`  → `git diff --name-only <pr base sha> HEAD`
   - `merge_group`   → `git diff --name-only <merge_group base sha> HEAD`
   - `push`          → `git diff --name-only <before> HEAD` (zero / unfetched
     before-SHA → `HEAD~1`, else fall back to full).

2. **Map changed files → host-safe tests, run only those, first.** The classifier
   in `scripts/ci-preflight.sh` buckets each changed path:
   - a changed **default-member crate** (`crates/<x>` → package `zapc_<x>`, driver
     → `zapc`) → a targeted `cargo test -p <pkg>`;
   - a changed **`.zap` fixture** in the single-file corpora (`tests/golden`,
     `tests/diff`, `tests/conformance`, `tests/gc-stress`, `tests/race`) →
     `zap fmt --check` + `zap ir` (lowering only — no codegen, no execution),
     ordered by diff membership. Negative/diagnostic fixtures (a `.stderr`
     sibling) are fmt-checked only, since they are *expected* to fail lowering.
   - `docs/GRAMMAR.ebnf` is load-bearing (the grammar corpus lints it) → the
     parser + driver packages.

3. **Gate the expensive legs on the pre-flight.** `full` / `arm64` / `ffi-asan` /
   `windows-*` now `needs: [changes, preflight]`. In the merge queue they only
   spin up once the pre-flight is green. `ci-gate` and `merge-queue-report` gain
   `preflight` as a dependency — required, because a *failed* pre-flight skips the
   matrix and a skipped required job counts as green, so the gate must watch the
   pre-flight directly.

## Hard invariants

- **Coverage is never reduced.** This is a reorder + an early gate only. The
  `host` job still runs the complete no-LLVM suite, and the gated matrix still
  runs every test it runs today, *after* the pre-flight passes.
- **Fail safe, always.** `scripts/ci-preflight.sh` falls back to the full
  host-safe suite (`cargo test` + `zap fmt --check tests/...`) on anything it does
  not recognise — an unknown crate, a workspace manifest / toolchain / CI /
  scripts change, an empty-but-unexpected set, or any failure to resolve the diff.
  A bug in the script can therefore only ever run **more** than necessary; it can
  never silently skip a test or wedge the pipeline. The classifier is the one real
  risk surface and is unit-tested offline in `scripts/tests/ci-preflight.test.sh`
  (34 cases: every mapping rule and every fail-safe).
- **codegen + runtime C are matrix-only.** `crates/codegen` needs LLVM and the
  runtime `*.c`/`*.inc.c` build only on the Windows / container legs, so a change
  there is recorded as "matrix-only" and left to the gated legs — the pre-flight
  does **not** fail on it (it cannot test it on a bare host), and it does **not**
  fall back to full for it either (the matrix will run it anyway).

## Tradeoffs considered

- **Gate on the pre-flight only, vs also on the full `host` suite.** We gate the
  matrix on the *cheap* pre-flight only (maintainer decision). The `host` full
  suite runs in parallel for complete signal; a failure that lives *outside* the
  changed surface (rare, per the clustering observation) lets the matrix run that
  one time, which we accept in exchange for the shortest happy-path latency and
  the biggest minute saving. Gating additionally on the full host suite would
  catch more before the matrix but add the host-suite latency to every merge.
- **Hard fail-fast everywhere, vs a gate.** We deliberately do **not** flip the
  cross-collector `gc-immix`/`gc-boehm` matrix of `full`/`arm64` to
  `fail-fast: true` (maintainer decision): both-collector signal is load-bearing
  and set deliberately. Aborting a sibling leg on first failure trades a few
  minutes for more re-run round-trips and a lost collector signal; the pre-flight
  gate is where the real saving is, so `cargo test`'s own per-leg fail-fast is the
  only fail-fast we rely on.
- **Self-contained script vs reusing the `changes` job's diff.** The pre-flight
  recomputes the diff itself rather than consuming the `changes` job's output.
  This keeps the two fully isolated: a bug in the pre-flight's resolution fails
  safe to "run full" and cannot perturb the existing `changes`-based skip logic.
  The resolution logic mirrors `changes`; a future cleanup could unify them, but
  the duplication is harmless here because any drift only ever makes the
  pre-flight run *more*.

## Measured / estimated effect

- **Pre-flight time:** dominated by the one-time workspace/`zap`-binary build
  (shared with `host`'s warm cache); the targeted `cargo test -p` + `zap ir`/`zap
  fmt` over a handful of changed files is seconds. ~1-2 min for a typical PR on a
  warm cache.
- **What the gate saves:** on a merge-queue candidate whose changed surface is
  broken, the pre-flight reds in ~1-2 min of ubuntu time and the entire heavy
  matrix — the LLVM-18 `full` × 2 collectors, the `arm64` container × 2, the ASan
  rebuild, and the four native-Windows / MSYS2 jobs — never starts. That is the
  bulk of a merge-queue run's minutes avoided for the common failure mode, at the
  cost of one cheap ubuntu job added to each PR (run concurrently with `host`, so
  no added PR latency).
