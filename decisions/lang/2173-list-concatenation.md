---
title: list[T] + list[T] concatenation
status: Locked
issue: 2173
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# `list[T] + list[T]` concatenation

**Status:** Locked. Fixes the codegen ICE in #2173 (part of the parity epic
#2171). sema already accepted `+` on two `list[T]` operands (`arith_result`
returns the list type), but IR lowering had no list arm and fell through to the
generic numeric `+`, which `ptrtoint`-adds the two list header pointers — the
compiler then panicked in inkwell (`Found PointerValue but expected the IntValue
variant`). The repro `print([1, 2] + [3, 4])` crashed `zapc` where CPython
prints `[1, 2, 3, 4]`.

## Decision

`list[T] + list[T]` concatenates into a **new** `list[T]` whose elements are the
left operand's followed by the right's — CPython sequence `+` semantics. The
concatenation is a **shallow** copy: each element word is copied (for a
reference element — `str`, a nested collection, a struct — the reference is
copied, not the pointee), and the result never aliases or mutates either
operand. Both operands must have matching element types (sema already types the
result as the left list; two lists of different element types is a pre-existing
loose spot shared verbatim with `tuple[T] +`, tracked separately).

Augmented `a += b` on a list reaches the same lowering through `aug_combine`
(no in-place extend arm for lists), so it rebinds `a` to the concatenated list —
observably identical to CPython's in-place `list.extend`.

## Representation (reuse)

A `list[T]` and a `tuple[T]` share the same underlying `ZapList` buffer, so list
concatenation reuses the tuple-concat runtime `zap_vartuple_concat(a, b, kind)`
(#1475) verbatim — it allocates a fresh buffer and copies both operands'
elements by the element-kind tag (0 = plain i64 word, 1 = `f64`, 2 = any pointer
word). The tag is derived from the element's physical word (`Elem::val_suffix`),
which classifies every list element kind: ints / `bool` / `char` / enum (word),
`f64`, and all pointer-word kinds (`str`, `bytes`, nested collections, structs,
`complex`, function values). No new runtime entry point, no new ZIR `Inst`
variant: the fresh list is produced by an `Inst::Call` with a `dest`, which
`inst_dest` already treats as a GC root, so the result is traced like any other
heap list.

## Consequences

- No new runtime, no new codegen arm, no `zaprt.c` fragment changes (only the
  `zap_vartuple_concat` doc comment now notes it serves both lists and tuples).
- Covered by the CPython differential fixture `tests/diff/list_concat.zap`:
  non-empty + non-empty, empty on either side, both empty, operands left
  unmutated, a left-associative three-way chain, `list[str]`, nested
  `list[list[int64]]`, and augmented `a += b` (including `acc += acc`).
