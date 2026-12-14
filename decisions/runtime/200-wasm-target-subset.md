---
title: WASM target — v1 target triple, subset, and GC model (B1)
status: Proposed
issue: 200
pr:
date: 2026-12-09
domain: runtime
supersedes:
superseded-by:
---

# WASM target — v1 target triple, subset, and GC model (B1)

**Status:** Proposed. **B2 (#201) and B3 (#202) are BLOCKED on #714 (Immix++)** —
see §Sequencing. B1 (#200) itself is done and merged.

> **Sequencing (decided 2026-12-09).** The WASM GC port (B2) and runtime subset
> (B3) are blocked on the Immix++ epic #714 (concurrent + generational Immix).
> B2's main runtime work is **single-threading the collector** (`#ifdef`-ing out
> the `pthread`/atomics/STW handshake), and #714 **restructures exactly that
> concurrency/threading machinery** (SATB + dirty-line barriers #716, concurrent
> marking #717, sticky-generational #718). Porting the current collector to wasm
> first would mean ad-hoc single-threading surgery on the most delicate code in
> the tree that #714 then supersedes, plus merge churn. #714 preserves the
> shadow-stack roots, block/line layout, `aligned_alloc` supply, and
> opportunistic evacuation the wasm port relies on, so waiting loses nothing
> structurally; the clean foundation is #714's (or a deliberate)
> **single-threaded-STW config seam**, on top of which the wasm port is "select
> that config + a wasm `aligned_alloc` arm." The collector-*independent* triple/
> codegen/link plumbing (overlapping C1 #203) is not blocked, but on its own it
> emits only a non-runnable wasm object, so there is no urgency to land it ahead
> of #714 either. WASM is non-launch-blocking (design/0016) and not runnable in
> CI yet, so the block costs little.

Part of platform epic #158, Area B. Feasibility RFC:
[Discussion #2368](https://github.com/zaplang-io/zap/discussions/2368). Normative
survey: [`design/0016-platform-1.0.md`](../../design/0016-platform-1.0.md),
Area B.

## Decision

1. **v1 target = `wasm32-wasi`** (WASI preview 1). It supplies a stable syscall
   ABI for exactly what `zaprt` needs (stdout via `fd_write`, clocks via
   `clock_time_get`, CSPRNG via `random_get`, fs via `path_open`/`fd_*`, args/env
   via `args_get`/`environ_get`, exit via `proc_exit`), runs under `wasmtime` /
   Node's `node:wasi`, and runs in a browser via a WASI shim — so one target
   serves both the CLI/playground and the browser. `wasm32-unknown-unknown` is
   deferred (no system interface; browser-only; strictly more work).

2. **v1 is single-threaded.** No coroutines/`spawn`, channels, `select`,
   concurrent `scope`, `threading`, sockets/`net`/http, async I/O/netpoller,
   subprocess, CPython interop, or native FFI/`dlopen`. These **trap with a
   clear "not supported on wasm v1" error** (compile-time diagnostic where
   statically detectable; never a silent miscompile). Signals, preemption,
   fault handlers, the M:N scheduler/monitor thread, and `--race` are compiled
   out / N/A. The full ✅/🚫/⛔️ matrix is §5 of the RFC. **Coroutines are
   trapped in v1 but are a committed goal, not abandoned:** v1 ships the
   collector port with coroutine entry points trapping; proper coroutines
   (compiler/runtime stack machinery via the A1-style wasm context-switch seam —
   Asyncify or the stack-switching proposal) land as the next milestone on top
   of the already-shipped shadow-stack collector. Synchronous fork-only `spawn`
   is explicitly **not** the plan (it would silently change concurrency
   semantics); the goal is real coroutines.

3. **GC model — ⚠️ PROPOSED, NEEDS MAINTAINER SIGN-OFF. Direction (updated after
   reading the collector): port Zap's existing precise shadow-stack Immix to
   wasm; do NOT ship bump-and-leak.** Boehm genuinely does not port (its
   conservative scan needs the native C stack, which is engine-private on wasm).
   But Zap's precise moving Immix does **not** scan the native stack: it finds
   roots precisely via a **per-coroutine shadow-stack chain** — codegen emits a
   `ZapShadowFrame` in every function holding live GC pointers and the collector
   walks the `prev` chain from each coroutine's saved `shadow_head`
   (`runtime/gc.inc.c:653–663`, `:1473`) — and it obtains heap blocks via
   `posix_memalign`/`_aligned_malloc` through the existing `zap_os_aligned_alloc`
   platform seam, with **no mmap** (`:40–62`). On wasm, address-taken locals (the
   `ZapShadowFrame`s) land in LLVM's linear-memory shadow stack automatically, and
   `aligned_alloc` is backed by wasi-libc malloc over linear memory + `memory.grow`
   — so the collector's root model and block supply port essentially unchanged.
   The real v1 porting work is (a) **single-threading** the collector (the
   STW handshake, `pthread` mutexes, and atomics collapse to a trivial inline
   collect-at-safepoint with one mutator and no `wasi-threads` in v1), and (b) the
   A1-style **wasm context-switch seam** for coroutines (Asyncify or the wasm
   stack-switching proposal) — the same thin seam Windows already re-implemented
   for its fibers. Bump-and-leak is **rejected**: it never reclaims (fatal for the
   long-running coroutine/server programs that are the point of coroutines) and
   gives none of the root infrastructure coroutines need. This remains an
   irreversible collector-model choice recorded Proposed until the maintainer
   confirms the "port the existing shadow-stack Immix, single-threaded for v1"
   direction.

4. **Exceptions (sub-decision, also Proposed).** Target the wasm EH proposal
   (`-fwasm-exceptions`, engine-gated) for `try`/`except`/`raise` and the
   catchable-fault surfaces (#1489, #1566); fall back to `raise` trapping if EH
   is unavailable. No Itanium `__cxa_*` personality / `-lstdc++` on wasm.

## Rationale

- **WASI over unknown-unknown:** WASI preview 1 turns the v1 runtime shims into
  thin adapters over a stable, polyfillable ABI instead of a bespoke import
  table we would have to define and version, and it reaches CLI, `wasmtime`, and
  browser from a single artifact. `wasm32-unknown-unknown` gives no I/O at all
  without hand-written embedder glue and is browser-only — more effort, less
  reach; kept on the shelf for a future zero-import embedding only.
- **Single-threaded by construction:** a stock wasm sandbox has no `ucontext`,
  pthreads, `epoll`, signals, or sockets, so the entire concurrency/signals/
  netpoller substrate is physically unavailable for v1. Trapping (loudly) rather
  than silently degrading preserves correctness and sets honest expectations.
- **Port the existing shadow-stack Immix, not bump-and-leak:** the RFC's first
  draft recommended bump-and-leak on the premise that "precise Immix assumes a
  native stack." Reading `runtime/gc.inc.c` showed that premise is false for Zap:
  the collector is already precise *and* shadow-stack-based *and* malloc-backed,
  i.e. already in the shape wasm needs. Porting it reuses Zap's entire root
  machinery (no new root-spill codegen to invent — codegen already emits the
  shadow frames for the native precise build), gives real reclamation, and
  produces exactly the root infrastructure coroutines require. Bump-and-leak
  would discard reclamation (unusable for long-running coroutine/server programs)
  and build toward nothing. Since the user has chosen proper coroutines
  (compiler/runtime stack machinery) as the goal, the shadow-stack collector is
  not a deferred luxury — it is the prerequisite, so v1 pays for the port up
  front. LLVM `gc.statepoint` is not needed (Zap never used it; the shadow stack
  is its root model).

## Consequences

- **Gates B2 (#201) and B3 (#202).** B2 threads a `wasm32-*` triple through
  codegen additively (overlapping C1 #203's explicit `--target`/`TargetMachine`
  plumbing — WASM is inherently a cross-compile) and ports the precise
  shadow-stack Immix behind the triple: back `zap_os_aligned_alloc` with the
  wasm `aligned_alloc` arm, `#ifdef` the `pthread`/atomics/STW-handshake machinery
  down to single-threaded inline collection, keep evacuation (it is already
  precise). All of this is triple-/`cfg`-gated so every native target stays
  byte-for-byte unaffected. B3 is the single-threaded `zaprt` subset with the
  WASI shims; coroutine entry points trap in v1, with the A1-style wasm
  context-switch seam (real coroutines) as the next milestone on top of the
  shipped collector.
- **ABI:** wasm32 is ILP32 (32-bit pointers); codegen already drives layout from
  `TargetData`, so the layout flows through once the triple is threaded in.
  Audit `zaprt.c` for 64-bit-pointer assumptions and the Unix `Signal`
  discriminants.
- **Decimal runtime:** the vendored libmpdec header and runtime adapter select
  the native 64-bit backend. The `wasm32-wasi` runtime subset (#202) needs a
  matching 32-bit libmpdec configuration and Decimal contract tests for the
  exponent range, underflow, and formatting.
- **Verification debt (flagged):** there is no WASM CI leg and no local
  `wasm-ld`/`wasmtime` in the current environment; standing up the toolchain and
  a `wasm32-wasi`-compile-and-run CI job is part of B2/B3, scaffolded
  failing-first. Until then, wasm execution is not end-to-end verified.
- **Blocked on #714 (Immix++) — see §Sequencing.** B2's collector port and B3 do
  not start until #714's barrier/generational core (or at least a deliberate
  single-threaded-STW config seam) exists, so the wasm port rides that seam
  rather than inventing ad-hoc single-threading the epic will supersede. The GC
  direction itself (port the shadow-stack Immix, not bump-and-leak) is signed
  off; the sequencing is the open item. The port stays additive and triple-gated:
  it does not touch the native collector, scheduler, or codegen path.
- **Coroutines are a committed goal.** The collector choice is driven by it: the
  shadow-stack Immix is the GC that makes suspended-coroutine roots scannable in
  linear memory, so real coroutines (via the wasm context-switch seam) are an
  incremental addition on top of it rather than a GC rewrite.

<!-- Related: design/0016 Area B; #714 Immix++ (blocks B2/B3 — see §Sequencing);
C1 #203 (target triples); #1489 null-deref, #1566 catchable errors (exception
surface); ticket #48 (TargetData-driven layout). -->
