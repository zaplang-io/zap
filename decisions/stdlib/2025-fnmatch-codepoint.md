---
title: fnmatch — code-point matching, [!]-only negation, bounded time, and the fnmatchcase / filter / translate / escape surface
status: Accepted
issue: 2025
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# fnmatch code-point rewrite (epic #2011, PR2)

`fs.fnmatch` matched **bytes**, treated `[^…]` as a negation, and backtracked
**exponentially** on a pattern of repeated stars (a user-supplied pattern could
stall the calling thread; `fs.glob` shares the matcher). This fixes all three
and fills the missing CPython `fnmatch` surface.

## Decisions

- **Code points, not bytes.** `?` and a bracket class match exactly one Unicode
  code point; ranges compare by code point. `fnmatch("é", "?")` is now `True`.
- **`[!…]` is the only negation** (matching the class syntax D-0216 documented);
  a leading `^` is an ordinary set member, so `fnmatch("a", "[^a]")` is `True`.
  A leading `]` is a member, a `-` at an edge is a literal, and an unterminated
  `[` is a literal `[` — CPython's `fnmatch.translate` rules.
- **Bounded time.** The matcher is a two-pointer greedy scan with a single
  star-backtracking point, O(len(name) · len(pattern)); the many-star pattern
  that took seconds now returns in microseconds.
- **New functions.** `fs.fnmatchcase(name, pattern)`, `fs.filter(names,
  pattern) -> list[str]`, `fs.translate(pattern) -> str`, `fs.escape(pathname)
  -> str`.
- **Case policy.** On Zap's single-separator POSIX model (D-0211) `os.path`
  normcase is identity, so `fs.fnmatch` is case-sensitive on every platform and
  is identical to `fs.fnmatchcase`. Documented in `PYTHON_DIFFERENCES`.
- **`translate`.** Returns an anchored PCRE-style regex (`(?s:…)\Z`). Zap's `=~`
  takes a regex *literal*, not a string, so the result is informational /
  interop; its exact spelling is not guaranteed byte-identical to CPython's.

## Tests

Golden `fnmatch_codepoint_2025` (non-ASCII `?`/classes, `[!]` vs `[^]`,
unterminated and edge classes, the many-star stress, `fnmatchcase` / `filter` /
`translate` / `escape`); `seam_kwargs` binding cases. The runtime matcher was
validated against CPython 3.13 over the issue's table.
