---
title: Build the shipping Windows runtime with -fno-optimize-sibling-calls so catchable errors unwind
status: Accepted
issue: 2387
pr:
date: 2026-12-09
domain: runtime
supersedes:
superseded-by:
---

# Build the shipping Windows runtime with -fno-optimize-sibling-calls so catchable errors unwind

**Status:** Accepted

## Context

The CI-contract fix for #2383
([decisions/tooling/2383-windows-fft-unwind-sibling-calls.md](../tooling/2383-windows-fft-unwind-sibling-calls.md))
hardened only the standalone PocketFFT *test* harness. Its Consequences section
flagged a wider, unresolved concern, now confirmed and tracked as #2387:

- `crates/codegen/src/runtime/fft.inc.c` (and its `_Noreturn` raise chain
  `zap_fft_err` → `zap_panic_typed` → `zap_raise`) is compiled **into the
  shipping runtime**: `crates/codegen/src/zaprt.c` `#include`s it.
- The default (non-LTO) build compiles the runtime TU with `cc` = **MinGW-w64
  GCC** at **`-O2`** (`ZAP_LTO` is off by default; `runtime_opt_flag` is `-O2`).
- The shipping raise path is **`__cxa_throw`** (`crates/codegen/src/runtime/array.inc.c`),
  which on Windows x64 performs a table-based SEH unwind — walking the same
  `.pdata`/`.xdata` of the same optimized runtime frames.

GCC's sibling-call (tail-call) optimization elides the raise-chain frames,
leaving unwind info the Windows unwinder (`RtlVirtualUnwind2`) intermittently
cannot walk. The #2383 diagnostic measured this directly: the `-O2` variant
crashed 100% of runs, `-O1` ~9%, `-O0` 0%, and `-DPOCKETFFT_NO_VECTORS` was
unchanged (so it is the unwind, not SIMD). Because the shipping runtime is the
`-O2` MinGW case, a real Zap program that raises and tries to catch a `ValueError`
from an FFT call on Windows could `SIGSEGV` during the unwind instead of entering
its `except` — breaking the #1566/#1489-class guarantee that recoverable faults
stay catchable.

## Decision

`build_executable`'s non-LTO runtime object compile (`native_runtime_object`)
passes `-fno-optimize-sibling-calls` when the target triple is Windows. `-O2` is
otherwise unchanged.

## Rationale

- Targeted and already blessed: the same flag fixed the CI contract (#2386); this
  extends it to the path real programs take.
- Gated on the **target triple** (`triple.contains("windows")`), not host `cfg!`,
  so it is correct for a cross-compile to Windows (`x86_64-w64-mingw32-gcc`) and a
  true no-op on Linux/macOS, whose DWARF/Itanium unwind handles tail-called frames
  (0 crashes observed). Disabling one minor stack optimization on the runtime TU
  has negligible perf cost.
- Rejected `-O0` (loses optimization) and a source-level function attribute on the
  raise functions (does not stop the *caller's* TU from tail-calling, and relies on
  fragile per-function attribute semantics).

## Consequences

- The Windows runtime build keeps `-fno-optimize-sibling-calls`; the cache key's
  flags-version string was bumped so stale pre-change objects are not reused.
- The regression guard is `tests/golden/fft_error_catchable_2387.zap`: it raises a
  `ValueError` from `fft.fft(x, n=0)` (a runtime length check) and asserts
  `except ValueError` catches it. It runs on every codegen leg; on the Windows leg
  it exercises the exact `__cxa_throw`-through-`-O2`-FFT-frames unwind this change
  protects.
- **Out of scope:** the opt-in LTO path (`ZAP_LTO=1`) compiles the runtime with
  clang/LLVM and re-optimizes the merged module with `opt -O2`, a different
  codegen with no evidence of this GCC-specific fault; a front-end
  `-fno-optimize-sibling-calls` there would likely not survive the post-merge
  re-opt anyway. Left unchanged and unverified; revisit if LTO-on-Windows ships.
- Verification is Windows-only (not reproducible on the maintainer's macOS host);
  it is confirmed by the merge-queue Windows leg running the golden above.
