---
title: JSON DOM operations
status: Accepted
issue: 1812
pr: 2501
date: 2026-12-16
domain: stdlib
---

# JSON DOM operations

`JsonValue` exposes indexed access to object keys, array indices, and
string characters. Indexing a missing key raises `KeyError`. Array and
string indices may be negative and raise `IndexError` when out of range.
`get(key, default=JsonValue.Null)` supplies an object default.
`at(index)` is integer indexing in method form.

`as_null`, `as_bool`, `as_int`, `as_float`, `as_str`, `as_array`,
`as_object`, and `as_decimal` check the active variant and raise
`TypeError` for incompatible values. `as_int` returns a `bigint`.
`as_float` also converts integers. Array and object accessors return
the underlying collections.

Objects, arrays, and strings support length, membership, and iteration.
Object keys and string characters iterate as `JsonValue.Str` because
Zap's iterator needs one static element type. String needles can be
passed directly to membership. Equality compares object fields without
regard to order and arrays in order. Numbers compare by value across
the boolean, integer, float, and decimal variants without first rounding
large integers to floats. Cyclic comparisons finish by checking each
pair of containers along the current traversal once.

`str`, `print`, and interpolation use compact JSON with sorted keys.
The normal serialization checks also apply to this representation.
