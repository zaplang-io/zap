---
title: "@derive(Json): one recursive type-driven codec (Optional transparent)"
status: Accepted
issue: 2256
pr:
date: 2026-12-02
domain: lang
supersedes: 2228-json-optional-datetime-decode, 2228-json-optional-nonscalar-decode
superseded-by:
---

# `@derive(Json)`: one recursive type-driven codec (#2256, #2257)

**Status:** Accepted. Collapses the three parallel dispatchers of the library
`@derive(Json)` codec (`crates/syntax/src/json_derive.zap`, E5 / #1558 / epic
#1551) into a single recursive, type-driven (encode, decode) pair, making
`Optional` fully transparent. Closes #2256 (a `DateTime` under a collection was
silently mis-serialized) and #2257 (narrow / unsigned integers and `float32` under
`Optional` were refused). Refines #1696, #2230
(`decisions/lang/2228-json-optional-nonscalar-decode.md`) and #2228
(`decisions/lang/2228-json-optional-datetime-decode.md`): their *decisions* about
wire form (base64 `bytes`, epoch/iso8601 `DateTime`, absent-or-null → `None`,
nested-`Optional` reject) are preserved byte-for-byte; what changes is the
*structure* that enforces them, and the per-type allowlist under `Optional` is
gone.

## Background — three dispatchers, three allowlists

The derive had three places that each decided, with its own hardcoded type set,
how a type maps to JSON:

1. the encode/decode **field loop** (`__derive_json_to` / `__derive_json_from`),
   which special-cased `optional` / `bytes` / `DateTime` / else;
2. the recursive **element codec** (`__json_enc_elem` / `__json_dec_elem`), which
   knew `int64` / `str` / `bool` / `float64` / `bytes` / `list` / `dict` / else;
3. the **`Optional` branch** inside the field loop, which re-hardcoded `DateTime`,
   rejected a nested `Optional`, and otherwise routed to the element codec.

"What is allowed under `Optional`" was therefore the *intersection* of three
allowlists, and a payload known to one dispatcher but not the one `Optional` routed
to broke. Two such holes were filed: #2256 and #2257.

## Decision — one codec, `Optional` transparent

A single recursive pair — `__json_enc[T](T x, str tsfmt) -> str` and
`__json_dec[T](JsonValue v, str tsfmt) -> T` — is the one source of truth for every
type: all integer widths (`int8/16/32/64`, `uint8/16/32/64`), both floats
(`float32/64`), `bool`, `str`, `bytes` (base64), `DateTime`, `list` (recurse
element), `dict` (recurse value), `Optional` (unwrap → recurse on payload), and a
nested derived struct / enum (through its own `__derive_json_*` generator). The
field loops are **thin wrappers**: for each field they call the codec on the
field's type.

`Optional` carries **no per-type knowledge**: the codec's `optional` arm checks
`is_some` and recurses into the payload. So every type the codec supports is
automatically supported under `Optional` / `list` / `dict`, with no second
allowlist to keep in sync — exactly the property #2256 and #2257 needed.

