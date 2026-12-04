# os constants + system queries (zaplang-io/zap#1784). Output is kept
# environment-INDEPENDENT: the path/OS constants are compile-time POSIX-portable
# literals (D-0211), and the queries print only invariant PROPERTIES (a byte
# count, a >=1 predicate, a non-empty check, an error class) — never a raw CPU
# count, hostname or terminal geometry, which vary per machine. The golden suite
# runs on POSIX (Linux x86_64/aarch64), so os.uname() returns a struct and the
# non-terminal fd makes os.get_terminal_size raise OSError.
import os
import io

def main():
    # Path / OS constants (portable literals).
    print(os.name)
    print(os.sep)
    print(os.extsep)
    print(os.pathsep)
    print(os.curdir)
    print(os.pardir)
    print(os.devnull)
    print(os.defpath)
    # linesep is "\n"; print its length so the output stays single-line.
    print(len(os.linesep))
    # The legacy call form still resolves.
    print(os.sep())

    # cpu_count / process_cpu_count are positive on any real host.
    if os.cpu_count() >= 1:
        print("cpu_ok")
    if os.process_cpu_count() >= 1:
        print("pcpu_ok")

    # urandom: exact length, random content (not printed); 0 -> empty.
    bytes r = os.urandom(16)
    print(len(r))
    bytes z = os.urandom(0)
    print(len(z))
    try:
        bytes bad = os.urandom(-1)
        print("no_raise")
    except ValueError:
        print("urandom_valueerror")

    # uname: the five fields are a one-syscall snapshot; sysname is non-empty.
    UnameResult u = os.uname()
    if len(u.sysname) > 0:
        print("uname_ok")

    # get_terminal_size on a regular-file fd is never a terminal -> OSError
    # (deterministic regardless of whether stdout is a pipe or a pty).
    int64 fd = io.open(os.devnull, "r")
    try:
        TerminalSize t = os.get_terminal_size(fd)
        print("term_no_raise")
    except OSError:
        print("term_oserror")
    io.close_fd(fd)
