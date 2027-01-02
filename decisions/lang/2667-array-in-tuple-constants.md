---
title: Membership on arrays and bytes-like types, and folded fixed-tuple constants
status: Accepted
issue: 2667
pr:
date: 2027-01-02
domain: lang
supersedes:
superseded-by:
---

# Membership on arrays and bytes-like types, and folded fixed-tuple constants

**Status:** Accepted (maintainer decisions on #2667 and #2672, epic #2645).
Amends the `in` row and the fixed-tuple cells of
[lang/2637](2637-capability-table.md), and the byte-probe rule of
[lang/2668](2668-view-index-slice-iter.md). Closes #2667, #2672, #2679, #2699
and #2700.

## Context

After CAP-1..4 three capability-table cells still diverged from Python:

- `x in a` on a numeric `array` was a sema reject, "not supported yet" (#2667).
- A fixed-tuple slice bound (#2672) and a fixed-tuple index (#2699) had to be
  a non-negative integer literal (the slice bound also took a negative
  literal). `t[True:]`, `t[-1]`, `t[1 + 1]` and `t[len(t) - 1]` were ZAP4051,
  although D-0049 only asks for a *compile-time-constant* index and CPython
  accepts every one of them.
- An integer byte probe outside 0..=255 (`256 in b"ab"`) was `False`; CPython
  raises `ValueError: byte must be in range(0, 256)` (#2679). And the
  bytes-like containers took only some of the bytes-like subsequence probes
  CPython takes (`b"a" in bytearray(...)`, `bytearray(...) in b"..."`, a
  `bytesview` probe into `bytes`), and no `bool` byte probe (#2700).

## Decision

### `x in a` on an array (#2667, Option A)

`x in a` is NumPy's `ndarray.__contains__`, `(a == x).any()`, over every
element of every axis. It is one runtime scan, `zap_array_contains(a, kind, iv,
fv)`, that reads a strided view in place and never raises.

- **Probe.** A real scalar: any fixed-width integer, an untyped integer
  literal, a float or a `bool`. An integer element compares exactly with an
  integer probe: a negative probe never equals a `uint64` element, and a
  `uint64` probe above `INT64_MAX` never equals a signed one. If either side is
  a float, both compare as `float64`, so NaN is never found and `-0.0 == 0.0`.
  A complex element equals a real probe when its imaginary part is 0.
- **Rejected probes (ZAP4021).** An array probe: NumPy broadcasts it, which is
  element-wise comparison, not membership, so the message points to
  `any(a == b)`. Also a `complex`, `bigint`, `str`, `char` or any other
  non-real probe. `Optional[array]` is still ZAP4102.

### Fixed-tuple constants (#2672 option (c) as far as sema can fold, #2699)

The position of a fixed-tuple index or slice bound decides the result type,
so it must be known at compile time. It is now any expression the shared folder
`cap::const_tuple_int` folds:

- an integer literal of any radix that fits `int64`, and `True` / `False`
  (1 / 0);
- unary `-` and `+`;
- `+ - * // % **` over folded operands, with Python's floor division and
  modulo. A zero divisor, a negative exponent or an `int64` overflow does not
  fold;
- `len(name)` where `name` is a fixed-tuple local, parameter or module global
  (its arity).

Everything else is still ZAP4051: a variable, a call, a shift, a bitwise
operator or a comparison. A float-valued bound such as `2 ** -1` fails the
slice-bound rule first (ZAP4024). Zap has no `bool` arithmetic, so
`True + True` is ZAP4012 in any position. A folded index counts from the end
when it is negative (`t[-1]` is the last field), and one that is out of range
is ZAP4050 (`tuple index -5 out of range for a 4-element tuple`).

Sema and lowering both call the one folder, and `cap::static_tuple_index`,
next to the existing `cap::static_slice_indices`. So the fields sema types the
result with are exactly the fields lowering reads.

The comptime evaluator (#1250) runs during monomorphization, after sema, so it
is not consulted. `const` module globals do not fold. If comptime folding later
reaches sema, this folder is the single place to extend.

### Byte probes (#2679, #2700)

The probe rule of the byte-like and array `in` strategies is now a table cell,
`cap::contains_probe_cap(strategy, ProbeShape)`. Both stages read it on their
own probe type (`sema_probe_shape`, and `probe_shape` in lowering).

| Probe | `bytes`, `bytearray`, `bytesview` | `array` |
|---|---|---|
| an integer | a byte-value scan; outside 0..=255 raises `ValueError` | a scalar scan |
| `bool` | the byte value 0 / 1 | a scalar scan |
| a float | ZAP4021 | a scalar scan |
| `bytes` / `bytearray` / `bytesview` | a subsequence search | ZAP4021 |
| an array | ZAP4021 | ZAP4021, pointing to `any(a == b)` |
| anything else | ZAP4021 | ZAP4021 |

- **Range check.** Lowering calls `zap_byte_probe_check(v)` (it raises, so it
  is `invoke`d) before the scan, so the check also fires on an empty container,
  as in CPython. A `bool` or `uint8` probe always fits and is not checked. A
  `uint64` above `INT64_MAX` is out of range. A constant out-of-range probe is
  not a compile error: it is a catchable runtime `ValueError`, like every other
  value.
- **Subsequence.** `bytes in bytes` is unchanged (`zap_str_contains`). Every
  other bytes-like pair searches with `zap_strview_contains`; a `bytearray`
  side is read through a `bytes` snapshot (`zap_bytearray_to_bytes`), since
  its buffer is not a `ZapStr`.
- **`bytesview`.** A `bytesview` keeps following `bytes` rather than
  `memoryview`. CPython's `256 in memoryview(b)` is `False` and
  `bytearray(b"a") in memoryview(b)` is `False`. Zap raises `ValueError` and
  searches the subsequence, as for the `bytes` the view windows. This is
  listed in docs/PYTHON_DIFFERENCES.md.

## Alternatives rejected

- **Keep rejecting `x in array`** (Option B of #2667). NumPy users expect it,
  and the scan is a single loop over the existing stride-aware element
  addressing.
- **Element-wise `in` for an array probe.** NumPy's result for `b in a` with an
  array `b` is `(a == b).any()` after broadcasting, which is rarely what
  "membership" means, and the explicit form already compiles.
- **Literals and `bool` only** (option (b) of #2672). `t[len(t) - 1]` and
  `t[-1]` are the common Python idioms. A pure syntactic folder shared by both
  stages costs little and cannot make the stages disagree.
- **A compile-time error for a constant out-of-range byte probe.** CPython
  raises at run time. A compile error would make a test such as
  `try: 256 in b except ValueError` impossible, and it would treat a literal
  differently from the same value in a variable.

## Consequences

- The table gains `ContainsStrategy::ArrayScan`, `ProbeShape`, `ProbeUse`,
  `ProbeReject`, `contains_probe_cap`, `sema_probe_shape`, `const_tuple_int`
  and `static_tuple_index`. The `IN_ARRAY` reject is gone.
- New runtime entry points: `zap_array_contains` (array.inc.c, a plain call)
  and `zap_byte_probe_check` (bytearray.inc.c, raises). Both are declared in
  codegen `declare_rt`.
- `zap ir` changes only for programs that use these forms: an integer probe
  into a bytes-like value now calls `zap_byte_probe_check`, and formerly
  rejected programs now lower.
- Tests: the grid (`crates/sema_types/src/cap/tests.rs`: the `in` cell, the
  probe grid, the folder against Python on a grid), `crates/sema/tests/cap_table_2667.rs`,
  `crates/ir/tests/cap_table_2667.rs`, and the `cap_membership_2667` golden.
  The `cap_views_2668` golden no longer pins `256 in w` as `False`.
