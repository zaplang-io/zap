---
title: os.path — keep flat path_* with a naming diagnostic, add getsize / commonpath / samefile / islink / expandvars and friends, and an explicit not-provided list
status: Accepted
issue: 2029
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# os.path missing functions + spelling (epic #2011, PR2)

CPython's `os.path` functions were spread over `os.path_*`, `fs.*`, and some had
no equivalent; `os.path.join(...)` gave an unhelpful error.

## Decisions

- **Spelling: keep flat `os.path_*`, improve the diagnostic.** Zap has no
  `os.path` submodule (consistent with its flat module model — there is no
  `X.Y.Z` stdlib namespace). A bare `os.path` attribute access now reports
  `module 'os' has no attribute 'path'` and names the fix: the flat `os.path_*`
  functions, or `import pathlib` for a path object. A real submodule namespace
  was considered and rejected as an out-of-scope module-system change.
- **Added (common, lexical or cheap):** `path_getsize`, `path_isdir`,
  `path_isfile`, `path_islink`, `path_lexists`, `path_commonpath`,
  `path_commonprefix`, `path_samefile`, `path_expandvars`, `path_getmtime` /
  `path_getatime` / `path_getctime` (as `float64` with sub-second precision),
  `path_splitdrive`, `path_splitroot`, `path_normcase`. Predicates return
  `False` (never raise) for a missing path, as in Python; `getsize` /
  `get*time` / `samefile` raise `OSError` on a missing path.
- **Not provided (documented):** `ismount`, `isjunction`, `isdevdrive`
  (filesystem-table / platform concepts outside Zap's POSIX model),
  `sameopenfile` / `samestat` (fd- and stat-struct-based; no such surface). On
  Zap's single-separator POSIX model `splitdrive` is always `("", path)` and
  `normcase` is the identity.

## Tests

Golden `os_path_posix_2028_2029` (predicates true/false incl. missing paths,
`getsize`, `samefile` over a hard-reachable link, `commonpath` / `commonprefix`
incl. the mixed-absolute `ValueError`, `expandvars`, `splitdrive` / `splitroot`);
`seam_kwargs` rows with Python parameter names.
