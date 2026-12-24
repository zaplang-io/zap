def keys[K, V](dict[K, V] d) -> list[K]:
    return list(d.keys())
def main():
    print(keys({"a": 1}))
