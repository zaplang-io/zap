# Golden fixture: sys.stdout() stream object + sys.write (ticket #1035, D-0217).
# Writes go straight to fd 1, so the output is exactly the written bytes in
# order (no print interleaving). stdin reading and stderr are covered by driver
# tests (they need a piped stdin / a separate stderr capture the golden harness
# does not provide).
import sys
import sys as system
import io
import gc


const int64 MAX_INDEX = sys.maxsize

def get_max_index(int64 limit = sys.maxsize) -> int64:
    return limit

def main():
    list[StdStream] streams = [sys.stdout(), sys.stderr()]
    gc.collect()
    gc.collect()
    auto out = streams[0]
    sys.flush(streams[1])
    sys.write(out, "hello\n")
    sys.write(out, "world\n")
    auto n = sys.write(out, "abcde")
    sys.write(out, "\n")
    if n == 5:
        sys.write(out, "wrote-5\n")
    assert sys.write(out, b"") == 0
    # #1805: a non-stream or the read-only stdin is now a COMPILE error
    # (crates/sema/tests/io_streams_1805.rs), not a runtime TypeError.
    # #1811: the streams are objects with the TextWriter surface.
    print(
        "stdout fileno=" + str(out.fileno()) + " stderr fileno=" + str(streams[1].fileno()),
    )
    print(
        "writable=" + str(out.writable()) + " readable=" + str(out.readable()) + " seekable=" + str(out.seekable()) + " closed=" + str(out.closed()),
    )
    print("write count=" + str(out.write("héllo\n")))
    out.flush()
    sys.stdout().write_bytes(b"raw bytes\n")
    assert system.platform == sys.platform()
    list[str] args = system.argv
    int64 count = len(args)
    args.append("--local")
    assert len(system.argv) == count
    assert len(sys.argv()) == count
    assert io.readn(system.stdin, 0) == ""
    assert sys.write(system.stdout, b"") == 0
    sys.flush(system.stderr)
    assert MAX_INDEX == 9223372036854775807
    assert get_max_index() == MAX_INDEX
    assert sys.maxunicode == 1114111
    assert sys.byteorder == "little" or sys.byteorder == "big"
    assert len(sys.version) > 0
    auto release = sys.version_info
    assert release[0] >= 0 and release[1] >= 0 and release[2] >= 0
    assert len(release[3]) > 0 and release[4] >= 0
    assert len(sys.executable) > 0
    list[int64] limits = [sys.maxsize for i in range(2)]
    assert limits[0] == MAX_INDEX and limits[1] == MAX_INDEX
