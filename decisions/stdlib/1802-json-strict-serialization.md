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

`yaml.dump` uses its own serializer. Its float spellings remain `nan`,
`inf`, and `-inf`.
