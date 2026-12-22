# Golden fixture: the process module's CPython `subprocess` surface (epic
# #2058, PR 2: #2050 #2053 #2054 #2055 #2056 #2057). POSIX paths (the golden
# suite runs on Linux x86-64 and aarch64). Every case prints a deterministic
# value; timing cases print a boolean bound, never a duration.
import fs
import os
import process
import shlex
import signal
import time


# --- #2053: typed failures carrying returncode, cmd and output --------------


def errors():
    # CalledProcessError: returncode, cmd, output/stdout and stderr, and a
    # message ending with the tail of stderr.
    try:
        process.run(
            ["/bin/sh", "-c", "echo out; echo boom 1>&2; exit 3"],
            capture_output=True,
            check=True,
        )
        print("no-raise")
    except process.CalledProcessError as e:
        print(e.returncode)  # 3
        print(e.cmd)  # ['/bin/sh', '-c', 'echo out; echo boom 1>&2; exit 3']
        print(e.output)  # b'out\n'
        print(e.stdout)  # b'out\n'
        print(e.stderr)  # b'boom\n'
        print(str(e))  # Command [...] returned non-zero exit status 3.\nboom

    # The message keeps the LAST error line of a long stderr (the old message
    # kept the first 511 characters).
    try:
        process.check_run(
            [
                "/bin/sh",
                "-c",
                "i=0; while [ $i -lt 300 ]; do echo line$i 1>&2; i=$((i+1)); done; echo FINAL-ERROR 1>&2; exit 3",
            ],
            capture_output=True,
        )
    except process.CalledProcessError as e:
        auto msg = str(e)
        print(msg.endswith("\nFINAL-ERROR"))  # True
        print("line299" in msg)  # True
        print("\nline0\n" in msg)  # False
        print(len(e.stderr))  # 2302

    # Without capture there is no tail: CPython's message exactly.
    try:
        process.check_call(["/bin/false"])
    except process.CalledProcessError as e:
        print(str(e))  # Command ['/bin/false'] returned non-zero exit status 1.
        print(len(e.output))  # 0

    # A death by signal names it.
    try:
        process.run(["/bin/sh", "-c", "kill -TERM $$"], check=True)
    except process.CalledProcessError as e:
        print(e.returncode)  # -15
        print(str(e))  # Command [...] died with <Signals.SIGTERM: 15>.

    # The bases: SubprocessError ⊂ RuntimeError, so an `except RuntimeError`
    # written for the former check_run keeps working; TimeoutExpired is also a
    # TimeoutError.
    try:
        process.check_run(["/bin/false"])
    except RuntimeError as e:
        print("runtime-error")  # runtime-error
    try:
        process.check_run(["/bin/false"])
    except process.SubprocessError as e:
        print("subprocess-error")  # subprocess-error
    try:
        process.run(["/bin/sleep", "5"], timeout=0)
    except TimeoutError as e:
        print("timeout-error")  # timeout-error
    try:
        process.run(["/bin/sleep", "5"], timeout=0)
    except process.SubprocessError as e:
        print("timeout-is-subprocess-error")  # timeout-is-subprocess-error

    # TimeoutExpired keeps the output read before the deadline.
    auto t0 = time.monotonic_ns()
    try:
        process.run_shell(
            "echo partial; echo err-partial 1>&2; sleep 5",
            timeout=0.5,
            capture_output=True,
        )
    except process.TimeoutExpired as e:
        print(e.output)  # b'partial\n'
        print(e.stderr)  # b'err-partial\n'
        print(e.timeout)  # 0.5
        print(e.cmd)  # ['echo partial; echo err-partial 1>&2; sleep 5']
        print(str(e))  # Command [...] timed out after 0.5 seconds
    print(time.monotonic_ns() - t0 < 4000000000)  # True

    # Constructed directly, as in CPython.
    auto made = process.CalledProcessError(2, ["x", "y"], output=b"o", stderr=b"e")
    print(made.returncode, made.cmd, made.output, made.stderr)  # 2 ['x', 'y'] b'o' b'e'
    print(str(made))  # Command ['x', 'y'] returned non-zero exit status 2.\ne
    auto te = process.TimeoutExpired(["z"], 3)
    print(str(te))  # Command ['z'] timed out after 3.0 seconds
    print(len(te.stdout))  # 0
    try:
        raise process.SubprocessError("plain")
    except process.SubprocessError as e:
        print(str(e))  # plain

    # A spawn failure names the program, or the working directory.
    try:
        process.run(["/nonexistent/zap-tool"])
    except FileNotFoundError as e:
        print(str(e))  # process.run: No such file or directory: /nonexistent/zap-tool
    try:
        process.run(["zap-no-such-program-anywhere"])
    except FileNotFoundError as e:
        print(str(e))  # process.run: No such file or directory: zap-no-such-program-anywhere
    try:
        process.run(["/bin/true"], cwd="/nonexistent-zap-dir")
    except FileNotFoundError as e:
        print(str(e))  # process.run: No such file or directory: /nonexistent-zap-dir
    try:
        process.run(["/bin/true"], cwd="/bin/sh")
    except NotADirectoryError as e:
        print(str(e))  # process.run: Not a directory: /bin/sh
    try:
        process.Popen(["/nonexistent/zap-tool"])
    except FileNotFoundError as e:
        print(str(e))  # process.Popen: No such file or directory: /nonexistent/zap-tool


