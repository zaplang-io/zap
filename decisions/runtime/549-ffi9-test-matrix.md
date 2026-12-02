---
title: C FFI testing matrix — both-collector goldens, ASan lane, move-stress + callback-GC
status: Proposed
issue: 549
pr:
date: 2026-12-02
domain: runtime
supersedes:
superseded-by:
---

# C FFI testing matrix (FFI-9, #549)

**Status:** Proposed

## Decision

FFI-9 completes `docs/design/c-ffi.md` §14 (Testing strategy) for the merged
FFI-0..FFI-8 + FFI-6b stack. It is an **audit-first consolidation** ticket, not a
language feature: inventory what the stack already tests, map it against §14's
five requirements, fill the one real test gap, and close the one real
CI-infrastructure gap. The audit found the matrix already substantially satisfied
§14 — three of five requirements fully met by work that shipped piecemeal across
the FFI PRs — so FFI-9 adds only what was genuinely missing.

### §14 requirement-by-requirement (audit verdict)

1. **Both-collector goldens, deterministic, no exact heap-byte asserts — MET.**
   Every FFI golden (`tests/golden/ffi_*.zap` + `tests/golden_projects/ffi_{alloc,
   link}_*`) runs under **both** gc-immix and gc-boehm via the `full` and `arm64`
   CI jobs (matrix `gc: [gc-immix, gc-boehm]`). No FFI golden is single-collector
   that should be both. The immix-only runtime self-tests in
   `crates/driver/tests/gc.rs` (`immix_ffi_root_handle_survives_gc`,
   `_finalizer_frees_resource_once`, `_handle_generation_tag_is_aba_safe`,
   atomic-leaf) are **correctly** immix-gated: they assert *prompt precise
   reclamation*, which Boehm's conservative scan cannot guarantee; the
   both-collector *behavioural* coverage of those seams is the goldens.

2. **Move-stress with pinned C escapes (`immix_evac_pinned` model) — MET.**
   `tests/golden/ffi_boundary.zap` → `move_stress`: `with pin` a `bytes`, hand
   `p.ptr`/`p.len` to the `zap_ffitest_sum_bytes` C shim, churn the heap to force a
   collection (an evacuation under immix) *while pinned*, and assert the shim's sum
   is identical before and after — the buffer neither moved nor was freed, program
   result unchanged.

3. **Leak/UAF under ASan/Valgrind in CI — was NOT MET; this ticket FIXES it.**
   No sanitizer lane existed in any workflow (a grep of `.github/workflows/*` for
   `asan|sanitize|valgrind` returned zero hits), even though several FFI ADRs
   asserted the goldens ran "under both collectors + ASan on CI". The
   both-collector half was true; **the ASan half was aspirational until FFI-9** —
   the lane that makes it real is introduced here (see "The ASan lane" below). No
   Valgrind lane: ASan covers §14's leak/UAF intent at far lower cost on the
   LLVM-built runtime (recommendation accepted by the epic owner).

4. **Boundary/GC callback — rooted handle live across the callback's own GC —
   was PARTIAL; this ticket FILLS it.** `ffi_cb.zap` already had `recover` (a
   rooted-userdata round-trip, no forced GC) and `spawn_gc` (a foreign-thread
   callback that allocates+GCs on *fresh* locals). The exact §14 case — C holds
   only an `ffi.root` handle id; a callback allocates and forces a GC; the rooted
   object is recovered *intact after* that in-callback collection — was not a
   both-collector golden. FFI-9 adds the `root_gc` case to `ffi_cb.zap`: root
   `Box(7)`, the callback churns 50 000 allocations (forcing a collection, an
   evacuation under immix), then `ffi.from_handle(tok)` recovers it and returns
   `churn_sum + b.v` (`1249975000 + 7 = 1249975007`) — deterministic under both
   collectors, proving the FFI root table kept the object alive and pinned in
   place across the callback's own GC (no premature reclamation).

