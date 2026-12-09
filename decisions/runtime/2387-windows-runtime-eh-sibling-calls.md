---
title: Windows shipping runtime is NOT exposed to the FFT SEH-unwind crash (no fix needed)
status: Rejected
issue: 2387
pr:
date: 2026-12-09
domain: runtime
supersedes:
superseded-by:
---

# Windows shipping runtime is NOT exposed to the FFT SEH-unwind crash (no fix needed)

**Status:** Rejected (investigated; the hypothesized defect does not reproduce)

## Context

#2383 found an intermittent Windows `SIGSEGV` when the PocketFFT *contract test
harness* raised an error through optimized `fft.inc.c` frames. That harness
raises via `longjmp` (UCRT `intrinsic_setjmpex` → `RtlUnwindEx` →
`RtlVirtualUnwind2`). This ADR originally hypothesized that the *shipping*
runtime shared the fragility, because `fft.inc.c` is compiled into `zaprt.c` at
`-O2` with MinGW GCC and the shipping raise path (`__cxa_throw`, `array.inc.c`)
also performs a table-based SEH unwind through the same frames — so it recorded a
decision to pass `-fno-optimize-sibling-calls` for the Windows runtime (#2388).

## Decision

**No shipping fix. #2388's `-fno-optimize-sibling-calls` on the runtime compile
is reverted.** The shipping `__cxa_throw` path is not affected.

## Rationale

Two empirical diagnostics (200 runs per variant, Windows UCRT64 / GCC 16.2)
settled it:

1. The flag does nothing for the crash. Flag-matrix on the `longjmp` contract
   harness: `-fno-optimize-sibling-calls` 21/200 vs `-O1` baseline 22/200; no
   `-O1` flag combination helps; only `-O0` is clean. (So the contract harness is
   fixed by pinning `-O0` — #2383 / its ADR.)
2. A faithful `__cxa_throw` harness — the real `fft.inc.c` frames, error raised
   via a C++ `throw` and caught in C++ `main`, i.e. exactly the shipping unwind —
   was **clean at every variant**, including the exact shipping config:

   | fft-frames flags | segv / 200 |
   |---|---|
   | `-O2` (shipping, no `-fexceptions`) | **0** |
   | `-O2 -fexceptions` | 0 |
   | `-O2 -fexceptions -fasynchronous-unwind-tables` | 0 |
   | `-O0` | 0 |

So the fault is specific to UCRT's `longjmp`/`RtlUnwindEx` unwind (the test
harness). The C++ exception path (`__cxa_throw` via libgcc's SEH personality)
walks the same optimized frames correctly. A real Zap program catching a
`ValueError` from a bad `fft()` call on Windows is **not** at risk.

## Consequences

- #2388's runtime-compile flag, its changelog fragment, and this ADR's original
  "Accepted" decision are reverted/superseded by this record.
- The only real defect is the `longjmp` contract harness, resolved by `-O0`
  (#2383, `decisions/tooling/2383-windows-fft-unwind-sibling-calls.md`).
- `tests/golden/fft_error_catchable_2387.zap` is kept as a plain cross-platform
  catchable-error correctness test (it passes on all legs; the windows-runtime
  leg does not run Zap goldens anyway).
- This ADR is deliberately retained (not deleted) so the shipping-exposure
  question is not re-chased: the answer is measured and negative.
