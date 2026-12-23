# Golden fixture: the program's own definitions shadow a built-in of the same
# name, as in Python (zaplang-io/zap#2458, #2457;
# decisions/lang/2458-program-names-shadow-builtins.md).
#
# Before #2458 each user definition below was accepted and then ignored: every
# unqualified use still reached the built-in (`len("banana")` was 6, `range(3)`
# iterated 0..2, `open("x")` opened a file, `zip(a=1, b=2)` was a zip() call),
# and a local or parameter named like a built-in was ignored the same way. A
# user `zap_str_concat` replaced the runtime string concat for every `a + b`.
#
# The prelude keeps the real built-ins: the statistics calls below run prelude
# code that calls `len(...)` and `range(...)` on its own lists.
import collections
import statistics

# --- top-level definitions named like built-ins -----------------------------

# Counts the letter "a" (the built-in counts every character).
def len(str s) -> int64:
    return s.count("a")

def range(int64 n) -> list[int64]:
    return [n, n * 10]

def close(int64 fd) -> int64:
    return fd + 1

def open(str path) -> str:
    return "opened " + path

# A runtime seam name (#2457) and a prelude function name.
def zap_str_concat(str a, str b) -> str:
    return "hijacked"

def new_counter(int64 x) -> int64:
    return x + 1

# A type named like a built-in function, and an enum.
struct zip:
    int64 a
    int64 b

enum hex:
    RED
    GREEN

# A module-level constant named like a built-in.
const int64 abs = 7

def triple(int64 x) -> int64:
    return x * 3

struct Adder:
    int64 base

    def __call__(self, int64 x) -> int64:
        return self.base + x

def apply(fn(int64) -> int64 sum, int64 x) -> int64:
    return sum(x)

def main():
    print("-- call --")
    print(len("banana"))
    print("-- function_value --")
    auto f = len
    print(f("aXa"))
    print("-- key_argument --")
    print(",".join(sorted(["aaa", "bbbbbb", "a"], key=len)))
    print("-- fstring_field --")
    print(f"{len('banana')}")
    print("-- comprehension --")
    print([len(w) for w in ["aa", "ab", "b"]])
    print("-- lambda_parameter --")
    fn(int64) -> int64 g = lambda len: len * 2
    print(g(4))
    print(len("aXa"))
    print("-- for_range --")
    for i in range(3):
        print(i)
    print("-- close_open --")
    print(close(41))
    print(open("x"))
    print("-- struct_and_enum --")
    auto z = zip(a=1, b=2)
    print(z.a + z.b)
    print(z)
    print(hex.GREEN)
    print("-- module_variable --")
    print(abs + 1)
    print("-- local_and_parameter --")
    auto max = triple
    print(max(5))
    auto min = Adder(base=1)
    print(min(2))
    print(apply(triple, 2))
    print("-- runtime_seam --")
    auto x = "a"
    print(x + "b")
    print(zap_str_concat("p", "q"))
    print("-- prelude_function --")
    auto c = collections.Counter[str]()
    c.update(["a", "b", "a"])
    print(c.total())
    print(new_counter(3))
    print("-- prelude_keeps_builtins --")
    print(statistics.mean([1.0, 2.0, 6.0]))
    print(statistics.median([3.0, 1.0, 2.0]))
