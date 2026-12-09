---
title: Heap ordering, selection, and merge
status: Accepted
domain: stdlib
date: 2026-12-09
issue: 1873
---

# Heap parity (#1873)

This decision extends [D-0057 and D-0236](../../DECISIONS.md) and the
[catchable empty replace contract](../lang/1579-heap-replace-catchable.md).

- `heap[T]()` and `heap[T](list[T])` own their storage. The latter copies
  the list and heapifies in linear time. `cmp="max"` reverses the priority.
  Scalar elements keep their types. Bytes use lexicographic byte comparison.
  Fixed tuples compare their fields in order, including nested tuples.
  Every compared field must be orderable. Float NaN sorts greatest, including
  in tuple fields. An ordered struct uses its `__cmp__`.
- `push(x)`, `replace(x)` and `pushpop(x)` take one element. `pop()`,
  `peek()`, `replace(x)` and `pushpop(x)` return `T`. Empty `pop`,
  `peek` and `replace` raise `IndexError`. Empty `pushpop` returns `x`.
- `x in h` and `h.remove(x)` use element equality. Removal deletes one
  matching element and raises `ValueError` when absent. `h.copy()` is
  shallow and preserves direction. `h.clear()` empties the heap.
  `h.extend(iterable)` reads the input and heapifies the combined contents
  in linear time. Self-extension duplicates the current contents.
- `str(h)`, `repr(h)`, f-strings, and `print(h)` render the same priority
  snapshot as `list(h)`. Direct heap equality is undefined. Compare
  `list(a) == list(b)` for ordered snapshots, or use `is` for identity.
- `heap.nlargest(n, iterable, key=None)` and
  `heap.nsmallest(n, iterable, key=None)` return `list[T]`. The count accepts
  machine integers. It is clamped to the input length, and a
  nonpositive count returns an empty list without advancing the input.
  A selector takes one `T` and returns an orderable key. Named functions,
  typed closures, contextually typed lambdas, `len`, `abs`, and method
  references are supported. `None` uses the elements' own order.
  Inputs tie in iteration order. Keyed selection reads from a materialized
  snapshot so callbacks that mutate the original list cannot invalidate it.
- `heap.merge(*iterables, key=None, reverse=False)` is an iterator over
  sorted inputs with a common element type. Supply each iterable as a
  positional argument. With `reverse=True`, each input must be descending.
  Ties preserve order within each input and then favor the earlier input.
  On the first step, merge fetches one head from each input. Each subsequent
  step advances the previously selected input, so the iterator can merge
  streams of unbounded length with one buffered head per input.

See #1874 for type checking, #1875 and #1876 for element types,
#1877 and #1878 for top-K, #1879 for merge, and #1880 for the collection API.
