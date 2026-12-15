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
partial order while retaining `__cmp__` for total orders. When the left
operand has no applicable rich comparison, the right operand's mirror is
tried (`a > b` calls `b.__lt__(a)`), as in Python.

Review follow-ups:

- `Counter(mapping)` is a compile error for every mapping kind. The mapping
  constructor stays unprovided (#972), and tallying the keys would silently
  give each key a count of one. `update` and `subtract` add the values of any
  mapping kind as counts.
- The one-argument `get(key)` returns `Optional[V]` only on defaultdict,
  OrderedDict and ChainMap. A user struct's own `get` is never redirected.
- Argument names follow CPython: `get`, `defaultdict(factory, mapping)` and
  `OrderedDict(pairs)` are positional-only, and `ChainMap.new_child` takes `m`.
  `most_common` accepts `None`.
- Equality between two defaultdicts, OrderedDicts or ChainMaps is expanded
  where `==` is used, not as a generic `__eq__` method. Every method of a
  generic prelude struct is instantiated for each type argument, so a method
  would require `==` of value types that are never compared.
- `ChainMap` adds `values`, `pop`, `popitem`, `clear`, `setdefault`, `update`,
  `copy` and a `ChainMap(...)` representation. Every mutation targets the
  first layer in place.
- `q += iterable` extends a deque and `q *= n` repeats it in place, so aliases
  observe the change, matching `deque.__iadd__` and `deque.__imul__`.
- A value that does not fit a monomorphized method's parameter or result is
  reported at the expression with its source type names. Lowering errors can
  carry a source span for this purpose.

See [Python differences](../../docs/PYTHON_DIFFERENCES.md#collections-1753)
for iteration order, typed defaults, and display differences.
