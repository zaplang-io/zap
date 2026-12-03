---
title: Expose Python directory and path operations under os
status: Locked
issue: 1779
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

# Expose Python directory and path operations under os

os.listdir(path=".") and os.scandir(path=".") default to the current
directory. os.mkdir(path, mode=511) uses the same mode rules as fs.makedirs.
os.makedirs(name, mode=511, exist_ok=False) shares recursive creation with
fs.makedirs, with Python's default collision policy.

os.rename(src, dst) uses the host rename policy. os.replace(src, dst) replaces
an existing compatible destination on POSIX and Windows. Both use a native
same-filesystem rename. os.unlink(path) aliases os.remove(path).
os.removedirs(name) removes a leaf directory and then prunes empty parents.
os.renames(old, new) creates missing destination parents, renames the entry
and then prunes empty source parents.

os.stat and os.scandir return the shared Stat and list[DirEntry] types.
os.walk(top, topdown=True, followlinks=False) uses the shared eager walker and
returns an empty list for an inaccessible root. fs.walk reports a root error.
Portable path strings are supported. dir_fd parameters and the onerror
callback are outside this surface.
