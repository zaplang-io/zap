# gc.stats() single-snapshot invariants (#2080). These relations hold on BOTH
# the precise Immix collector and the conservative Boehm fallback, so they run
# under either leg of the CI collector matrix. The figures are asserted by
# RELATION, never by exact byte count (byte counts are collector- and
# allocation-dependent; #2080 acceptance).
import gc

def main():
    list[str] keep = []
    for i in range(2000):
        keep.append("v" + str(i))
    gc.collect()
    auto m = gc.stats()
    # Every field is a non-negative count/byte figure.
    print(m.heap_bytes >= 0)
    print(m.live_bytes >= 0)
    print(m.free_bytes >= 0)
    # A collection has run. coroutines is a non-negative count; the exact value
    # is collector-dependent (on the Boehm fallback the main native thread is not
    # a registered coroutine, so it can be 0), so only >= 0 holds on both.
    print(m.gc_count >= 1)
    print(m.coroutines >= 0)
    # Single snapshot: live and free each fit within the mapped heap, and their
    # sum never exceeds it (free never double-counts live memory). The gap, on
    # Immix, is allocations since the last collection plus any arena reservation.
    print(m.heap_bytes >= m.live_bytes)
    print(m.heap_bytes >= m.free_bytes)
    print(m.live_bytes + m.free_bytes <= m.heap_bytes)
    print(len(keep))
