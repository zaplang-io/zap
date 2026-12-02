---
title: "json: exact numbers — arbitrary-precision Int(bigint) + parse_float=\"decimal\""
status: Accepted
issue: 1806
pr:
date: 2026-12-02
domain: lang
supersedes:
superseded-by:
---

# `json`: exact numbers — `Int(bigint)` + `parse_float="decimal"` (#1806)

**Status:** Accepted. Amends the **number model (fork N)** of the `json` design
(`design/0010-json.md`, D-0059). The dynamic DOM now carries every JSON integer
as an arbitrary-precision `JsonValue.Int(bigint)`, and `json.loads` grows an
optional `parse_float` carrier-tag so a fraction can be read into an exact
`JsonValue.Decimal(Decimal)` instead of a lossy `float64`. The D-0059 limitation
"integers outside `i64` range decode to `Float` (lossy beyond 2^53);
arbitrary-precision `BigInt` and a lossless raw-number path are deferred" is
**lifted** — `bigint` (#1657) and `Decimal` (#981) now both exist.

## Decision

1. **Integers are arbitrary-precision, always.** `JsonValue.Int` carries a
   `bigint`, not an `int64`. An integer literal of any magnitude decodes to
   `Int(bigint)` and re-serializes byte-for-byte (`str(bigint)`); nothing ever
   silently widens an integer to `Float`. There is deliberately **one** integer
   variant (matching CPython, whose `int` is arbitrary-precision), not an
   `Int`/`BigInt` split — a magnitude split would reintroduce exactly the
   footgun this issue is about (code matching only `Int` would miss large IDs).

2. **Fractions default to `Float(float64)`; opt into exact `Decimal`.**
   `json.loads(s, parse_float="decimal")` reads every fraction/exponent literal
   into `JsonValue.Decimal(Decimal)` (exact base-10, #981), re-serializing via
   the Decimal's canonical text (trailing zeros preserved). The default
   `parse_float="float"` keeps the lossy `float64` carrier — CPython's default.
   This is the typed-DOM analogue of CPython's `parse_float=Decimal`: Zap's DOM
   is a fixed enum, so the hook selects the carrier *variant* by a string tag
   (the established convention — cf. the `decimal` module's rounding-mode tags)
   rather than taking an arbitrary callable. An unknown tag raises `ValueError`
   up front (Python-eager). `json.loads(s)` stays a one-argument call (the seam
   binder fills the trailing optional; `seam_sigs.rs` gains the row).

3. **No `parse_int` / `parse_constant`.** Integers are already exact under every
   call, so `parse_int` has no job. `parse_constant` is not added: `NaN` /
   `Infinity` are not RFC 8259 and stay a strict reject (a documented divergence
   from CPython's lenient default).

4. **New DOM variant `JsonValue.Decimal(Decimal)`**, appended last (so existing
   variant tags are unchanged). Every exhaustive `match` over `JsonValue` across
   the tree is updated in the same PR (prelude `dumps` / `yaml` walkers; the
   `@derive(Json)` codec `json_derive.zap`; the `scan` token enum; golden
   fixtures; driver tests) — the [[new-expr-variant-feature-gated-matches]]
   fan-out.

5. **Tokenizer.** The C lexer (`crates/codegen/src/runtime/json.inc.c`) never
   widens an integer to float: an integer literal is always an `INT` token
   whatever its magnitude, and a new `json._lex_num` primitive returns the raw
   literal text (offset-based, GC-safe per #1799) that the prelude feeds to
   `bigint(text)` or `Decimal(text)`.

6. **`scan` and `yaml.load`.** `json.scan`'s `JsonToken.Int` carries a `bigint`
   too, so a streaming parse of a large integer is exact; `yaml.load` shares the
   JSON DOM, so a YAML integer beyond `int64` is an exact `bigint`. `scan` has no
   `parse_float` hook (a raw-number token is a possible follow-up); fractions
   stay `Float` there.

## Rationale

- **`Int(bigint)` over `Int`/`BigInt` split:** one integer kind is CPython-faithful
  and makes it *impossible* for a consumer to silently mishandle a large value —
  the whole point of #1806. The cost is a `bigint` allocation per integer
  (today's `bigint` has no small-int inline); a fits-in-`i64` fast lane in the
  DOM is a measured perf follow-up, not a correctness requirement.
- **Carrier-tag over callable `parse_float`:** a typed fixed-variant DOM cannot
  let a callable change the static return type; a tag that selects the variant is
  the honest typed analogue and matches CPython's *observable* result (the tree
  holds exact Decimals). A real callable hook can layer on later without an API
  break (a tag is a degenerate hook).
- **Encode via `str(x)`:** `@derive(Json)` encodes an integer field as its exact
  decimal text (`str(x)`), which renders each width with its own signedness — so
  a `uint64` above `int64` range stays its true unsigned value (the old
  `int64(x)` cast silently wrapped it negative), byte-identical to the old
  `dumps(Int(...))` for every value that path rendered correctly.

## Consequences

- **Backward-compat:** a program that `match`ed `JsonValue.Int(i)` now binds `i`
  as a `bigint`, not an `int64` (narrow with `int64(i)` where an `int64` is
  wanted); every exhaustive `JsonValue` match needs a `Decimal` arm or a `_`.
  `json.dumps` of a previously-`Float` large integer now emits the exact integer
  instead of `9.22e+18`. `JsonValue.Decimal` can be serialized by `dumps` (CPython
  raises on a `Decimal`); its wire form is the canonical decimal text.
- **Typed decode into a fixed-width field** narrows the `bigint`: an `int64` field
  decodes an in-range value exactly and raises a catchable `ValueError` on a value
  beyond `int64` range (rather than the old silent `0`). A **`uint64` field whose
  value exceeds `int64` range cannot round-trip** — `bigint→int64`
  (`zap_bigint_to_i64`) raises, and there is no `bigint→uint64` reinterpret, nor
  does `bigint(uint64_above_i64max)` build the right magnitude (it routes through
  `int64`). This is a core `bigint`↔unsigned gap, **reported separately as #2283** and NOT
  worked around here (golden rule, [[language-first-no-workarounds]]); the DOM
  loads→dumps round-trip for uint64-max is fully exact regardless, because it
  never goes through a fixed-width conversion.
- **Behavioural gate:** the end-to-end goldens (`tests/golden/json_numbers_1806`)
  and the `@derive`/`scan`/`yaml` goldens run under the CI LLVM matrix; the
  number-tokenizer behaviour is pinned host-side (no LLVM) by the ASan+UBSan C
  unit test `crates/codegen/tests/zapjson_test.c`.

<!-- Refines design/0010-json.md (D-0059) fork N; builds on #981 (decimal),
     #1657 (bigint(str)), #2256 (unified derive codec). -->
