---
title: NanoID counts characters, not bytes; alphabet must be str
status: Accepted
issue: 2156
pr:
date: 2026-12-07
domain: stdlib
---

# NanoID counts characters, not bytes (#2156)

## Context

D-0233 specified `uuid.nanoid([alphabet,] size)` as "`size` chars" drawn from an
alphabet whose length is in `1..256`, without saying whether "chars" and the
`1..256` bound are measured in bytes or in Unicode characters. The original
runtime (`crates/codegen/src/runtime/uuid.inc.c`, `zap_uuid_nanoid`) measured
both in **bytes**: it took the alphabet length from `al->len`, selected one
*byte* per output position, and applied the `1..256` limit to the byte length.
For any non-ASCII alphabet this split multibyte characters and returned a `str`
holding invalid UTF-8 (e.g. `nanoid("é", 5)` returned 5 random bytes drawn from
`c3 a9`), and it rejected alphabets of fewer than 256 *characters* once their
byte length crossed 256.

Separately, the sema facet (`crates/sema/src/modules/uuid.rs`) accepted a
`bytes` alphabet via `expect_data` while the result is typed `str`, so
`uuid.nanoid(b"\xff", 3)` type-checked and produced an invalid `str`.

## Decision

`nanoid` operates on **whole characters**, matching the third-party
`nanoid.generate(alphabet, size)` (Python's standard library has no NanoID) and
the str byte-vs-codepoint direction of epic #1638:

1. The result is always a valid `str` of exactly `size` **characters**, each a
   whole character of the alphabet, chosen uniformly **by character**. The
   existing masked rejection sampling over the OS CSPRNG is preserved; the mask
   and step are now computed from the **character count**, and the selected
   index addresses a character via a per-character byte-offset table, so no
   character is biased and no multibyte sequence is split.
2. The `1..256` alphabet-length limit counts **characters**. An alphabet of
   257 or more characters raises the existing catchable `ValueError`
   ("alphabet length must be between 1 and 256"), regardless of byte length.
3. A **`bytes`** alphabet is **rejected at compile time** (ZAP4024): the
   `nanoid` alphabet argument must be `str`. A `str` is always valid UTF-8, so
   the runtime can never be handed bytes that would produce an invalid `str`.
   This is the preferred clean path over a runtime validation of arbitrary
   bytes; `bytes` remains accepted by every *other* uuid entry point
   (`parse`/`UUID`/`from_bytes*`/`uuid3`/`uuid5`) via `expect_data`.

`size == 0` (yields `""`), an empty alphabet (`ValueError`), and a negative
`size` (`ValueError`) are unchanged. The default URL-safe alphabet and every
ASCII custom alphabet are byte-for-byte unaffected: for a pure-ASCII alphabet
character count equals byte count, and the runtime keeps the original
direct-write fast path, so the CSPRNG stream and output are identical to before.

## Consequences

- Non-ASCII alphabets now work: `nanoid("é", 5) == "ééééé"`, and mixed-width
  alphabets return valid UTF-8 of the requested character length.
- `uuid.nanoid(b"...", n)` is now a compile error rather than a silent source of
  invalid `str`. This is the intended tightening; no released program relied on
  it producing a valid value.
