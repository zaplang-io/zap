# gc.disable/enable/isenabled/get_count (#2082). Behaviour identical on BOTH the
# precise Immix collector and the conservative Boehm fallback, so it runs under
# either leg of the CI collector matrix: a plain process-wide flag, idempotent
# disable/enable, get_count as bytes-since-last-collection, and an explicit
# gc.collect() that still collects while automatic collection is off.
import gc

def main():
    # Collection is on at startup.
    print(gc.isenabled())
    gc.disable()
    print(gc.isenabled())
    gc.disable()  # idempotent: still off, no nesting count
    print(gc.isenabled())
    # get_count is the non-negative bytes-since-last-collection; it grows as the
    # program allocates while nothing is collected.
    auto c0 = gc.get_count()
    list[str] keep = []
    for i in range(0, 10000):
        keep.append("item-" + str(i))
    auto c1 = gc.get_count()
    print(c0 >= 0)
    print(c1 >= c0)
    # Explicit collection runs even while disabled, and resets the counter; it
    # does not turn automatic collection back on.
    gc.collect()
    print(gc.get_count() < c1)
    print(gc.isenabled())
    gc.enable()
    print(gc.isenabled())
    gc.enable()  # idempotent
    print(gc.isenabled())
    print(len(keep))
