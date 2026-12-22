# #2552: Optional.Some(<interface value>) must outlive the frame that built it.
interface Target:
    def hit(self, str s) -> str

struct A:
    str tag = "A"

    def hit(self, str s) -> str:
        return self.tag + ":" + s

struct Holder:
    Optional[Target] target = None

enum Maybe:
    Just(Target t)
    Nothing

def returned() -> Optional[Target]:
    Target t = A(tag="returned")
    return Optional.Some(t)

def in_field() -> Holder:
    Target t = A(tag="field")
    return Holder(target=Optional.Some(t))

def assign(Holder h):
    Target t = A(tag="assigned")
    h.target = Optional.Some(t)

def append(list[Optional[Target]] xs, str tag):
    Target t = A(tag=tag)
    xs.append(Optional.Some(t))

def store(dict[str, Optional[Target]] d):
    Target t = A(tag="dict")
    d["k"] = Optional.Some(t)

def wrap(Target t) -> Optional[Target]:
    return Optional.Some(t)

def select(Optional[Target] given = None) -> Holder:
    Target chosen = A(tag="default")
    if given.is_some():
        chosen = given.unwrap()
    return Holder(target=Optional.Some(chosen))

def just() -> Maybe:
    Target t = A(tag="just")
    return Maybe.Just(t)

def clobber(int64 depth) -> int64:
    # Reuse the stack of the frames above.
    list[int64] xs = [depth, depth + 1, depth + 2]
    if depth == 0:
        return xs[0]
    return clobber(depth - 1) + xs[2]

def main():
    auto r = returned()
    auto f = in_field()
    auto h = Holder()
    assign(h)
    list[Optional[Target]] xs = []
    for tag in ["l0", "l1", "l2"]:
        append(xs, tag)
    dict[str, Optional[Target]] d = {}
    store(d)
    auto w = wrap(A(tag="param"))
    auto s1 = select()
    auto s2 = select(Optional.Some(wrap(A(tag="given")).unwrap()))
    auto m = just()
    print(clobber(8))
    print(r.unwrap().hit("1"))
    print(f.target.unwrap().hit("2"))
    print(h.target.unwrap().hit("3"))
    for x in xs:
        print(x.unwrap().hit("4"))
    print(d["k"].unwrap().hit("5"))
    print(w.unwrap().hit("6"))
    print(s1.target.unwrap().hit("7"))
    print(s2.target.unwrap().hit("8"))
    match m:
        case Maybe.Just(t):
            print(t.hit("9"))
        case Maybe.Nothing:
            print("nothing")
