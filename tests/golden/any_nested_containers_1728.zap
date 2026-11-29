# Nested containers under `Any` (epic #1724, issue #1728): a `list[Any]` whose
# elements are themselves a `list`, a `dict`, and a struct. Each heap-shaped
# payload is boxed into `Any` as a heap pointer (`AnyDesc::List`/`Dict`/struct),
# so the `Any` cell traces into the nested collection, and the nested
# collection traces its own elements. Unbox each element back to its concrete
# container type and read through it.
struct Point:
    int64 x
    int64 y

def main():
    list[Any] xs = [Any([1, 2, 3]), Any({"k": 10}), Any(Point(4, 5))]
    auto inner = xs[0] as list[int64]
    print(len(inner))
    print(inner[2])
    auto d = xs[1] as dict[str, int64]
    print(d["k"])
    auto p = xs[2] as Point
    print(p.x + p.y)
