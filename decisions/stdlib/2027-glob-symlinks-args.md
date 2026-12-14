---
title: glob — CPython glob.glob parity (./, ../, absolute, trailing slash, **), symlink following made cycle-safe, and the root_dir / include_hidden / escape surface
status: Accepted
issue: 2027
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# glob CPython parity + cycle-safe symlinks (epic #2011, PR2)

`fs.glob` returned nothing for `./`, `../` and absolute patterns, dropped a
leading `/`, mishandled a trailing `/` and trailing `**`, and did not follow
symlinks. This realigns it to CPython `glob.glob` and corrects the symlink
clause of D-0216.

## Decisions

- **Signature follows CPython:** `fs.glob(pattern, root_dir=".",
  include_hidden=False) -> list[str]` — the argument order is `(pattern,
  root_dir)` (the previous `(root, pattern)` order is replaced). Results stay
  root-relative and **sorted** (D-0216). `recursive` is implicit: `**` always
  spans directories; there is no `recursive` flag (nor the `ZAP4023` it raised).
- **Lexical segments resolve.** A literal `.` / `..` segment resolves for
  traversal but is kept verbatim in the result (`glob("sub/../*.txt")` →
  `sub/../a.txt`). A no-magic pattern returns itself when it exists.
- **Trailing `/` matches directories only** (and keeps the slash); a trailing
  `**` matches the directory itself (as `prefix/`) plus every descendant,
  files included.
- **Absolute pattern** searches from `/` and returns absolute paths; `root_dir`
  is ignored for it. An empty `root_dir` means the current directory.
- **Symlinks are followed, cycle-safe (corrects D-0216).** `fs.glob` follows
  symlinked directories like `glob.glob` (so `**/*.txt` reaches files under a
  symlink). Unlike CPython — whose `**` walk is bounded only by the OS `ELOOP`
  limit and can run for a very long time on a cycle — Zap never re-enters a
  directory already on the current descent path, so a symlink cycle yields a
  **finite** result. This is the one intended divergence, documented in
  `PYTHON_DIFFERENCES`.
- **New:** `include_hidden` (dot entries are otherwise skipped unless the
  pattern segment itself starts with `.`), and `fs.escape(pathname)`.
- **Deferred:** `fs.iglob` (lazy) waits on the iterator protocol (#1031);
  recorded as a follow-up.

## Tests

Golden `glob_pattern_2027` (every issue row over a mkdtemp tree with a symlink,
`include_hidden`, an absolute pattern, the default/empty root, and a symlink
cycle that must terminate); `seam_kwargs` binding cases. Validated against
CPython 3.13.
