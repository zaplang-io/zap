---
title: Validate strings before using OS C-string APIs
status: Locked
issue: 1786
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

# Validate strings before using OS C-string APIs

OS-bound paths, file modes, glob patterns, environment strings and subprocess
arguments with an embedded NUL raise ValueError before a syscall uses them.
Subprocess calls validate argv, cwd and environment overrides before acquiring
pipes or temporary files. Environment names must be nonempty and free of '='.
Environment values can contain '='.

The boolean queries os.hasenv, os.path_exists, fs.exists, fs.is_dir, fs.is_file
and sys.cpu_has return False for unrepresentable inputs. Lexical path functions
and file and subprocess input contents use length-aware strings. Those
operations continue to preserve embedded NUL.
