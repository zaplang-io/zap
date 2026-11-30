---
title: "`print`/`str`/`repr` of `bytes` render the CPython `b'...'` form"
status: Locked
issue: 2178
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# `bytes` stringifies to its `b'...'` repr

**Status:** Locked. Closes the display-parity gap in #2178 (part of the
Python-parity epic #2171, a probe point for #1214 / the spec #1211). `print`,
`str`, and an f-string field of a `bytes` value previously rendered the
**decoded UTF-8 text** (`print(b"ab")` printed `ab`, and a 1-arg `str(b"ab")`
implicitly UTF-8-decoded, faulting on invalid UTF-8). CPython renders the
quoted-escaped `b'...'` bytes-repr instead — `print(b"ab")` and `str(b"ab")`
both yield `b'ab'`. The issue was labelled `design-decision`; the maintainer has
directed CPython-parity, recorded here.

## Decision

`str(x)`, `print(x)`, `repr(x)`, and an f-string field `f"{x}"` of a `bytes`
value `x` all render CPython's quoted-escaped bytes-repr, `b'...'`:

- Printable ASCII bytes `0x20..=0x7e` pass through literally, **except** the
  active quote and backslash, which are backslash-escaped.
- `\t`, `\n`, `\r`, and `\\` use their short escapes.
- Every other byte — the remaining C0 controls, `DEL` (`0x7f`), and **all** high
  bytes `0x80..=0xff` — uses `\xNN` with lowercase hex. Unlike a `str` repr,
  high bytes are never passed through as raw UTF-8: a `bytes` repr is pure
  ASCII.
- Quote selection matches CPython: single quotes by default, switching to double
  quotes only when the value contains a single quote but no double quote. When
  both are present the value is single-quoted and the embedded single quotes are
  escaped.
- Empty `bytes` renders `b''`.

This makes `str(bytes)` equal to `repr(bytes)`, exactly as CPython's `bytes`
type has no decoding `__str__`. The single `RenderMode::Str`/`RenderMode::Repr`
Display protocol (#274, D-0124) now routes `bytes` to the same `b'...'` renderer
in both modes.

An **explicit decode** is unchanged and remains the only way to obtain the
decoded text: the 2-arg `str(bytes, encoding[, errors])` form (#1459), e.g.
`str(b"ab", "utf-8") == "ab"`. It still routes through `zap_str_decode` and
still raises a catchable `ValueError` on a strict decode failure. Byte-level
operations (indexing → `int`, slicing → `bytes`, concatenation, equality,
iteration, `len`) are untouched.

## Rationale

Zap aims to be Python-readable with CPython's runtime semantics over the shared
subset (#374). The implicit-UTF-8-decode of 1-arg `str(bytes)` was a silent
divergence: it produced different output from CPython and could fault at runtime
on binary data that has no textual reading. Routing the default render to the
`b'...'` repr removes both the surprise and the fault, and leaves one obvious,
explicit spelling (`str(bytes, "utf-8")`) for callers that genuinely want the
decoded text. The alternative — keeping the implicit decode — was rejected: it
diverges from CPython, is lossy/raising on non-text bytes, and splits the
`str`/`repr` contract that is unified everywhere else.

## Representation (reuse)

No new ZIR `Inst` variant, no new codegen arm, and **no runtime change**: the
`b'...'` renderer `zap_bytes_repr` already existed (it served nested/`repr`-mode
rendering and container elements, which were already correct). Three IR/sema
touch points route `bytes` to it:

- `crates/ir/src/lower/strings.rs`: the `Ty::Bytes` arm of `render_value` now
  dispatches to `zap_bytes_repr` in **both** `RenderMode::Str` and
  `RenderMode::Repr` (where `Str` previously called the decoding
  `zap_bytes_to_str`). This is the `str()`/`repr()`, f-string-field, and
  keyword-`print` path. Because `zap_bytes_repr` performs no decode and never
  raises, the call is a plain (non-throwing) `Inst::Call`.
- `crates/ir/src/lower.rs`: the bare `print(...)` fast path (`Inst::Print`) kept
  `bytes` on the raw write path (emitting the decoded bytes); it now routes
  `Ty::Bytes` — and a materialized `bytesview` — through `render_str` too, so
  `print(b"ab")` equals `print(str(b"ab"))`. A bare `str` still writes unquoted.
- `crates/sema/src/lib.rs`: the f-string renderability gate (`check_renderable`,
  `ZAP4024`) did not list `Ty::Bytes`, so `f"{some_bytes}"` was a compile error;
  it now accepts `bytes`, matching the renderer.

`zap_bytes_to_str` is retained for any future use but is no longer reached by the
render path; container-of-`bytes` rendering was already `b'...'` and is
unaffected.

## Consequences

- `print`/`str`/`repr`/f-string of `bytes` are parity-correct; one more entry
  for the conformance matrix (#1212), pinned as a CPython differential fixture
  `tests/diff/bytes_repr.zap` (printable, `\x00`/`\xff`, short escapes, embedded
  quotes with both quote-selection branches, empty `b""`, `str`/`repr`/f-string
  agreement, the issue's `a + b` concat repro, and an explicit decode still
  yielding plain text).
- Observable behavior change for existing programs that relied on 1-arg
  `str(bytes)` / `print(bytes)` to decode: they now see `b'...'`. The in-tree
  fixtures that used `str(bytes)` as the decode idiom were migrated to the
  explicit `str(bytes, "utf-8")` form (same expected output), and
  `tests/golden/bytes_invalid_utf8.zap` now exercises the decode fault through
  that explicit form.
- The pre-existing "Zap's `print(bytes)` repr diverges from CPython" note (e.g.
  in `tests/diff/seq_repeat_bytes.zap`, decisions/lang/2176-sequence-repetition.md)
  is resolved by this decision.
