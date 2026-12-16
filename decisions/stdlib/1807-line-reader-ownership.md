---
title: LineReader ownership — fs.open_reader owns its fd; close_, with, release at EOF and on collection
status: Accepted
issue: 1807
pr:
date: 2026-12-16
domain: stdlib
supersedes:
superseded-by:
---

# `LineReader` ownership

**Status:** Accepted

## Decision

- **`fs.open_reader(path)` owns the descriptor it opens.** It is released by
  `close_()`, by `with` exit (also on unwind, `break` and `return`), as soon as
  a read reaches end of file, and by a collector finalizer when an abandoned
  reader is reclaimed. Releasing at end of file means
  `for line in fs.open_reader(p):` in a loop never piles up descriptors even
  without `with`; end of file is then sticky for that reader.
- **`io.lines(io.reader(fd))` borrows `fd`.** `close_()` marks the reader
  closed but leaves `fd` open for its owner; `io.lines` keeps leaving the
  caller's fd open.
- **After `close_()`** every read (`__next__`, `io.readline`, `io.readall`,
  `io.readn`) raises `ValueError`; `with` on a closed reader raises
  `ValueError`; `closed()` reports it. The process-wide stdin reader
  (`sys.stdin()`, `io.reader(0)`) is never closed by `close_`.
- **Handles that own a descriptor are finalizable.** The owned reader handle
  and the `File` handle are allocated under their own pointer-free type
  descriptors instead of the generic string descriptor, because Immix may
  evacuate strings and the finalizer registry is keyed by address. `File`
  gains the same finalizer: a `File` dropped without `close_` releases its
  descriptor when collected (`closefd=False` files are left alone).

## Rationale

CPython closes an unreferenced file at refcount zero; Zap has no refcounts, so
end-of-file release covers the common loop and the finalizer covers the rest
at the next collection.

## Consequences

`fs.open_reader` lowers to one runtime call (`zap_io_reader_open`) instead of
`io.open` + `io.reader`.
