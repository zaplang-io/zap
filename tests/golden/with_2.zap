# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 2 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: with_exit_on_unwind ===
# Golden (I#185): `__exit__` must run while an exception unwinds OUT of the with
# body, and the exception must still propagate. `risky` raises inside `with
# Guard():`; the guard's `__exit__` runs during unwind (prints "exit"), then the
# exception reaches main's handler. "after raise" is never printed. Proves the
# per-with landing pad runs cleanup then re-raises (chaining to the caller).
struct Guard:
    int64 id
    def __enter__(self) -> Guard:
        print("enter")
        return self
    def __exit__(self):
        print("exit")

def risky():
    with Guard(1):
        print("before raise")
        raise "boom"
        print("after raise")

def c0_main():
    try:
        risky()
    except Exception as e:
        print("caught:")
        print(e)

# === case: with_open_as ===
# Golden (I#185): the general context-manager protocol on a user struct, with
# `with EXPR as NAME:`. `__enter__` runs on entry and its result is bound to `f`
# (typed as File, so `f.read()` type-checks — D-0069 Q4); `__exit__` runs on
# normal exit. Proves `as` binding + __enter__-before-body + __exit__-after over
# a real file written to a temp dir (output independent of the temp path).
struct File:
    str path
    def __enter__(self) -> File:
        print("open")
        return self
    def read(self) -> str:
        return fs.read_file(self.path)
    def __exit__(self):
        print("close")

def c1_main():
    auto d = fs.mkdtemp()
    auto p = os.path_join(d, "hello.txt")
    fs.write_file(p, "hello world")
    with File(p) as f:
        print(f.read())
    os.remove(p)
    os.rmdir(d)

def main():
    print("== case: with_exit_on_unwind ==")
    c0_main()
    print("== case: with_open_as ==")
    c1_main()
