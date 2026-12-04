---
title: C FFI conservatively-scanned C arena (FFI-11a)
status: Proposed
issue: 2281
pr:
date: 2026-12-04
domain: runtime
supersedes:
superseded-by:
---

# C FFI conservatively-scanned C arena (FFI-11a, #2281)

**Status:** Proposed — **this is a change to the precise Immix collector model and
needs the maintainer's sign-off at PR review (their merge is the sign-off).**

## Context

FFI-11 (#551, merged PR #2280) shipped the **experimental arena-backed C
allocator** (`a.c_allocator()` over a `with arena(...)` region) as **leaf /
opaque**: arena blocks are non-moving and 16-aligned, but the collector **never
scans them**. The hard C-side contract is therefore *"C must not store the sole
surviving reference to a live Zap object in arena memory"* — to retain a Zap
object across a safepoint, C uses the FFI-4 handle table (`ffi.root`), not this
allocator. The FFI-11 design (and `docs/design/c-ffi.md` §9 option 3 / Appendix A)
explicitly flagged the **fully-general conservatively-scanned arena** — where a
Zap object reachable *only* through a pointer stored in C-arena memory stays live
— as a **precise-collector change**, deferred to this follow-up (#2281), to be
designed and signed off as a collector change.

This ADR specifies that follow-up. The precise Immix collector is, by
construction, *not* built to conservatively scan opaque memory (Appendix A
hazard 1: C memory has no layout descriptor; hazard 2: hidden/tagged/XOR'd
pointers → UAF / false-retention; hazard 3: atomic-vs-pointerful is unknowable).
The decision below adds a **bounded, opt-in, pin-only conservative root scan over
C-arena blocks** that is sound for the trusted-leaf eligibility rule, pays
**zero cost and is byte-identical when the opt-in is off**, and keeps every
Appendix-A hazard either solved or explicitly gated-out-and-documented.

## Decision

Add an **opt-in conservative scan of C-arena blocks as a non-moving (pinned) root
region** to the precise Immix collector. When armed, the stop-the-world mark
treats each pointer-aligned word in a scanned arena block as a *potential*
pointer into the Zap heap, resolves it (including interior pointers) to the
containing live object via a per-block **object-start bitmap**, and **marks it in
place (pins it)** so it survives the collection and is never relocated.

Under **Boehm** there is no new scan pass: a scanned arena's C allocations are made
with the **scanned (`GC_MALLOC`) allocator** instead of the atomic
(`GC_MALLOC_ATOMIC`, unscanned) one, so Boehm's existing conservative scan of the
heap keeps arena-referenced Zap objects live, and Boehm (non-moving) never relocates
them. No FFI-boundary quiescence is needed under Boehm because its stop-the-world
already conservatively scans C thread stacks and registers — the mid-store /
register-only window that is unsafe under precise Immix is covered there. The only
Boehm change is the atomic→scanned allocator switch for a scanned arena; a
non-scanned (default) arena stays **byte-identical** (`GC_MALLOC_ATOMIC`, as shipped).

### The opt-in (the gate) — `ZAP_FFI_ARENA_SCAN`

The conservative scan is gated by a **startup environment variable
`ZAP_FFI_ARENA_SCAN=1`**, read once in the existing `zap_gc_read_env`
constructor (alongside `ZAP_GC_HEAP_LIMIT` / `ZAP_GC_NO_EVAC`). The arm is at
**startup**, not per-arena-mid-run, *by necessity*: a conservative candidate may
reference an object allocated **before** the arena opened, so the object-start
oracle must be maintained for **every** allocation since init. A mid-run per-arena
flag could not retroactively cover pre-existing objects and would be unsound.

- **Off (default):** the object-start bitmap is never allocated, the scan pass
  never runs, and the FFI boundary is unchanged. The shipped leaf/opaque arena
  stays the default and is **byte-identical** — same heap layout (see
  "Byte-identical" below), same observable behaviour. Its scan cost and
  false-retention risk are never silently paid.
- **On:** every `a.c_allocator()` arena's blocks are tagged for scanning; the
  object-start bitmap is maintained; the scan pass runs each collection; FFI C
  calls made while a scanned arena is open are GC-synchronous (see
  "Reentrancy / quiescence").

This is the "explicit opt-in distinct from the leaf default" the issue requires.
A **future** code-level surface (`a.c_allocator(scan=true)` selecting *which*
arenas are scanned) is a noted follow-up; it still requires the startup arm, so
the environment gate is the real soundness gate and ships first. Generic #553
leaf arenas (no `c_allocator`) are **never** scanned, even when armed.

### Mechanism (precise Immix)

1. **Object-start oracle.** Each `ZapBlock` gains `uint8_t *obj_start` — a
   256-byte bitmap, one bit per 16-byte granule of the 32 KiB block, allocated
   **only when armed** (NULL and untouched otherwise). The bit for an object's
   **header granule** is set when the object is placed (the small/medium bump
   paths, the LOS path, and the evacuation-copy target), and cleared for every
   **free line** at sweep. Invariant: *a set bit means a live object — or a dead
   object still sharing a line with a live one — starts at that granule.* The
   second case yields only bounded false retention (that object's line is still
   live, so its header is intact); it never resolves a non-start word, so it
   never corrupts.

2. **Interior-pointer resolution** (Appendix A: "interior pointers handled"). For
   a candidate word `w` whose block base is a registered non-arena heap block:
   round `w` down to its granule and scan **backwards** (bounded by the max
   small/medium object, 512 granules) for the nearest set header-start bit `s`;
   the object is live-containing iff `w` lies within `[header(s),
   header(s) + round16(16 + ZAP_OSIZE))`. LOS (large) targets are resolved
   directly (one object per block at a fixed payload offset). This accepts plain
   pointers and in-object interior pointers at any alignment; **tagged / XOR'd /
   hidden pointers and pointers kept only in a C register or kernel buffer are
   out of the trusted-leaf contract** (Appendix A hazard 2) and documented as
   such — a conservative scan cannot find them.

3. **Pin, never move.** The scan runs as the **first** pass of
   `zap_mark_roots`, i.e. in the existing pin pass **before any evacuation**.
   Resolved targets are marked via `zap_mark_push` (mark-in-place), so an
   already-marked object is never selected by the evacuator — the arena's raw C
   pointer stays valid with **no relocation and no slot-rewrite** (the arena is
   itself non-moving, and its words are opaque C memory the collector must not
   write). Children of pinned targets are traced normally by the drain, so a
   whole object graph reachable only through the arena survives.

4. **What is scanned.** Only blocks with `b->arena && b->scan` (set when a
   `c_allocator()` arena is created while armed, propagated to blocks claimed on
   growth). For each such block the used payload range is walked at pointer
   (8-byte) alignment: `[ZAP_RESERVED_BYTES, hole_cursor)` for a pooled region,
   `[ZAP_RESERVED_BYTES, ZAP_RESERVED_BYTES + los_size)` for a humongous one.
   Arena targets and metadata offsets are skipped.

### Reentrancy / quiescence (Appendix A hazard 6)

This is a **precise-Immix-only** concern. A collection can fire while a coroutine
is inside an `extern` C call, because the FFI boundary (`zap_entersyscall`) makes
the thread GC-safe and hands off its P so the collector proceeds. If that C call is
concurrently writing arena memory (or holds a Zap pointer only in a register,
mid-store), a concurrent STW scan could read a half-published word and **miss a
live pointer → UAF**. (Under Boehm this cannot happen: Boehm's stop-the-world
conservatively scans C thread stacks and registers, so a pointer mid-store or held
only in a register is still found; the leaf arena avoids it by never scanning.) The
scanned Immix arena must therefore guarantee the scan sees a **quiescent** arena.

**Decision:** while **any** scanned arena is open (`zap_ffi_scan_active > 0`,
bumped at scanned-`c_allocator` creation, dropped at that arena's `close`,
including the exception-unwind path), the FFI boundary is made **GC-synchronous**:
`zap_entersyscall` latches a per-coroutine (`G.ffi_syscall_inhibit`; a
thread-local for the no-coroutine main-thread case) bit and stays fully ACTIVE
(no GC-safe transition, no P hand-off) for the duration of the C call;
`zap_exitsyscall` clears the latch. A collection requested by another coroutine
then **waits** for that C call to return and the coroutine to reach a safepoint —
at which point the arena is quiescent and the scan is race-free. The latch is
read at exit (never re-reading the global counter), so enter/exit stay balanced
even if another coroutine opens/closes a scanned arena mid-call.

This is bounded by the C call's length and introduces **no new deadlock** for a
leaf (non-reentrant) library: a scanned-arena C call that re-enters Zap (a reverse
callback) or blocks on the scheduler is **outside the eligibility rule** and
documented as unsupported. It is deliberately **coarse** (process-wide while a
scanned arena is open) for v1 simplicity and robustness; a per-coroutine
refinement is a noted follow-up. When off (`zap_ffi_scan_active == 0`) the FFI
boundary is **byte-identical** (one relaxed load of a zero global, predicted
not-taken).

### Byte-identical (default off)

Two `ZapBlock` fields are added (`uint8_t scan`, `uint8_t *obj_start`).
`sizeof(ZapBlock)` goes 312 → 320 bytes, which still rounds to the **same**
`ZAP_RESERVED_BYTES` (384, 3 lines), so **object placement is unchanged** and the
default heap is byte-for-byte identical. Both fields are 0/NULL and never read
when unarmed; the scan pass, the bitmap, and the FFI-boundary latch are all
behind the `armed` / `zap_ffi_scan_active` guards.

## Hazard analysis (Appendix A)

| # | Hazard | Disposition in FFI-11a |
|---|--------|------------------------|
| 1 | Precise tracing can't read C memory | **Solved for the supported contract:** a *conservative* scan + object-start oracle resolves words without a descriptor; targets are **pinned** (never traced *out of* the arena — arena objects stay leaf; we trace out of the *pinned Zap targets*, which are precise). |
| 2 | Conservative scan of hostile C → UAF / false-retention | **Bounded + contracted.** False-retention is bounded (≤ one object per aligned arena word, re-evaluated each cycle) and documented. Missed live pointers are possible only for **tagged / XOR'd / hidden / register-only / kernel-buffer** pointers, which are **out of the trusted-leaf contract** (documented). Plain and interior pointers are found. |
| 3 | Atomic-vs-pointerful unknowable | Accepted as the source of the bounded false-retention in (2); the scan treats every aligned word as a potential pointer. |
| 4 | Static linking defeats interposition | N/A — this is the arena route, not the global-`malloc` redirect (still deferred, musl/#287). |
| 5 | Early / async `malloc` | Gated out by the FFI-11 **eligibility rule** (synchronous, own-thread, in-block), unchanged. |
| 6 | Reentrancy (collection mid-C-call under a held lock) | **Handled** by the GC-synchronous FFI boundary while a scanned arena is open (above); a reverse-callback / blocking scanned C call is out of contract. |

## Validation plan

**Host (`cargo test`, no LLVM):** runtime builds; `cargo fmt` / `clippy -D
warnings`; `ZapBlock` size assertion that `ZAP_RESERVED_BYTES` is unchanged.

**CI (the merge gate, both collectors + ASan):** the existing arena + FFI goldens
stay green and byte-identical with the env **unset** (proving default
byte-identicality); a new golden project (`tests/golden_projects/ffi_arena_scan`,
with an `env` sidecar setting `ZAP_FFI_ARENA_SCAN=1`) exercises C storing a Zap
heap-buffer pointer into a scanned arena, dropping the Zap reference, and recovering
the bytes intact after churn + a forced `gc.collect()` — deterministic and identical
under both collectors. Under Boehm with the env set, the scanned (`GC_MALLOC`)
arena keeps the object alive via Boehm's own scan; with the env unset the arena is
atomic/unscanned and the object is collected — both asserted via a deterministic
finalizer-counter oracle, **never heap-byte counts**.

**On the `picolearn-nonprod` EC2 boxes (GC-critical, no local LLVM, Docker
forbidden), under gc-immix AND gc-boehm AND ASan, x86_64 + aarch64:**

- **(a) no missed live pointer / no UAF:** a Zap object reachable **only** via an
  arena-stored pointer (plain and interior) survives a forced `gc.collect()` and
  adversarial GC-stress churn; ASan-clean.
- **(b) bounded false retention:** random non-pointer C data in a scanned arena
  retains at most a bounded set, released once the pattern/arena is gone.
- **(c) reentrancy:** a collection requested concurrently while a coroutine is in
  a scanned-arena C call is held until the call returns (GC-synchronous), then
  scans a quiescent arena; no UAF, no deadlock.

Cases (a)–(c) that are not CI-deterministic are run interactively on the boxes and
the runs recorded here at impl time. **CI is the sole merge gate; the maintainer
merges (their review is the collector-model sign-off).**

## Alternatives considered

- **Always-on object-start bitmap** (no env gate): rejected — pays a per-alloc
  cost and is not byte-identical for every program, for a feature almost nobody
  uses.
- **Code-level `a.c_allocator(scan=true)` as the sole gate:** rejected for v1 —
  it still requires the startup arm (pre-existing objects), so it cannot be the
  real gate; it adds parser/sema/lowering surface and LLVM-only-catch risk for no
  soundness gain. Noted as a future selector once the runtime mechanism is proven.
- **Per-coroutine (not process-wide) GC-synchronous FFI boundary:** deferred —
  the coarse global form is simpler and robustly sound; the refinement is a
  bounded-pause optimisation, not a correctness need.
- **Header heuristic instead of an object-start bitmap:** rejected — a mid-object
  16-aligned word can look like a header; marking it would corrupt a live object.
  Only a maintained start bitmap is sound.

## References

- `docs/design/c-ffi.md` §9 option 3 + Appendix A (hazard list); FFI-11 ADR
  `decisions/runtime/551-ffi11-c-arena.md`; arena `docs/design/arena.md`
  (#553 / D-0158); `docs/design/gc-immixpp.md`.
- Runtime: `crates/codegen/src/runtime/gc.inc.c` (marker, arena engine,
  `zap_mark_roots`, `zap_sweep`), `crates/codegen/src/zaprt.c` (FFI boundary
  `zap_entersyscall`/`zap_exitsyscall`, FFI-11 arena-C-allocator block).
