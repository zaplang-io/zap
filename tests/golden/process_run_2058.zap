# Golden fixture: the process module's runtime correctness (epic #2058, PR 1:
# #2045 #2046 #2047 #2048 #2049 #2051 #2052; ported to the PR 2 surface: output
# is captured on request and is `bytes` unless `text=True`). POSIX paths (the golden suite runs
# on Linux x86-64 and aarch64). Every case prints a deterministic value; the
# timing cases print a boolean bound, never a duration.
import os
import process
import runtime
import signal
import time

# --- #2045: typed arguments, an int timeout is accepted --------------------


def typed_arguments():
    auto r = process.run(
        ["/bin/echo", "int-timeout"],
        timeout=5,
        capture_output=True,
        text=True,
    )
    print(r.stdout.strip())  # int-timeout
    int64 secs = 3
    auto r2 = process.run_shell(
        "printf ok",
        timeout=secs,
        capture_output=True,
        text=True,
    )
    print(r2.stdout)  # ok
    Optional[float64] none_timeout = None
    auto r3 = process.check_run(["/bin/true"], timeout=none_timeout)
    print(r3.returncode)  # 0
    Optional[str] none_input = None
    auto r4 = process.run(
        ["/bin/echo", "kw"],
        input=none_input,
        cwd="/",
        env={"A": "B"},
        capture_output=True,
        text=True,
    )
    print(r4.stdout.strip())  # kw
    # every option by keyword, in any order
    auto r5 = process.run(
        merge_stderr=True,
        capture_output=True,
        input="in",
        timeout=2.5,
        cwd="/",
        env={},
        text=True,
        args=["/bin/cat"],
    )
    print(r5.stdout)  # in


# --- #2052: CompletedProcess, -N for signal deaths -------------------------


def completed_process():
    auto ok = process.run(
        ["/bin/sh", "-c", "printf out; printf err 1>&2"],
        capture_output=True,
        text=True,
    )
    print(ok.returncode)  # 0
    print(ok.stdout)  # out
    print(ok.stderr)  # err
    print(len(ok.args))  # 3
    print(ok.args[0])  # /bin/sh
    ok.check_returncode()
    print("check ok")

    auto three = process.run_shell("exit 3")
    print(three.returncode)  # 3
    print(len(three.args))  # 1
    print(three.args[0])  # exit 3
    try:
        three.check_returncode()
        print("no-raise")
    except RuntimeError as e:
        print("exit status 3" in str(e))  # True

    # A signal death is -N, distinct from `exit 128+N`.
    auto term = process.run_shell("kill -TERM $$")
    print(term.returncode)  # -15
    auto fake = process.run_shell("exit 143")
    print(fake.returncode)  # 143
    auto killed = process.run_shell("kill -KILL $$")
    print(killed.returncode)  # -9

    # check_run raises on a signal death too.
    try:
        process.check_run(["/bin/sh", "-c", "kill -TERM $$"])
        print("no-raise")
    except RuntimeError as e:
        print("died with <Signals.SIGTERM: 15>" in str(e))  # True

    # Unpacking follows the field order (args, returncode, stdout, stderr).
    auto args, code, out, err = process.run(
        ["/bin/echo", "u"],
        capture_output=True,
        text=True,
    )
    print(args[1])  # u
    print(code)  # 0
    print(out.strip())  # u
    print(len(err))  # 0

    # Built directly (CPython's CompletedProcess(args, returncode, stdout,
    # stderr)); `T` is the output type.
    process.CompletedProcess[bytes] cp = process.CompletedProcess(
        ["x", "y"],
        4,
        b"",
        b"",
    )
    print(cp.returncode)  # 4
    print(len(cp.stdout))  # 0
    try:
        cp.check_returncode()
    except RuntimeError as e:
        print("exit status 4" in str(e))  # True
    process.CompletedProcess[str] zero = process.CompletedProcess(
        [],
        0,
        stdout="o",
        stderr="e",
    )
    zero.check_returncode()
    print(zero.stdout + zero.stderr)  # oe


# --- #2048: input, merge_stderr, timeouts, output after the child exits ------


