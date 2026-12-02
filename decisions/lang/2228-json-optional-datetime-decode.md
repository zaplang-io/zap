---
title: "@derive(Json) (de)serialize of Optional[DateTime] fields"
status: Accepted
issue: 2228
pr:
date: 2026-12-02
domain: lang
supersedes:
superseded-by: 2256-json-unified-codec
---

# `@derive(Json)` (de)serialize of `Optional[DateTime]` (#2228)

**Status:** Accepted. Second cut of #2228, following #2230
(decisions/lang/2228-json-optional-nonscalar-decode.md), which carried `bytes`
in the shared element codec and cleared the `Optional[bytes]` arm but
deliberately left `Optional[DateTime]` and nested `Optional[Optional[T]]` as
`ZAP7003` rejects. This closes the dominant residual that red-gated the
generated AWS SDK (`zaplang-io/aws-codegen`): the whole-SDK compile gate reported
**~276 of 435** clients still failing `ZAP7003 unsupported Optional payload` after
#2230, and **323 of 410** generated clients carry at least one
`Optional[DateTime]` field — every timestamp AWS marks optional (e.g.
`accessanalyzer`'s `policyUpdatedAt`, `acm_pca`'s audit-report timestamps),
reached directly or transitively through a nested derived struct.

## Background

A `DateTime` field is the one leaf type whose JSON form is not a function of its
type alone. Its wire form is chosen per field by a `@json(timestamp=…)`
attribute:

- `epoch` (the default) — a JSON number, `datetime.to_timestamp` /
  `datetime.from_timestamp`;
- `iso8601` — a JSON string, `datetime.format` / `datetime.parse`.

The top-level (non-Optional) `DateTime` field has always had a bespoke arm in the
encode/decode field loop that reads `f.attrs` and branches on the format (#346 /
D-0086, golden case `json_aws_timestamp`). The shared recursive element codec
(`__json_enc_elem` / `__json_dec_elem`), by contrast, is parameterized on the
element *type* only and never sees the field or its attributes — so it cannot
select the timestamp format. #1696 routed every Optional payload through that
element codec, which is why `Optional[DateTime]` could not be supported there and
#2230 kept it a reject (falling into the codec's `else` would have emitted a
`__derive_json_from[DateTime]` call to a nonexistent derived codec).

## Decision

Handle `Optional[DateTime]` **in the field loop**, not the element codec —
exactly as the top-level `DateTime` arm already is — on both directions, with the
value wrapped in / unwrapped from `Some`:

- **Encode** (`__derive_json_to`): in the existing `optional` branch, when
  `f.ty.inner.name == "DateTime"` and the field is `Some`, read the
  `@json(timestamp=…)` attribute off `f.attrs` and emit the epoch number or the
  ISO-8601 string, identically to the top-level `DateTime` arm. A `None` field is
  omitted, like every other Optional.
- **Decode** (`__derive_json_from`): replace the `Optional[DateTime]`
  `comptime.error` reject with an arm that reads the field by name, reads the same
  attribute, and — for a present value — wraps `datetime.from_timestamp` (epoch)
  or `datetime.parse` (iso8601) in `Some`. An **absent key** or an **explicit JSON
  `null`** leaves the field at the `None` the zero-construct gave it.

This keeps the byte-identical round-trip contract (#1558): the Optional form
produces the same wire bytes as the required form for a present value, and omits
the key for `None`.

## Scope boundary

> **Superseded by decisions/lang/2256-json-unified-codec.md (#2256/#2257).** The
> `Optional[DateTime]` behavior decided here is preserved byte-for-byte, but it is
> now carried by the one type-driven codec (threaded the `@json(timestamp=…)`
> format through a `tsfmt` argument) rather than a bespoke field-loop arm, so a
> `DateTime` under a collection also (de)serializes as epoch (#2256). The
> nested-`Optional` reject below is unchanged.

A nested `Optional` payload (`Optional[Optional[T]]`) **stays a deliberate
`ZAP7003` reject**, now with a message that names the shape
(`unsupported Optional payload (nested Optional[Optional[T]])`). It has no element
form and no unambiguous JSON encoding — absent, `null`, and `Some(None)` all
collapse to the same wire shape, so an inner `None` cannot be distinguished from
an outer `None` on decode. It occurs in **zero** generated AWS clients (a static
sweep of all 410), so there is no demand to resolve that ambiguity; the reject is
kept so a future change to support it is a conscious design decision, not an
accident. Encode stays symmetric (it never supported a nested Optional either).

## Testing

- `tests/golden/json.zap` case `json_derive_optional_datetime` — a `Rec` with an
  epoch `Optional[DateTime]`, an `@json(timestamp="iso8601")` `Optional[DateTime]`,
  and a required non-Optional `DateTime` sibling. Exercises present (both wire
  forms encode in `Some`), round-trip (decode + byte-identical re-encode), decode
  of both wire forms directly from a literal document, absent keys (→ `None`,
  omitted on dump), and explicit JSON `null` (→ `None`). Driven from a fixed Unix
  timestamp (`1700000000` = `2023-11-14T22:13:20Z`) for determinism.
- Host tests (`crates/driver/tests/derive_json_optional_datetime_2228.rs`, no
  LLVM): `Optional[DateTime]` epoch and iso8601 derive both directions; a required
  `DateTime` sibling is undisturbed; an `Optional[DateTime]` mixed with the #2230
  payloads (scalar / list / dict / bytes / nested struct / open enum) does not
  regress them; an AWS timestamp-heavy struct derives; and
  `Optional[Optional[T]]` stays the clean, self-describing reject.
- `crates/driver/tests/zap_cli.rs`: `derive_json_rejects_nested_optional_payload_cleanly`
  (narrowed from the #2230 test that also asserted the now-cleared DateTime reject).

Local Docker/LLVM-18 is down, so the runtime round-trip is gated by the CI
LLVM-18 matrix under both collectors; host `zap ir` proves the full front-end
(derive expansion + sema) and lowering. Verified against the real generated AWS
clients compiled in place as root (`zap zenv create` + `zap ir`): `acm_pca`,
`accessanalyzer`, `acm`, and `dynamodb` (28–42 `Optional[DateTime]` fields each)
all drop their `ZAP7003` with this change, confirmed against a pre-change build.