Dispatch is a comptime-constant `if`/`elif` chain on `reflect.type_info(T)`; at each
monomorphization exactly one arm is live and the rest are pruned. The
`Optional`-only `is_some` / `unwrap` / `Some` / `None` live only in the `optional`
arm (and the field loop's `optional`-guarded branch), so they are **never
synthesized on a non-`Optional` receiver** (#2233) — the walled-garden tests
`derive_json_nonoptional_2233.rs` and `derive_json_encode_nested_2233.rs` stay
green.

### The one field-level seam: `DateTime` wire form

A `DateTime`'s JSON form is the one thing a type alone does not fix: it is epoch
seconds (a JSON number, the default) or an ISO-8601 string, chosen per field by a
`@json(timestamp=epoch|iso8601)` attribute (#346 / D-0086, #2228). The codec cannot
see the field, so the field loop reads the attribute and threads the choice into
the codec as a plain `str tsfmt` argument; only the `DateTime` arm reads it. A
`DateTime` reached **under a collection** has no field to carry the attribute, so
the `list` / `dict` arms recurse with the `"epoch"` default.

### #2256 — `DateTime` under a collection (SILENT, 38 live AWS sites)

Before: a `list[DateTime]` / `dict[str, DateTime]` / `Optional[list[DateTime]]`
*compiled* but fell to the element codec's `else`, so it (de)serialized `DateTime`
as the 9-field value struct `{"year":..,...,"zone_id":..}` instead of the epoch
number a direct `DateTime` field emits — wrong for the AWS wire form and not
caught by the compile gate. Now the codec's `DateTime` arm is reached wherever a
`DateTime` is, so a `list[DateTime]` emits the **same epoch form** as a bare
`DateTime` field (default; no per-field attribute exists under a collection).
Golden: `json_derive_datetime_in_collection`.

### #2257 — narrow / unsigned ints and `float32` (LATENT, 0 live uses, LOUD)

Before: `int8/16/32`, `uint8/16/32/64`, and `float32` under `Optional` / `list` /
`dict` hit `ZAP6001 reflect.construct … #1454` (the element codec had only an
`int64` / `float64` arm, so a narrow width fell to `else` → `reflect.construct` on a
non-struct). Now each width has an arm and (de)serializes as a plain JSON number
(decode coerces through `__json_rd_int` / `__json_rd_float` with an explicit width
cast). Golden: `json_derive_narrow_numbers` (narrow / unsigned / float32 under
`Optional`, plus a direct `int32`). A `uint64` is carried through `JsonValue.Int`
(`int64`), lossy only above `i64::MAX` — out of range for every AWS field and
acceptable for a shape with zero live uses.

## Scope boundary — what stays a reject

- **`tuple[...]`** — no canonical JSON mapping (array vs object, and decode cannot
  re-infer positional element types), and zero live uses. **Decision: reject.** It
  is a hard compile failure, never a silent mis-encode. It currently surfaces as a
  type error rather than a one-line diagnostic because a tuple type argument does
  not monomorphize into the generic codec (a core limit on tuple type-args, not
  specific to this derive — the previous element codec floods on a tuple field the
  same way); a clean per-field message is a follow-up once tuple type-args
  monomorphize. Pinned by `tuple_field_is_rejected`.
- **`set[...]`** — **Decision: reject.** `reflect.type_info` has no `set` shape
  (`Ty::Set` is not in `reflect_type_info`), so the codec cannot introspect a set
  type; it is refused with a clean `ZAP7003`. Encoding a `set` as a JSON array
  (decode dedups) is the right eventual behavior, but it needs a **core reflect
  extension** (`TypeShape::Set` / `TypeKind::Set` + a comptime `.elem` accessor),
  which is a separate change, not part of this library derive (reported as a core
  follow-up). Zero live uses. Pinned by `set_field_is_rejected`.
- **nested `Optional[Optional[T]]`** — unchanged deliberate reject: absent / null /
  `Some(None)` collapse to one wire shape, so an inner `None` cannot be
  distinguished from an outer `None` on decode. The clean, self-describing
  `unsupported Optional payload (nested Optional[Optional[T]])` message is kept, now
  pointed at the field's declaration on both directions. Zero live uses. Pinned by
  `nested_optional_optional_is_rejected` (and `zap_cli.rs`).

Collections of `float32` or unsigned ints (`dict[str, float32]`, `list[uint16]`),
and `list[Optional[T]]`, are gated by **pre-existing core codegen limits** on those
*value types* (`ZAP4027` / "collections of unsigned-integer elements" / "type
'Optional' not supported by codegen"), independent of the derive — the codec
handles them, the language does not yet represent the value. Not changed here.

## Byte-identity (#1558)

The refactor reproduces the existing wire output byte-for-byte for every
previously-supported shape (scalars, `str`, `bool`, `float64`, `bytes` base64,
`list`, `dict`, nested derived struct, open `@json(open)` enum, `Optional` of each,
a direct `DateTime` field in epoch and iso8601, and `Optional[DateTime]`). Each
field hits exactly one codec arm whose body is identical to the arm it replaced, so
the bytes are unchanged by construction. The frozen `tests/golden/json.zap` cases
keep their existing `.expected` output.

## Testing

- `tests/golden/json.zap` (CI LLVM-18 matrix, both collectors): all pre-existing
  cases keep their `.expected` byte-for-byte; new cases
  `json_derive_datetime_in_collection` (#2256 — a `list` / `dict` / `Optional[list]`
  of `DateTime` emits the same epoch form as a direct `DateTime` field, round-trip)
  and `json_derive_narrow_numbers` (#2257 — `Optional[int32]` / `Optional[float32]` /
  `Optional[uint64]` and a direct `int32`, round-trip). Driven from the fixed
  timestamp `1700000000`; `float32` value `1.5` is exactly representable.
- Host (`crates/driver/tests`, no LLVM — `zap ir` front-end + expansion + lowering):
  new `derive_json_unified_codec_2256_2257.rs` (DateTime-in-collection and
  narrow/unsigned/float32-under-Optional accept; set / tuple / nested-Optional
  reject). The #2228 (`derive_json_optional_datetime_2228.rs`), #2230 / #1696
  (`zap_cli.rs`) and #2233 (`derive_json_nonoptional_2233.rs`,
  `derive_json_encode_nested_2233.rs`) suites are unchanged and stay green,
  confirming the unification preserves their behavior.

Local Docker / LLVM-18 is down, so the runtime byte-identical round-trip is gated
by the CI LLVM-18 matrix under both collectors (and an LLVM-18 box run); host
`zap ir` proves the full front-end and lowering.
