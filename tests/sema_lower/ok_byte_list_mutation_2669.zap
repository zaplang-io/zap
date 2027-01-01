def drop_range[T](list[T] xs):
    del xs[0:1]


def main():
    bytearray b = bytearray(b"abcdef")
    del b[0]
    del b[-1]
    b[1:3] = b"XY"
    b[::2] = bytearray(b"qq")
    b[:] = b
    b[1:] = [1, 2, 3]
    del b[1:3]
    del b[::2]
    list[int64] xs = [1, 2, 3, 4]
    del xs[1:3]
    del xs[::-1]
    list[str] ws = ["a", "b"]
    drop_range(ws)
    print(len(b), len(xs), len(ws))