def run_options():
    # Explicit empty input: the child reads EOF at once (cat prints nothing).
    auto e = process.run(["/bin/cat"], input="", capture_output=True, text=True)
    print(e.returncode)  # 0
    print(len(e.stdout))  # 0
    auto e2 = process.run_shell(
        "cat; echo after-eof",
        input="",
        capture_output=True,
        text=True,
    )
    print(e2.stdout.strip())  # after-eof
    auto e3 = process.check_run(
        ["/bin/cat"],
        input="data",
        capture_output=True,
        text=True,
    )
    print(e3.stdout)  # data

    # A large input and a large output at the same time (no pipe deadlock).
    auto big_in = "y" * 300000
    auto big = process.run(["/bin/cat"], input=big_in, capture_output=True, text=True)
    print(len(big.stdout))  # 300000

    # Zero and negative timeouts have already passed: TimeoutError at once,
    # with the child killed and reaped (no 5-second wait).
    auto t0 = time.monotonic_ns()
    for t in [0.0, -1.0, -0.001]:
        try:
            process.run(["/bin/sleep", "5"], timeout=t)
            print("no-timeout")
        except TimeoutError:
            print("timeout")  # timeout (x3)
    try:
        process.check_run(["/bin/sleep", "5"], timeout=-1)
    except TimeoutError:
        print("check timeout")
    try:
        process.run_shell("sleep 5", timeout=0)
    except TimeoutError:
        print("shell timeout")
    print(time.monotonic_ns() - t0 < 3000000000)  # True

    # Output a background grandchild writes after the shell exits is kept:
    # capture reads to end-of-file, as CPython's pipes do.
    auto bg = process.run_shell(
        "(sleep 0.3; echo late) & echo now",
        capture_output=True,
        text=True,
    )
    print(bg.stdout.replace("\n", " ").strip())  # now late

    # Reopening /dev/stdout or /dev/stderr cannot truncate earlier output.
    auto dev = process.run_shell(
        "echo one; echo two > /dev/stdout; echo three",
        capture_output=True,
        text=True,
    )
    print(dev.stdout.replace("\n", " ").strip())  # one two three
    auto deverr = process.run_shell(
        "echo first >&2; echo second | tee /dev/stderr >/dev/null",
        capture_output=True,
        text=True,
    )
    print(deverr.stderr.replace("\n", " ").strip())  # first second

    # merge_stderr with capture: stderr follows stdout into the capture.
    auto m = process.run_shell(
        "printf a; printf b 1>&2; printf c",
        merge_stderr=True,
        capture_output=True,
        text=True,
    )
    print(m.stdout)  # abc
    print(len(m.stderr))  # 0


# --- #2046: children see only fds 0, 1, 2 -----------------------------------


def child_fds() -> list[str]:
    # The shell lists its own descriptors; its listing descriptor is the only
    # extra one besides 0, 1 and 2.
    auto r = process.run_shell("ls /proc/$$/fd", capture_output=True, text=True)
    list[str] out = []
    for name in r.stdout.split():
        out.append(name)
    return out


def descriptors():
    # A descriptor this program holds (a file open while the children run) is
    # not passed on: the shell sees exactly 0, 1 and 2.
    auto f = open("/proc/self/status")
    auto before = child_fds()
    print(" ".join(before))  # 0 1 2
    # Two Popens with piped stdin: the second must not hold the first's stdin
    # open, so the first sees EOF after close_stdin().
    auto a = process.Popen(["/bin/cat"], stdin=process.PIPE, stdout=process.PIPE)
    auto b = process.Popen(["/bin/cat"], stdin=process.PIPE, stdout=process.PIPE)
    try:
        scope(timeout=10000):
            a.write(b"hi")
            a.close_stdin()
            print(a.read_stdout_all())  # b'hi'
            print(a.wait())  # 0
    except ScopeTimeout:
        print("hang: a never saw EOF")
    b.close_stdin()
    print(b.wait())  # 0
    # A child of the run family does not inherit the Popen pipes either.
    auto c = process.Popen(["/bin/cat"], stdin=process.PIPE, stdout=process.PIPE)
    auto during = child_fds()
    print(len(during) == len(before))  # True
    c.close_stdin()
    print(c.read_stdout_all())  # b''
    print(c.wait())  # 0
    f.close_()


def roundtrip(int64 i, Atomic[int64] good):
    auto p = process.Popen(["/bin/cat"], stdin=process.PIPE, stdout=process.PIPE)
    auto msg = "msg" + str(i)
    p.write(bytes(msg))
    p.close_stdin()
    # Compare as text: `str.encode()` yields list[int64] today (#2519).
    if str(p.read_stdout_all(), "utf-8") == msg:
        if p.wait() == 0:
            good.add(1)


def concurrent_spawns():
    Atomic[int64] good = Atomic(0)
    try:
        scope(timeout=20000):
            for i in range(16):
                spawn roundtrip(i, good)
    except ScopeTimeout:
        print("concurrent spawns hung")
    print(good.load())  # 16


# --- #2047: broken pipes raise, children start with signals unblocked --------


def signals():
    auto p = process.Popen(["/bin/true"], stdin=process.PIPE)
    p.wait()
    try:
        p.write(bytes("x" * 200000))
        print("no-raise")
    except BrokenPipeError:
        print("broken pipe")  # broken pipe
    try:
        p.write(b"again")
        print("no-raise")
    except OSError:
        print("broken pipe again")  # broken pipe again

    # Subscribing blocks SIGTERM / SIGUSR1 on this program's threads; children
    # must still start with an empty mask and default dispositions.
    auto term = signal.notify(Signal.SIGTERM)
    auto usr1 = signal.notify(Signal.SIGUSR1)
    auto s = process.Popen(["/bin/sleep", "30"])
    s.terminate()
    print(s.wait())  # -15
    auto r = process.run_shell("kill -USR1 $$; echo survived")
    print(r.returncode)  # -10
    print(len(r.stdout))  # 0
    auto q = process.run_shell("ulimit -c 0; kill -QUIT $$; echo survived")
    print(q.returncode)  # -3
    auto u2 = process.run_shell("kill -USR2 $$; echo survived")
    print(u2.returncode)  # -12


