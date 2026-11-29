# `Type` handle + moving-GC soundness (epic #1724, issue #1730).
#
# A `Type` handle is the one-field reference struct `$type { const ZapTypeDesc*
# desc }`: an ordinary heap object whose single field is a STATIC descriptor
# global (out of the GC heap). Hold handles live across heap churn and forced
# collections, then use them afterwards, so each is spilled as a GC root and its
# interior `desc` field is walked by the precise collector's generic descriptor.
# The out-of-heap guard (`zap_is_heap_ptr`) must skip the descriptor word rather
# than trying to relocate it; a mis-trace would corrupt the heap and crash here.
# The handle object itself is an ordinary heap object the collector may move, so
# the root must be rewritten correctly too. Output is a fixed sentinel plus the
# names read back afterwards (descriptor identity is immortal, so the names are
# stable across collections).

def keep(Type t) -> Type:
    return t

def churn(int64 n):
    for i in range(0, n):
        auto g = [i, i + 1, i + 2]

def main():
    Any ai = Any(42)
    Any astr = Any("a reasonably long heap-allocated string payload")
    Type ti = type(ai)
    Type ts = type(astr)
    Type tl = type([1, 2, 3])

    churn(100000)
    gc.collect()
    gc.collect()

    auto ti2 = keep(ti)
    auto ts2 = keep(ts)
    auto tl2 = keep(tl)

    churn(100000)
    gc.collect()

    # The descriptors survived: names and identity are intact.
    print(ti2.name)  # int64
    print(ts2.name)  # str
    print(tl2.name)  # list
    print(ti2 == type(Any(7)))  # True — same int64 descriptor after GC
    print(isinstance(ai, ti2))  # True
    print("ok")
