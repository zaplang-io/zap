---
title: Keep the merge queue under its timeout — no queue pre-flight/host, corpus legs sharded
status: Accepted
issue: 2564
pr:
date: 2026-12-22
domain: tooling
supersedes:
superseded-by:
---

# Keep the merge queue under its timeout — no queue pre-flight/host, corpus legs sharded

**Status:** Accepted. Amends [2399](2399-ci-failfast-changed-surface.md): the
pre-flight no longer runs on `merge_group`.

## Context

The merge queue has a check timeout of about 60 minutes. Its wall time grew from
~43 min (2026-12-17) to 54–61 min (2026-12-22). Run 51031241374 took 61 min and
bounced a green PR (#2547). Measured on merge_group runs 51031241374,
51024343049 and 50987488727:

| Job / step | Time |
|---|---|
| `changed-surface pre-flight` (serial, before every heavy leg) | 9.5 – 15.5 min |
| `host (no LLVM)` (parallel, ~11 runner-min) | 9.7 – 14.4 min |
| `full` Test step, per collector | 34 – 42 min |
| `arm64` Test step, per collector | 32 – 34 min |
| Total wall | 54 – 61 min |

Per test binary, the 42-min `full (gc-boehm)` Test step was golden 1046 s +
conformance 182 s + diff_cpython 31 s (≈ 21 min of end-to-end corpus), and
≈ 21 min of every other test binary (`seam_kwargs` 145 s,
`prelude_shadow_drop_2473` 102 s, `native_handles_2483` 81 s, `zap_cli`, `repl`,
`runtime_cache`, the crate unit tests, …). arm64 has the same shape: ≈ 13 min of
corpus, ≈ 19 min of the rest. Cargo runs test binaries one after another, so the
non-corpus half is a hard floor for any split that leaves it on one runner.

Three things made up the wall time:

1. The pre-flight re-ran in the queue and gated every heavy leg serially. Every
   queued PR already passed it on `pull_request`.
2. `host` re-ran in the queue. `full` already runs `cargo test --workspace` and
   clippy with LLVM, a superset of `host`'s tests.
3. Each collector leg ran the whole Test step on one 4-core runner.

## Decision

1. **No pre-flight on `merge_group`.** It still runs on `pull_request` (fast
   feedback) and on `push` to `main`, where it still gates the heavy legs. The
   heavy legs use
   `!cancelled() && needs.changes.result == 'success' && rust && (merge_group || push) && (preflight == success || (merge_group && preflight == skipped))`.
   They start right after `changes` in the queue, and still need a green
   pre-flight on `push`. `!cancelled()` rather than `always()`, so a cancelled
   run never starts new heavy legs. `CI gate` already treats `skipped` as green
   and `failure`/`cancelled` as red, so its rule is unchanged. It also `needs` the
   new `lint` job.

2. **No `host` on `merge_group`. A small `lint` job runs there instead.** What
   `host` runs and `full` doesn't:

   | `host` step | Covered in the queue by |
   |---|---|
   | `cargo fmt --all --check` | `lint` |
   | `zap fmt --check` over golden/diff/conformance | `lint` |
   | `cargo clippy --all-targets` **without** LLVM (default members, no `codegen` feature, so the `cfg(not(feature = "codegen"))` stubs in driver `lib`/`cli`/`repl`/`playground`/`build_worker`/`mcp`) | `lint` (same command) |
   | `cargo test` (default members, no LLVM) | `full` `unit` runs the same tests with LLVM, except the no-codegen branch of `missing_member_2536.rs` and the no-backend error stubs |

   The one gap: tests whose *behaviour* differs without the `codegen` feature
   (`missing_member_2536.rs`'s no-codegen branch, the "needs codegen" error
   stubs). They are exercised on every PR by `host` and on every push to main.
   A queue-only breakage of them needs a combination of PRs that changes those
   stubs, and post-merge `push` CI would catch it. We accept that. `lint`
   restores from the `host` cache (`save-if: false`) and runs in parallel with
   the heavy legs, off the critical path.

3. **Each `full`/`arm64` collector leg runs as three parallel parts:**
   `part: [unit, corpus-0, corpus-1]`.
   - `unit`: clippy (x86 only) and `cargo test --workspace` with
     `ZAP_GOLDEN_SHARD=none`, so every corpus runner returns immediately.
   - `corpus-k`: `cargo test -p zapc $ZAP_CORPUS_TESTS` (`--test golden --test
     conformance --test diff_cpython`) with `ZAP_GOLDEN_SHARDS=2`,
     `ZAP_GOLDEN_SHARD=k`. The LTO smoke step runs once per collector, on
     `corpus-1`.

   The split lives in the single shared runner, `common::run_e2e_parallel`, so
   it covers every corpus: golden, golden projects, both race passes,
   conformance, and the curated and seeded-random diff corpora. Fixture `i` of
   the **sorted** list belongs to shard `i % N`. That is a partition by
   construction. The list is sorted inside the harness, so directory order can't
   change the split. The random diff corpus uses a fixed seed, so every shard
   generates the same list. Shard sizes differ by at most one. A malformed
   config (half set, `k >= N`, `N = 0`, non-numeric) panics, so a CI typo can't
   silently drop fixtures. With neither variable set, everything runs: local
   behaviour is unchanged.

   Only `unit` saves the per-collector `rust-cache`. It builds every target. A
   corpus part builds a subset and would otherwise race to save a smaller cache
   under the same key.

## Why three parts and not two

The task as first scoped assumed the Test step was ~90% corpus and proposed
`shard: [0, 1]`, with the non-corpus tests riding shard 0. The measurement above
says the corpus is about half. That layout would leave shard 0 at ≈ 21 min of
non-corpus tests + ≈ 10.5 min of corpus ≈ 32 min, a saving of only ~10 min per
leg. Putting the non-corpus tests on their own `unit` part and splitting only the
corpus gives `unit` ≈ 22 min and `corpus-k` ≈ 13 min. A plain two-way split by
binary (`unit` vs the whole corpus) gives about the same wall time today
(≈ 22 vs ≈ 23 min), but every new golden fixture would add straight to the
critical path. The three-part layout leaves ~9 min of corpus headroom, and
adding a third corpus shard is a one-line matrix change.

## Walled garden

- `crates/driver/tests/common/mod.rs` unit tests: parsing (unset, blank,
  `none`, every invalid form), exact partition with no gaps, no overlaps and
  sizes within one, for synthetic lists of length 0–41 × 1–7 shards and for the
  real checked-in `tests/golden`, `tests/golden_projects`, `tests/race`,
  `tests/conformance` and `tests/diff` corpora × 1–4 shards, and independence
  from input order.
- `golden.rs::corpus_test_targets_match_ci`: the set of test targets that call
  `run_e2e_parallel` must equal `ZAP_CORPUS_TESTS` in `ci.yml`. Otherwise a new
  corpus runner would be skipped by `unit` and never run. It also checks that
  each of `full`/`arm64` has exactly one matrix leg per shard index `0..N`, a
  `ZAP_GOLDEN_SHARD: none` unit part, and corpus parts that run
  `$ZAP_CORPUS_TESTS`. It runs without LLVM, so it fails on the PR's `host`
  gate.

## Hidden test-order dependence the split exposed

The first queue run of this change failed `perf.rs::perf_bench_suite` on both
gc-immix `unit` legs (`array_matmul_floor` at 775k macs/s, floor 1M). Its timed
window includes `zapc run`, so a cold compiled-runtime-object cache entry
(`$ZAP_RT_CACHE`, D-0157; keyed per backend gate, so the array program needs its
own entry) adds a multi-second `-O2` runtime compile. On the old single leg,
`golden.rs` (which sorts before `perf.rs`) always warmed every variant first. Now
the bench compiles each program once, untimed, before it starts timing, so it no
longer depends on another test binary having run. The same run also hit the
known, pre-existing boehm hang of `gc_collect_preempt_stress` (#2510) on
aarch64. That one is unrelated to sharding: the fixture runs in the same
conservative lane at the same width as before.

## Expected effect

- Queue wall time: `changes` (~0.3 min) → `unit` (≈ 22 min on x86, ≈ 21 min on
  arm64, counting container + cache + build) → `CI gate`, so **≈ 24 min**, down
  from 54–61. The first real queue run (51054122540) took 21 min from `changes`
  to `CI gate`: x86 `unit` 16.5 min, arm64 `unit` 20 min, corpus parts 4–14.5
  min. The critical path is now the non-corpus `unit` part.
- Runner minutes per queue run are about the same (≈ +10): three parts per
  collector each pay container/cache/build overhead (~2–3 min), while ~25
  runner-min of in-queue `host` + pre-flight disappear.
- Concurrency: up to 12 Linux heavy legs + 5 Windows + ASan + `lint` at once.

## Follow-ups

- The `unit` part is now the floor. The next lever is running its test
  binaries concurrently (e.g. cargo-nextest), or splitting it by package.
- `merge_group` can't be triggered from a PR, so this proves out on the first
  real queued PR. The first queue run should show: no `host`/pre-flight jobs;
  `lint`; `full`/`arm64` each as six legs named `(gc-*, unit|corpus-0|corpus-1)`
  starting right after `changes`; each corpus Test step printing
  `corpus shard Slice { index: k, count: 2 }: running X of Y fixture(s)` with the
  two halves' X summing to Y; a green `CI gate`.
