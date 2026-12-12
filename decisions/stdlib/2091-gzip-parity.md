---
title: gzip compression and streaming file compatibility
status: Locked
issue: 2091
pr: 2418
date: 2026-12-12
domain: stdlib
---

# gzip compression and streaming files

`gzip.compress(data, compresslevel=6, *, mtime=0)` returns `bytes`.
The timestamp accepts integer seconds from 0 through 4294967295. Pass
`mtime=None` to use the current time. The OS byte is 255 on every target.
The one-shot gzip and zlib functions and zlib checksums accept `bytes`,
`bytearray`, `bytesview`, and UTF-8 `str`. Zlib receives large buffers in
chunks that fit its 32-bit counters. Views operate on their selected range.
The public compression calls validate integer levels before narrowing them.

`gzip.decompress(data)` returns every member's bytes in order. It accepts
empty input and zero padding between members or after the last trailer.
Invalid framing, method, CRC or size raises `gzip.BadGzipFile`, a subclass of
`OSError`. A truncated member raises `EOFError`. Invalid DEFLATE data raises
`zlib.error`. Exceptions propagate through local `try` and `with` cleanup.
System zlib also validates the gzip header CRC and reserved flags.

## Files and streams

```zap
with gzip.open("sample.gz", "wt", compresslevel=6) as output:
    output.write("one\ntwo\n")
with gzip.open("sample.gz", "rt") as input_file:
    assert input_file.readline() == "one\n"
```

`gzip.open(filename, mode="rb", compresslevel=6, *, encoding=None, errors=None,
newline=None)` opens a `str` path or wraps a `GzipStream`. Binary modes are
`r/rb`, `w/wb`, `x/xb`, and `a/ab`. The literal modes `rt`, `wt`, `xt`,
and `at` select `GzipTextFile` at compile time. A runtime mode string selects
the binary API. The `x` modes require a new path and the `a` modes add a
member. A borrowed stream's current position determines where data starts.

Both handles implement `with` and line iteration. Call `close_()` to close
explicitly. The binary handle returns `bytes` and counts byte positions.
The text handle reads and writes `str`. It supports UTF-8, the `strict`,
`ignore`, and `replace` decoding policies, and either universal newline
translation (`None`) or LF-only input (`"\n"`). Text writes use the exact
line endings supplied by the caller. Other text options raise `ValueError`.

`gzip.GzipFile(filename=None, mode=None, compresslevel=6, fileobj=None,
mtime=None)` produces the binary `GzipFile`. Omitted mode means `"rb"`.
When writing, omitted `mtime` uses the current time. Binary handles provide
`read`, `read1`, `readline`, `readlines`, `readinto(bytearray)`, `peek`,
`write`, `writelines(list[bytes])`, `flush`, `tell`, and `seek`. Use
`readable()`, `writable()`, `seekable()` and `closed` to query state.
Backward seeks replay from the compressed origin on seekable sources. Write
seeks advance by padding with zeros. Reads with explicit lengths and internal
codec buffers are bounded. Reading to EOF or returning an entire line naturally
allocates storage for that result.

The structural `GzipStream` protocol exposes `read(int64) -> bytes`,
`write(bytes) -> int64`, `flush()`, `seek(int64, int64) -> int64`, and
`seekable() -> bool`. Unsupported operations on a particular source may raise
`OSError`. A borrowed source stays open when the gzip wrapper closes. Read
results must fit the requested length and empty bytes indicate EOF. Path
descriptors close on scope exit, including when an exception leaves the body.
Use a context manager or explicitly close the wrapper to finish the gzip trailer.

`name` is the supplied path or filename. A writer uses the basename without
a trailing `.gz` as the member's Latin-1 FNAME. An empty basename or a basename
with characters outside Latin-1 omits the entire FNAME field.
`mtime` is `Optional[int64]` and reflects the most recently decoded header
on a reader. `member_name` exposes the decoded FNAME, if present, as Latin-1,
with a 4095-byte metadata limit.

## Implementation

Keep stream ownership, iteration, and typed file mode wrappers in the Zap
prelude. Keep zlib state and bounded codec buffers in a finalized native handle.
Use the portable `os` descriptor seams for path I/O. The backend remains
selected by the existing gzip/zlib link gate. The existing qualified calls,
keyword binding, attributes, and exception grammar cover the API.
