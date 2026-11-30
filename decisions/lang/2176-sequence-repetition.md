---
title: Sequence repetition `str`/`bytes`/`list[T]` `* int`
status: Locked
issue: 2176
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Sequence repetition with `*`

**Status:** Locked. Closes the parity gap in #2176 (part of the Python-parity
epic #2171). `*` was numeric-only: `str * int`, `int * str`, `list * int`,
`int * list` all rejected at check time with `error[ZAP4012]: arithmetic needs
numbers`, where CPython repeats the sequence (`"ab" * 3 == "ababab"`,
`[0] * 3 == [0, 0, 0]`, with the count on either side). The issue was labelled
`design-decision`; the maintainer has directed CPython-parity, recorded here.

## Decision

`seq * n` and `n * seq` repeat a `str`, `bytes`, or `list[T]` sequence `n`
times, matching CPython's sequence-repetition semantics:

- The result is a **new** value of the **same type** as the sequence operand,
  never aliasing or mutating it.
- The repeat is a **shallow** copy: each element word / payload byte is copied.
  For a `list[T]` of references (`list[str]`, nested `list[list[...]]`, structs)
  the element **references** are copied, so `[[0]] * 3` yields three positions
  holding the *same* inner list — CPython's well-known aliasing gotcha,
  reproduced exactly.
- `n <= 0` yields an empty sequence (`"x" * 0 == ""`, `[1] * -2 == []`).
- The count may be any integer type **except `bigint`**: a repeat count that
  large is not materializable, and the runtime takes an `int64`. CPython itself
  raises `OverflowError` for such a count; Zap raises a catchable `MemoryError`
  when `len * count` overflows `int64`.
- Augmented `s *= n` / `xs *= n` rebinds the target to the repeated value
  (reached through `aug_combine`), observably identical to CPython.

`*` between a sequence and a non-integer operand (`"a" * 1.5`), or between two
sequences (`"a" * "b"`, `[1] * [2]`), remains a type error (`ZAP4012`) — the
error message now points at the supported form (two numbers, or a
str/bytes/list and an integer count) rather than "arithmetic needs numbers".

## Representation (reuse)

No new ZIR `Inst` variant and no new codegen arm. sema's `arith_result` `Mul`
case accepts the sequence/count pairing and types the result as the sequence;
IR lowering adds a repetition arm ahead of the numeric fall-through (mirroring
the `list[T] + list[T]` concat arm, #2173) that dispatches to two runtime
helpers:

- `zap_str_repeat(s, count)` serves both `str` and `bytes` — they share the
  one-buffer `ZapStr` layout (`str` lowers to `Ty::Ptr`, `bytes` to
  `Ty::Bytes`), so one helper builds the repeated buffer for both; the caller
  types the result.
- `zap_list_repeat(list, count, kind)` copies the operand's elements `count`
  times by the element-kind tag (0 = plain `i64` word, 1 = `f64`, 2 = pointer
  word), taken from `Elem::val_suffix` (the same tag `zap_vartuple_concat`
  uses), so every list element kind is handled.

Both allocate a fresh value and may raise `MemoryError` on an `int64` overflow,
so lowering emits them as **throwing calls** (invoke), letting a surrounding
`try/except` catch the overflow. Each produces an `Inst::Call`/invoke with a
`dest`, already treated as a GC root by `inst_dest`, so the fresh value — and
the reference elements copied into a repeated list — stay traced.

## Consequences

- `str`/`bytes`/`list[T]` repetition is a supported, parity-correct operation;
  one entry for the conformance matrix (#1212).
- Two small runtime helpers, two codegen declarations, one sema arm, one
  lowering arm. No new `Inst`, no `zaprt.c` fragment split touched.
- Covered by the CPython differential fixtures `tests/diff/seq_repeat.zap`
  (str + list: both operand orders, counts 1/0/negative, empty sequence,
  operand unmutated, `list[str]`, repeat chained with concat, nested-list
  shallow-copy aliasing, augmented `*=`) and `tests/diff/seq_repeat_bytes.zap`
  (bytes, probed by length/indexing/equality since Zap's `print(bytes)` repr
  diverges from CPython — a pre-existing documented divergence).
