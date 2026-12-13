# Golden fixture: sys.stdout() stream object + sys.write (ticket #1035, D-0217).
# Writes go straight to fd 1, so the output is exactly the written bytes in
# order (no print interleaving). stdin reading and stderr are covered by driver
# tests (they need a piped stdin / a separate stderr capture the golden harness
# does not provide).
import sys
import sys as system
import io
import gc


def main():
    list[bytes] streams = [sys.stdout(), sys.stderr()]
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
    try:
        sys.write(b"not a stream", "correct payload")
    except TypeError:
        print("invalid stream")
    try:
        sys.write(sys.stdin(), "wrong direction")
    except TypeError:
        print("stdin is read-only")
    assert system.platform == sys.platform()
    list[str] args = system.argv
    int64 count = len(args)
    args.append("--local")
    assert len(system.argv) == count
    assert len(sys.argv()) == count
    assert io.readn(system.stdin, 0) == ""
    assert sys.write(system.stdout, b"") == 0
    sys.flush(system.stderr)
