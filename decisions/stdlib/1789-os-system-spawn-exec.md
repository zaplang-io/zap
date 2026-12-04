---
title: os system, posix_spawn, exec and the omitted launch surface
status: Locked
issue: 1789
pr:
date: 2026-12-04
domain: stdlib
supersedes:
superseded-by:
---

# `os` system, posix_spawn, exec, and the omitted launch surface

**Status:** Locked

## Decision

Record, per function, which of Python's `os` process-launch names Zap provides,
which it routes through `process`, and which it deliberately omits (closing
#1789).

### Provided

- **`os.system(cmd) -> int64`** — run `cmd` through the system shell, inheriting
  the parent's stdio, returning the **raw platform status** (a wait-encoded
  status on POSIX, the exit code on Windows — CPython parity per platform).
- **`os.posix_spawn(path, argv, env) -> int64`** (the child pid) — launch
  without forking.
- **`os.execv(path, argv)`**, **`os.execvp(file, argv)`**,
  **`os.execve(path, argv, env)`** — replace the current process image; they
  never return on success and raise `OSError` on failure.

For `os.posix_spawn` and `os.execve`, an **empty `env` dict inherits** the
parent environment — the Zap `process` convention — rather than giving the child
an empty environment. This is a **deliberate divergence from CPython**, where an
empty mapping means an empty environment; it keeps `os` consistent with
`process.run` / `process.Popen` and avoids the near-always-a-bug empty
environment. Documented in `docs/PYTHON_DIFFERENCES.md`.

### Omitted (with a replacement hint)

Each omitted name reports a `ZAP3003` that **names its Zap replacement** instead
of a bare "no such function":

- **`os.fork`** — unsafe under Zap's M:N scheduler and moving GC: `fork` would
  duplicate only the calling thread, leaving runtime locks and the collector
  mid-flight. → `os.posix_spawn`, or `process.Popen` / `process.run`.
- **`os.popen`** — returns a CPython text file object; Zap streams through
  `process.Popen`. → `process.Popen` / `process.run_shell`.
- **`os.spawn*`** family (`spawnv`/`spawnve`/`spawnvp`/`spawnvpe`/`spawnl`/
  `spawnle`/`spawnlp`/`spawnlpe`) — the `P_WAIT`/`P_NOWAIT` mode surface. →
  `os.posix_spawn` + `os.waitpid`, or `process.run`.
- **`os.execl*`** (`execl`/`execle`/`execlp`/`execlpe`) and **`os.execvpe`** — the
  variadic / PATH+env convenience forms. → the provided `execv`/`execvp`/
  `execve`.

### `os.system` == `process.run_shell(cmd, capture_output=False)`

The faithful `os.system` replacement for code that wants the output on the
terminal (not captured) is `process.run_shell(cmd, capture_output=False)`
(D-0237): it runs `cmd` through the system shell and inherits the parent's
stdout/stderr. `os.system` additionally returns the raw wait status for callers
that only need the status int.

## Rationale

- **`fork` cannot be made safe here.** In a multithreaded process `fork`
  duplicates only the calling thread; the moving GC and the M:N scheduler can be
  mid-operation in another thread, so the child inherits locks held by threads
  that no longer exist — classic post-`fork` deadlock/corruption, which CPython
  itself warns about. `posix_spawn` (fork-free spawn-and-exec, already used
  internally by `process.run`) is the safe primitive, so it is what the `fork`
  diagnostic points to.
- **Provide `posix_spawn` and `exec*`, route the rest through `process`.**
  `posix_spawn` and the `exec*` core are genuinely needed by launchers and
  wrappers (the issue's example is `os.execvp`). The `spawn*` mode family and the
  `execl*`/`execvpe` convenience forms are thin sugar over these primitives;
  Python's own docs steer users to `subprocess`, so Zap omits them with a hint
  rather than carrying redundant surface. `popen`'s file-object return is a poor
  fit for Zap's streaming model, which is `process.Popen`.
- **Empty `env` inherits.** Matching CPython's empty-environment meaning would be
  a footgun (a child with no `PATH`/`HOME`) and would diverge from the rest of
  the `process` surface, which already treats `{}` as "inherit". Consistency
  within Zap wins; the divergence is documented.
- **Diagnostic hints, not silent absence.** Since Python users reach for these
  names by habit, the omitted ones emit a `ZAP3003` that names the replacement,
  turning a dead end into a one-line fix.
