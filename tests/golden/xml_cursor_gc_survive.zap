# Golden fixture: the xml parser cursor must stay sound under the precise moving
# Immix collector (#2115). The cursor used to cache raw interior pointers into the
# source `str` (`lx->data` / `lx->nm` / `lx->vl`) in a pointer-free (untraced) leaf
# block. The prelude builder (`__xml_parse` / `__xml_build`) allocates on nearly
# every token while the cursor is live, so a safepoint between two cursor calls can
# evacuate the movable source — and once it does, the cached pointers dangle and
# the parser reads relocated / reclaimed memory. The fix makes the cursor a precise
# object that holds the source as a traced `ZapStr*` and locates slices by offset,
# so the collector keeps the source reachable (both collectors) and rewrites the
# reference on a move.
#
# Each scenario deliberately leaves the source reachable ONLY through the cursor
# (the `str` local is dead the moment `xml.parse` has opened its cursor), parses
# under allocation pressure, and verifies that every byte read back is intact. The
# totals are allocation-order- and schedule-independent, so the output is
# deterministic however the collector and scheduler interleave.

# Fragment the small-object heap so later collections have sparse source blocks to
# evacuate (that is what actually relocates the live source string mid-parse).
def churn(int64 n):
    int64 i = 0
    while i < n:
        auto g = [i, i + 1, i + 2, i + 3]
        i = i + 1

# Build a large document as a throwaway joined string (a "temporary str source").
def big_doc(int64 n) -> str:
    list[str] parts = ["<r>"]
    int64 i = 0
    while i < n:
        parts.append("<k>value-value-value</k>")
        i = i + 1
    parts.append("</r>")
    return "".join(parts)

# Parse a document whose source is reachable only through the cursor, then confirm
# every child survived relocation intact. Returns the number of corrupt children.
def parse_count_corrupt(str src) -> int64:
    auto r = xml.parse(src)
    int64 bad = 0
    for c in r.children:
        if c.name != "k":
            bad = bad + 1
        elif c.text != "value-value-value":
            bad = bad + 1
    return bad

# Build an entity-dense document: every text run and attribute value exercises the
# `has_ent` decode path, which re-derives the source pointer a SECOND time (after
# allocating its scratch buffer) — a distinct relocation window from the plain copy.
def esc_doc(int64 n) -> str:
    list[str] parts = ["<r>"]
    int64 i = 0
    while i < n:
        parts.append("<k a=\"x&lt;y&amp;z&#65;\">1 &lt; 2 &amp; 3 &#66; &#x43;</k>")
        i = i + 1
    parts.append("</r>")
    return "".join(parts)

def parse_esc_corrupt(str src) -> int64:
    auto r = xml.parse(src)
    int64 bad = 0
    for c in r.children:
        if c.get_attr("a").unwrap_or("") != "x<y&zA":
            bad = bad + 1
        elif c.text != "1 < 2 & 3 B C":
            bad = bad + 1
    return bad

# One coroutine: build + parse its own throwaway document and report corruption.
def worker(int64 n, channel[int64] out):
    out <- parse_count_corrupt(big_doc(n))

def main():
    # Scenario A — the issue repro: a large document, source held only by the
    # cursor, parsed straight after fragmenting the heap so the parse's own
    # allocations evacuate the source.
    churn(100000)
    auto a = xml.parse(big_doc(30000))
    int64 abad = 0
    for c in a.children:
        if c.name != "k" or c.text != "value-value-value":
            abad = abad + 1
    print("A", len(a.children), abad)

    # Scenario B — heavier heap fragmentation before the parse, then two explicit
    # full collections, so a cycle is very likely to evacuate the live source while
    # the cursor still owns the only reference to it.
    churn(150000)
    gc.collect()
    int64 bbad = parse_count_corrupt(big_doc(20000))
    gc.collect()
    print("B", bbad)

    # Scenario C — entity-dense: the decode path's post-allocation source re-read.
    churn(50000)
    int64 cbad = parse_esc_corrupt(esc_doc(15000))
    print("C", cbad)

    # Scenario D — many coroutines parsing throwaway sources concurrently; constant
    # context switches + allocation keep collections frequent and catch a worker
    # mid-parse. Sum is order-independent.
    auto done = channel[int64](16)
    for k in range(8):
        spawn worker(4000, done)
    int64 dbad = 0
    for k in range(8):
        dbad = dbad + <-done
    print("D", dbad)
