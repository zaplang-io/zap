---
title: A `char` compares with a `str` by value; dead `match` literals are ZAP4099
status: Locked
issue: 2541
pr:
date: 2026-12-22
domain: lang
supersedes:
superseded-by:
---

# A `char` compares with a `str` by value

**Status:** Locked (maintainer decision on #2541)

## Context

Indexing or iterating a `str` yields a `char` (SPEC: string indexing), and Zap
has no char literal (DECISIONS.md, "Char: no dedicated char literal"). Python
has no char type: `s[i]` there is a one-codepoint `str`. Ported code therefore
writes `ch == "/"`.

Before #2541 that comparison type-checked and lowered to a constant `False`.
The #2179 cross-type `==` rule (heterogeneous equality never raises; provably
unequal kinds fold to a constant) classed a `char` as a *number*, and a number
never equals a string. The same gap covered `!=`, `Optional[char]` operands,
`match c: case "/"` (an arm that never ran), `ch in list[str]` and
`"/" in list[char]`, and `list[char] == list[str]`. Ordering (`ch < "z"`),
`ch in "abc"`, `ch in set[str]` and `ch in dict[str, _]` failed in lowering
with an unlocated ZAP6001 / ZAP4001. The ElementPath parser of #2528 scanned
paths with `ch == "/"`, so every path holding `/`, `[` or `=` was silently
rejected; the fault surfaced only when the merge queue ran the golden.

The scan for #2541 found no live char-vs-str comparison in the tree (all 764
tracked `.zap` files, bundled stdlib modules and preludes, checked with an
instrumented compiler). Three places already worked around it with `str(ch)`
(shlex, the XML prelude, the parser prelude).

Options weighed:

1. Reject char vs str with a fix-it (`str(ch) == "/"`). Strict, but ported
   Python stops compiling.
2. Accept only one-codepoint string literals against a `char`; error otherwise.
3. Value semantics: a `char` compares as the one-codepoint `str` it renders to,
   exactly as Python behaves.

## Decision

1. **Value semantics (option 3).** In every comparison a `char` behaves as the
   one-codepoint `str` it renders to (`str(ch)`):
   - `ch == s` is true iff `s` is exactly one codepoint equal to `ch`; `!=` is
     its negation. `ch == "ab"` and `ch == ""` are plain `False` (no diagnostic).
   - `< <= > >=` and chained comparisons order `str(ch)` against `s`
     codepoint-lexicographically (D-0025).
   - `ch in s` / `s in ch` are substring tests; `ch in ch2` is equality.
   - Membership in a container of the other text type compares by value:
     `list`, fixed and variadic tuples, `deque`, `heap`, `set`, `oset` and
     `dict` keys, in both directions (`ch in set[str]`, `"/" in set[char]`).
   - `Optional[char]` / `Optional[str]` against the other text type, or against
     each other, compare their payloads by value (`None` equals only `None`).
     Ordering an `Optional` against the other text type is a located ZAP4012:
     an `Optional` orders only against its own payload type (#1368), so unwrap
     it first.
   - `list[char]` against `list[str]` (and `deque`) compare element-wise by value,
     for both equality and ordering.
   - `match ch: case "/":` matches by value.
2. **A `char` against a number stays C style.** `ch == 47`, `ch < 100` and
   `ch in list[int]` keep comparing the codepoint, unchanged from before #2541
   (maintainer decision). `ord(ch)` / `chr(n)` remain the documented explicit
   spellings. Equality between the three kinds is therefore not transitive
   (`ch == "/"` and `ch == 47`, while `"/" != 47`); the maintainer accepted that.
3. **ZAP4099 — a `match` literal that can never equal the scrutinee is a compile
   error.** Families: numbers (ints, floats, `bool`, `complex`) equal numbers;
   text (`str`, `char`) equals text; `bytes`/`bytearray` equal bytes; a `char`
   is in both the text and number families. A `case` literal outside the
   scrutinee's families (`match n: case "a"`, `match s: case 1`,
   `match s: case b"a"`, `match b: case "a"`) is ZAP4099, located on the
   literal. Against a `char` scrutinee a string literal that is not exactly one
   codepoint (`case "ab"`, `case ""`) is ZAP4099 too. An `Optional[T]`
   scrutinee is checked against `T`; `case None` is untouched. This mirrors
   ZAP4074 (a comparison that is always constant is rejected) for the one place
   a dead comparison is never intended: a `match` arm.