# --- #2054: bytes by default, text on request, never an invalid str ----------


def bytes_and_text():
    auto raw = process.run(["/usr/bin/printf", "\\377"], capture_output=True)
    print(raw.stdout)  # b'\xff'
    print(len(raw.stdout))  # 1
    try:
        process.run(["/usr/bin/printf", "\\377"], capture_output=True, text=True)
        print("no-raise")
    except ValueError:
        print("invalid utf-8")  # invalid utf-8
    auto rep = process.run(
        ["/usr/bin/printf", "a\\377b"],
        capture_output=True,
        errors="replace",
    )
    print(rep.stdout)  # a�b
    print(len(rep.stdout))  # 3
    auto ign = process.run(
        ["/usr/bin/printf", "a\\377b"],
        capture_output=True,
        encoding="utf-8",
        errors="ignore",
    )
    print(ign.stdout)  # ab
    auto latin = process.run(
        ["/usr/bin/printf", "\\351"],
        capture_output=True,
        encoding="latin-1",
    )
    print(latin.stdout)  # é

    # Universal newlines: "\r\n" and "\r" become "\n" in text mode only.
    auto crlf = process.run(
        ["/usr/bin/printf", "a\\r\\nb\\rc"],
        capture_output=True,
        text=True,
    )
    print(crlf.stdout == "a\nb\nc")  # True
    auto crlfb = process.run(["/usr/bin/printf", "a\\r\\nb"], capture_output=True)
    print(crlfb.stdout)  # b'a\r\nb'
    auto un = process.run(
        ["/usr/bin/printf", "x\\r\\n"],
        capture_output=True,
        universal_newlines=True,
    )
    print(un.stdout == "x\n")  # True

    # Empty output in both modes.
    print(process.run(["/bin/true"], capture_output=True).stdout)  # b''
    print(len(process.run(["/bin/true"], capture_output=True, text=True).stdout))  # 0

    # bytes input, NUL included; text input; multi-byte text round trip.
    auto nul = process.run(["/bin/cat"], input=b"a\x00b", capture_output=True)
    print(nul.stdout)  # b'a\x00b'
    auto txt = process.run(
        ["/bin/cat"],
        input="héllo ✓",
        capture_output=True,
        text=True,
    )
    print(txt.stdout)  # héllo ✓
    print(len(txt.stdout))  # 7

    # Popen lines: readline() and iteration park, and a character split across
    # writes arrives whole.
    auto p = process.Popen(["/usr/bin/printf", "a\\nb\\nc"], stdout=process.PIPE)
    print(p.stdout.readline())  # b'a\n'
    list[bytes] rest = []
    for line in p.stdout:
        rest.append(line)
    print(rest)  # [b'b\n', b'c']
    print(p.stdout.readline())  # b''
    print(p.wait())  # 0

    auto split = process.Popen(
        [
            "/bin/sh",
            "-c",
            "printf '\\303'; sleep 0.2; printf '\\251\\r\\n'; sleep 0.2; printf 'z\\r'; sleep 0.2; printf '\\nend'",
        ],
        stdout=process.PIPE,
        text=True,
    )
    print(split.stdout.readline() == "é\n")  # True
    print(split.stdout.readline() == "z\n")  # True
    print(split.stdout.read())  # end
    print(split.wait())  # 0

    auto chars = process.Popen(
        ["/usr/bin/printf", "ééé"],
        stdout=process.PIPE,
        text=True,
    )
    print(chars.stdout.read(2))  # éé
    print(chars.stdout.read(5))  # é
    print(chars.stdout.read(1) == "")  # True
    chars.wait()

    auto lim = process.Popen(["/usr/bin/printf", "abcdef\\ngh"], stdout=process.PIPE)
    print(lim.stdout.readline(4))  # b'abcd'
    print(lim.stdout.readline())  # b'ef\n'
    print(lim.stdout.readlines())  # [b'gh']
    lim.wait()

    # The child waits for stdin after the CR. Any LF arrives through
    # communicate, which must continue the same universal-newline translation.
    for command in ["printf 'ready\\r'; read -r gate; printf '\\nrest'", "printf 'ready\\r'; read -r gate; printf 'rest'"]:
        with process.Popen(["/bin/sh", "-c", command], stdin=process.PIPE, stdout=process.PIPE, text=True) as boundary:
            assert boundary.stdout.readline() == "ready\n"
            auto tail, err = boundary.communicate("go\n")
            assert tail == "rest"
            assert err == ""

    with process.Popen(["/bin/sh", "-c", "printf 'ready\\r'; read -r gate; printf '\\nrest'"], stdin=process.PIPE, stdout=process.PIPE) as raw_boundary:
        assert raw_boundary.stdout.read(6) == b"ready\r"
        auto tail, err = raw_boundary.communicate(b"go\n")
        assert tail == b"\nrest"
        assert err == b""

    with process.Popen(["/bin/sh", "-c", "printf 'ready\\r'; read -r gate; sleep 0.3; printf '\\nrest'"], stdin=process.PIPE, stdout=process.PIPE, text=True) as retry_boundary:
        assert retry_boundary.stdout.readline() == "ready\n"
        try:
            retry_boundary.communicate("go\n", timeout=0.01)
            assert False
        except process.TimeoutExpired:
            pass
        auto tail, err = retry_boundary.communicate(timeout=10.0)
        assert tail == "rest"
        assert err == ""


