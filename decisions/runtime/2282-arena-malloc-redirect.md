---
title: C FFI global malloc redirect for the C arena (FFI-11b, musl-only)
status: Proposed
issue: 2282
pr:
date: 2026-12-04
domain: runtime
supersedes:
superseded-by:
---

# C FFI global `malloc` redirect for the C arena (FFI-11b, #2282)

**Status:** Proposed — **design only; not built, and blocked on the musl /
fully-static link mode (epic #2314), which does not exist yet.** This is the most
GC-hazardous form in the C-FFI epic (#539): a *global* redirect catches allocations
on paths the shipped opt-in arena deliberately gates out (before GC init, on async /
signal paths, on threads the collector has never seen). It must not be implemented
until (a) the musl mode (#2314) lands and (b) the maintainer signs off this model at
PR review. This ADR records the model and the hazard dispositions so that sign-off
can happen ahead of the toolchain investment.

## Context

`docs/design/c-ffi.md` §9 lists three allocator strategies. Option 1 (per-library
hooks, FFI-8 / #548) and option 3 (the arena-backed C allocator, FFI-11 / #551, with
the opt-in conservatively-scanned mode FFI-11a / #2281 / PR #2313) both require the C
library to **cooperate** — either it exposes a `malloc`/`free` hook API, or the Zap
program drives its allocations synchronously from inside a `with arena(...)` block via
`a.c_allocator()`. An **unmodified** C library with *no* allocator-hook API cannot be
routed into the arena by either path.

Appendix A sketches the remaining form — the **global `malloc` redirect**, the way
Boehm's `--enable-redirect-malloc` works: interpose the process `malloc`/`free`/
`realloc`/`calloc` so *every* allocation, including an uncooperative library's, routes
into Zap-managed memory. Appendix A marks it unsound as a *default* under a precise
collector and lists the hazards (1–6). FFI-11/11a handled hazards 1/2/3/6 for the
cooperative arena and gated 5/6 out via the eligibility rule. The redirect re-opens
hazards **4** (static-link interposition), **5**, and **6** for *all* of a library's
allocations, because it no longer controls *when* or *on which thread* they happen.

## Decision

Specify the redirect as a **musl-only, explicitly build/link-gated, trusted-leaf-only**
mode that pairs with the **conservatively-scanned arena** (#2281/#2313). It is **not**
a default and **never** silently on. The model:

### Interposition (hazard 4)

Under the `--static-musl` link mode (#2314) the runtime **defines** `malloc`, `free`,
`realloc`, `calloc` (and the usual aliases: `posix_memalign`, `aligned_alloc`,
`memalign`, `valloc`, `reallocarray`, `malloc_usable_size`) as strong symbols. musl's
own internal allocation sites resolve to these definitions under a static link
(unlike glibc — the reason for the musl gate, see #2314). Each redirected `malloc(n)`
returns a pointer into the **active redirect arena** (a `c_allocator()` region armed
for scanning); `free` is a no-op (bulk-freed at arena close); `realloc`-grow is
alloc-new + copy; over `cap` returns `NULL` (the library's own OOM path — **nothing
raises across the boundary**). This is the same backing-store contract as the shipped
`a.c_allocator()` (FFI-11), with a 16-byte size header for `realloc`/accounting.

### Why it pairs with the conservative scan (#2281)

A redirected allocation has **no layout descriptor** and is written by code the Zap
compiler never saw, so a Zap object reachable only through a pointer the library
stored in redirected memory would be collected unless that memory is scanned. The
redirect is therefore only meaningful with `ZAP_FFI_ARENA_SCAN=1` (#2281): the
conservatively-scanned arena is exactly what retains Zap objects through
descriptor-less redirected allocations (object-start bitmap, interior-pointer
resolution, mark-in-place/pinned). The redirect **requires** the scan; it is refused
(diagnostic / abort) if the scan is not armed.

### The gate (never silent)

Four independent gates, all required:

1. **Build/link gate:** only linkable under `--static-musl` (#2314). On any other
   libc/link mode the interposed definitions are not emitted — a glibc build cannot
   accidentally get a half-working redirect (hazard 4 made structural, not a runtime
   check).
2. **Explicit opt-in gate:** a distinct startup arm (e.g. `ZAP_FFI_MALLOC_REDIRECT=1`,
   *in addition to* `ZAP_FFI_ARENA_SCAN=1`). Absent the arm, the defined `malloc`
   forwards to musl's real allocator (via the `dlsym`/weak-real path), i.e. a
   byte-identical passthrough — the redirect arena is never engaged.
3. **Scope gate:** redirection is active only while a redirect arena is open
   (`with arena(...) as a: a.c_redirect()` or equivalent surface, TBD at impl);
   outside the scope, `malloc` is passthrough.
4. **Trusted-leaf contract + STABILITY = Experimental,** `-sys` layer unsafe. The
   target library must be a trusted leaf: it may store the sole reference to a live
   Zap object (the scan retains it), but only via **plain** pointers (tagged / XOR'd /
   hidden / register-only pointers are outside the contract, as for any conservative
   scan), and it must obey the eligibility rule below.

### Bootstrap recursion

Handled as Boehm does and as Appendix A states: the GC takes OS memory via
`mmap`/`sbrk`, **never** the public `malloc`, so redirecting public `malloc` does not
recurse into the collector's own growth. The redirect arena's own metadata allocations
likewise use the internal (non-public-`malloc`) path.

## Hazard analysis (Appendix A) — handled or explicitly refused

| # | Hazard | Disposition |
|---|--------|-------------|
| 1 | Precise tracing can't read C memory | Inherited from #2281: the scanned arena resolves words via the object-start bitmap and **pins** targets; redirected memory is scanned, never precisely traced. |
| 2 | Conservative scan → UAF / false-retention | Inherited from #2281: false-retention is **bounded** (≤ one object per aligned word, re-evaluated each cycle); missed pointers are possible only for tagged/XOR'd/hidden/register-only pointers, which are **out of the trusted-leaf contract** (documented). |
| 3 | Atomic-vs-pointerful unknowable | Accepted as the (bounded) source of (2); every aligned word is treated as a candidate. |
| 4 | **Static linking defeats interposition** | **Gated structurally:** interposition symbols are emitted **only** under `--static-musl` (#2314), where musl resolves internal sites to them. On glibc the feature does not exist (not a runtime fallback). |
| 5 | **Early / async `malloc`** (before GC init, on signal paths, on never-seen threads) | **Refused, not papered over.** Redirection is **scoped** (gate 3): `malloc` is passthrough to the real musl allocator outside an open redirect arena, so allocations before `zap_gc_init`, from async/signal handlers, and on threads with no coroutine context **never** enter the arena — they hit the real allocator, exactly as today. An allocation that reaches the redirect on a thread the collector has not registered is **refused** (abort with a diagnostic) rather than silently entering the GC. The eligibility rule (synchronous, own-thread, in-scope) is a **hard precondition**, enforced, not assumed. |
| 6 | **Reentrancy** (collection mid-C-call under a non-GC-aware lock) | Inherited from #2281: while a scanned/redirect arena is open, `extern` C calls are **GC-synchronous** (the thread stays ACTIVE, P-handoff inhibited) so a collection never fires mid-call and the STW scan reads a quiescent arena. A redirected call that re-enters Zap (reverse callback) or blocks on the scheduler is **outside the contract** and refused. |

The honest line: hazards 1/2/3/6 are handled by inheriting #2281's mechanism; hazard 4
is handled by the musl build gate; **hazard 5 is handled by *refusing* the unsafe
cases (scoped passthrough + abort on an unregistered thread), not by making early/async
allocation into the GC sound** — which it is not, and which is why this stays
Experimental and trusted-leaf-only.

## Status / blocking

- **Blocked-by:** epic #2314 (musl / fully-static link mode). No implementation until
  that lands and this model is signed off.
- **Depends-on (built):** #2281 / PR #2313 (conservatively-scanned arena) — the
  retention mechanism; the redirect cannot retain without it.
- **Validation (when unblocked):** the #2318 musl matrix leg + the GC-stress boxes
  (gc-immix + gc-boehm + ASan, x86_64 + aarch64): an unmodified leaf C library whose
  allocations are redirected keeps its Zap-pointer graph alive across forced GC; the
  early/async/foreign-thread cases hit passthrough or abort (never silent arena entry);
  reentrancy is held GC-synchronous. All deterministic cases are goldens; the
  adversarial conservative-scan + reentrancy cases are box runs (as for #2281).

## Alternatives considered

- **Redirect as a default** — rejected (Appendix A, §16): unsound/brittle under a
  precise collector and under static linking.
- **glibc `--portable` + `LD_PRELOAD`** — rejected: not self-contained (D-0021), does
  not cover static internal call sites.
- **Redirect without the conservative scan** — rejected: redirected memory has no
  descriptor, so Zap objects held only by the library would be collected; the scan
  (#2281) is a hard dependency, not optional.
- **Making early/async allocation into the GC sound** — not attempted: it is not sound
  (async-signal-safety, pre-init ordering, unregistered threads). Refused and
  documented instead (hazard 5).

## References

- `docs/design/c-ffi.md` §9 option 3 + Appendix A (hazards 1–6, bootstrap recursion);
  §16 (redirect-as-default rejected).
- `decisions/runtime/2314-musl-static-link-mode.md` (the prerequisite);
  `decisions/runtime/2281-arena-conservative-scan.md` (the retention mechanism,
  reentrancy/quiescence); `decisions/runtime/551-ffi11-c-arena.md` (the arena-backed
  allocator + eligibility rule); `decisions/runtime/548-ffi8-allocator-hooks.md`.
