---
title: Unicode NFKC normalization subsystem + url.split confusable-netloc check
status: Locked
issue: 1962
pr:
date: 2026-12-12
domain: stdlib
supersedes:
superseded-by:
---

# Unicode NFKC normalization subsystem + `url.split` confusable-netloc check

**Status:** Locked

## Context

`url.split` (epic #1969, #1962) was the last `url` Python-parity gap: CPython
`urlsplit` runs `_checknetloc`, which NFKC-normalizes a non-ASCII authority and
rejects it if normalization introduces a `/?#@:` delimiter — the defence against
confusable homographs such as `a＃@evil.com` (`＃` → `#`), `a／b`
(`／` → `/`) or `℀` → `a/c`. The runtime had **no** Unicode-normalization
capability, so this required building the primitive from scratch.

## Decision

1. **Build a full NFKC normalization subsystem in the runtime.** NFKC-grade,
   equivalent to `unicodedata.normalize("NFKC", s)`: full compatibility
   decomposition → canonical ordering (stable sort by canonical combining class
   within each non-starter run) → canonical composition (UAX #15), with Hangul
   handled algorithmically.

2. **UCD tables are a committed, generated C source** —
   `crates/codegen/src/runtime/unicode_ucd_tables.inc.c` (canonical combining
   class, one-level compatibility+canonical decomposition mappings, primary
   canonical composites with composition exclusions already applied). Generated
   by `tools/gen-unicode-nfkc.py` from the host CPython `unicodedata`; the build
   never downloads UCD data and never runs the generator. CI verifies the
   committed file is up to date on a Python pinned to the target version
   (`python3 tools/gen-unicode-nfkc.py --check`).

3. **Unicode 15.1.0**, matching this project's reference CPython 3.13 — so the
   `_checknetloc` behaviour is byte-exact with the CPython version the rest of
   the `url` parity work is verified against, and the host `unicodedata` oracle
   agrees.

4. **The primitive is internal for now.** The NFKC core
   (`unicode_nfkc.inc.c`, pure C over byte/codepoint buffers — no GC, no ZapStr)
   backs only the `url` security check. `zap_url_check` (url.inc.c) calls
   `zap_unicode_nfkc_checknetloc` on a non-ASCII authority and raises a catchable
   `ValueError` on a confusable. A public `unicodedata.normalize(form, s)` /
   `str` method surface is a **follow-up**, tracked separately.

5. **Tracking:** a single new zaplang-io/zap issue covers the subsystem (not an
   epic); #1962 is closed by the `url` wiring.

## Rationale

- Committed generated tables keep the build offline and deterministic; a regen
  script + CI `--check` prevent silent drift.
- Deriving composition exclusions from `unicodedata` (a character is excluded
  iff its fully decomposed form does not recompose to it under NFC) avoids
  parsing `CompositionExclusions.txt` and is byte-exact with the reference.
- The algorithm and the committed C were validated against the official
  **NormalizationTest.txt** (Unicode 15.1.0) NFKC column and a full
  single-codepoint sweep (0 mismatches), run in CI by the `unicode_nfkc`
  isolation harness under ASan+UBSan.

## Divergence from Python

None intended: `url.split` now matches CPython 3.13 `urlsplit` `_checknetloc`.
An authority that is not valid UTF-8 is not rejected (it is not a confusable
vector), which CPython does not reach because it operates on an already-decoded
`str`.

## Tests

- `crates/codegen/tests/unicode_nfkc_test.c` (via `unicode_nfkc_c.rs`): the
  official conformance vectors (`tests/data/nfkc_conformance.txt`, derived from
  NormalizationTest.txt 15.1.0), idempotence, hand-picked confusables,
  combining-class reordering, Hangul LVT (de)composition, a composition
  exclusion, the ASCII fast path, and the `checknetloc` verdicts.
- `tests/golden/url_nfkc_1962.zap`: every #1962 confusable row raises; legit
  non-ASCII IDN and ASCII authorities pass. CPython-3.13-verified.