# --- #2050: communicate, wait(timeout), send_signal, with, args --------------


def popen_api():
    # communicate() feeds a large input while draining stdout: no deadlock.
    with process.Popen(["/bin/cat"], stdin=process.PIPE, stdout=process.PIPE) as p:
        auto out, err = p.communicate(bytes("x" * 1000000), timeout=30.0)
        print(len(out))  # 1000000
        print(len(err))  # 0 (stderr not piped)
        print(p.args)  # ['/bin/cat']
    # Both pipes at once: neither fills and blocks the other.
    auto both = process.Popen(
        ["/bin/sh", "-c", "head -c 300000 /dev/zero; head -c 300000 /dev/zero 1>&2"],
        stdout=process.PIPE,
        stderr=process.PIPE,
    )
    auto bo, be = both.communicate()
    print(len(bo), len(be))  # 300000 300000
    print(both.returncode().unwrap())  # 0

    # A timed-out communicate() keeps what it read; the next call returns it.
    auto slow = process.Popen(
        ["/bin/sh", "-c", "echo early; exec sleep 5"],
        stdout=process.PIPE,
        text=True,
    )
    try:
        slow.communicate(timeout=0.5)
        print("no-raise")
    except process.TimeoutExpired as e:
        print(e.timeout)  # 0.5
    slow.kill()
    auto so, se = slow.communicate()
    print(so == "early\n")  # True
    print(slow.returncode().unwrap())  # -9

    # Input after communication started is refused (CPython).
    auto started = process.Popen(["/bin/sh", "-c", "sleep 5"], stdin=process.PIPE)
    try:
        started.communicate(timeout=0.1)
    except process.TimeoutExpired:
        print("first timeout")  # first timeout
    try:
        started.communicate(b"late", timeout=0.1)
    except ValueError as e:
        print(str(e))  # process.Popen.communicate: Cannot send input after starting communication
    started.kill()
    started.wait()

    # wait(timeout) raises and leaves the child running.
    auto w = process.Popen(["/bin/sleep", "30"])
    try:
        w.wait(timeout=0.2)
        print("no-raise")
    except process.TimeoutExpired as e:
        print(e.cmd)  # ['/bin/sleep', '30']
    print(w.poll().is_some())  # False
    w.send_signal(signal.SIGTERM)
    print(w.wait())  # -15
    w.send_signal(signal.SIGKILL)  # reaped already: no-op
    print(w.wait(timeout=1))  # -15

    # with: the child is waited for on exit.
    auto q = process.Popen(["/bin/sh", "-c", "exit 4"])
    with q as inner:
        print(inner.args[0])  # /bin/sh
    print(q.returncode().unwrap())  # 4

    # read(0) is empty without reading; read() is to end-of-file.
    auto r = process.Popen(["/bin/echo", "hi"], stdout=process.PIPE)
    print(r.stdout.read(0))  # b''
    print(r.stdout.read())  # b'hi\n'
    print(r.stdout.read())  # b''
    r.wait()

    # Unpiped and closed streams are ValueErrors.
    auto u = process.Popen(["/bin/true"])
    for which in [0, 1, 2]:
        try:
            if which == 0:
                u.stdin.write(b"x")
            elif which == 1:
                u.stdout.read()
            else:
                u.stderr.readline()
            print("no-raise")
        except ValueError as e:
            print(str(e))  # process.Popen.<op>: <stream> was not piped
    u.wait()
    auto c = process.Popen(["/bin/cat"], stdin=process.PIPE)
    c.stdin.close_()
    c.stdin.close_()  # idempotent
    try:
        c.stdin.write(b"x")
    except ValueError as e:
        print(str(e))  # process.Popen.stdin.write: I/O operation on closed file
    print(c.wait())  # 0


