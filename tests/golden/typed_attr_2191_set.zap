# Typed `setattr(p, "f", v)` (#2191): a compile-time-constant name on a plain
# struct is exactly the field store `p.f = v` — a bare value, NOT an `Any` box
# (the dynamic `@reflect` form requires `Any(v)`). The stored value reads back
# with its real type, through either `getattr` or direct field access.
struct P:
    int64 x
    str label

def main():
    P p = P(1, "old")
    setattr(p, "x", 42)  # exactly `p.x = 42`
    setattr(p, "label", "new")  # exactly `p.label = "new"`
    print(getattr(p, "x"))  # typed read-back
    print(getattr(p, "label"))
    print(p.x)  # and direct access agrees
    print(p.label)

    setattr(p, "x", getattr(p, "x") + 100)  # read-modify-write
    print(p.x)
