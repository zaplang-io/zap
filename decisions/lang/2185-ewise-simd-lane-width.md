---
title: Dtype-aware element-wise SIMD lane width (fill one XMM, floor 4 lanes)
status: Proposed
issue: 2185
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Dtype-aware element-wise SIMD lane width

**Status:** Proposed

## Decision

The element-wise array-op kernels in `crates/codegen/src/lib.rs` (`array_binop`,
`emit_bcast_kernel`, `array_unaryop`) choose their SIMD vector body's lane count
from the widest operand element rather than using a fixed 4 lanes:

```
lanes = max(4, 16 / max_operand_elem_bytes)
```

so `int8` runs 16 lanes and `int16` 8 lanes (a full 128-bit XMM), while
`int32`/`float32`/`int64`/`float64` stay at 4 lanes — unchanged.

## Rationale

Lane count, not byte width, was constant at 4, so a sub-word dtype filled only a
fraction of a register: `<4 x i8>` touched 4 of a 16-byte XMM, `<4 x i16>` 8 of
16. On-box (c7i.xlarge, Sapphire Rapids) that cost up to **1.68x** on cache-
resident `int8 a+b` and **1.22x** on `int16`, and NumPy already beat Zap on these
dtypes.

The target is deliberately **one 128-bit XMM**, not a wider vector. The program
module is compiled for the generic baseline (`cpu=generic`, no `+avx*`), so every
LLVM vector legalizes onto SSE2 XMM ops. Measuring a 256-bit body first showed a
`<8 x f32>` kernel runs **~1.4x slower** than `<4 x f32>` on the generic module —
two XMM ops, more register pressure, split unaligned stores, and no actual wide
register to land in. Hence the `max(4, …)` floor: it widens only the genuinely
starved sub-word dtypes and leaves every dtype that already fills ≥1 XMM exactly
as it was (measured flat, 0.96–1.02x, within GC/alloc noise).

Rejected alternatives:
- **256-bit (or 512-bit) generic vectors** — regressed the 32-bit dtypes (above);
  wide vectors without `+avx*` are a net loss.
- **Compiling the whole module for a higher CPU baseline / host-native** —
  abandons the deliberate portable-baseline + runtime-dispatch design (#944) and
  changes every emitted binary; out of scope.

## Consequences

- No behavior change: results are bit-identical (golden
  `tests/golden/array_ewise_simd_width.zap` covers every dtype across the flat,
  scalar-broadcast and N-D-broadcast paths at sizes crossing the new widths with
  a scalar tail).
- Only `int8`/`int16` element-wise ops change code; all other dtypes are
  byte-for-byte identical codegen.
- Element-wise `a+b` is memory-bandwidth-bound at DRAM-resident sizes (≈1 flop per
  ~24 bytes), so the win is concentrated in cache-resident data and narrow dtypes;
  DRAM-sized ops converge to the bandwidth limit regardless of lane width.
- A true wide-register (YMM/ZMM) body for the 32/64-bit dtypes needs an
  AVX2/AVX-512-targeted multiversioned clone with runtime CPU dispatch — the
  #944 facility plus the I#841 LTO target-feature exemption the matmul
  `_mvsimd_avx512` microkernel already uses — tracked as a follow-up under the
  ISA-accel facility [lang/1721-complex-array-op-guards](1721-complex-array-op-guards.md)'s
  sibling perf work (#139). This decision does not attempt it.

<!-- Follow-on to #896 (vectorized broadcast element-wise kernel) under the
closed arrays-perf epic #914. -->
