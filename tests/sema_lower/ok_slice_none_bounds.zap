def main():
    str s = "héllo"
    print(s[None:2], s[None::-1], s[1:None])
    list[int64] xs = [1, 2, 3]
    print(xs[None:None:2])
    xs[None:1] = [0]
    auto a = array[f64]([1.0, 2.0])
    print(len(a[None:1]))
    auto t = (1, "a", 2.0)
    auto u = t[None:2]
    print(u[1])
    strview v = s.view()
    print(v[None:2].to_str())