## Implementation

- Lowering (`crates/ir/src/lower/operators.rs`, `char_text_binop`) normalizes a
  char/str pair at the top of `binop`, ahead of the #2179 rule:
  a one-codepoint string literal folds to its codepoint (no runtime call); a
  non-literal `str` is narrowed for `==`/`!=` and `char`-keyed probes with the
  new non-allocating runtime helper `zap_str_as_char` (returns the codepoint,
  or -1, which no `char` equals); ordering and substring tests widen the `char`
  with `zap_char_to_str`. The `Optional` arms of `try_cross_type_eq` and the
  element-wise list/deque comparisons route through the same rule.
- Sema adds ZAP4099 (`check_pattern`), the `Optional` ordering ZAP4012, and
  admits a char/str pair in `heap`/`deque` membership.

## Consequences

- Ported Python that compares `s[i]` with a one-character string now behaves as
  in Python; the `str(ch)` workarounds are no longer needed (left in place).
- A `char` is still not a `str` for typed APIs: `s.startswith(ch)`,
  `list[char].index("/")`, `d[ch]` / `d.get(ch)` on a `dict[str, _]`, and
  `list[str].append(ch)` keep their typed signatures (located errors, except
  the last, which fails unlocated in lowering: #2558).
- Equality between a `set`/`dict`/`oset`/fixed tuple of `char` and one of `str`
  was still rejected in lowering (loud, unlocated): #2559, resolved by the
  2026-12-23 amendment below.

## Python parity

Matches CPython for every char/str form above. Diverges for char vs int
(Python: `"/" == 47` is `False`, `"/" < 47` raises `TypeError`; Zap compares
the codepoint) — recorded in `docs/PYTHON_DIFFERENCES.md`.

## Amendment 2026-12-23: containers of `char` and of `str` (#2559)

The rule extends to every container comparison, with no new design choice:
a container of `char` compares with the same container of `str` exactly as
Python compares the two containers of one-character strings.

- `set[char]` against `set[str]`: `==`, `!=` and the subset/superset orders
  `< <= > >=`. Each member of the walked set is re-keyed to the other side's
  member kind (`zap_char_to_str`, or `zap_str_as_char`) before the hash probe;
  a `char` hashes as an `i64` word and a `str` by its bytes, so a direct probe
  could never match. The map is one-to-one on the members it can find (a `str`
  that is not one codepoint narrows to -1, which no `char` equals), so the
  equal-length-plus-membership argument still holds.
- `dict` keys likewise (`dict[char, V] == dict[str, V]`, in either order and
  with `char`/`str` values). A `char` value is read back as its `i64` word,
  so it is narrowed before the value `==`, as list elements are; without that
  `dict[K, char] == dict[K, str]` was a constant `False`.
- `oset` compares element by element through `==`, like a `list` (#2541), so
  osets of different element kinds no longer need to match.
- Fixed tuples of different layouts compare field by field through `==` and
  order field by field through `<`/`>`: `("a", 1) == (s[0], 1)` is `True`.
  This is Python's sequence rule in general: different lengths are never
  equal, and when the shared fields are equal the shorter tuple sorts first
  (`(1, 2) < (1, 2, 3)`); `(1, 2) == (1.0, 2)` is `True`.
- A tuple probe of another text layout (`("a", 1) in set[tuple[char, int64]]`,
  or a `dict` key test) is rebuilt by value in the key's layout before the
  probe.
- `Optional` operands: two `Optional`s of one container kind with different
  element types (`Optional[set[char]] == Optional[set[str]]`) are equal when
  both are `None` or both payloads are equal; an `Optional` container against
  a bare container of another element type compares the payload by value.
  Both forms used to lower silently wrong (a "both None" test, and a
  reinterpretation of one tuple layout as the other).
- Nested containers follow, since every element, key and value pair goes
  through the same `==`. List membership and `list.index`/`count`/`remove`
  now read an element back at its full type: a nested collection or tuple
  element used to be read as a `str`, so `[1] in [[1]]` was a constant `False`
  (#2588).

Out of scope, tracked separately: ordering operands sema never checks
(`1 < "a"`, #2589), and `set`/`dict` equality across other key kinds
(`set[int64] == set[float64]`, #2590).
