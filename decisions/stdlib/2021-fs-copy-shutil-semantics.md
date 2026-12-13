---
title: fs copy/move/copytree adopt shutil destinations, return values, dirs_exist_ok default and aggregated errors
status: Accepted
issue: 2021
pr:
date: 2026-12-12
domain: stdlib
supersedes:
superseded-by:
---

# fs copy shutil semantics

**Status:** Accepted

## Decision

- `fs.copy` / `fs.copy2` / `fs.move` into an existing **directory** place the
  file as `dst/basename(src)` (shutil parity), and `fs.move` across devices now
  handles directories (tree-copy then remove) and symlinks (recreated as a
  symlink).
- `fs.copy` / `fs.copyfile` / `fs.copy2` / `fs.move` / `fs.copytree` return the
  **destination path** (`str`); previously they returned `()`.
- `fs.copytree` creates missing parents of the destination, rejects a regular-file
  source with `NotADirectoryError`, and its `dirs_exist_ok` default is **`False`**
  (an existing destination raises `FileExistsError`); `dirs_exist_ok=True` opts
  into the merge. This **supersedes D-0224**, which recorded always-merge.
- `fs.copytree` continues past a failed entry and raises **one aggregated**
  `OSError` at the end listing every entry it could not copy (shutil.Error
  behaviour); a structured `.errors` list is deferred.
- New functions: `fs.copyfile`, `fs.copy2`, `fs.copymode`, `fs.copystat`. New
  `fs.copytree` keywords: `symlinks`, `ignore_dangling_symlinks`, `dirs_exist_ok`.
- **Not provided** (recorded in docs/PYTHON_DIFFERENCES.md): the callable
  `copy_function=` and `ignore=` / `ignore_patterns` keywords. They take a
  first-class function value, which the seam cannot yet thread; filed for a
  follow-up rather than approximated.

## Rationale

Every row here is a `shutil` divergence that surprises a Python reader:
`copy("f", dir)` raised `Is a directory` instead of creating `dir/f`;
`move(dir, empty_dir)` replaced the target instead of nesting under it;
`copytree` always merged and overwrote, stopped at the first failure, and
returned nothing. Matching `shutil` makes the surface predictable and lets a
caller use the returned path. Flipping `dirs_exist_ok` to `False` is also the
safer default (the old always-merge silently overwrote), and is worth revisiting
D-0224 for. The aggregated-error behaviour is what makes `copytree` usable on a
tree with one bad entry (a dangling symlink) without losing the rest.

Deferring the callable options keeps this PR free of a new language dependency
(function values through the seam); they are the only `shutil.copytree` features
that need one.

## Consequences

- `seam_sigs.rs` gains the new rows and `SeamDefault::Bool(false)` for the three
  `copytree` keywords; `copy`/`move`/`copytree` lower throwing `call_ret`
  returning a `str` pointer.
- `copytree`'s continue-and-accumulate relies on the non-raising copy core from
  [2016](2016-fs-copy-data-safety.md).
- D-0224's always-merge wording is now superseded; the merge path lives behind
  `dirs_exist_ok=True`.

Data-safety is [2016](2016-fs-copy-data-safety.md); metadata is
[2018](2018-fs-copy-metadata.md).
