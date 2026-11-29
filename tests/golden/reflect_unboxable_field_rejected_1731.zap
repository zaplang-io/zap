# NEGATIVE (epic #1724, issue #1731): every field of a `@reflect` struct must be
# `Any`-boxable, since `getattr` returns a field boxed as `Any`. A `uint64`
# field has no `Any` descriptor in v1, so the type is rejected (ZAP4095).
@reflect
struct Counter:
    uint64 n

def main():
    Counter c = Counter(1)
    print(hasattr(c, "n"))
