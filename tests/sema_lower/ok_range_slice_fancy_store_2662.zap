def tail(range r) -> range:
    return r[1:]


def show(range r) -> str:
    return f"{r} {repr(r[::-1])}"


def main():
    auto r = range(0, 20, 2)
    range s = tail(r)[::2]
    print(s, str(s), show(s), len(s), s[0], 4 in s)
    list[range] rs = [r, s]
    print(rs, (r, 1))
    auto m = array[i64]([[1, 2, 3], [4, 5, 6]])
    auto a = array[i64]([1, 2, 3])
    auto ix = array[i64]([0, 1])
    auto mk = array[bool]([True, False, True])
    m[ix, 0:2] = 5
    m[0, ix] = array[i64]([7, 8])
    m[ix, ix] += 1
    m[:, mk] *= 2
    a[ix] += 1
    a[mk] -= a[ix[0:1]]
    a[ix[::-1]] = m[ix, 0] = 3
    print(m[0, 0], a[0], a[1], a[2])
