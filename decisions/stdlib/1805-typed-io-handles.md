---
title: io and sys handles are distinct opaque types; io._* / sys._* are prelude-only; sys streams are objects
status: Accepted
issue: 1805
pr:
date: 2026-12-16
domain: stdlib
supersedes:
superseded-by:
---

# Typed io handles (#1805)

**Status:** Accepted. Revises D-0217 (`sys.stdin()` / `stdout()` / `stderr()`
returned opaque `bytes`) and the `bytes` typing of the D-0212 reader and the
D-0240 writer handles.

## Decision

- **`Ty::IoHandle(kind)`**, modelled on `Ty::NetHandle` (#1977) and
  `Ty::TlsHandle` (#2013): `io.Reader` (`io.reader(fd)`, `http.body_reader`,
  `http.req_body_reader`), `io.WriterHandle`, `io.FileHandle`, `io.StdHandle`,
  `io.StringBuffer` and `io.BytesBuffer` (the handles inside `Writer`, `File` /
  `TempFile`, `StdStream`, `StringIO`, `BytesIO`). A handle is assignable only
  to its own kind; `bytes` and other kinds are compile errors (`ZAP4001` /
  `ZAP4021`); indexing, slicing, `len`, `print`, `+` and iteration are
  rejected. Sema-only: one GC pointer word at the IR level, so codegen and GC
  rooting are unchanged.
- **The io read functions** (`io.readline` / `readall` / `readn` / `lines`)
  take an `io.Reader` or a `LineReader`.
- **`sys.stdin()`** is a `LineReader` over the shared stdin reader, so
  `for line in sys.stdin():` yields lines (it used to iterate the handle's
  bytes) and `sys.stdin().readline()` / `read()` work. **`sys.stdout()` /
  `sys.stderr()`** are the prelude `StdStream` (`write`, `write_bytes`, `flush`,
  `fileno`, `isatty`, `readable` / `writable` / `seekable`, `closed`).
  `sys.write(stream, data)` / `sys.flush(stream)` take a `StdStream`, so
  `sys.write(sys.stdin(), …)` and `sys.write(b"x", …)` are compile errors.
- **Internal entry points.** `io._*` and `sys._*` exist only inside prelude
  bodies (`checker.in_internal_fn`), the json / xml / uuid convention: user code
  gets "module 'io' has no function '_writer_write'".
- **Other modules.** zlib, gzip, process and http still have `bytes`-typed
  handles and/or user-callable `_*` internals; they are listed in #2483.

## Rationale

The runtime casts each handle to its own C struct without checking, so a
`bytes` value or a handle of the wrong kind read or wrote out of bounds. With a
distinct type per kind, a wrong value can no longer reach the runtime.

## Consequences

Code that stored the old handles as `bytes` (`list[bytes] s = [sys.stdout()]`)
must use the new types (`list[StdStream]`, `io.Reader r = io.reader(0)`).
