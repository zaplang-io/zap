# static-receiver `isinstance(x, T)` (#1383): the #1727 runtime test extended to
# a statically-typed receiver, where Zap decides the answer from the value's
# known static type (a descriptor-identity compare). It prints `True`/`False`
# exactly like the `Any`-receiver form. Each call also raises the non-fatal
# ZAP5142 "statically decidable" advisory (on stderr) — suppressed per-site with
# `# noqa` so this fixture pins runtime output without warning noise.
struct Point:
    int64 x
    int64 y

struct Line:
    int64 a

def main():
    Point p = Point(1, 2)
    int64 n = 5
    print(isinstance(p, Point))  # noqa: ZAP5142
    print(isinstance(p, Line))  # noqa: ZAP5142
    print(isinstance(n, int64))  # noqa: ZAP5142
    print(isinstance(n, bool))  # noqa: ZAP5142
