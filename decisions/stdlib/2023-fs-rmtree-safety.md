---
title: fs.rmtree refuses files and symlinks, traverses symlink-safely, and gains ignore_errors
status: Accepted
issue: 2023
pr:
date: 2026-12-12
domain: stdlib
supersedes:
superseded-by:
---

# fs.rmtree safety

**Status:** Accepted

## Decision

`fs.rmtree(path, ignore_errors=False)`:

- A non-directory argument raises `NotADirectoryError` and a symbolic-link
  argument raises `OSError`; neither removes anything (shutil parity). Previously
  a file was unlinked and a directory symlink's link was deleted.
- The POSIX traversal is anchored to open directory descriptors
  (`openat` / `unlinkat` / `fstatat` with `AT_SYMLINK_NOFOLLOW`, directories
  opened `O_NOFOLLOW | O_DIRECTORY`), so swapping a directory for a symlink
  mid-walk cannot redirect a delete outside the tree.
- On Windows the per-entry check uses the no-follow `GetFileAttributes`
  reparse-point test (not `stat`), so a directory symlink or junction inside the
  tree is removed as a link, never followed into the target.
- `ignore_errors=True` swallows every per-entry failure.

The callable `onexc=` hook of CPython is **not provided** (it takes a first-class
function value); recorded in docs/PYTHON_DIFFERENCES.md and left for a follow-up.

## Rationale

`shutil.rmtree` raises `NotADirectoryError` for a file and `OSError` for a
symlink, and uses a symlink-attack-resistant traversal where the platform allows
it. Zap's version deleted a plain file argument outright, deleted a directory
symlink's link, and — most dangerously — on Windows used `stat` (following
reparse points), so a junction inside the tree had its *target's* contents
deleted. The path-based POSIX traversal was also TOCTOU-racy. Anchoring to open
fds and refusing the non-directory/symlink argument closes both the surprising
deletes and the escape-the-tree hazard.

## Consequences

- `zap_fs_rmtree` takes an `ignore_errors` bool (as `int64`); the lowering pads
  the optional keyword and `seam_sigs.rs` carries `SeamDefault::Bool(false)`.
- The POSIX core is a recursive `*_at` helper owning each directory fd; the
  Windows core is a path-based recursion that never descends a reparse point.
- `onexc=` remains a gap until function values can be threaded through the seam.
