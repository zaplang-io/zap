# Golden fixture (#2409): a local binding shadows a global function of the same
# name at a call site. The needle-gated prelude — fired here by the "http"
# string literal and the `collections` import — injects `DefaultDict.__getitem__`,
# whose body binds a local `fn() -> V mk = self.factory` and calls `mk()`. That
# local `mk()` must resolve to the closure, never to this program's global
# two-argument `mk`; the call checker and the lowerer both decide the
# local-shadow precedence before any global interpretation. This fixture pins the
# end-to-end behaviour: the global `mk` stays callable with a prelude-firing
# argument, a local `mk` closure shadows it, and the injected `DefaultDict`
# (reached through the public `collections.defaultdict` surface) actually runs.
import collections

def mk(str a, str b) -> str:
    return a

def zero() -> int64:
    return 0

def main():
    # The global `mk`, called with a prelude-firing "http" literal.
    print(mk("http", "s"))
    # A local function value shadows the global `mk`; `mk()` is an indirect call
    # through its closure, not the two-argument global.
    fn() -> int64 mk = zero
    print(mk())
    # Exercise the injected `DefaultDict` prelude, whose own local `mk()` must
    # bind to its `factory` closure. Autovivifies "a" from `zero` (0), then
    # increments it twice — the defaultdict accumulate idiom.
    collections.defaultdict[str, int64] counts = collections.defaultdict(zero)
    counts["a"] = counts["a"] + 1
    counts["a"] = counts["a"] + 1
    print(counts["a"])
