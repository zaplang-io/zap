---
title: Range expressions produce immutable indexable values
status: Accepted
issue: 1872
pr: 2349
date: 2026-12-08
domain: lang
supersedes:
superseded-by:
---

# Range expressions produce immutable indexable values (#1872)

## Decision

A `range(stop)`, `range(start, stop)`, or `range(start, stop, step)` call
can be saved as a value. The defaults are `start=0` and `step=1`, and the
end is exclusive in either direction. Values and bounds are `int64`.
A zero step raises `ValueError`.

```zap
auto evens = range(0, 10, 2)
print(len(evens))  # 5
print(evens[-1])  # 8
for number in evens:
    print(number)
```

An index returns an `int64`. A negative index counts from the end, and an
out-of-range access raises `IndexError`. A length greater than the maximum
`int64` raises `OverflowError` when read with `len` or when an operation
needs that length, such as iterating a stored range or bisecting with a
default upper bound. Direct `for x in range(...)` retains its counting loop.

## Rationale

Binary search over a range needs constant-time indexing without building a
list of its elements. The runtime stores only start, step, and count. It
computes the distance and count as unsigned 64-bit quantities so endpoints
at opposite ends of the signed range work on every supported target.
Indexing then computes the selected value from the same metadata.
