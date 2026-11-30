# Typed `getattr(p, "f")` (#2191): when the attribute name is a
# compile-time-constant string literal and the receiver is a plain
# (non-`@reflect`) struct, `getattr` is exactly the typed field read `p.f` — the
# field's real static type, with no `@reflect` opt-in and no `Any` box. A
# `value struct` receiver takes the same typed read.
struct Inner:
    int64 v

struct P:
    int64 x
    str label
    Inner inner

value struct V:
    int64 a
    int64 b

def main():
    P p = P(10, "hello", Inner(7))
    int64 a = getattr(p, "x")  # typed int64, no unbox
    str s = getattr(p, "label")  # typed str
    Inner i = getattr(p, "inner")  # typed struct, a further field read works
    print(a)
    print(s)
    print(i.v)
    print(getattr(p, "x") + 5)  # flows straight into int64 arithmetic

    V vv = V(3, 4)
    int64 b = getattr(vv, "b")  # a value struct reads typed too
    print(b)
