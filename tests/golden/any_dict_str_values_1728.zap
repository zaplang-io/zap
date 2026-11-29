# `dict[str, Any]` — the decoded-JSON-shaped value (epic #1724, issue #1728).
# A string-keyed dict whose values are heterogeneous `Any` boxes: build it,
# read each value back by key, unbox with `x as T`, and measure its length.
# The dict VALUE position admits `Any` (the key stays a concrete `str`); each
# value is a GC-traced boxed `{desc, data}` pair.
def main():
    dict[str, Any] obj = {
        "n": Any(1),
        "label": Any("x"),
        "ok": Any(True),
        "ratio": Any(0.5),
    }
    print(obj["n"] as int64)
    print(obj["label"] as str)
    print(obj["ok"] as bool)
    print(obj["ratio"] as float64)
    print(len(obj))
