# The `process` module's pure-Zap surface: CPython's `subprocess` (epic #2058).
#
# Appended to the built-in prelude by `parser::process_prelude_src`, which also
# instantiates the `@...@` templates at the end of this file: the run-family
# wrappers (bytes / text x argv / shell) and the two `Popen` flavours (bytes
# `Popen`, text `TextPopen`). `process.run(..., text=True)` and
# `process.Popen(..., shell=True)` reach the matching variant through the seam
# callee rewrite (`zapc_syntax::seam::process_call_variant`), which reads the
# literal `text=` / `universal_newlines=` / `encoding=` / `errors=` / `shell=`
# arguments, so the result type is known statically.
#
# The internal `process._*` primitives are positional-only seam calls into the
# C runtime (`os_fs.inc.c`). Stream specs: a descriptor >= 0, PIPE (-1), STDOUT
# (-2, stderr only), DEVNULL (-3), or -4 for None (inherit).


# The result of the run family (#2052): CPython's `subprocess.CompletedProcess`.
# `T` is `bytes`, or `str` for a text-mode run (#2054). `args` is the command
# as given (`[cmd]` for a shell command); `returncode` is the exit status, or
# `-N` when signal N killed the child (POSIX); `stdout` / `stderr` hold the
# captured output (empty when not captured; CPython: None).
struct CompletedProcess[T]:
    list[str] args
    int64 returncode
    T stdout
    T stderr

    # Raise CalledProcessError when `returncode` is non-zero (#2053).
    def check_returncode(self):
        if self.returncode != 0:
            raise process.CalledProcessError(self.returncode, self.args, self.stdout, self.stderr)


# `process.CompletedProcess(args, returncode, stdout, stderr)`.
def __process_completed[T](list[str] args, int64 returncode, T stdout, T stderr) -> CompletedProcess[T]:
    return CompletedProcess[T](args=args, returncode=returncode, stdout=stdout, stderr=stderr)


# A stream argument (`stdin=` / `stdout=` / `stderr=`) as the runtime's spec:
# None (inherit) is -4; PIPE / STDOUT / DEVNULL and descriptors pass through.
def __process_spec(Optional[int64] s) -> int64:
    if s.is_some():
        return s.unwrap()
    return -4


# The encoding of a text-mode run: `encoding`, else UTF-8 (Zap's locale
# encoding).
def __process_encoding(Optional[str] encoding) -> str:
    if encoding.is_some():
        return encoding.unwrap()
    return "utf-8"


# The decode error handler of a text-mode run: `errors`, else "strict".
def __process_errors(Optional[str] errors) -> str:
    if errors.is_some():
        return errors.unwrap()
    return "strict"


# Decode captured output for a text-mode result (#2054): `encoding` (UTF-8,
# ASCII or Latin-1) under `errors` ("strict" raises ValueError on invalid
# input, "replace", "ignore"), then CPython's universal newlines ("\r\n" and
# "\r" become "\n"). No path yields a `str` holding invalid UTF-8.
def __process_decode(bytes b, Optional[str] encoding, Optional[str] errors) -> str:
    auto s = str(b, __process_encoding(encoding), __process_errors(errors))
    return s.replace("\r\n", "\n").replace("\r", "\n")


# Is `encoding` one the streaming text pipes support (they count UTF-8
# characters as bytes arrive): UTF-8 or ASCII.
def __process_stream_encoding_ok(str encoding) -> bool:
    auto e = encoding.lower().replace("_", "-")
    return e == "utf-8" or e == "utf8" or e == "ascii" or e == "us-ascii"


# Encode text input for a text-mode run: UTF-8 (or its ASCII subset); another
# encoding raises ValueError (pass bytes instead).
def __process_encode(Optional[str] text, Optional[str] encoding) -> Optional[bytes]:
    if not text.is_some():
        return None
    if encoding.is_some() and not __process_stream_encoding_ok(encoding.unwrap()):
        raise ValueError("process: text input supports UTF-8 and ASCII; pass bytes for encoding '" + encoding.unwrap() + "'")
    return bytes(text.unwrap())


# A text-mode result from a bytes one (#2054).
def __process_text_result(CompletedProcess[bytes] r, Optional[str] encoding, Optional[str] errors) -> CompletedProcess[str]:
    return CompletedProcess[str](args=r.args, returncode=r.returncode, stdout=__process_decode(r.stdout, encoding, errors), stderr=__process_decode(r.stderr, encoding, errors))


# Raise TimeoutExpired (#2053, partial output attached) or, with `check`,
# CalledProcessError; else build the result.
def __process_finish(list[str] shown, int64 code, bytes out, bytes err, int64 timed_out, float64 secs, bool check) -> CompletedProcess[bytes]:
    if timed_out != 0:
        raise process.TimeoutExpired(shown, secs, out, err)
    if check and code != 0:
        raise process.CalledProcessError(code, shown, out, err)
    return CompletedProcess[bytes](args=shown, returncode=code, stdout=out, stderr=err)


