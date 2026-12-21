---
title: YAML syntax, schema and safe APIs
status: Accepted
issue: 2119
pr: 2539
date: 2026-12-18
domain: stdlib
---

# YAML syntax, schema and safe APIs

Accepted for [#2119](https://github.com/zaplang-io/zap/issues/2119).
Supersedes the parser and deferred syntax choices in D-0063.

## Loading

Zap embeds the libyaml 0.2.5 event parser. The compiler carries the C sources
for native builds and the JIT, so the program needs no system YAML library.
The adapter accepts block and flow collections, compact nested blocks,
plain and quoted multi-line scalars, literal and folded blocks with YAML
chomping and indentation indicators, comments, and document markers. It reads
LF, CRLF and CR, accepts a leading UTF-8 BOM, and recognizes UTF-16LE and
UTF-16BE bytes by BOM. Byte input without a BOM is UTF-8.

The adapter resolves plain scalars with the YAML 1.2 core schema. Decimal
integers have arbitrary precision. Leading zeroes are decimal, and the
unsigned `0o` and `0x` forms explicitly select octal and hexadecimal. Fractions
and exponent forms produce binary64, including signed zero, infinity and NaN.
The YAML 1.1 boolean, timestamp, sexagesimal, underscore and binary forms stay
strings. Quoted and block scalars stay strings. Scalar keys preserve their
string spelling and duplicate keys take the last value.

Anchors, aliases, plain merge keys, explicit tags, tag directives and collection
keys raise. An explicit scalar key such as `? key` is supported. Zap accepts
the YAML 1.2 version directive. A version directive selecting a different
schema raises. An unknown directive raises, where PyYAML ignores it. An empty
plain mapping key (`?` with no key) raises, because `JsonValue` has no null
key. A JSON surrogate pair (`"\ud83d\ude00"`) in a double-quoted scalar is one
character, and an unpaired surrogate raises. Loader classes, arbitrary tags and custom constructors would
need a separate public representation and security model.

A document can contain 128 nested collections. The event adapter counts
collections before handing data to the DOM builder. It consumes the whole
stream before returning any values. YAML format, encoding and subset errors
raise `yaml.YAMLError`, a direct subclass of `Exception`, with `problem`
(also `msg`), `lineno` and `colno`. The position is one-based and measured
in characters in the original source. A manually constructed or dump-time
error has line and column zero. The public hierarchy has one error class.

## Calls and streams

| Call | Result |
| --- | --- |
| `load(stream)`, `safe_load(stream)` | One `JsonValue`. An empty stream gives null, and a second document raises. |
| `load_all(stream)`, `safe_load_all(stream)` | An eager `list[JsonValue]`. Empty streams contain zero documents. An explicit empty document contributes null. |
| `dump(data, stream=None, …)`, `safe_dump(data, stream=None, …)` | Serialize a DOM value or a statically JSON-encodable native value. |
| `dump_all(documents, stream=None, …)`, `safe_dump_all(documents, stream=None, …)` | Serialize a `list[JsonValue]` in order. An empty list produces empty text. |

Loaders accept text, bytes, `File`, `TempFile`, `io.Reader`, `LineReader`,
`StringIO` and `BytesIO`. They read from the current position to EOF.
Dumpers return text when the writer is omitted. With a writer they return
`None` and write to `File`, `TempFile`, `Writer`, `StringIO`, or `BytesIO`.
Binary streams receive UTF-8. Stream ownership stays with the caller, and I/O
failures retain their stream error types. Both single-document functions also
accept the legacy `s=` and `v=` keyword spellings respectively.

Native values use the JSON codec's statically typed encoder and its type and
numeric restrictions. The encoder's own failures, such as a non-finite float,
raise `yaml.YAMLError`. Use a `JsonValue` for YAML special floats. The YAML
core schema has no exact Decimal representation, so dumping a native `Decimal`
or a container of them is a compile error. A `Decimal` among mixed literal
values and a `JsonValue.Decimal` raise. A record's own `to_json` text, and a `JsonValue` inside a native
container, are read back with the load schema, so a decimal fraction there
becomes binary64.

## Writing

All formatting options are keyword-only. The defaults are `sort_keys=True`,
`default_flow_style=False`, `indent=2`, `width=80`, `allow_unicode=False`,
`explicit_start=False` and `explicit_end=False`. `indent` accepts 1–9.
`width` is a preferred column for block-style quoted values, and zero disables
wrapping. Flow collections and mapping keys stay on one line. Unsorted keys
follow the DOM dictionary's unspecified iteration order.

The writer double-quotes keys and string values, uses YAML Unicode escapes and
writes nonfinite floats as `.nan`, `.inf` or `-.inf`. Exponent floats include
a decimal point and signed exponent for PyYAML interoperability. Each
document uses LF and ends with a newline. Additional documents always have a
start marker. Cycles and nesting beyond 128 collections raise before stream
output. PyYAML's byte-for-byte layout, `canonical`, `default_style`,
`line_break`, `version`, `tags` and alternate output encodings are outside this
surface. Loader/Dumper classes, representers, YAMLObject and low-level
scan/parse/compose/emit/serialize tools are outside this surface as well.

Derived YAML scalar and collection fields use the YAML string and float
formatters, preserving content through the shared loader (#2538).
