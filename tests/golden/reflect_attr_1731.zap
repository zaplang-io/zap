# Runtime-name getattr/setattr/hasattr over an `@reflect` type (epic #1724,
# issue #1731, decisions/lang/1724-any-type.md point 10). The attribute name is
# a runtime `str` and the value crosses the dynamic boundary as `Any`. A miss
# raises a catchable `AttributeError` (flat `⊂ Exception`).
@reflect
struct Point:
    float64 x
    float64 y
    str label

def main():
    Point p = Point(1.0, 2.0, "origin")

    # getattr with a RUNTIME name (bound to a variable, not a literal), unboxed
    # to the field's static type.
    str fx = "x"
    print(getattr(p, fx) as float64)
    print(getattr(p, "label") as str)

    # hasattr: present (runtime and literal name) and absent.
    print(hasattr(p, "y"))
    print(hasattr(p, fx))
    print(hasattr(p, "z"))

    # setattr stores through the field table; read it back, and confirm the
    # literal-name field access sees the same mutation.
    setattr(p, "x", Any(10.0))
    setattr(p, "label", Any("moved"))
    print(getattr(p, "x") as float64)
    print(p.label)

    # Miss -> catchable AttributeError, by its own type and by the base.
    try:
        Any vz = getattr(p, "z")
        print(vz as float64)
    except AttributeError as e:
        print(e)
    try:
        setattr(p, "w", Any(0.0))
        print("unreachable")
    except Exception:
        print("base caught")
