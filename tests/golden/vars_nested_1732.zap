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

def main():
    Inner i = Inner(42, "deep")
    dict[str, Any] d = vars(Outer(i, "t"))
    print(len(d))
    # The "inner" value unboxes back to the whole `Inner` struct, not to `v`.
    Inner got = d["inner"] as Inner
    print(got.v)
    print(got.name)
    print(d["tag"] as str)
