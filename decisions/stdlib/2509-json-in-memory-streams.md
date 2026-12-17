---
title: JSON load and dump over in-memory streams
status: Accepted
issue: 2509
pr: 2521
date: 2026-12-17
domain: stdlib
---

# JSON load and dump over in-memory streams

`json.load` accepts `io.StringIO` and `io.BytesIO` in addition to the
streams in the [stream decision](1813-json-streams.md). `json.dump`
accepts `io.StringIO`. Both read or write at the buffer's current
position, as CPython does.

- A `StringIO` load reads its text from the current position to the end
  and applies the `str` rules: an initial BOM raises CPython's
  `Unexpected UTF-8 BOM` decode error.
- A `BytesIO` load reads its bytes from the current position to the end
  and applies the byte rules: UTF-8 with an optional initial BOM, and
  `UnicodeDecodeError` for invalid UTF-8.
- A `StringIO` dump writes the encoded text at the current position, so
  it appends at the end, overwrites in the middle, and follows the
  buffer's `newline` translation. The whole document is encoded before
  the write, so a value that cannot be encoded leaves the buffer
  unchanged.
- A closed buffer raises `ValueError` from its read or write.

## `json.dump` to a `BytesIO` is a compile-time error

`json.dump` writes `str`. CPython raises `TypeError` at run time when
`BytesIO.write` receives the first chunk. Zap knows the stream type
statically, so the call fails to compile with ZAP4024 and a hint to
write `json.dumps(obj).encode()` instead. Binary `File` and `TempFile`
streams keep their run-time `io.UnsupportedOperation`, because their
mode is not part of their type.

## Dispatch

The accepted stream types stay an explicit list in the json sema check
rather than a structural `TextReader` / `TextWriter` interface. The
lowering selects a prelude helper (`__json_load_sio`,
`__json_load_bio`, `__json_write_sio`) by the stream's struct id, as it
does for `File`, `TempFile`, `Writer` and `LineReader`. A list keeps the
diagnostic naming every accepted stream, and keeps bytes-versus-text
decoding a compile-time choice: an interface would not tell a
`StringIO` from a `BytesIO` reader. Accepting any user type that
implements the stream interfaces is a separate extension.
