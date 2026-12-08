# Golden fixture: typed list binding for `nargs`-collected destinations through
# the argparse-backed handler adapter (#2279).
#
# The object parser collects list-valued destinations via `nargs` and exposes
# `Namespace.get_list` (str), `get_int_list` (int64), and `get_float_list`
# (float64). A returning decorator whose receiver method declares its handler as
# `fn(Namespace) -> R` receives a compiler-synthesized adapter; this fixture
# proves that adapter now binds `list[str]`/`list[int64]`/`list[float64]`
# parameters by their normalized destination name — alongside scalars, as the
# first parameter, and under the #1621 explicit-context seam — reading zero and
# multiple collected values (decisions/lang/2279-argparse-list-bind.md).
#
#     @runner.command                   def count$adapter(Namespace ns) -> int64:
#     def count(list[str] paths):           return count$impl(ns.get_list("paths"))

# The repro shape: `command` returns the handler as a `fn(Namespace) -> R`, so
# the decorated name is rebound to the synthesized adapter.
struct Runner:
    def command(self, fn(Namespace) -> int64 handler) -> fn(Namespace) -> int64:
        return handler

# The #1621 seam: a leading typed context the dispatcher supplies directly, then
# the trailing Namespace.
struct Ctx:
    str name

struct CtxRunner:
    def command(
        self,
        fn(Ctx, Namespace) -> int64 handler,
    ) -> fn(Ctx, Namespace) -> int64:
        return handler

# list[str]: read back the raw collected strings (count them).
@runner.command
def count(list[str] paths) -> int64:
    return len(paths)

# list[int64]: element-wise int conversion, summed.
@runner.command
def total(list[int64] nums) -> int64:
    int64 acc = 0
    for v in nums:
        acc = acc + v
    return acc

# list[float64]: element-wise float conversion, summed and truncated to an int
# count of whole units (keeps the fixture's stdout integer-stable).
@runner.command
def ftotal(list[float64] rs) -> int64:
    float64 acc = 0.0
    for r in rs:
        acc = acc + r
    return int64(acc)

# A list parameter ALONGSIDE scalar arguments, bound by name in signature order.
@runner.command
def scaled(int64 k, list[str] paths) -> int64:
    return k * len(paths)

# A handler with an explicit leading context param (#1621) followed by a list;
# the context is passed through, the list binds from the namespace.
@ctxrunner.command
def withctx(Ctx c, list[int64] nums) -> int64:
    int64 acc = len(c.name)
    for v in nums:
        acc = acc + v
    return acc

def main():
    auto runner = Runner()
    auto ctxrunner = CtxRunner()

    # list[str]: multiple values, then zero values.
    auto p1 = argparse.ArgumentParser()
    p1.add_argument("paths", nargs="*")
    print(count(p1.parse_args(["a", "b", "c"])))
    print(count(p1.parse_args([])))

    # list[int64]: sum of collected ints, and the empty sum.
    auto p2 = argparse.ArgumentParser()
    p2.add_argument("nums", nargs="*")
    print(total(p2.parse_args(["10", "20", "12"])))
    print(total(p2.parse_args([])))

    # list[float64]: sum truncated.
    auto p3 = argparse.ArgumentParser()
    p3.add_argument("rs", nargs="*")
    print(ftotal(p3.parse_args(["1.5", "2.5", "3.0"])))

    # list alongside a scalar: k * len(paths).
    auto p4 = argparse.ArgumentParser()
    p4.add_argument("k")
    p4.add_argument("paths", nargs="*")
    print(scaled(p4.parse_args(["3", "x", "y"])))

    # explicit leading context + trailing list.
    auto p5 = argparse.ArgumentParser()
    p5.add_argument("nums", nargs="*")
    Ctx c = Ctx(name="cli")
    print(withctx(c, p5.parse_args(["4", "5"])))
