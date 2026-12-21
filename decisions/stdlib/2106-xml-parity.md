---
title: XML parsing, tree operations, and serialization
status: Accepted
issue: 2106
date: 2026-12-18
domain: stdlib
---

# XML parsing, tree operations, and serialization

This decision amends [D-0085](../../design/0033-xml.md) for issues
[#2107–#2114, #2116–#2118](https://github.com/zaplang-io/zap/issues/2106).

- Parse one XML 1.0 document with strict structural, lexical, character, and
  namespace checks. A catchable `xml.ParseError` is a `ValueError` with a
  one-based line, a zero-based column, an Expat-compatible category code for
  recognized faults, and diagnostic text. The qualified spelling allows
  programs to define their own `ParseError` exception.
- Treat a DOCTYPE as an opaque declaration with quote-, comment-, and
  PI-aware boundaries. The parser does not load external resources, expand
  declared general or parameter entities, apply DTD attribute defaults, or
  validate against a DTD. Only predefined and numeric references are accepted.
- Whole-document bytes accept UTF-8, UTF-16LE/BE, US-ASCII and ISO-8859-1.
  Unicode `str` input is already decoded. Pull parsing consumes UTF-8 bytes
  and supports chunk boundaries inside multibyte scalars and XML delimiters.
- Normalize physical CRLF and CR to LF, then literal attribute whitespace
  to spaces. Preserve characters supplied by references. Escape attribute
  tabs, LFs and CRs and text CRs on output to preserve their values.
- Preserve raw qualified names and ordered attributes, including namespace
  declarations. Resolve namespace URIs on parsed elements and attributes.
  Clark notation and a query-local namespace map support URI-based matches.
  Clark notation on builders creates local, deterministic bindings. There is
  no global namespace registry. The serializer can restore an inherited
  binding when a parsed child is serialized under a different parent.
- Store text before the first child in `text` and subsequent runs in each
  child's `tail`. Absent text uses the empty string. The parser discards
  comments and processing instructions, while builders can create both
  for serialization.
- Use explicit walk stacks and cap the parse and output depth at 256 elements.
  This bound also catches serialization cycles. Inherited prefix maps are
  shared by frames until a local declaration changes them.
- Keep content-based `xml.parse` and `xml.dumps(e) -> str`. Use
  `fromstring` or `XML` for aliases, `parse_file` or `load` for file input,
  and `write` for file output. `tostring` and `tostringlist` return bytes
  by default. A literal `encoding="unicode"` selects text. Output methods
  support a requested default namespace and preserve qualified attributes.
  `XMLPullParser` and `iterparse` accept start and end event selection.
  Use `retain_tree=False` and drain events as they arrive to release
  completed direct children of the root with their descendants intact.
- Keep the compact `<tag/>` default. Serialization preserves tree order;
  canonical XML and full XPath are outside this API. The usage guide defines
  the supported ElementPath subset and Python differences.
