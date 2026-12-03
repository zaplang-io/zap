---
title: Capture errno and paths on native OS errors
status: Locked
issue: 1778
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

# Capture errno and paths on native OS errors

The errno-driven OS, filesystem and I/O seam maps ENOENT to FileNotFoundError,
EEXIST to FileExistsError, EACCES and EPERM to PermissionError, EISDIR to
IsADirectoryError and ENOTDIR to NotADirectoryError. Other errno failures use
OSError. Each of these types is catchable as OSError or Exception.

An ordinary catch naming a built-in OSError type exposes errno as
Optional[int64] and strerror, filename and filename2 as Optional[str]. A raise
with only a message has None in those fields. A caught binding still yields
the human-readable message in string operations. Paths are included in the
error message and stored separately for programmatic use.

os.strerror(code) returns the host C library's description for a native errno
number. The host determines the errno number and localized message.
