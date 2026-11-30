# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: vars_basic_1732 ===
# `vars(obj) -> dict[str, Any]` (epic #1724, issue #1732,
# decisions/lang/1724-any-type.md point 10 — the final sub-issue of the `Any`
# epic). `vars` snapshots an `@reflect` object's data fields into a string-keyed
# dict whose values are boxed `Any`. Every data field appears under its name and
# unboxes back to its own static type with `x as T`. Dict iteration order is
# unspecified (Zap's dict-order decision, #1066), so the snapshot is probed by
# key, never by iterating the dict.
@reflect
struct Point:
    float64 x
    float64 y
    str label
    int64 n
    bool ok

def c0_main():
    dict[str, Any] d = vars(Point(1.0, 2.0, "origin", 7, True))
    print(d["x"] as float64)
    print(d["y"] as float64)
    print(d["label"] as str)
    print(d["n"] as int64)
    print(d["ok"] as bool)
    print(len(d))

# === case: vars_empty_1732 ===
# `vars` on an empty `@reflect` struct yields an empty dict (epic #1724, issue
# #1732): the field set is empty, so no entries are inserted.
@reflect
struct Empty:
    pass


def c1_main():
    dict[str, Any] d = vars(Empty())
    print(len(d))
    print(hasattr(Empty(), "x"))

# === case: vars_nested_1732 ===
# `vars` boxes a nested struct field as an `Any` holding the nested struct — it
# is NOT flattened into the nested struct's own fields (epic #1724, issue
# #1732). The nested type need not itself be `@reflect`; only the receiver of
# `vars` must opt in.
struct Inner:
    int64 v
    str name

@reflect
struct Outer:
    Inner inner
    str tag

def c2_main():
    Inner i = Inner(42, "deep")
    dict[str, Any] d = vars(Outer(i, "t"))
    print(len(d))
    # The "inner" value unboxes back to the whole `Inner` struct, not to `v`.
    Inner got = d["inner"] as Inner
    print(got.v)
    print(got.name)
    print(d["tag"] as str)

# === case: vars_snapshot_1732 ===
# `vars` returns an independent read-only snapshot, not a live view (epic
# #1724, issue #1732). Two directions prove independence: writing to the
# returned dict does not write back to the object, and mutating the object
# after the call does not change the already-taken snapshot.
@reflect
struct Box:
    int64 n
    str s

def c3_main():
    Box b = Box(1, "a")
    dict[str, Any] d = vars(b)

    # Writing to the returned dict does not write back to the object.
    d["n"] = Any(99)
    print(d["n"] as int64)
    print(b.n)

    # Mutating the object after the snapshot does not change the snapshot: each
    # field was copied into its `Any` box at the time of the call.
    setattr(b, "n", Any(7))
    print(b.n)
    print(d["n"] as int64)

def main():
    print("== case: vars_basic_1732 ==")
    c0_main()
    print("== case: vars_empty_1732 ==")
    c1_main()
    print("== case: vars_nested_1732 ==")
    c2_main()
    print("== case: vars_snapshot_1732 ==")
    c3_main()