# --- #2049: inherited streams, output kept across wait(), close_() ----------


def popen_streams():
    # Default streams are inherited (CPython's default of None; the driver test
    # process_2058.rs observes where the output goes). Reading a stream that was
    # not piped is a ValueError (#2050; CPython: the attribute is None).
    auto inherit = process.Popen(["/bin/true"])
    print(inherit.wait())  # 0
    try:
        inherit.read_stdout_all()
        print("no-raise")
    except ValueError:
        print("stdout not piped")  # stdout not piped
    print(inherit.stderr.piped())  # False

    # wait() keeps unread output: read it afterwards.
    auto a = process.Popen(["/bin/echo", "hi"], stdout=process.PIPE)
    print(a.wait())  # 0
    print(a.read_stdout_all())  # b'hi\n'
    print(a.read_stdout_all())  # b''
    auto b = process.Popen(["/bin/sh", "-c", "printf e 1>&2"], stderr=process.PIPE)
    print(b.wait())  # 0
    print(b.read_stderr_all())  # b'e'

    # merge_stderr into a piped stdout, and into an inherited one.
    auto m = process.Popen(
        ["/bin/sh", "-c", "printf o; printf e 1>&2"],
        stdout=process.PIPE,
        merge_stderr=True,
    )
    print(m.read_stdout_all())  # b'oe'
    print(m.stderr.piped())  # False
    print(m.wait())  # 0

    # A poll()-only spawn loop that releases each handle leaks no descriptor.
    auto start = len(os.listdir("/proc/self/fd"))
    for i in range(40):
        auto p = process.Popen(
            ["/bin/echo", "x"],
            stdout=process.PIPE,
            stderr=process.PIPE,
            stdin=process.PIPE,
        )
        while not p.done():
            time.sleep_for(time.millis(2))
        p.close_()
        p.close_()  # idempotent
    print(len(os.listdir("/proc/self/fd")) == start)  # True

    # close_() before the child exits: the child sees EOF on stdin.
    auto c = process.Popen(["/bin/cat"], stdin=process.PIPE, stdout=process.PIPE)
    c.close_()
    print(c.wait())  # 0
    try:
        c.write(b"late")
        print("no-raise")
    except ValueError:
        print("stdin closed")  # stdin closed


# --- #2051: waits park and are cancellable ----------------------------------


def nap(Atomic[int64] cleaned):
    try:
        process.run(["/bin/sleep", "10"])
    finally:
        cleaned.add(1)


def ticker(Atomic[int64] ticks, Atomic[int64] stop):
    while stop.load() == 0:
        ticks.add(1)
        time.sleep_for(time.millis(20))


def cancellation():
    # A scope deadline wakes a parked run, which kills its child.
    Atomic[int64] cleaned = Atomic(0)
    auto t0 = time.monotonic_ns()
    try:
        scope(timeout=100, grace=3000):
            spawn nap(cleaned)
    except ScopeTimeout:
        print("timed out")  # timed out
    print(cleaned.load())  # 1
    print(time.monotonic_ns() - t0 < 5000000000)  # True

    # More concurrent waits than workers: other coroutines keep running.
    Atomic[int64] ticks = Atomic(0)
    Atomic[int64] stop = Atomic(0)
    Atomic[int64] done = Atomic(0)
    auto n = runtime.maxprocs() + 1
    scope:
        spawn ticker(ticks, stop)
        scope:
            for i in range(n):
                spawn sleeper(done)
        stop.store(1)
    print(done.load() == n)  # True
    print(ticks.load() >= 10)  # True

    # A cancelled Popen.wait() leaves the child running. The wait runs in a
    # coroutine: the native main thread has no scheduler to park on, so a
    # scope deadline cannot interrupt a wait made directly in a scope body (the
    # same holds for time.sleep_for).
    auto p = process.Popen(["/bin/sleep", "30"])
    try:
        scope(timeout=100, grace=3000):
            spawn waiter(p)
    except ScopeTimeout:
        print("wait timed out")  # wait timed out
    print(p.poll().is_some())  # False
    p.kill()
    print(p.wait())  # -9


def waiter(Popen p):
    p.wait()


def sleeper(Atomic[int64] done):
    auto r = process.run(["/bin/sleep", "0.5"])
    if r.returncode == 0:
        done.add(1)


def main():
    typed_arguments()
    completed_process()
    run_options()
    descriptors()
    concurrent_spawns()
    signals()
    popen_streams()
    cancellation()
