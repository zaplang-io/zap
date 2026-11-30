# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: channel_list ===
# Golden fixture: a channel of a nested collection (#1100 / #625).
#
# A `channel[list[int]]` element is a reference, but the received value must
# recover its *collection* type, not default a bare pointer to `str`: `len()`
# and indexing on the received list must use the list entry points. Uses a
# buffered channel inline so the test turns purely on element read-back.
def c0_main():
    auto c = channel[list[int]](1)
    auto xs = [10, 20, 30]
    c <- xs
    auto ys = <-c
    print(len(ys))  # 3
    print(ys[0])  # 10
    print(ys[2])  # 30

# === case: channel_struct ===
# Golden fixture: struct elements over a typed channel (#1100).
#
# The issue reproducer. A value received from `channel[Entry]` must come back as
# an `Entry`, not an opaque pointer, so field access on it compiles and reads the
# delivered struct. (Before the fix the channel element was classified from a
# bare name and collapsed to a pointer, so the received value read back as `str`
# and `entry.amount` failed to lower with "field access on a non-struct value".)
# Covers both the buffered path and the unbuffered rendezvous; `main` does all
# the receiving and printing, so the output is deterministic regardless of how
# the producer coroutine is scheduled.
struct Entry:
    int amount

def produce(channel[Entry] ch, int n):
    ch <- Entry(n)

def c1_main():
    # Buffered: send then receive without a second coroutine.
    auto inbox = channel[Entry](1)
    inbox <- Entry(42)
    auto entry = <-inbox
    print(entry.amount)  # 42

    # Unbuffered: the send in `produce` rendezvouses with the receive here, so
    # the struct crosses a real blocking handoff and the field is still read.
    auto rendezvous = channel[Entry]()
    spawn produce(rendezvous, 7)
    auto got = <-rendezvous
    print(got.amount)  # 7

# === case: channel_struct_mixed ===
# Golden fixture: a struct with mixed field kinds over a channel (#1100).
#
# The received value must recover the *whole* struct type, so every field reads
# back correctly — a scalar `int`, a reference `str`, and a nested reference
# `struct` field. This guards against a fix that recovers only the first field
# or special-cases a single field kind.
struct Point:
    int x
    int y

struct Rec:
    int n
    str label
    Point at

def c2_main():
    auto c = channel[Rec](1)
    c <- Rec(7, "hi", Point(1, 2))
    auto r = <-c
    print(r.n)  # 7
    print(r.label)  # hi
    print(r.at.x)  # 1
    print(r.at.y)  # 2

def main():
    print("== case: channel_list ==")
    c0_main()
    print("== case: channel_struct ==")
    c1_main()
    print("== case: channel_struct_mixed ==")
    c2_main()
