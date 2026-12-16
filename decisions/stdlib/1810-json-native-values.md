---
title: Native values in JSON serialization
status: Accepted
issue: 1810
pr: 2501
date: 2026-12-16
domain: stdlib
---

# Native values in JSON serialization

`json.dumps` and `json.dump` accept native statically typed values as
well as `JsonValue`. The supported types are booleans, strings and
characters, integer and float widths, `bigint`, `Decimal`, `Optional`,
lists, tuples, dictionaries with string keys, and values with the
`@derive(Json)` encoder. The encoder uses the same formatting options
for these inputs and the DOM. A missing optional element encodes as
`null`. A derived record keeps the omission rules of its generated
encoder.

Encoding rejects unsupported shapes at compile time, naming the type or
key type. The supported dictionary key type is `str`. Convert keys
explicitly if another type has a suitable string representation.

The Python callable and subclass options `default`, `skipkeys`, `cls`,
`JSONEncoder`, `object_hook`, `object_pairs_hook`, and `JSONDecoder`
are outside this interface. Use `@derive(Json)` for typed records,
`parse_float="decimal"` for exact decimal decoding, and
`json.raw_decode` for prefix parsing.
