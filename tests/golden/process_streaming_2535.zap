# Exercise the same streaming contract with native subprocesses on each OS.
import os
import process
import sys
import time

def child_args(str mode) -> list[str]:
    return [sys.executable, mode]

def child(str mode):
    if mode == "echo":
        while True:
            bytes chunk = os.read(0, 4096)
            if len(chunk) == 0:
                return
            os.write(2, chunk)
            os.write(1, chunk)
    elif mode == "lines":
        os.write(1, b"first\r\nsecond\r\nlast")
    elif mode == "wait":
        time.sleep_for(time.seconds(30))

def wait_for_child(Popen p):
    p.wait()

def main():
    if len(sys.argv) > 1:
        child(sys.argv[1])
        return

    when target.os == .windows:
        auto shell = process.Popen(
            ["cmd.exe", "/D", "/C", "echo portable"],
            stdout=process.PIPE,
            text=True,
        )
    else:
        auto shell = process.Popen(
            ["/bin/sh", "-c", "echo portable"],
            stdout=process.PIPE,
            text=True,
        )
    assert shell.stdout.readline() == "portable\n"
    assert shell.wait() == 0

    bytes payload = bytes("x" * 1000000)
    with process.Popen(child_args("echo"), stdin=process.PIPE, stdout=process.PIPE, stderr=process.PIPE) as echo:
        auto out, err = echo.communicate(payload, timeout=20.0)
        assert out == payload
        assert err == payload
        assert echo.returncode().unwrap() == 0

    with process.Popen(child_args("lines"), stdout=process.PIPE, text=True) as lines:
        assert lines.stdout.read(0) == ""
        assert lines.stdout.readline(3) == "fir"
        list[str] remaining = []
        for line in lines.stdout:
            remaining.append(line)
        assert remaining == ["st\n", "second\n", "last"]
        assert lines.stdout.read() == ""
        assert lines.wait(timeout=10.0) == 0

    auto slow = process.Popen(child_args("wait"), stdout=process.PIPE)
    try:
        slow.wait(timeout=0.01)
        assert False
    except process.TimeoutExpired as e:
        assert e.cmd == child_args("wait")
    try:
        slow.communicate(timeout=0.01)
        assert False
    except process.TimeoutExpired:
        pass
    try:
        scope(timeout=100, grace=3000):
            spawn wait_for_child(slow)
        assert False
    except ScopeTimeout:
        pass
    assert slow.poll().is_none()
    slow.kill()
    auto out, err = slow.communicate(timeout=10.0)
    assert out == b""
    assert err == b""
    when target.os == .windows:
        assert slow.wait() == 1
    else:
        assert slow.wait() == -9
    slow.close()

    try:
        process.Popen(["zap-2535-nonexistent-program"])
        assert False
    except FileNotFoundError:
        pass
    print("process streaming ok")
