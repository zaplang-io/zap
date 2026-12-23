---
title: `close` is an ordinary name, not a reserved keyword
status: Locked
issue: 2525
pr:
date: 2026-12-18
domain: lang
supersedes:
superseded-by:
---

# `close` is not reserved

**Status:** Locked

## Context

`close` was a reserved keyword, but its only meaning is the built-in channel
function `close(ch)` (design/0005-concurrency.md). The parser already read it
back as a callable name in expression position, and #1782 already accepted it
after `.` so `os.close(fd)` parsed. What the reservation still did was make
`def close(self)` a parse error. Every stdlib object with Python's `close()`
method therefore used `close_()` instead: `File`, the io readers, writers and
in-memory streams, `NamedTemporaryFile`, `GzipFile`, `TarFile`, `ZipFile`, and
`process.Popen` (#2058). Python code ported to Zap had to rename every call.

## Decision

1. The lexer no longer reserves `close`; it is an IDENT. `close(ch)` resolves
   to the built-in exactly as before. A program can now use `close` as a
   method, field, parameter, keyword label or variable name, like any built-in
   function name (`len`, `print`).
2. Each stdlib type that had `close_()` gains `close()`. `close_()` stays as an
   alias, so existing code keeps compiling. Deprecating it is left to a later
   decision.
3. `docs/GRAMMAR.ebnf` records `close` beside the soft keywords. Removing a
   reserved word is strictly widening: every program that parsed before still
   parses.

## Consequences

- A user-defined free function named `close` shadows the built-in, as a
  function named `len` does.

## Amendment (2026-12-23, #2458)

The Consequences line "A user-defined free function named `close` shadows the
built-in, as a function named `len` does" was not true when it was written:
an unqualified `close(...)` (and `len(...)`) still reached the built-in.
It holds from [2458-program-names-shadow-builtins](2458-program-names-shadow-builtins.md)
on. The decision above is otherwise unchanged.