# --- #2055: env replaces the environment; its PATH finds the program ---------


def environment():
    os.setenv("ZAP_PARENT_ONLY", "leak")
    auto only = process.run(
        ["/usr/bin/env"],
        env={"A": "1"},
        capture_output=True,
        text=True,
    )
    print(only.stdout.strip())  # A=1
    auto empty = process.run(["/usr/bin/env"], env={}, capture_output=True, text=True)
    print(len(empty.stdout))  # 0
    auto inherit = process.run(["/usr/bin/env"], capture_output=True, text=True)
    print("ZAP_PARENT_ONLY=leak" in inherit.stdout)  # True
    # Adding to the inherited environment, and unsetting a variable.
    auto plus = os.environ()
    plus["ZAP_ADDED"] = "yes"
    plus.pop("ZAP_PARENT_ONLY")
    auto both = process.run(["/usr/bin/env"], env=plus, capture_output=True, text=True)
    print("ZAP_ADDED=yes" in both.stdout)  # True
    print("ZAP_PARENT_ONLY" in both.stdout)  # False
    os.unsetenv("ZAP_PARENT_ONLY")

    # The child's PATH resolves the program; without one, /bin:/usr/bin.
    auto viapath = process.run(
        ["env"],
        env={"PATH": "/usr/bin:/bin"},
        capture_output=True,
        text=True,
    )
    print(viapath.stdout.strip())  # PATH=/usr/bin:/bin
    auto defpath = process.run(["true"], env={})
    print(defpath.returncode)  # 0
    try:
        process.run(["env"], env={"PATH": "/nonexistent-zap-dir"})
    except FileNotFoundError as e:
        print(str(e))  # process.run: No such file or directory: env

    # Invalid names are ValueErrors, before anything is spawned.
    for bad in ["A=B", "", "NUL\0"]:
        try:
            process.run(["/bin/true"], env={bad: "v"})
            print("no-raise")
        except ValueError:
            print("bad name")  # bad name (x3)
    try:
        process.run(["/bin/true"], env={"V": "nul\0"})
    except ValueError:
        print("bad value")  # bad value


# --- #2056: PIPE / STDOUT / DEVNULL / descriptors, pipelines, groups ---------


