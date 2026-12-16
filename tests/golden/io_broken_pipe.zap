# Golden fixture: writing to a pipe whose reader has gone raises a catchable
# BrokenPipeError (zaplang-io/zap#1801) on every write path instead of killing
# the process with SIGPIPE: io.write, os.write, io.writer (write past its
# buffer / flush / close_), the File object (text and binary), print(file=fd)
# and logging-free sys paths. BrokenPipeError is an OSError (via
# ConnectionError), carries errno EPIPE, and the program keeps running after
# each one. Plain print / sys.write to a closed stdout are covered by the driver
# test crates/driver/tests/io_process_1790.rs (they need the process's own
# stdout to be a closed pipe).

import io
import os


def broken() -> int64:
    auto r, w = os.pipe()
    os.close(r)
    return w


def main():
    int64 w = broken()
    try:
        io.write(w, "x")
        print("io.write: no error (wrong)")
    except BrokenPipeError as e:
        print("io.write: BrokenPipeError errno=" + str(e.errno.unwrap()))
    try:
        io.write(w, "again")
    except OSError:
        print("io.write again: caught as OSError")
    try:
        os.write(w, b"x")
    except ConnectionError:
        print("os.write: caught as ConnectionError")
    try:
        print("to a closed pipe", file=w)
    except BrokenPipeError:
        print("print(file=fd): BrokenPipeError")
    try:
        print("flushed", file=w, flush=True)
    except BrokenPipeError:
        print("print(file=fd, flush=True): BrokenPipeError")
    os.close(w)

    # io.writer: small writes are buffered, the failure surfaces at flush.
    int64 w2 = broken()
    auto wr = io.writer(w2)
    wr.write("small")
    try:
        wr.flush()
    except BrokenPipeError:
        print("Writer.flush: BrokenPipeError")
    # a write larger than the buffer goes straight to the descriptor.
    try:
        wr.write("y" * 20000)
    except BrokenPipeError:
        print("Writer.write (large): BrokenPipeError")
    try:
        wr.close_()
    except BrokenPipeError:
        print("Writer.close_: BrokenPipeError")
    print("writer closed=" + str(wr.closed()))

    # with: the failure in __exit__ propagates, the fd is still released.
    int64 w3 = broken()
    try:
        with io.writer(w3) as ww:
            ww.write("in with")
    except BrokenPipeError:
        print("with io.writer: BrokenPipeError on exit")
    try:
        os.fstat(w3)
    except OSError:
        print("with io.writer: fd released")

    # the File object, text and binary.
    int64 w4 = broken()
    auto f = open(w4, "w")
    try:
        f.write("text")
    except BrokenPipeError:
        print("File.write: BrokenPipeError")
    f.close_()
    int64 w5 = broken()
    with open(w5, "wb") as fb:
        try:
            fb.write_bytes(b"bin")
        except BrokenPipeError:
            print("File.write_bytes: BrokenPipeError")

    # many writes in a loop, as `prog | head -1` does: caught once, then done.
    int64 w6 = broken()
    int64 caught = 0
    try:
        for i in range(100000):
            io.write(w6, str(i) + "\n")
    except OSError:
        caught = caught + 1
    os.close(w6)
    print("loop caught=" + str(caught))

    print("still running")