# The engine behind every run-family function (#2045 #2048 #2053 #2055 #2056).
# Spawns `argv` (or `shell_cmd` through the system shell), feeds `input`,
# captures what is piped, waits (parking the coroutine) and returns the bytes
# result. CPython's argument rules: `input` with `stdin`, and `capture_output`
# with `stdout` / `stderr`, are ValueErrors; `merge_stderr=True` is
# `stderr=STDOUT`. `env` (None = inherit) replaces the environment, and its
# PATH resolves the program. `timeout` SIGKILLs the child — its whole process
# group when `start_new_session` or `process_group=0` made it a leader — and
# raises TimeoutExpired with the output read so far.
def __process_exec(list[str] argv, str shell_cmd, bool is_shell, Optional[bytes] input, Optional[int64] stdin, Optional[int64] stdout, Optional[int64] stderr, bool capture_output, Optional[float64] timeout, bool check, Optional[dict[str, str]] env, str cwd, Optional[str] executable, list[int64] pass_fds, bool start_new_session, Optional[int64] process_group, bool merge_stderr) -> CompletedProcess[bytes]:
    if input.is_some() and stdin.is_some():
        raise ValueError("stdin and input arguments may not both be used.")
    auto si = __process_spec(stdin)
    auto so = __process_spec(stdout)
    auto se = __process_spec(stderr)
    if capture_output:
        if stdout.is_some() or stderr.is_some():
            raise ValueError("stdout and stderr arguments may not be used with capture_output.")
        so = -1
        se = -1
    if merge_stderr:
        if stderr.is_some():
            raise ValueError("merge_stderr and stderr arguments may not both be used.")
        se = -2
    float64 secs = 0.0
    if timeout.is_some():
        secs = timeout.unwrap()
    bytes data = b""
    if input.is_some():
        data = input.unwrap()
    dict[str, str] envd = {}
    if env.is_some():
        envd = env.unwrap()
    str exe = ""
    if executable.is_some():
        exe = executable.unwrap()
        if len(exe) == 0:
            raise ValueError("executable must not be empty")
    int64 sflags = 0
    if start_new_session:
        sflags = 1
    int64 pgid = -1
    if process_group.is_some():
        pgid = process_group.unwrap()
        if pgid < 0:
            raise ValueError("process_group must be a non-negative process group id")
    if start_new_session and pgid >= 0:
        raise ValueError("start_new_session and process_group may not both be used.")
    if is_shell:
        auto c1, o1, e1, t1 = process._run_shell(shell_cmd, envd, env.is_some(), cwd, secs, timeout.is_some(), data, input.is_some(), si, so, se, exe, pass_fds, sflags, pgid)
        return __process_finish([shell_cmd], c1, o1, e1, t1, secs, check)
    auto c2, o2, e2, t2 = process._run(argv, envd, env.is_some(), cwd, secs, timeout.is_some(), data, input.is_some(), si, so, se, exe, pass_fds, sflags, pgid)
    return __process_finish(argv, c2, o2, e2, t2, secs, check)


# `process.getstatusoutput(cmd)`: run `cmd` through the shell with stderr
# merged into stdout and return `(returncode, output)` as text, one trailing
# newline removed (CPython; a death by signal N is -N).
def __process_getstatusoutput(str cmd, *, Optional[str] encoding=None, Optional[str] errors=None) -> (int64, str):
    list[str] none = []
    list[int64] nofds = []
    auto r = __process_exec(none, cmd, True, None, None, -1, -2, False, None, False, None, "", None, nofds, False, None, False)
    auto data = __process_decode(r.stdout, encoding, errors)
    if data.endswith("\n"):
        data = data[0:len(data) - 1]
    return (r.returncode, data)


# `process.getoutput(cmd)`: the output part of `getstatusoutput(cmd)`.
def __process_getoutput(str cmd, *, Optional[str] encoding=None, Optional[str] errors=None) -> str:
    auto code, data = __process_getstatusoutput(cmd, encoding=encoding, errors=errors)
    return data


# Decode bytes a text-mode pipe returned (#2054): the runtime has already
# translated newlines and never splits a UTF-8 sequence before end-of-file.
def __process_stream_decode(bytes raw, str errors) -> str:
    return str(raw, "utf-8", errors)


# The parent's view of one child stream (#2050 #2054): CPython's `proc.stdin` /
# `proc.stdout` / `proc.stderr` file object. A stream that was not piped raises
# ValueError on use (CPython: the attribute is None), as does one already
# closed. Reads park the coroutine.
@POPEN_TEMPLATE@
