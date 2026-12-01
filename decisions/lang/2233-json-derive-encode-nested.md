---
title: "@derive(Json) encode of a nested derived member routes through the free generator, not the to_json method"
status: Accepted
issue: 2233
pr:
date: 2026-12-01
domain: lang
supersedes:
superseded-by:
---

# `@derive(Json)` encode of a nested derived member (#2233)

**Status:** Accepted. The encode sibling of #1696 / #2228
(decisions/lang/2228-json-optional-nonscalar-decode.md): decode already recurses
into a nested derived member through the free generator `__derive_json_from[E]`,
but encode recursed through the member's `to_json` **method**. Closes the two
`to_json` failures the `zaplang-io/aws-codegen`#24 whole-SDK compile gate hit
(`glacier`, `logs`), distinct from the `unwrap_or`/`is_some` decode bucket that
#1696/#2228 fixed.

## Background

`__json_enc_elem[E]` (crates/syntax/src/json_derive.zap) encodes one element —
a scalar leaf, a `list`/`dict` that recurses, or, in its `else` arm, a nested
derived struct/enum. That `else` arm called the **instance method**:

```zap
else:
    return x.to_json()
```

Its decode twin `__json_dec_elem[E]` instead calls the **free generator**
directly, never a method:

```zap
else:
    return __derive_json_from[E](json.dumps(v))
```

`x.to_json()` resolves only when `E`'s `__JsonDeriveEncode` method is anchored —
instantiated because some reachable code calls `.to_json()` on an `E` value. In
an ordinary program that serializes its types, it is. But a derived struct's
*own* generated `to_json` is lowered whenever the struct is reachable as a
top-level item, **even if nothing calls it** — and lowering that body
monomorphizes `__json_enc_elem[<each field type>]`. When a field (directly, or
nested under `Optional`/`list`/`dict`) is another derived struct or enum whose
`to_json` method was never anchored, the `else` arm's `x.to_json()` fails method
resolution with a **spanless** `error[ZAP6001]: no method 'to_json' on that
value` — spanless because the call lives in the injected derive, not user source.

This is exactly what the aws-codegen gate surfaces: it compiles every generated
client **in place as the root module** (`zap zenv create` + `zap ir
src/<svc>.zap`), which lowers *all* of the client's derived `to_json` methods,
including the many that the client itself never calls. `glacier` and `logs` were
the two clients with a nested derived member reached this way — e.g. glacier's
`OutputLocation`→`S3Location`→`list[Grant]`→`Grantee`, whose `Type` is a derived
enum — so their root-module compile tripped the unanchored-method path. A client
imported by a program that actually calls `.to_json()` does not, which is why the
shape slipped past the per-type unit tests and the used-path goldens.

## Decision

Make encode symmetric with decode: the `else` arm calls the free generator.

```zap
else:
    return __derive_json_to[E](x)
```

`__derive_json_to[E]` is the `@derivable(__JsonDeriveEncode)` generator itself;
the instance method `E.to_json` is only a thin wrapper around
`__derive_json_to[Self]`. Calling the generator directly is therefore
**byte-identical** to the method call and needs no anchored method — it
monomorphizes the generator for `E` on the spot, the same way decode already
monomorphizes `__derive_json_from[E]`. It also handles enums (the generator's
first arm branches on `kind == "enum"`), so an open-enum member encodes
identically.

## Rationale

- **Symmetry.** Encode and decode now use the same free-generator recursion; the
  element codec no longer depends on a method being anchored elsewhere in the
  program, which is a property the derive cannot guarantee for a nested member.
- **Byte-identical.** `x.to_json()` is defined as `__derive_json_to[Self](x)`,
  so no wire output changes; the existing `tests/golden/json.zap` round-trips
  (which exercise nested derived encode through the *used* path) keep their
  recorded output, and CI's byte-identical golden check is the guard.
- **Narrower, not wider.** The free-generator form only accepts `@derivable`
  types. In the element codec the `else` arm is reached only for a nested member
  of a derived aggregate, which is itself derivable by the derive's own
  contract, so nothing that previously compiled stops compiling (confirmed: the
  full `tests/golden` derive/yaml fixtures still lower, and all host
  comptime/sema suites pass).

### Alternatives considered

- **Anchor every derived `to_json` method eagerly.** Would force the method to
  resolve, but it treats the symptom (method not anchored) rather than the cause
  (encode should not depend on method anchoring at all) and risks lowering cost
  for never-serialized types. Rejected for the one-line symmetry fix.

## Consequences

- `glacier` and `logs` compile clean in place (the gate's method); the minimal
  repro is a derived struct whose `to_json` is lowered-but-unused that contains a
  nested derived struct/enum member (crates/driver/tests/derive_json_encode_nested_2233.rs).
- No change to the retired built-in's wire form or to any used-path behavior.
- The decode-refusal path (#2228, `ZAP7003` for an unsupported Optional payload)
  is unaffected: this fix is the *proceeds-and-emits-bad-code* encode case, not a
  refusal.
