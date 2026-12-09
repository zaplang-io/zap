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

**Status:** Proposed (the GC model in §Decision awaits maintainer sign-off)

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
   out / N/A. The full ✅/🚫/⛔️ matrix is §5 of the RFC.

3. **GC model — ⚠️ PROPOSED, NEEDS MAINTAINER SIGN-OFF.** Neither native
   collector ports: Boehm's conservative stack scan and precise Immix's
   stack-map walk both need to enumerate roots on the native stack, but on wasm
   the value stack and wasm *locals* are engine-private and unaddressable in
   linear memory. Recommended path: **v1 = a bump-and-leak linear-memory
   allocator** (no reclamation — trivially correct, requires zero codegen root
   discipline, leaves native codegen byte-for-byte unaffected), with **v2 = a
   precise shadow-stack collector** (roots spilled to a linear-memory root stack
   at each safepoint/alloc, enabling moving/Immix-style reclamation). This is an
   irreversible collector-model choice on par with the arena/collector PRs that
   required sign-off; it is recorded Proposed until the maintainer confirms
   bump-and-leak is acceptable for v1 (vs requiring a reclaiming collector from
   the start).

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
- **Bump-and-leak for v1:** it is the only option that ships a *working,
  provably-correct* wasm target without inventing codegen root-spill machinery,
  and it keeps the native collectors and codegen untouched (the hard
  constraint). The shadow-stack precise collector is the real long-term answer
  but is the bulk of the work and an irreversible memory-model commitment, so it
  is deferred to a signed-off v2 rather than half-built now. LLVM
  `gc.statepoint` on wasm is too immature to rely on.

## Consequences

- **Gates B2 (#201) and B3 (#202).** B2 threads a `wasm32-*` triple through
  codegen additively (overlapping C1 #203's explicit `--target`/`TargetMachine`
  plumbing — WASM is inherently a cross-compile), implements the signed-off v1
  collector behind the triple, and must keep every native target byte-for-byte
  unaffected. B3 is the single-threaded `zaprt` subset with the WASI shims and
  the concurrency traps.
- **ABI:** wasm32 is ILP32 (32-bit pointers); codegen already drives layout from
  `TargetData`, so the layout flows through once the triple is threaded in.
  Audit `zaprt.c` for 64-bit-pointer assumptions and the Unix `Signal`
  discriminants.
- **Verification debt (flagged):** there is no WASM CI leg and no local
  `wasm-ld`/`wasmtime` in the current environment; standing up the toolchain and
  a `wasm32-wasi`-compile-and-run CI job is part of B2/B3, scaffolded
  failing-first. Until then, wasm execution is not end-to-end verified.
- **Held pending sign-off:** B2's collector implementation and B3 do not land
  until the §Decision GC model is confirmed. The decision does not touch any
  native collector, scheduler, or codegen path.

<!-- Related: design/0016 Area B; C1 #203 (target triples); #1489 null-deref,
#1566 catchable errors (exception surface); ticket #48 (TargetData-driven
layout). -->
