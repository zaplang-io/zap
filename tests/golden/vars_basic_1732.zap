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

def main():
    dict[str, Any] d = vars(Point(1.0, 2.0, "origin", 7, True))
    print(d["x"] as float64)
    print(d["y"] as float64)
    print(d["label"] as str)
    print(d["n"] as int64)
    print(d["ok"] as bool)
    print(len(d))
