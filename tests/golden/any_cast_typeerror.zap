# A mismatched `x as T` downcast raises the new catchable `TypeError`
# (epic #1724, issue #1727): `TypeError ⊂ Exception` (flat, #1566 family),
# distinct from `ValueError` (Python-sibling semantics). The message names the
# actual and the expected type. This fixture pins that it is caught by
# `except TypeError` and by the base `except Exception`, but NOT by a sibling
# `except ValueError` — which lets it escape to the outer `except TypeError`.
def main():
    Any a = Any(42)

    auto caught = 0
    try:
        str s = a as str
        print(s)
    except TypeError as e:
        caught = 1
        print(e)
    print(caught)

    try:
        str s2 = a as str
        print(s2)
    except Exception:
        print("base caught")

    try:
        try:
            bool b = a as bool
            print(b)
        except ValueError:
            print("value caught (wrong)")
    except TypeError:
        print("type caught (correct)")
