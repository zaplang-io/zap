---
title: Recursive directory creation validates collisions and accepts mode
status: Locked
issue: 1787
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

# Recursive directory creation validates collisions and accepts mode

fs.makedirs(path, mode=511, exist_ok=True) creates missing ancestors and
applies mode to the final directory. The mode accepts bits 0000 through 7777
in octal. POSIX applies the umask and gives newly created parents mode 0777
before masking. Windows uses inherited permissions.

The existing-directory default preserves fs callers. Pass exist_ok=False to
raise FileExistsError on any existing final entry. With exist_ok=True, a
directory or a symlink to a directory succeeds. A regular file or a symlink
to a file still raises FileExistsError. An intermediate file raises
NotADirectoryError. Trailing separators retain the same final-entry checks.
