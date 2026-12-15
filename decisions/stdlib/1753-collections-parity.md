---
title: "collections mappings and deque compatibility"
status: Accepted
issue: 1753
date: 2026-12-15
domain: stdlib
supersedes: 972
---

# Collections mappings and deque compatibility

`collections.Counter`, `defaultdict`, `OrderedDict`, and `ChainMap` use
typed prelude structs. `collections.deque` aliases the built-in `deque[T]`
ring buffer. Constructors and method calls use the normal Zap argument grammar.

- `Counter(items)` tallies an iterable. `update` and `subtract` take iterables,
  counters, and `dict[K, int64]` counts. Keep the existing
  `subtract(key, n=1)` form when the argument has the counter's key type.
  Use `subtract_items` to pass an iterable that also has the key type.
  `get(key, fallback=0)` preserves the existing zero default. Comparisons
  treat a missing key as zero. Multiset arithmetic filters non-positive
  results after combining signed counts. `most_common()` returns all
  entries and `most_common(n)` returns empty for non-positive limits.
- `defaultdict(factory, base={})` makes a shallow copy of an optional input
  dictionary. Only a subscript read calls the factory. `get(key)` returns
  `Optional[V]` and `get(key, fallback)` returns `V`.
- `OrderedDict(items=[])` takes key/value pairs. Reassigning a key keeps
  its position. A dictionary indexes the linked order entries, so moving,
  deleting and popping an endpoint take amortized constant time. Missing
  subscripts and removals raise `KeyError`. Equality between two ordered
  maps includes the key order.
- `ChainMap[K, V](m1, m2, ...)` takes variadic dictionaries. Each layer
  remains live, and mutations through the view affect its first layer.
  The empty constructor makes one fresh dictionary. `new_child` adds a layer
  and `.parents` exposes the remaining layers.
- `deque[T](iterable, maxlen=n)` holds any list-compatible element type. The
  optional bound counts stored items and a zero bound discards appends.
  Negative bounds raise `ValueError`. Negative indices are relative to the
  right. Bounded insertions into a full deque raise `IndexError`. Concatenation
  and repetition keep the left deque's bound. `.maxlen` is `Optional[int64]`.
  Deque and mapping iteration use snapshots.

Struct truthiness uses `__bool__`, then `__len__`. Indexed augmented
assignment evaluates the receiver and key once. Structs with `__delitem__`
can handle `del x[key]`. Rich comparison dunders let counters express a
partial order while retaining `__cmp__` for total orders.

See [Python differences](../../docs/PYTHON_DIFFERENCES.md#collections-1753)
for iteration order, typed defaults, and display differences.
