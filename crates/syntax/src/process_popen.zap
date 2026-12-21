struct @PIPE@:
    process.PopenHandle _h
    int64 _which
    str _errors

    # Read up to end-of-file (`size` < 0, the default) or until `size` @UNIT@
    # arrived; @EMPTY@ at end-of-file. `read(0)` returns @EMPTY@ at once.
    def read(self, int64 size = -1) -> @T@:
        return @DEC@(process._popen_read(self._h, self._which, size)@DECTAIL@)

@READ1@
    # One line including its "\n" (the rest at end-of-file; @EMPTY@ once
    # exhausted). A `size` >= 0 caps the line at that many @UNIT@.
    def readline(self, int64 size = -1) -> @T@:
        return @DEC@(process._popen_readline(self._h, self._which, size)@DECTAIL@)

    # Every remaining line.
    def readlines(self) -> list[@T@]:
        list[@T@] lines = []
        while True:
            auto line = self.readline()
            if len(line) == 0:
                break
            lines.append(line)
        return lines

    # Write all of `data` to the child's stdin, parking while the pipe is full;
    # returns len(data). A child that stopped reading raises BrokenPipeError.
    def write(self, @T@ data) -> int64:
        process._popen_write(self._h, @ENC@(data))
        return len(data)

    # Pipes are unbuffered on the write side: nothing to flush.
    def flush(self):
        pass

    # Close the stream (stdin: the child sees end-of-file). Idempotent.
    def close(self):
        process._popen_close_stream(self._h, self._which)

    # The older spelling of `close()` (#2525).
    def close_(self):
        self.close()

    # True for a stream that was piped (CPython: the attribute is not None).
    def piped(self) -> bool:
        return process._popen_piped(self._h, self._which) != 0

    # The parent's descriptor of the pipe, e.g. to connect a pipeline:
    # `process.Popen(cmd2, stdin=p1.stdout.fileno())`.
    def fileno(self) -> int64:
        return process._popen_fileno(self._h, self._which)

    def __iter__(self) -> @PIPE@:
        return self

    def __next__(self) -> (@T@, bool):
        auto line = self.readline()
        if len(line) == 0:
            return (line, False)
        return (line, True)


# The streaming subprocess handle (#976, D-0237; #2049-#2056): CPython's
# `subprocess.Popen`@TEXTDOC@. `process.Popen(...)` desugars to the
# `__process_popen*` factories below, which spawn the child and return this
# struct wrapping the opaque runtime handle `_h` (a stable non-GC address).
# Each std stream is inherited unless PIPE / DEVNULL / a descriptor (or, for
# stderr, STDOUT) is given. Reads, writes, `wait()` and `communicate()` park
# the calling coroutine (POSIX); streaming is not yet available on Windows.
struct @POPEN@:
    process.PopenHandle _h
    list[str] args
    @PIPE@ stdin
    @PIPE@ stdout
    @PIPE@ stderr
    str _encoding
    str _errors

    # Non-blocking status check: the exit status once the child has exited
    # (reaping it), else None. A death by signal N is -N.
    def poll(self) -> Optional[int64]:
        if process._popen_poll(self._h) != 0:
            return process._popen_returncode(self._h)
        return None

    # Park until the child exits and return its exit status (-N for a death by
    # signal N). With `timeout` (seconds) raise TimeoutExpired once it passes;
    # the child keeps running (CPython). Output still unread stays readable.
    def wait(self, Optional[float64] timeout = None) -> int64:
        float64 secs = 0.0
        if timeout.is_some():
            secs = timeout.unwrap()
        if process._popen_wait(self._h, secs, timeout.is_some()) == 0:
            raise process.TimeoutExpired(self.args, secs)
        return process._popen_returncode(self._h)

    # Send `input` to stdin (then close it), read stdout and stderr to
    # end-of-file and wait for the child, all concurrently, so neither side can
    # deadlock on a full pipe (#2050). Returns `(stdout, stderr)` (empty for a
    # stream that is not piped; CPython: None). With `timeout` raise
    # TimeoutExpired once it passes, keeping what was read: call communicate()
    # again (without input) to continue and get everything.
    def communicate(self, Optional[@T@] input = None, Optional[float64] timeout = None) -> (@T@, @T@):
        float64 secs = 0.0
        if timeout.is_some():
            secs = timeout.unwrap()
        @T@ data = @EMPTY@
        if input.is_some():
            data = input.unwrap()
        if process._popen_communicate(self._h, @ENC@(data), input.is_some(), secs, timeout.is_some()) == 0:
            raise process.TimeoutExpired(self.args, secs)
        auto out = process._popen_take(self._h, 1)
        auto err = process._popen_take(self._h, 2)
        return (@DECALL@(out@DECALLTAIL@), @DECALL@(err@DECALLTAIL@))

    # Send signal `sig` (e.g. `signal.SIGINT`); a child that already exited is
    # left alone.
    def send_signal(self, Signal sig):
        process._popen_signal(self._h, sig)

    # Request graceful termination (SIGTERM).
    def terminate(self):
        process._popen_signal(self._h, Signal.SIGTERM)

    # Force kill (SIGKILL).
    def kill(self):
        process._popen_signal(self._h, Signal.SIGKILL)

    # The exit status recorded by an earlier poll() / wait(), else None
    # (CPython's `returncode` attribute; it never reaps by itself).
    def returncode(self) -> Optional[int64]:
        if process._popen_exited(self._h) != 0:
            return process._popen_returncode(self._h)
        return None

    # The child's process id.
    def pid(self) -> int64:
        return process._popen_pid(self._h)

    # Release every pipe still open to the child (unread output is dropped);
    # the child is neither waited for nor signalled.
    def close(self):
        process._popen_close(self._h)

    # The older spelling of `close()` (#2525).
    def close_(self):
        self.close()

    # `with process.Popen(...) as p:` closes the pipes and waits for the child
    # on exit (CPython).
    def __enter__(self) -> @POPEN@:
        return self

    def __exit__(self):
        process._popen_close_stream(self._h, 1)
        process._popen_close_stream(self._h, 2)
        process._popen_close_stream(self._h, 0)
        process._popen_wait(self._h, 0.0, False)

    # True once the child has exited (a non-blocking reap under the hood).
    def done(self) -> bool:
        return process._popen_poll(self._h) != 0

    # D-0237 spellings, kept: `p.stdin.write(data)`, `p.stdin.close()`,
    # `p.stdout.read1(n)` / `p.stdout.read()` (and the stderr pair).
    def write(self, @T@ data) -> int64:
        return self.stdin.write(data)

    def close_stdin(self):
        self.stdin.close()

    def read_stdout_all(self) -> @T@:
        return self.stdout.read()

    def read_stderr_all(self) -> @T@:
        return self.stderr.read()
@POPEN_EXTRA@

