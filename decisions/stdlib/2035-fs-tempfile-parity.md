---
title: tempfile parity — mkdtemp args, TemporaryDirectory, absolute/cloexec/random mkstemp, gettempdir candidate order
status: Accepted
issue: 2035
pr:
date: 2026-12-14
domain: stdlib
supersedes:
superseded-by:
---

# fs tempfile parity (epic #2011, PR3)

`fs.mkdtemp` took no arguments, there was no `TemporaryDirectory`, `mkstemp`
returned a relative path with an inheritable, predictably-named descriptor, and
`gettempdir` returned a candidate without checking it was usable.

## Decisions

- **`fs.mkdtemp(prefix="tmp", suffix="", dir="") -> str`** (Python
  `tempfile.mkdtemp`). Creates a uniquely-named directory and returns its
  **absolute** path. POSIX `mkdtemp(3)` cannot place a `suffix` after its
  mandatory `XXXXXX`, so an own mkdir + `EEXIST` retry loop (the directory twin
  of the mkstemp create) supports a suffix on every platform.
- **`fs.temp_dir(prefix="tmp", suffix="", dir="") -> TemporaryDirectory`**
  (Python `tempfile.TemporaryDirectory`). The prelude `TemporaryDirectory` has a
  public on-disk `name`, an idempotent `cleanup()`, and context-manager support:
  `with fs.temp_dir() as d:` binds `d` to the path **string** (Python's
  `__enter__` returns the name) and removes the whole tree on scope exit — even
  on unwind — without following a symlink out of the tree (the `fs.rmtree`
  no-follow semantics). A repeated `cleanup()` is a no-op (`fs._rmtree_quiet`
  tolerates an already-gone root).
- **`mkstemp` hardening.** The returned path is now absolute; the descriptor is
  close-on-exec (`O_CLOEXEC` / `_O_NOINHERIT`), so an `exec*`'d child does not
  inherit it; and the 6 random characters are seeded once from the OS CSPRNG
  (`/dev/urandom`; Windows `QueryPerformanceCounter` + pid) rather than the pid
  and a counter alone, so the candidate names are no longer guessable. The
  `O_EXCL` create (which prevents clobbering) is unchanged.
- **`gettempdir` candidate order + usability.** `zap_tempdir` now follows the
  CPython candidate order — the environment variables first (POSIX: `TMPDIR`,
  `TEMP`, `TMP`; Windows: `TMP`, `TEMP`, `USERPROFILE`), then the well-known
  system dirs, then the current directory — and skips a candidate that is not an
  existing writable directory. A missing `$TMPDIR` is therefore skipped, and
  `$TEMP` is honoured on POSIX (the two pre-#2035 divergences).

## Keyword argument order (flagged)

`mkdtemp` / `temp_dir` / `mkstemp` take `(prefix, suffix, dir)` — matching each
other — whereas Python's positional order is `(suffix, prefix, dir)`. Since all
three are **recommended keyword** arguments, the positional order is only a
divergence for positional callers; it is recorded in
`docs/PYTHON_DIFFERENCES.md`. Internal consistency across the three Zap functions
was preferred over Python's positional order.

## Deferred to the io file-object model (NOT done here)

- **`temp_file` read-back** (a readable temp file, seek) needs the io file-object
  / `open()` model (#1791) — `fs.temp_file` stays write-oriented (reopen the
  `name`, or `fs.open_reader`, to read back), as documented under D-0242.
- **`TemporaryFile` / `SpooledTemporaryFile`** likewise need a readable file
  object (#1791) and are deferred there.
- The `gettempdir` usability probe approximates CPython's create-write-unlink
  test with `stat` + `access(W_OK|X_OK)` (recorded in PYTHON_DIFFERENCES).
