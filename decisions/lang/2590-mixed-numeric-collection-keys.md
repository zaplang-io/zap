---
title: Mixed numeric keys in set and dict comparisons
status: Locked
issue: 2590
pr: 2597
date: 2026-12-23
domain: lang
---

# Mixed numeric keys in set and dict comparisons

Set equality, set subset and superset operators, and dict equality use exact
numeric key matching across the two collections' key types.
Integer-backed key kinds use their signed storage word.
This follows the numeric equality rules of
[#2179](2179-cross-type-equality.md) and the character codepoint rules of
[#2541](2541-char-str-value-comparison.md).

A signed integer and a `float64` match only if they represent the exact same
integer.
A fractional, infinite, or out-of-range float cannot match an integer key.
An integer that rounds to a different value when converted to `float64` cannot
match a float key.
Each probe uses the destination collection's own key representation and hash
table.
Dict values still use ordinary equality after their keys match.
Fixed tuple keys are re-keyed recursively into the destination layout, with an
exact conversion check on each numeric field.
Mixed unsigned or `float32` numeric tuple fields require an explicit conversion.

Collections whose key types are disjoint share no members, so equality holds
only when both are empty.
For sets with disjoint element types, the subset test holds exactly when the
candidate subset is empty.
Fixed tuple keys are disjoint when their arities differ or corresponding
fields have disjoint types.
Hash tables for user struct, Optional, variadic tuple, and existential
`Hashable` keys use their declared type's hash and equality. Comparison
operators require matching declared types for these keys. For example,
comparing a `set[Hashable]` directly with a `set[int64]` is a located type error.
Char/str keys and tuple keys with compatible text fields use the
[#2559 text conversion](2541-char-str-value-comparison.md).
The `issubset`, `issuperset`, and `isdisjoint` methods use these same probes
for set and iterable operands (#2604).
They can widen either input to `Hashable` or a compatible exception key type.
For example, `set[int64].issubset(set[Hashable])` and its mirrored
`issuperset` call box the same concrete keys.
