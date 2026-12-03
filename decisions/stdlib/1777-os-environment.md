---
title: Distinguish missing and empty environment variables
status: Locked
issue: 1777
pr:
date: 2026-12-03
domain: stdlib
supersedes:
superseded-by:
---

# Distinguish missing and empty environment variables

os.getenv(key) returns Optional[str]. A missing key returns None and an empty
value returns a present empty string. A string default produces str. An
Optional[str] default, including None, produces Optional[str]. The getenv
keyword is key. Existing code that expects an empty string for a missing
variable can use os.getenv(key, "").

os.putenv(key, value) and os.setenv(name, value) overwrite a process variable.
os.unsetenv(key) removes it and succeeds if it was already absent. Child
processes inherit updates. Windows uses the native UTF-16 environment and Zap
keys and values use UTF-8. POSIX uses the process environment directly.

os.environ() returns a dict[str, str] snapshot. Changes to that dictionary
apply to the local copy. Use putenv, setenv and unsetenv for process writes.
Both setters are visible in subsequent snapshots. CPython's os.putenv updates
the process environment independently of its os.environ mapping.
