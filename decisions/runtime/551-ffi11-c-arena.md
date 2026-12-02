---
title: C FFI experimental arena-backed C allocator (segregated C arena)
status: Proposed
issue: 551
pr:
date: 2026-12-02
domain: runtime
supersedes:
superseded-by:
---

# C FFI experimental segregated C arena (FFI-11, #551)

**Status:** Proposed

## Decision

FFI-11 implements `docs/design/c-ffi.md` §9 option 3 + Appendix A — the
**experimental segregated C arena**, the only sound form of "route C memory
through the GC" under a precise collector — as a **thin arena-backed C allocator
context layered over the already-shipped #553 (D-0158) scope-bound arena**, gated
and for trusted leaf libraries. It realizes the one target FFI-8 (#548) explicitly
deferred to FFI-11: *route a C library's allocations into a GC-tracked region*.

It does **not** build a new arena and does **not** change the precise Immix
collector model. The soundness rests on three properties the #553 arena already
has and this ticket reuses verbatim:

- **Non-moving.** The evacuator skips arena-tagged blocks (`b->arena`,
  `crates/codegen/src/runtime/gc.inc.c`), so a C allocation in the arena has a
  stable address for the whole `with arena(...)` scope — the core property C needs.
- **16-aligned.** Arena payloads are `max_align_t`-aligned (`ZAP_HEADER_BYTES == 16`,
  `zap_round16`), so they are natively handable to C.
- **Leaf / opaque.** The collector never scans arena memory and never traces out of
  it; the region is bulk-freed as a unit at block exit, never swept. This is what
  makes the whole thing sound without a conservative scan — see the contract below.

### Surface

`a.c_allocator()` is a new method on a `with arena(...) as a:` handle (a compiler
intrinsic, like `a.alloc`/`a.new`). It returns a prelude `CArena` whose:

- `.opaque() -> cptr[cvoid]` is the token a trusted leaf library's own
  allocator-registration API receives (through its `opaque`/`pAppData` channel), so
  the library's `malloc`/`free`/`realloc` route into the arena.
- `.reserved_bytes() -> int64` is the cumulative bytes this allocator has drawn from
  the arena (`free` is a no-op, so it only grows until block exit).
- `.allocations() -> int64` is the cumulative successful-allocation count.

The runtime primitives a tier-2 `-sys` adapter forwards to (FFI-7 `link: source`,
including the shipped `crates/codegen/include/zap_ffi_arena.h`): `zap_ffi_arena_alloc`
/ `_free` / `_realloc` / `_calloc` / `_usable`, each over the opaque context. `free`
is a **no-op** (the region is bulk-freed at block exit); `realloc`-grow allocates a
fresh arena block and copies (the old one is abandoned, reclaimed at close);
`realloc`-shrink is in place; `calloc` leans on the arena's zero-fill. Every
allocation carries the same 16-byte size header the FFI-8 passthrough uses, so
`realloc`/`xSize`/accounting are collector-uniform (the Immix arena header is not
relied on). A NULL return is the arena's `cap`/heap-OOM path — the library's own OOM
path; nothing raises across the C boundary (the arena-OOM raise is on the Zap-side
`a.alloc`/`a.new` path, #553).

The allocator context control block is itself allocated **in** the arena (a leaf
buffer), so it is bulk-freed with the region — no separate lifetime, no finalizer,
no leak.

### The soundness contract (documented, loud)

Because the arena is leaf/opaque and never scanned, **C must not store the sole
surviving reference to a live Zap object inside arena memory.** To retain a Zap
object across a safepoint, C uses the FFI-4 handle/root table (`ffi.root`, #544),
not this allocator. The `CArena` is itself an `@scoped` value region-bound to its
arena: it may not escape the `with` block (the #553 escape check, ZAP5129/ZAP5131),
and its misuse (any argument to `a.c_allocator()`) is ZAP5173.

### Eligibility (the gate)

The arena-backed allocator enters the collector's allocation path, so it is sound
**only** for a library that allocates **synchronously, on the calling coroutine's
own thread, inside the `with arena` block**. A library that allocates on a
background C thread, from an async/signal path, or before GC init is **ineligible**
and must use the FFI-8 system-`malloc` passthrough (`ffi.allocator()`) instead;
Appendix-A hazards 5/6 are gated **out** by this eligibility rule, not solved. The
feature is opt-in (nothing routes C memory to the GC unless the program writes
`a.c_allocator()`); the C FFI arena surface is marked **Experimental**, and the
`-sys` arena layer is unsafe.

## Why this shape

- The non-moving region beside precise Immix that Appendix A asks for is already
  shipped by #553 — reusing it means **zero precise-collector change** and that the
  feature works on **both** collectors (the Immix region pool; Boehm's conservative
  non-moving heap), not Boehm-only.
- `zap_gc_alloc_atomic` leaves move under the evacuator and the FFI-4 pin table does
  not scale to a library's allocation churn (the FFI-8 rejection of the atomic/pin
  route); the arena's block-granularity non-moving carve-out is the scalable form.
- Routing through the collector is sound only under the eligibility rule; a general
  allocator-hook context (arbitrary thread/async) must stay on system `malloc`,
  which is exactly why FFI-8 is the default and FFI-11 is experimental.

## Deferred (tracked #539 follow-ups, not silently narrowed)

- **(β) Conservatively-scanned C arena** — making the marker treat arena blocks as a
  conservative root region so a Zap object reachable *only* through a pointer stored
  in C-arena memory stays live. This **is** a precise-Immix collector-model change (a
  new STW scan pass, with Appendix-A hazard 2 false-retention risk) and needs
  maintainer collector sign-off; **not built here**.
- **(γ) Global `malloc` redirect** (musl-only) — interposing public `malloc` so an
  unmodified library's allocations route to the arena. Needs the musl/static link
  mode (#287, not built) and re-opens hazards A.4/A.5/A.6; **not built here**.
- **In-place `realloc` / per-object `free` reclaim inside a scope** — out of arena
  semantics (bump + bulk-free); the `cap` bounds total reservation. A documented
  trade-off; revisited only if a real trusted-leaf library proves it necessary.

## Testing

- Host (`cargo test`, no LLVM): the `CArena` surface types + the ZAP5173 misuse
  diagnostic (`crates/sema/tests/ffi_arena_551.rs`); the `@scoped` escape rule for a
  `CArena` (`crates/driver/tests/error_codes.rs::arena_codes`, ZAP5131).
- CI end-to-end (LLVM-18, both collectors + ASan): `tests/golden_projects/ffi_arena_zlib`
  (zlib `zalloc`/`zfree` shape routed into the arena: zeroed + 16-aligned + the
  C-held pointers non-moving across forced GC) and `tests/golden_projects/ffi_arena_sqlite`
  (SQLite `mem_methods` shape: realloc content-preservation + `xSize`, `free` no-op,
  and the `cap` → NULL OOM path with no raise across the boundary).

## Consequences

- One new user-facing surface (`a.c_allocator()` / `CArena`), one diagnostic
  (ZAP5173), four runtime primitives + `xSize` + two accounting readers in `zaprt.c`,
  and the shipped `zap_ffi_arena.h` header. No new `.inc.c` fragment (the primitives
  live beside the FFI-8 block in `zaprt.c`), so the two-write-sites rule does not
  apply. No `seam_sigs.rs` change (structural `ffi.*`; `a.c_allocator()` is no-arg).
- On its merge the C FFI epic (#539, D-0012) is complete.