5. **Full matrix CI-gated + no exact heap-byte asserts — MET.** The multi-collector
   matrix is the sole gate (local Docker/LLVM is down, per §14 bullet 5). No GC
   heap-byte assertions appear in the FFI goldens. The `ffi_alloc_*`
   `live_bytes()`/`total_bytes()` values are the **FFI allocator-hook's own request
   accounting** (the C library's deterministic malloc/free pattern routed through
   the accounted passthrough), **not** GC heap bytes, so they are deterministic by
   construction and do not violate §14's "GC byte counts are non-deterministic"
   rule. §14 is clarified to state this distinction explicitly.

### The ASan lane (new CI job `ffi-asan`)

A single CI job builds the runtime with `-fsanitize=address` and runs the FFI
golden subset under it. Scoping decisions, chosen to respect the tight
action-minutes budget:

- **One collector — gc-immix only.** The precise *moving* collector is where the
  pin/root use-after-free risk lives; Boehm is non-moving and its conservative
  scanner is ASan-unfriendly, so a second ASan leg would cost minutes for little
  coverage. Both-collector behavioural coverage remains the ordinary goldens.
- **FFI goldens only** — `ZAP_GOLDEN_ONLY=ffi_` (a path-substring allowlist
  selecting `tests/golden/ffi_*.zap` + the `ffi_{alloc,link}_*` projects, and not
  the scheduler-only `ffi0_phandoff_*`), through the `golden` test target only.
- **No Valgrind lane** (as above).
- **Leak detection left ON** (LeakSanitizer, bundled): a lost FFI `malloc` is
  exactly the defect this lane must catch, so it is not suppressed. The runtime's
  own SIGSEGV fault handler (null-deref → `NullReferenceError`, #1489) coexists
  with ASan via `allow_user_segv_handler=1`; FFI goldens do not fault, so this
  neither hides nor manufactures a finding.
- **Mechanics.** `ZAP_CC_EXTRA` threads `-fsanitize=address` into both the runtime
  compile and the final link (`crates/codegen/src/lib.rs`), and is part of the
  runtime bitcode/object **cache key**, so the instrumented runtime is built fresh
  and never served from a non-ASan cache entry. `clang-18` (with
  compiler-rt/ASan) is already in the `zap-ci` image. The job gates with the
  `full`/`arm64` legs (merge-queue candidate + post-merge main, not every PR push)
  and is a required dependency of `ci-gate`.

## Context / notes

- **This is where the ASan claim became real.** The FFI ADRs 540, 543, 544, 546,
  548 and 2260 each state the goldens run under ASan on CI. That was true of the
  both-collector dimension from each ticket's landing, but the ASan dimension had
  no implementing lane until FFI-9. Those ADRs' wording is corrected to say "both
  collectors (ASan from FFI-9, #549)" so the record shows when the claim became
  enforceable; no other history is rewritten.
- **CI is the sole gate.** Local Docker/LLVM is down, so none of the matrix
  (collectors, ASan, the new `root_gc` golden's end-to-end run) is host-buildable;
  the host-safe `zap fmt --check` on the edited fixture and the Rust host tests are
  the only local verification. This is the §14 bullet-5 posture.
- **Report-and-stop posture.** If the ASan lane surfaces a genuine leak/UAF in the
  shipped FFI runtime, that is a real defect to report to the epic owner and stop
  on, not to paper over with an ASan suppression or `detect_leaks=0`.

## Scope

In: the `ffi-asan` CI lane; the `root_gc` golden case; §14 promoted to describe
the shipped matrix + the `live_bytes`-vs-GC-bytes clarification; the factual ASan
wording correction in the sibling FFI ADRs; this ADR + a changelog fragment.

Out: a Valgrind lane; a gc-boehm ASan leg; instrumenting the LLVM-generated
program object (ASan here instruments the C runtime + links the ASan runtime,
which is where the FFI memory bugs live); any new FFI feature. The C FFI surface
stays **Experimental**.
