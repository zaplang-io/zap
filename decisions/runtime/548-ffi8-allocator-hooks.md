---
title: C FFI per-library allocator hooks — accounted system-malloc passthrough
status: Proposed
issue: 548
pr:
date: 2026-12-02
domain: runtime
supersedes:
superseded-by:
---

# C FFI per-library allocator hooks (FFI-8, #548)

**Status:** Proposed

## Decision

FFI-8 implements `docs/design/c-ffi.md` §9 option 1 — per-library allocator hooks,
the **default** allocator strategy — as an **accounted, system-`malloc`-backed
passthrough**, not by routing C allocations through the garbage collector.

- A new runtime target allocator (`crates/codegen/src/zaprt.c`): `zap_ffi_alloc` /
  `zap_ffi_free` / `zap_ffi_realloc` / `zap_ffi_calloc` / `zap_ffi_usable`, each over
  an **accounting context** that tracks outstanding/cumulative bytes + allocation
  count and enforces an optional soft byte limit. Every allocation carries a
  16-byte (`= alignof(max_align_t)` on the x86-64 and aarch64 targets) size header,
  so the returned pointer is `max_align_t`-aligned, `free`/`realloc` keep exact
  accounting, and a library's own `xSize` hook can report the request. Size + header
  and `count * size` are integer-overflow-checked (→ NULL). Counters are plain
  `int64_t` touched only through `__atomic_*` RELAXED; the path never takes the GC
  or scheduler lock.
- A Zap surface: `ffi.allocator() -> Allocator` (a prelude struct) whose `.opaque()`
  token is handed to a C library's own allocator-registration API, with
  `.live_bytes()` / `.total_bytes()` / `.allocations()` / `.set_limit(n)` reading and
  capping the accounting. The context is process-lifetime (chained in a static
  registry, so a leak checker sees it reachable).
- A **two-tier registration convention**, both riding on already-merged FFI-6 and
  FFI-7: **tier 1** — runtime canonical-shape shims (`zap_ffi_c_malloc` /
  `_c_free` / `_c_realloc` / `_c_calloc`) over the default context, declared
  `extern "c"` by a `-sys` author and passed by bare name to a plain-shape hook API
  (FFI-6 extern-name → `cfn` coercion, no trampoline, no GC entry); **tier 2** — for
  a library whose hook ABI differs (SQLite `int` sizes + `xSize`, zlib
  `(opaque, items, size)`, OpenSSL `file`/`line` debug args), a thin vendored C
  adapter (FFI-7 `link: source`) that `#include`s the shipped `zap_ffi_alloc.h`
  (canonical copy `crates/codegen/include/zap_ffi_alloc.h`) and forwards to the
  runtime primitives, carrying the context through the library's own
  `opaque`/`pAppData` channel.

New diagnostics: ZAP5167 (`ffi.allocator` misuse), ZAP5168 (`Allocator.set_limit`
misuse). The C FFI surface stays **Experimental**.

## Rationale

The crux is §9's "route that library's allocations to a pinned/atomic Zap
allocation **or to the C arena**": the arena is option 3 / FFI-11 (#551), which is
**not built**. Three candidate v1 targets were evaluated against the shipped tree:

- **(i) system-`malloc` passthrough with accounting — CHOSEN.** Sound (the platform
  allocator gives `max_align_t` alignment, `free`, and content-preserving `realloc`
  for free), scales (it *is* `malloc`), and — decisively — **safe in the allocator-
  hook calling context**. A hook is called by the C library before `zap_gc_init`,
  possibly while the library holds its own allocator lock, possibly on an async /
  signal path, on arbitrary C threads, at high frequency. A passthrough touches
  neither the collector nor the scheduler, so it is exactly as early/async/
  reentrancy-safe as the `malloc` the library would otherwise have called — zero new
  hazard — while giving the `-sys` layer the single accounting/limit choke point §9
  names.
- **(ii) `zap_gc_alloc_atomic` made non-moving + C-owned lifetime — REJECTED.** Three
  independent tree facts disqualify it: a `zap_desc_atomic` leaf is *moved* by the
  evacuator (`runtime/gc.inc.c`), and the only non-moving mechanism, the FFI-4 pin
  table, is a fixed 1024-slot O(n) linear scan that cannot absorb a real library's
  allocation churn; the atomic-leaf `{len; data[]}` payload is 8-byte aligned, below
  C's `max_align_t`; and routing a hook into the collector hits Appendix-A hazards 5
  (early/async `malloc` needs async-signal-safety `GC_malloc` lacks) and 6 (a
  collection fired mid-C-call under a non-GC lock risks deadlock). Each alone is
  fatal; together they *are* the FFI-11 segregated-arena work.
- **(iii) route into the precise moving heap — OUT OF SCOPE (unsound).** C memory has
  no layout descriptor; it cannot be precisely traced or moved (Appendix A.1).

A user Zap `def` as an allocator-hook body is likewise rejected: a `cfn` whose body
is a Zap `def` runs through the FFI-6 reverse boundary (`zap_ffi_cb_enter` → becomes
a GC mutator, may allocate, may park for a collection) — exactly the forbidden hook
context above. Allocator hooks are therefore always C leaves (tier-1 runtime shim or
tier-2 vendored adapter).

## Consequences

- v1 delivers the full §9.1 *default allocator strategy* value — per-library,
  opt-in, no global symbol interposition, static-link-safe, with a Zap-owned
  accounted and limitable sink — on merged FFI-6 (#546) + FFI-7 (#547) only. It does
  **not** depend on FFI-4's atomic/pin runtime or on the unbuilt FFI-11.
- The genuinely-sound "route C memory through the GC" target (a non-moving,
  conservatively-scanned segregated arena) remains **FFI-11 (#551)** — the home of
  the deferred arena-backed allocator target. No separate FFI-8 tracking issue: the
  epic (#539) tracks this follow-up under #551.
- Over-aligned allocation (> `max_align_t`, e.g. SIMD 32/64-byte) is out of v1 scope
  (the 16-byte header guarantees `max_align_t` only); it is a follow-up.
- Validation: host sema (`crates/sema/tests/ffi_alloc_548.rs`) + IR lowering
  (`crates/ir/tests/ffi_alloc_548.rs`); end-to-end `tests/golden_projects/ffi_alloc_*`
  (SQLite-shape, zlib-shape, soft-limit) on CI under both collectors (ASan lane
  added in FFI-9, #549).

<!-- Related: [runtime/544-ffi4-mem-lifetimes](544-ffi4-mem-lifetimes.md),
     [runtime/546-ffi6-callbacks](546-ffi6-callbacks.md),
     [tooling/547-ffi7-build-sys](../tooling/547-ffi7-build-sys.md). -->
