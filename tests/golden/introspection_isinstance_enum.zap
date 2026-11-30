# static-receiver `isinstance(enumvalue, T)` (#2190): a statically-typed enum
# value's test is decided from its known enum type — true iff `T` is that same
# enum, or an interface the enum conforms to. A tier-1 enum is a bare
# discriminant with no runtime descriptor, so the outcome is folded to a
# compile-time constant (the same `const_bools` channel `issubclass` uses)
# rather than a descriptor compare; a tier-3 enum folds the same way. Prints
# `True`/`False` like the other `isinstance` forms. Each call raises the
# non-fatal ZAP5142 "statically decidable" advisory, suppressed per-site with
# `# noqa` so this fixture pins runtime output without warning noise.
interface Named:
    def tag(self) -> int64

enum Color:
    Red
    Green
    Blue

enum Mood:
    Happy
    Sad

enum Shape:
    Dot
    Box(int64 w)

    def tag(self) -> int64:
        return 1

def main():
    Color c = Color.Green
    print(isinstance(c, Color))  # noqa: ZAP5142
    print(isinstance(c, Mood))  # noqa: ZAP5142
    print(isinstance(c, int64))  # noqa: ZAP5142

    # Tier-3 (data-carrying) enum against its own type and an interface it
    # conforms to.
    Shape s = Shape.Dot
    print(isinstance(s, Shape))  # noqa: ZAP5142
    print(isinstance(s, Named))  # noqa: ZAP5142
    print(isinstance(c, Named))  # noqa: ZAP5142
