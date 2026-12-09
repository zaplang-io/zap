---
title: Compile the Windows PocketFFT runtime contract with -fno-optimize-sibling-calls
status: Accepted
issue: 2383
pr:
date: 2026-12-09
domain: tooling
supersedes:
superseded-by:
---

# Compile the Windows PocketFFT runtime contract with -fno-optimize-sibling-calls

**Status:** Accepted

## Context

The `windows-runtime` leg's `Run the PocketFFT runtime contract` step
(`.github/workflows/ci.yml`) builds `crates/codegen/tests/zapfft_test.c` (which
`#include`s the shipping `crates/codegen/src/runtime/fft.inc.c`) plus the
PocketFFT backend and runs the resulting binary. It began intermittently
crashing with `SIGSEGV` (exit 139) on UCRT64 / GCC 16.2 — ~9% of invocations at
`-O1`, 0% at `-O0`, 100% at `-O2` — with no output, which reddened the Windows
merge-queue leg of unrelated PRs (first seen on #2377; the step and harness
landed with #2364).

A gdb backtrace from a crashing run placed the fault inside the stack unwind that
`longjmp` performs on Windows x64:

```
#0 ntdll!RtlVirtualUnwind2
#2 ntdll!RtlUnwindEx
#4 ucrtbase!.intrinsic_setjmpex
#5 zap_panic_typed   crates/codegen/tests/zapfft_test.c:56   (longjmp)
#6 zap_fft_err       crates/codegen/src/runtime/fft.inc.c:11
#7 zap_fft_axis      crates/codegen/src/runtime/fft.inc.c:49
#8 zap_fft_shift / #9 test_shift / #10 main
```

Building the same source with `-DPOCKETFFT_NO_VECTORS` left the crash rate
unchanged, ruling out SIMD/alignment; the `-O0`-clean / `-O1`-and-up-broken split
identified optimized codegen as the trigger. GCC's sibling-call (tail-call)
optimization collapses the `_Noreturn` raise chain (`zap_fft_err` ->
`zap_panic_typed`), so the SEH unwinder walking the resulting `.pdata`/`.xdata`
reads a return address from a stack slot the optimizer left stale; whether that
garbage address faults depends on leftover stack contents and ASLR, which is why
it is intermittent.

## Decision

Compile the PocketFFT runtime contract with `-fno-optimize-sibling-calls` (both
the C harness TU and the C++ backend TU). Keep `-O1` otherwise.

## Rationale

- `-fno-optimize-sibling-calls` is the **targeted** fix: it disables only the
  one transform that strips the unwind frames, so the contract still compiles and
  runs under the optimizer (`-O1`), preserving the optimized-codegen coverage
  that caught this in the first place.
- `-O0` was rejected as the primary fix: it is 0/300 clean, but it would stop the
  contract from exercising optimized codegen at all, losing coverage. (If a
  future change shows `-O0` is materially safer, revisit here.)
- Disabling vectorization (`-DPOCKETFFT_NO_VECTORS`) was rejected: it does not
  change the crash rate, so it does not address the cause.

## Consequences

- The Windows FFT contract step must keep `-fno-optimize-sibling-calls`; a future
  contributor removing it reintroduces the flake. The `ci.yml` step carries a
  comment pointing here.
- **Open, wider concern (not resolved by this change):** `fft.inc.c` is compiled
  into the shipping runtime (`zaprt.c` `#include`s it) at `-O2`, and the shipping
  runtime raises catchable errors via `__cxa_throw`
  (`crates/codegen/src/runtime/array.inc.c`), which performs the *same*
  table-based SEH unwind through the *same* FFT frames. The evidence here
  (`-O2` = 100% crash for the `longjmp` path) suggests a real Zap program that
  raises a `ValueError` from an FFT validation on Windows may share this
  fragility — turning a catchable error into a `SIGSEGV`. That is a larger,
  separate question (whether `build_executable` should pass
  `-fno-optimize-sibling-calls`/stronger unwind flags for the Windows runtime, or
  the raise functions need a no-tail-call attribute, or it is a GCC 16.2 MinGW
  unwind-info bug to report upstream). It needs a maintainer decision and its own
  tracking; it is deliberately out of scope for this CI-contract fix.
