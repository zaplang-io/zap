# `vars` returns an independent read-only snapshot, not a live view (epic
# #1724, issue #1732). Two directions prove independence: writing to the
# returned dict does not write back to the object, and mutating the object
# after the call does not change the already-taken snapshot.
@reflect
struct Box:
    int64 n
    str s

def main():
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
