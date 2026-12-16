# Golden fixture: io.writer safety (zaplang-io/zap#1800). The descriptor is
# checked at construction (closed -> OSError, read-only ->
# io.UnsupportedOperation); close_() always releases the fd, even when its final
# flush fails, and still raises the flush error; `with` on a closed writer is a
# ValueError; io.close_fd / os.close write a writer's queued bytes before the
# number can be reused; fs.temp_file shares the write-through File handle. The
# exit-time flush of a writer that is never closed is covered by the driver
# test crates/driver/tests/io_process_1790.rs (it needs the process to end).

import fs
import io
import os


def main():
    auto d = fs.mkdtemp()
    auto p = d + "/w.txt"
    fs.write_file(p, "seed")

    # --- the descriptor is checked when the writer is made ---------------------
    int64 rfd = io.open(p, "r")
    try:
        auto _w = io.writer(rfd)
        print("read-only fd: accepted (wrong)")
    except UnsupportedOperation as e:
        print("read-only fd: UnsupportedOperation: " + str(e))
    io.close_fd(rfd)
    int64 gone = io.open(p, "w")
    io.close_fd(gone)
    try:
        auto _w2 = io.writer(gone)
        print("closed fd: accepted (wrong)")
    except OSError:
        print("closed fd: OSError")
    try:
        auto _w3 = io.writer(-1)
    except OSError:
        print("negative fd: OSError")
    # a read-write descriptor is fine
    int64 rw = io.open(p, "r+")
    auto rww = io.writer(rw)
    rww.write("RW")
    rww.close_()
    print("r+ writer: " + fs.read_file(p))

    # --- closed() and the closed-writer errors ------------------------------
    auto w = io.writer(io.open(p, "w"))
    print("fresh closed=" + str(w.closed()))
    w.write("abc")
    w.close_()
    print("after close closed=" + str(w.closed()))
    w.close_()
    print("second close_: no-op")
    print("written: " + fs.read_file(p))
    try:
        with w as again:
            again.write("x")
        print("with on closed: entered (wrong)")
    except ValueError as e:
        print("with on closed: ValueError: " + str(e))
    try:
        w.write("x")
    except ValueError:
        print("write on closed: ValueError")
    try:
        w.flush()
    except ValueError:
        print("flush on closed: ValueError")

    # `with` closes on exit, also on unwind.
    try:
        with io.writer(io.open(p, "w")) as uw:
            uw.write("unwound")
            raise RuntimeError("boom")
    except RuntimeError:
        print("unwind: " + fs.read_file(p))

    # --- close_ releases the fd even when the final flush fails ---------------
    auto pr, pw = os.pipe()
    auto pw_writer = io.writer(pw)
    pw_writer.write("never read")
    os.close(pr)
    try:
        pw_writer.close_()
        print("close_ on broken pipe: no error (wrong)")
    except BrokenPipeError:
        print("close_ on broken pipe: BrokenPipeError")
    print("closed after failed flush=" + str(pw_writer.closed()))
    try:
        os.fstat(pw)
        print("fd still open (leak)")
    except OSError:
        print("fd released")
    pw_writer.close_()
    print("close_ after failure: no-op")
    # the dropped bytes are not retried: flush is now a closed-writer error.
    try:
        pw_writer.flush()
    except ValueError:
        print("flush after failed close_: ValueError")

    # --- io.close_fd / os.close write queued bytes first ----------------------
    int64 qfd = io.open(p, "w")
    auto queued = io.writer(qfd)
    queued.write("queued-io")
    io.close_fd(qfd)
    print("io.close_fd drained: " + fs.read_file(p))
    int64 ofd = os.open(p, os.O_WRONLY | os.O_TRUNC)
    auto oq = io.writer(ofd)
    oq.write("queued-os")
    os.close(ofd)
    print("os.close drained: " + fs.read_file(p))
    # a later file that reuses the number gets none of the old bytes
    auto other = d + "/other.txt"
    int64 reused = io.open(other, "w")
    io.close_fd(reused)
    print("reused fd file: [" + fs.read_file(other) + "]")

    # --- buffering is per writer and flush delivers it --------------------------
    auto bw = io.writer(io.open(p, "w"))
    bw.write("buffered")
    print("before flush: [" + fs.read_file(p) + "]")
    bw.flush()
    print("after flush: [" + fs.read_file(p) + "]")
    bw.close_()

    # --- fs.temp_file is write-through (nothing to lose) -----------------------
    auto t = fs.temp_file()
    t.write("temp-data")
    print("temp before close: " + fs.read_file(t.name))
    t.close_()
    try:
        with t as again_t:
            again_t.write("x")
    except ValueError:
        print("temp with on closed: ValueError")

    # --- the File object: `with` on a closed file ------------------------------
    auto f = open(p, "w")
    f.close_()
    try:
        with f as g:
            g.write("x")
    except ValueError as e:
        print("file with on closed: ValueError: " + str(e))

    fs.rmtree(d)
    print("done")
