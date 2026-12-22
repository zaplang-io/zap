---
title: process follows CPython's subprocess surface — bytes by default, typed failures, replacing env, PIPE/STDOUT/DEVNULL, Popen streams, helpers and shlex
status: Locked
issue: 2058
pr:
date: 2026-12-18
domain: stdlib
supersedes:
superseded-by:
---

# `process` API surface (epic #2058, PR 2)

**Status:** Locked. Builds on
[2058-process-runtime-correctness](2058-process-runtime-correctness.md)
(PR 1) and amends D-0237 (#976) where noted below.

Issues: #2050, #2053, #2054, #2055, #2056, #2057.

## Context

After PR 1 the run family was typed and correct, but its surface still
diverged from CPython's `subprocess`: output was an unvalidated `str`, failures
were `RuntimeError` / `TimeoutError` with the details only in the message,
`env=` could only add variables, streams were "captured" or "inherited" with
no PIPE / DEVNULL / descriptor targets, `Popen` had no `communicate`,
`wait(timeout)`, `send_signal`, context manager or line reads, and the helpers
(`call`, `check_output`, `getoutput`, …) and shell quoting were missing.

## Decision

The maintainer approved the CPython model throughout (option "A": bytes by
default, capture on request).

1. **Bytes by default, text on request (#2054).** The run family returns
   `CompletedProcess[T]` (a generic prelude struct): `T` is `bytes`, or `str`
   when the call passes a literal `text=True`, `universal_newlines=True`, or an
   `encoding=` / `errors=` argument. Text mode decodes with `encoding` (UTF-8 by
   default; ASCII and Latin-1 also) under `errors` (`strict` raises
   `ValueError`, `replace`, `ignore`) and translates `\r\n` and `\r` to `\n`.
   No path produces a `str` holding invalid UTF-8. Because the result type must
   be static, `text=` / `universal_newlines=` / `shell=` must be literals
   (ZAP4024 otherwise); the seam callee rewrite
   (`zapc_syntax::seam::process_call_variant`) picks the prelude variant
   (`__process_run_shell_text`, …), generated from one template by
   `parser::process_prelude_src`. `input=` is `bytes` (text mode: `str`,
   UTF-8 or ASCII encoded); NUL bytes pass through.

2. **Capture is opt-in (#2048 amended).** `capture_output` defaults to `False`,
   as in CPython; uncaptured streams are inherited and the result holds empty
   output (CPython: `None`). Amends D-0237 and PR 1 item 6.

3. **Typed failures (#2053).** `process.SubprocessError` ⊂ `RuntimeError`
   (CPython: `Exception`; chosen so `except RuntimeError` written for the old
   `check_run` keeps working), `process.CalledProcessError` ⊂ it, and
   `process.TimeoutExpired` ⊂ it **and** `TimeoutError` (a second base,
   honoured by the runtime's `zap_exception_is_a` and by sema, so
   `except TimeoutError` keeps catching a timeout; through `TimeoutError` it is
   also an `OSError`). Built-in type ids 61 / 62 / 63 (59 and 60 belong to
   `UnicodeEncodeError` and `xml.ParseError`). Attributes, typed:
   `returncode: int64` and `timeout: float64` (each on its own class),
   `cmd: list[str]` (`[cmd]` for a shell command), `output` / `stdout` /
   `stderr: bytes` (empty when not captured; a text-mode run stores the bytes
   it decoded). Constructors follow CPython:
   `CalledProcessError(returncode, cmd, output=None, stderr=None)`,
   `TimeoutExpired(cmd, timeout, output=None, stderr=None)` (`stdout=` names
   `output`). Messages follow CPython (`Command [...] returned non-zero exit
   status N.`, `... died with <Signals.SIGTERM: 15>.`, `... timed out after 0.5
   seconds`); a `CalledProcessError` message also ends with the last 2 KiB of the
   captured stderr (else stdout), decoded with replacement, so the final error
   line is always shown. A timeout keeps the output read so far on the
   exception. `check=True` / `check_run` / `check_returncode()` raise
   `CalledProcessError`.

4. **Spawn failures name what failed (#2053).** A missing program raises
   `FileNotFoundError("process.run: No such file or directory: <program>")`
   with `filename` set; a missing or non-directory `cwd` is checked before the
   spawn and names the directory instead.

5. **`env` replaces the environment (#2055, supersedes D-0237's "augment").**
   `env=None` (the default) inherits; a dict is the child's whole environment
   (`{}` is empty). Add to the inherited environment with
   `env = os.environ(); env["X"] = "1"`; unset by leaving a name out. The
   program is resolved against the child's `PATH` when `env` is given (CPython's
   `os.get_exec_path(env)`), else this program's; an unset `PATH` searches
   `/bin:/usr/bin`. A name that is empty or contains `=` or NUL, or a value with
   NUL, raises `ValueError` before anything is spawned; failing to build the
   environment raises `MemoryError` (it used to drop the overrides silently).

6. **Streams and spawn options (#2056).** `process.PIPE` (-1),
   `process.STDOUT` (-2, stderr only) and `process.DEVNULL` (-3) constants, a
   descriptor (`>= 0`; a file's or a pipe's `fileno()`), or `None` (inherit) for
   `stdin` / `stdout` / `stderr` of the run family and `Popen`.
   `merge_stderr=True` stays as `stderr=STDOUT`; `capture_output` with
   `stdout` / `stderr`, and `input` with `stdin`, are `ValueError`s (CPython's
   wording). A pipeline is `Popen(cmd2, stdin=p1.stdout.fileno())` (a parameter
   cannot take both an int and a stream object). A descriptor handed to a child
   has `O_NONBLOCK` cleared (it shares the open file description). Provided
   options: `start_new_session` (`setsid`), `process_group` (`setpgid`; the two
   together are a `ValueError`), `executable` and `pass_fds` (POSIX; Windows
   raises `ValueError` for the three POSIX ones and passes `executable` to
   `CreateProcess`). A `run` timeout or cancellation kills the child's whole
   process group when it leads one (`start_new_session=True` or
   `process_group=0`) — the documented way to stop a shell's grandchildren.
   Deliberately omitted (unknown keyword): `user`, `group`, `extra_groups`,
   `umask` (`posix_spawn` cannot do them), `preexec_fn` (unsafe with the
   coroutine runtime), `close_fds=False` and `restore_signals=False` (#2046 /
   #2047 always apply), `startupinfo`, `creationflags`, `bufsize`, `pipesize`.

7. **`Popen` (#2050 #2054).** `p.stdin` / `p.stdout` / `p.stderr` are pipe
   objects (`PopenPipe`; `TextPopenPipe` in text mode) with `read(size=-1)`
   (`read(0)` is empty at once; `size > 0` waits for that many bytes or
   characters or end-of-file), `read1` (bytes only), `readline(size=-1)`,
   `readlines()`, line iteration, `write`, `flush`, `close()` (alias `close_()`), `fileno()` and
   `piped()`. Using a stream that was not piped, or one that was closed, raises
   `ValueError` (CPython: the attribute is `None` / "I/O operation on closed
   file"). New methods: `communicate(input=None, timeout=None)` (feeds stdin and
   drains stdout and stderr concurrently through the PR 1 pump, then waits; a
   timeout raises `TimeoutExpired` and keeps the output for the next call;
   input after communication started is a `ValueError`), `wait(timeout=None)`
   (raises `TimeoutExpired`, the child keeps running), `send_signal(Signal)`
   (a no-op once the child has exited), `with` (closes the pipes and waits) and
   the `args` field. A text-mode `Popen` (`text=True` …) is the struct
   `TextPopen`: its streams translate newlines as bytes arrive, count sizes in
   characters, never split a UTF-8 sequence, and decode with `errors` (UTF-8
   or ASCII only). `shell=True` runs a command string through `/bin/sh -c`. The
   D-0237 methods (`write`, `close_stdin`, `read_stdout[_all]`,
   `read_stderr[_all]`, `done`) remain as spellings of the stream methods.

8. **Helpers (#2057).** `call`, `check_call`, `check_output` (stdout; no
   `stdout=` / `capture_output=` argument, as in CPython), `getoutput` and
   `getstatusoutput` (shell, stderr merged, one trailing newline removed, `-N`
   for a signal death) behave as in CPython. `run(..., check=True)` and
   `run(cmd, shell=True)` work; `check_run` / `run_shell` remain. `import
   subprocess` is not an alias (the module is `process`).

9. **`shlex` (#2057).** A bundled pure-Zap module with CPython's `quote`,
   `split(s, comments=False, posix=True)` and `join`, in POSIX mode (verified
   against CPython 3.13 on 25k generated inputs plus the golden). `posix=False`
   raises `ValueError`; the `shlex` lexer class is not provided.

10. **Windows.** The run family keeps temp-file capture and gains the stream
    specs, `env` replacement and `executable`. Streaming `Popen` on Windows is
    added in [#2535](2535-windows-process-streams.md), which supersedes the
    temp-file capture model in this item.

## Consequences

- Source break (PR 1 was not yet released): run results are `bytes` unless
  text mode is requested, nothing is captured unless asked, `env` replaces,
  `Popen(stdin=True)` is `stdin=process.PIPE`, `Popen.write` takes `bytes`
  (`str` in text mode), reading an unpiped stream raises, the run family's
  command parameter is named `args` (CPython), and options are keyword-only.
- New runtime entry points (`zap_popen_read1` / `_readline` / `_fileno` /
  `_piped` / `_communicate` / `_take` / `_close_stream_at`,
  `zap_called_process_error_new`, `zap_timeout_expired_new` and the
  `zap_subprocess_error_*` getters); `zap_process_exec` and `zap_popen_spawn`
  take the new options.
- The `process` prelude moved to `crates/syntax/src/process_prelude.zap` and
  `process_popen.zap`.
- `docs/PYTHON_DIFFERENCES.md` lists the remaining differences.
