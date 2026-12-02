---
title: "@derive(Json) decode of Optional-of-non-scalar payloads (bytes via the element codec)"
status: Accepted
issue: 2228
pr:
date: 2026-12-01
domain: lang
supersedes:
superseded-by: 2256-json-unified-codec
---

# `@derive(Json)` decode of `Optional[<non-scalar>]` payloads (#2228)

**Status:** Accepted. Follow-up to #1696
(decisions/lang/1696-json-optional-decode-payloads.md), which made the Optional
decode arm recurse through the shared element codec but kept `bytes` a reject.
Closes the residual that red-gated **~110 of 435** generated AWS SDK clients
(`zaplang-io/aws-codegen`#24) past #1696 — the confirmed single-variable repro is
`acm_pca::ImportCertificateAuthorityCertificateRequest`, whose only Optional
field is `Optional[bytes]`.

## Background

After #1696 an Optional field decoded through `__json_dec_elem[f.ty.inner]`
(symmetric with encode's `__json_enc_elem`), so `Optional[int64]`,
`Optional[str]`, `Optional[float64]`, `Optional[bool]`, `Optional[list[T]]`,
`Optional[dict[str, V]]`, `Optional[<nested @derive(Json) struct>]`, and
`Optional[<open enum>]` all lowered. The shared element codec had **no `bytes`
arm**, so `bytes` (handled only as a bespoke top-level base64 field) fell to the
codec's `else` — which assumes a derived nested type — and the Optional arm
pre-empted that with a `comptime.error("@derive(Json): unsupported Optional
payload")` to avoid a dangling symbol. The practical effect: any AWS shape with
an `Optional[bytes]` member (and, transitively, a `list[bytes]` /
`dict[str, bytes]`) failed to derive its decoder.

## Decision

Carry `bytes` **in the shared element codec**, next to the scalar arms, on both
directions:

- `__json_enc_elem`: `bytes` → `json.dumps(JsonValue.Str(base64.encode(x)))`.
- `__json_dec_elem`: `bytes` → `base64.decode(__json_rd_str(v))`.

This is the identical base64 representation (standard alphabet, padded) the
top-level `bytes` field already uses (#346 / D-0086) — the top-level field keeps
its dedicated arm, which is matched before the element-codec `else`, so its
output is unchanged; the element-codec arm simply makes `bytes` composable the
way scalars are. With `bytes` now reachable by the element codec, the Optional
decode arm drops its `bytes` reject and lets `Optional[bytes]` decode like any
other Optional payload:

- an **absent key** or an **explicit JSON `null`** leaves the field `None`;
- a present JSON **string** base64-decodes to the exact bytes, wrapped in `Some`.

`list[bytes]` and `dict[str, bytes]` now (de)serialize as well, as a free
consequence of the shared codec, keeping the byte-identical round-trip contract
(#1558).

### Null vs. empty

Consistent with #1696 and CPython `json`: for an `Optional` field, both an
absent key and an explicit JSON `null` decode to `None` (never to empty bytes /
an empty collection). An empty bytes value is only produced by a present but
non-string JSON value (`__json_rd_str` returns `""`, which base64-decodes to
empty) — an edge that cannot arise from a well-formed encode, which always emits
a base64 string.

## Scope boundary

> **Superseded by decisions/lang/2256-json-unified-codec.md (#2256/#2257).** The
> boundary below changed: `DateTime` is no longer handled by a bespoke dispatcher
> but by the one type-driven codec, so `DateTime` under a collection
> (`list[DateTime]`, etc.) now (de)serializes as epoch (#2256), and narrow /
> unsigned ints and `float32` are supported wherever the codec is reached (#2257).
> The `Optional[DateTime]` and nested-`Optional` *decisions* are preserved; only
> the dispatcher structure is unified.

`DateTime` stays a clean `unsupported Optional payload` reject: its wire format
(epoch seconds vs. ISO-8601) is selected by a **per-field `@json(timestamp=…)`
attribute** that the element codec — which sees only the element *type*, not the
field — cannot read, so it cannot be made a context-free element arm without a
separate design. A nested `Optional` payload (`Optional[Optional[T]]`) likewise
stays rejected (it has no element form). Neither occurs in the generated AWS SDK.
Both remain symmetric with encode.

## Testing

- `tests/golden/json.zap` case `json_derive_optional_payloads_nonscalar` — a
  `Doc` with `Optional[bytes]`, `Optional[dict[str, str]]`,
  `Optional[dict[str, <struct>]]`, and `Optional[list[<struct>]]`, round-tripped
  across present / absent / explicit-null, inspecting dict payloads by key (order
  is unspecified, #1066) and round-tripping the `bytes` payload end to end.
- Host tests (`crates/driver/tests/zap_cli.rs`):
  `derive_json_decodes_optional_nonscalar_payloads` (the matrix lowers through
  the library decoder) and
  `derive_json_rejects_optional_datetime_and_nested_optional_payloads_cleanly`
  (DateTime / nested-Optional stay the clean reject — narrowed from #1696's test,
  which also covered `bytes`).

Local Docker/LLVM-18 is down, so the runtime round-trip is gated by the CI
LLVM-18 matrix under both collectors; host `zap ir` proves lowering.
