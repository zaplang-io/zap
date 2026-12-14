---
title: pathlib.PurePath — a single POSIX path value type in a bundled pure-Zap module
status: Accepted
issue: 2030
pr:
date: 2026-12-13
domain: stdlib
supersedes:
superseded-by:
---

# pathlib PurePath (epic #2011, PR2)

Zap had no path object — `import pathlib` was `ZAP3010` and `Path("a") / "b"`
was `ZAP3003`. D-0211 ruled a `pathlib` object out of scope for #968; this adds
it.

## Decisions

- **`pathlib` ships as a bundled pure-Zap stdlib module** (the D-0081 /
  `serde` / `buildkit` mechanism): `import pathlib`, no `zap add`. It is ordinary
  Zap over the corrected `os.path_*` / `fs.*` seam, so it needs no path-specific
  compiler change (two internal `fs._purepath_norm` / `fs._path_parts` runtime
  helpers do the one lexical normalization).
- **One value type, `PurePath`** — an immutable `value struct` wrapping one
  **normalized POSIX** path string. D-0211's single `/` separator means one
  flavour: there is **no `PureWindowsPath`** (documented). Structural auto-derive
  over the string gives equality, hashing and ordering, so a `PurePath` is a
  `dict` key and is sortable.
- **Constructor `pathlib.Path(s)`** normalizes like `PurePosixPath`: collapse
  redundant separators, drop `.`, **keep `..`**, preserve the POSIX root
  (`""` / `/` / `//`). `pathlib.cwd()` / `pathlib.home()` are the environment
  entry points. (A separate normalizing `PurePath(s)` factory is not provided —
  the struct name is `PurePath`; `pathlib.Path(s)` is the one constructor.)
- **Scalar decompositions are fields** (`name`, `stem`, `suffix`, `root`,
  `drive`, `anchor`), materialized once at construction so they read as plain
  attributes (`p.name`), matching Python. Collections and recombinations are
  methods: `parts()`, `suffixes()`, `parent()`, `parents()`, `with_name()`,
  `with_stem()`, `with_suffix()`, `joinpath()`, `relative_to()`,
  `is_relative_to()`, `match()`, `full_match()`, `is_absolute()`, `as_posix()`,
  `as_uri()`.
- **`/` operator** joins a `str` on either side (`p / "seg"`, `"seg" / p`). Two
  `PurePath` operands join via `a.joinpath(b.as_posix())` (documented). `match`
  is per-segment right-aligned and does not interpret `**` (use `full_match`);
  `as_uri` does no percent-encoding in v1. These limits are in
  `PYTHON_DIFFERENCES`.

## Tests

Golden `pathlib_2030_2032` (normalization, name/stem/suffix/suffixes/parts/
parent/parents, with_*, `/` on either side, relative_to / match / full_match,
dict-key + equality); the pure members were validated against
`pathlib.PurePosixPath` on CPython 3.13.
