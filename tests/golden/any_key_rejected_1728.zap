# NEGATIVE (epic #1724, issue #1728): `Any` as a hashed collection KEY is a
# deferred follow-up (it needs hash/compare-through-descriptor dispatch), so
# `set[Any]` — like `dict[Any, _]` / `heap[Any]` / `oset[Any]` — is rejected at
# compile time with ZAP4094. `Any` is supported only as a container VALUE.
def main():
    set[Any] s = set[Any]()
    print(len(s))
