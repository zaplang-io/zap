# Golden fixture: LineReader ownership and closing (zaplang-io/zap#1807).
# fs.open_reader(path) owns the descriptor it opens: `with` and close_() release
# it, reaching end of file releases it, and an abandoned reader is released by
# the collector. io.lines(io.reader(fd)) borrows `fd`: close_() marks the reader
# closed but leaves the caller's descriptor open. A read after close_() and
# `with` on a closed reader raise ValueError. The loops below open far more
# readers than the default descriptor limit (256 on macOS, 1024 on Linux), so a
# leak would end in OSError "Too many open files".

import fs
import gc
import io
import os


def first_line(str p) -> str:
    with fs.open_reader(p) as r:
        for line in r:
            return line
    return ""


def main():
    auto d = fs.mkdtemp()
    auto p = d + "/lines.txt"
    fs.write_file(p, "one\ntwo\nthree\n")

    # --- with + iteration --------------------------------------------------
    auto r0 = fs.open_reader(p)
    with r0 as r:
        auto w1, _w1ok = r.__next__()
        print("with: " + w1, end="")
        print("closed inside with=" + str(r.closed()))
        for line in r:
            print("with: " + line, end="")
    print("closed after with=" + str(r0.closed()))

    # --- explicit close_ and read-after-close ---------------------------------
    auto r2 = fs.open_reader(p)
    auto _first, _ok = r2.__next__()
    r2.close_()
    print("close_ closed=" + str(r2.closed()))
    try:
        auto _more, _ok2 = r2.__next__()
        print("read after close: no error (wrong)")
    except ValueError as e:
        print("read after close: ValueError: " + str(e))
    r2.close_()
    print("second close_: no-op")
    try:
        with r2 as again:
            print("entered (wrong)")
    except ValueError as e:
        print("with on closed: ValueError: " + str(e))

    # --- far more readers than the descriptor limit -------------------------
    # 1. iterate to the end with no close: end of file releases the fd.
    int64 total = 0
    for i in range(5000):
        for line in fs.open_reader(p):
            total = total + 1
    print("exhausted readers: lines=" + str(total))
    # 2. `with` and an early break.
    int64 broke = 0
    for i in range(5000):
        with fs.open_reader(p) as r3:
            for line in r3:
                broke = broke + 1
                break
    print("with + break: lines=" + str(broke))
    # 3. `with` and an exception unwinding out of the block.
    int64 unwound = 0
    for i in range(5000):
        try:
            with fs.open_reader(p) as r4:
                for line in r4:
                    raise ValueError("stop")
        except ValueError:
            unwound = unwound + 1
    print("with + unwind: caught=" + str(unwound))
    # 4. return from inside a `with` in a helper.
    int64 returned = 0
    for i in range(5000):
        if first_line(p) == "one\n":
            returned = returned + 1
    print("with + return: ok=" + str(returned))
    # 5. abandoned mid-file without with: the collector's finalizer releases
    #    them, and must never touch a live reader's descriptor. (How many are
    #    reclaimed per collection is not deterministic, so this stays well under
    #    the descriptor limit and asserts only the live reader's integrity.)
    auto live = fs.open_reader(p)
    auto l1, _l1ok = live.__next__()
    int64 abandoned = 0
    for i in range(300):
        for line in fs.open_reader(p):
            abandoned = abandoned + 1
            break
        if i % 50 == 49:
            gc.collect()
    gc.collect()
    auto l2, _l2ok = live.__next__()
    auto l3, _l3ok = live.__next__()
    live.close_()
    print(
        "abandoned + gc: lines=" + str(abandoned) + " live=" + l1.strip() + l2.strip() + l3.strip(),
    )

    # --- end of file releases the descriptor; later reads see EOF -------------
    auto r5 = fs.open_reader(p)
    int64 n5 = 0
    for line in r5:
        n5 = n5 + 1
    print("eof lines=" + str(n5) + " closed=" + str(r5.closed()))
    auto tail, more = r5.__next__()
    print("after eof: more=" + str(more) + " tail=[" + tail + "]")
    r5.close_()

    # --- io.lines borrows the caller's descriptor ---------------------------
    int64 fd = io.open(p)
    auto borrowed = io.lines(io.reader(fd))
    auto b1, _bok = borrowed.__next__()
    print("borrowed first: " + b1, end="")
    borrowed.close_()
    print("borrowed closed=" + str(borrowed.closed()))
    os.lseek(fd, 0, os.SEEK_SET)
    print("caller fd still open: " + io.read(fd, 3))
    io.close_fd(fd)
    int64 fd2 = io.open(p)
    with io.lines(io.reader(fd2)) as lr:
        for line in lr:
            pass
    print("borrowed with: fd usable=" + str(os.lseek(fd2, 0, os.SEEK_SET) == 0))
    io.close_fd(fd2)

    # --- a missing path is still a FileNotFoundError at open ------------------
    try:
        auto _missing = fs.open_reader(d + "/missing.txt")
    except FileNotFoundError:
        print("missing: FileNotFoundError")

    fs.rmtree(d)
    print("done")