def redirection():
    # stderr into stdout; stdout to the null device; one stream captured.
    auto merged = process.run(
        ["/bin/sh", "-c", "printf a; printf b 1>&2"],
        stdout=process.PIPE,
        stderr=process.STDOUT,
    )
    print(merged.stdout)  # b'ab'
    print(merged.stderr)  # b''
    auto nulled = process.run(
        ["/bin/sh", "-c", "echo gone; echo kept 1>&2"],
        stdout=process.DEVNULL,
        stderr=process.PIPE,
    )
    print(nulled.stdout)  # b''
    print(nulled.stderr)  # b'kept\n'
    auto noin = process.run(["/bin/cat"], stdin=process.DEVNULL, capture_output=True)
    print(noin.stdout)  # b''

    # A file descriptor as stdout, then read back.
    auto path = os.path_join(fs.gettempdir(), "zap_process_2058_out.txt")
    int64 fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 420)
    process.run(["/bin/echo", "to-file"], stdout=fd)
    os.close(fd)
    print(fs.read_file(path).strip())  # to-file
    int64 rfd = os.open(path, os.O_RDONLY, 0)
    auto fromfile = process.run(["/bin/cat"], stdin=rfd, capture_output=True)
    os.close(rfd)
    print(fromfile.stdout)  # b'to-file\n'
    os.remove(path)

    # A pipeline: stdin=p1.stdout.fileno().
    auto a = process.Popen(["/usr/bin/printf", "x\\ny\\nz\\n"], stdout=process.PIPE)
    auto b = process.Popen(
        ["/usr/bin/wc", "-l"],
        stdin=a.stdout.fileno(),
        stdout=process.PIPE,
    )
    a.stdout.close_()
    auto count, berr = b.communicate()
    print(str(count, "utf-8").strip())  # 3
    print(a.wait(), b.wait())  # 0 0

    # A shell pipeline through shell=True.
    print(
        process.run("printf 'b\\na\\n' | sort", shell=True, capture_output=True, text=True).stdout,
    )  # a\nb\n

    # A timeout kills the whole new session: the shell's background
    # grandchild never writes its file.
    auto marker = os.path_join(fs.gettempdir(), "zap_process_2058_grandchild")
    for stale in [marker, marker + ".pg"]:
        if fs.exists(stale):
            os.remove(stale)
    try:
        process.run_shell(
            "(sleep 1; echo alive > " + marker + ") & sleep 5",
            start_new_session=True,
            timeout=0.3,
        )
    except process.TimeoutExpired:
        print("session timeout")  # session timeout
    try:
        process.run_shell(
            "(sleep 1; echo alive > " + marker + ".pg) & sleep 5",
            process_group=0,
            timeout=0.3,
        )
    except process.TimeoutExpired:
        print("group timeout")  # group timeout
    time.sleep_for(time.millis(1500))
    print(fs.exists(marker))  # False
    print(fs.exists(marker + ".pg"))  # False

    # The new session's leader leads its own session and process group
    # (/proc/<pid>/stat fields 5 and 6).
    auto sid = process.run(
        [
            "/bin/sh",
            "-c",
            "read -r a b c d pgrp sess rest < /proc/$$/stat; echo $$ $pgrp $sess",
        ],
        start_new_session=True,
        capture_output=True,
        text=True,
    )
    auto ids = sid.stdout.split()
    print(ids[0] == ids[1] and ids[1] == ids[2])  # True
    auto grp = process.run(
        [
            "/bin/sh",
            "-c",
            "read -r a b c d pgrp sess rest < /proc/$$/stat; echo $$ $pgrp $sess",
        ],
        process_group=0,
        capture_output=True,
        text=True,
    )
    auto gids = grp.stdout.split()
    print(gids[0] == gids[1] and gids[1] != gids[2])  # True

    # pass_fds keeps a descriptor; without it the child does not see it.
    int64 keep = os.open("/dev/null", os.O_RDONLY, 0)
    auto kept = process.run_shell(
        "[ -e /dev/fd/" + str(keep) + " ] && echo kept || echo closed",
        pass_fds=[keep],
        capture_output=True,
        text=True,
    )
    print(kept.stdout.strip())  # kept
    auto closed = process.run_shell(
        "[ -e /dev/fd/" + str(keep) + " ] && echo kept || echo closed",
        capture_output=True,
        text=True,
    )
    print(closed.stdout.strip())  # closed
    os.close(keep)
    try:
        process.run(["/bin/true"], pass_fds=[-1])
    except ValueError as e:
        print(str(e))  # process.run: bad value(s) in pass_fds

    # executable runs another program under the given argv[0].
    auto named = process.run(
        ["zap-alias", "-c", "echo $0"],
        executable="/bin/sh",
        capture_output=True,
        text=True,
    )
    print(named.stdout.strip())  # zap-alias

    # Conflicting arguments are ValueErrors (CPython's wording).
    try:
        process.run(["/bin/cat"], input=b"x", stdin=process.PIPE)
    except ValueError as e:
        print(str(e))  # stdin and input arguments may not both be used.
    try:
        process.run(["/bin/true"], capture_output=True, stdout=process.PIPE)
    except ValueError as e:
        print(str(e))  # stdout and stderr arguments may not be used with capture_output.
    try:
        process.run(["/bin/true"], stdout=process.STDOUT)
    except ValueError as e:
        print("stdout=STDOUT")  # stdout=STDOUT
    try:
        process.run(["/bin/true"], start_new_session=True, process_group=0)
    except ValueError as e:
        print(str(e))  # start_new_session and process_group may not both be used.


