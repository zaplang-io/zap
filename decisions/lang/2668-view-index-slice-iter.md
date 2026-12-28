---
title: Borrowed views read like their owning type (index, stepped slice, iteration, byte probe, conversions)
status: Accepted
issue: 2668
pr:
date: 2026-12-28
domain: lang
supersedes:
superseded-by:
---

# Borrowed views read like their owning type

**Status:** Accepted (maintainer decision on #2668 and #2670, epic #2645).
Amends the borrowed-view cells of
[lang/2637](2637-capability-table.md), and extends the read-only surface of
[lang/1082](1082-borrowed-bytes-strview.md) (`strview`) and
[lang/1106](1106-bytesview.md) (`bytesview`).

## Context

CAP-2..4 put the view shapes on the capability table and left four of their
read cells rejected: `v[i]` (#2668, after the #2655 miscompile), a stepped
slice `v[::k]` (#2670), iteration (#2676) and an integer probe `int in
bytesview` (#2677). The `str(v)` / `bytes(v)` conversions were also rejected
(#2678), although the `v[i]` reject message suggested them.

## Decision

A view reads its window `[off, off + len)` of the backing with the **owning
type's** rules. Every write stays rejected: a view is read-only.

| Operation | `strview` (like `str`) | `bytesview` (like `bytes`) |
|---|---|---|
| `v[i]` (#2668) | the `char` at a codepoint index | the byte at a byte index, an `int64` in 0..=255 |
| `v[a:b]`, `v[a:b:1]`, `v[a:b:None]` | a sub-view (unchanged, #2643) | a sub-view (unchanged) |
| `v[a:b:k]`, any other step (#2670) | an owned `str` copy | an owned `bytes` copy |
| `for x in v` (#2676) | `char`s | `int64` bytes |
| `x in v` | text probe (unchanged) | an `int` byte value, or a `bytes` / `bytesview` subsequence (#2677) |
| `str(v)` / `bytes(v)` (#2678) | an owned copy of the window | an owned copy; `str(w)` is the `b'…'` form `print(w)` shows |

- **Index.** Negative indexes count from the window's end. Out of range raises a
  catchable `IndexError` with the owning type's message. A `strview` index is a
  codepoint walk of the window, O(n) on a non-ASCII backing, the same cost as
  `str[i]`.
- **Stepped slice: copy out (Option B).** A view is one contiguous window with
  no stride, so a stepped slice copies the selected elements into an owned value.
  The result type follows the slice's **form**, which sema reads statically
  (`SliceForm`): an absent, literal-`None` or literal-`1` step is `Unit` (a view);
  any other written step, including a runtime value that happens to be 1, is
  `Stepped` (an owned `str` / `bytes`). A zero step raises a catchable
  `ValueError`.
- **Iteration walks the window in place.** No copy is made: the loop runs the
  owning type's cursor over the backing from the window's first byte to its
  end. The backing and the bounds are spilled across a `yield` like the `str` /
  `bytes` loops (I#453).
- **Byte probe.** `int in bytesview` follows `int in bytes`, including that a
  value outside 0..=255 is `False` today (CPython raises `ValueError`; filed
  for both as #2679). A `bool` probe is rejected, as for `bytes`.

## Alternatives rejected

- **Keep the rejects** (Option B of #2668, Option A of #2670). Users already
  convert with `.to_str()` / `.to_bytes()`; but `str` / `bytes` read these the
  Python way, and a view that cannot be indexed or iterated is a needless
  divergence from the type it windows.
- **Strided views** (Option C of #2670). A stride field changes every view
  operation, and every consumer that hands a contiguous `(ptr, len)` to C
  (net, tls, http, hmac, FFI) would need a copy path anyway. A UTF-8 `strview`
  cannot have a fixed byte stride at all. Other languages agree: Rust `&str` /
  `&[u8]` and C++ `string_view` / `span` are contiguous, and stepping is a lazy
  iterator (`step_by`, `views::stride`) or a copy; Go has no stepped slice;
  Python copies for `str`. Strided views exist only for fixed-width numeric
  buffers (NumPy, `memoryview` over the buffer protocol), which Zap's arrays
  already are (D-0030).

## Consequences

- The table gains `IndexGetStrategy::{StrViewCodepoint, BytesViewByte}`,
  `SliceGetStrategy::{StrViewCopy, BytesViewCopy}`,
  `IterStrategy::{StrViewCodepoints, BytesViewBytes}` and
  `ContainsStrategy::BytesViewProbe`; the reject constants `INDEX_VIEW`,
  `SLICE_VIEW_STEP` and `ITER_VIEW` are gone.
- New runtime entry points (`array.inc.c`): `zap_strview_index`,
  `zap_bytesview_index`, `zap_strview_slice`, `zap_bytesview_slice`,
  `zap_bytesview_has_byte`. Indexing and slicing raise, so lowering `invoke`s
  them.
- Tests: the grid (`crates/sema_types/src/cap/tests.rs`,
  `a_view_reads_like_its_owning_type`), `crates/sema/tests/cap_table_views_2668.rs`,
  `crates/ir/tests/cap_table_views_2668.rs`, and the `cap_views_2668` golden.
