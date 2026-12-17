---
title: str(bytes, encoding) decode follows CPython's codec names and errors
status: Accepted
issue: 2523
pr: 2521
date: 2026-12-17
domain: lang
supersedes: 1459-str-bytes-decode
superseded-by:
---

# `str(bytes, encoding)` decode follows CPython's codec names and errors

[#1459](1459-str-bytes-decode.md) raised `ValueError` for every decode
problem and matched a few exact spellings of each encoding. The encoder added
by [#2519](2519-str-encode-bytes.md) follows CPython, so the two disagreed.

## Decision

`str(bytes, encoding, errors="strict")` keeps its signature and its three
codecs, and changes as follows:

- **Names.** The encoding goes through the encoder's lookup: CPython's
  normalization and the alias sets of `utf_8`, `ascii` and `latin_1`
  (`UTF8`, `utf_8`, `u8`, `us`, `646`, `iso8859-1`, `l1`, `cp819`, ...).
- **Unknown names.** An unknown encoding raises
  `LookupError("unknown encoding: <name>")`. An unknown handler raises
  `LookupError("unknown error handler name '<name>'")`, and only when a byte
  needs the handler, as in CPython.
- **Strict failures** raise `UnicodeDecodeError` (a `ValueError`, so existing
  `except ValueError` blocks still catch them) with CPython's message: the
  byte value and position for one byte, the position range when the
  offending UTF-8 prefix is longer, and CPython's reason (`invalid start
  byte`, `invalid continuation byte`, `unexpected end of data`, `ordinal not
  in range(128)`).
- **Handlers.** `replace` (one U+FFFD per maximal invalid subpart), `ignore`,
  and now `backslashreplace` (`\xNN` per byte). `xmlcharrefreplace` is
  encode-only and raises CPython's `TypeError` when consulted.
  `surrogateescape` and `surrogatepass` act as `strict`, because a Zap `str`
  cannot hold the lone surrogates CPython would produce.
- `latin-1` never fails.

## Consequences

Code that caught an unknown encoding or handler with `except ValueError` must
catch `LookupError` instead. Strict decode failures are still caught by
`except ValueError`.