# --- #2057: call, check_call, check_output, getoutput, shell=True, shlex -----


def helpers():
    print(process.call(["/bin/sh", "-c", "exit 3"]))  # 3
    print(process.call("exit 5", shell=True))  # 5
    print(process.check_call(["/bin/true"]))  # 0
    try:
        process.check_call("exit 6", shell=True)
    except process.CalledProcessError as e:
        print(e.returncode, e.cmd)  # 6 ['exit 6']
    print(process.check_output(["/bin/echo", "hi"]))  # b'hi\n'
    print(process.check_output(["/bin/echo", "hi"], text=True) == "hi\n")  # True
    print(
        process.check_output(
            "echo out; echo err 1>&2",
            shell=True,
            stderr=process.STDOUT,
        ),
    )  # b'out\nerr\n'
    try:
        process.check_output(["/bin/sh", "-c", "echo partial; exit 2"])
    except process.CalledProcessError as e:
        print(e.returncode, e.output)  # 2 b'partial\n'
    print(process.getoutput("echo hi; echo there") == "hi\nthere")  # True
    auto code, out = process.getstatusoutput("echo x; exit 1")
    print(code, out)  # 1 x
    auto code2, out2 = process.getstatusoutput("echo err 1>&2")
    print(code2, out2)  # 0 err
    auto code3, out3 = process.getstatusoutput("kill -KILL $$")
    print(code3, len(out3))  # -9 0
    print(
        process.run("echo $((6*7))", shell=True, capture_output=True, text=True).stdout.strip(),
    )  # 42
    print(process.run(["/bin/true"], check=True).returncode)  # 0

    # shlex, checked against CPython 3.13.
    print(shlex.quote(""))  # ''
    print(shlex.quote("plain-word_1.2/x@y%z+=:,"))  # plain-word_1.2/x@y%z+=:,
    print(shlex.quote("a b; rm -rf x"))  # 'a b; rm -rf x'
    print(shlex.quote("it's"))  # 'it'"'"'s'
    print(shlex.quote("$HOME `id` \"q\""))  # '$HOME `id` "q"'
    print(shlex.quote("line1\nline2") == "'line1\nline2'")  # True
    print(shlex.quote("héllo"))  # 'héllo'
    print(shlex.split("cp 'a b' \"c\\\"d\" e\\ f"))  # ['cp', 'a b', 'c"d', 'e f']
    print(shlex.split("a 'it'\"'\"'s' \"$x\" ''"))  # ['a', "it's", '$x', '']
    print(shlex.split("  lead  trail  "))  # ['lead', 'trail']
    print(shlex.split("a # comment", comments=True))  # ['a']
    print(shlex.split("a # comment"))  # ['a', '#', 'comment']
    print(shlex.split("x\"y\"z 'a'b \"\\$\\\\\\q\""))  # ['xyz', 'ab', '\\$\\\\q']
    print(shlex.split("é 'ü ö'"))  # ['é', 'ü ö']
    print(len(shlex.split("")))  # 0
    try:
        shlex.split("'open")
    except ValueError as e:
        print(str(e))  # No closing quotation
    try:
        shlex.split("trailing\\")
    except ValueError as e:
        print(str(e))  # No escaped character
    auto argv = ["echo", "it's", "a b", "", "$x", "é"]
    print(shlex.join(argv))  # echo 'it'"'"'s' 'a b' '' '$x' 'é'
    print(shlex.split(shlex.join(argv)) == argv)  # True
    auto echoed = process.run_shell(
        shlex.join(["printf", "%s|", "a b", "it's", "$HOME"]),
        capture_output=True,
        text=True,
    )
    print(echoed.stdout)  # a b|it's|$HOME|


def main():
    errors()
    bytes_and_text()
    popen_api()
    environment()
    redirection()
    helpers()
