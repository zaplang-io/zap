---
title: Strict JSON serialization
status: Accepted
issue: 1802
pr: 2501
date: 2026-12-16
domain: stdlib
---

# Strict JSON serialization

`json.dumps` raises `ValueError` for NaN and either infinity. This follows
Python's `allow_nan=False` behavior and preserves RFC 8259 decoding (#630).
An exponent that overflows during decoding can produce infinity and that
value raises if serialized. The same guard covers nested values and typed
float encoding.

Serialization accepts up to 128 levels of containers, matching JSON
decoding. It rejects an array or object encountered again on the active
path. Sibling references can share an array or object. Container identity
is stable across garbage collections.

The `@derive(Json)` encoder counts the containers it opens in the same
way, so `to_json` and `json.dumps` of a record graph that refers to itself
raise `ValueError` at the 128-level limit instead of exhausting the native
stack. Native values that combine a record with other containers are
checked against the same limit before they are written.

`str`, `print` and interpolation of a `JsonValue` are display forms and do
not raise for these values: they write `NaN`, `Infinity` and `-Infinity`,
and print a container met again on its own path as `[...]` or `{...}`.
They still raise past 128 levels.

`yaml.dump` uses its own serializer. Its float spellings remain `nan`,
`inf`, and `-inf`.
