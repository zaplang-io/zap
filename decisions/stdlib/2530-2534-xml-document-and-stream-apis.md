---
title: XML document, parser target, pull event and canonical output APIs
status: Accepted
issue: 2106
date: 2026-12-22
domain: stdlib
---

# XML document, parser target, pull event and canonical output APIs

This decision extends [the XML parity decision](2106-xml-parity.md)
for issues #2530 through #2534, #2546, #2548 and #2549.

- The pull cursor detects UTF-8 and both UTF-16 byte orders at the source
  boundary and reads XML declarations to select US-ASCII or ISO-8859-1
  for ASCII-compatible inputs. It retains partial markers and scalars,
  normalizes XML line endings across feeds, and rejects conflicting encodings
  and incomplete terminal input with a located `xml.ParseError`. Both parse
  paths recognize the same case-insensitive declaration aliases and
  distinguish unknown names (18) from known conflicting declarations (19).
- Keep the pull event pair and its `XmlElement` payload for compatibility.
  Comment and PI payloads are markup nodes. Namespace payloads expose a
  typed `XmlNamespaceBinding`. Namespace payloads cannot be inserted or
  serialized as markup. Emit declaration events before the element
  start in source order and withdrawal events after the corresponding end
  in reverse order. Capture the declared binding before exposing the start
  node so caller mutations cannot affect the matching end events.
- Use the validated token stream for both tree building and target callbacks.
  A target receives resolved attributes and namespace declarations at each
  start. `XMLParser` calls the target's close only after a complete document,
  returns its element, and stops accepting input on a parse or callback error.
  `TreeBuilder` supports element factories and independent, keyword-only
  retention flags for interior comments and processing instructions. DTD
  policy applies to every parser entry point.
- (#2548) A parser reads either bytes (`feed`) or decoded text (`feed_text`),
  never both. Text ignores the declared encoding. `XMLParser(encoding=)`
  selects a byte codec that overrides the declaration and strips only its
  own byte order mark; the runtime cursor receives the choice before the
  first byte through `xml._stream_encoding`. An unknown codec raises
  `LookupError` at construction. Namespace callbacks use a separate typed
  `XmlNamespaceTarget` passed as `namespace_target=`. Zap has no
  optional-method probing on interface values, so a second interface keeps
  existing `XmlParserTarget` implementations source-compatible. They follow
  the pull-event order. `TreeBuilder(comment_factory=, pi_factory=)` build
  retained nodes only, and factory results are validated as markup.
- `ElementTree` stores an optional root. Its methods own path-based file
  handles for their duration and borrow caller-supplied binary streams.
  Parsing replaces the root after success. Writing applies the same encoding,
  namespace and serialization options as module-level `write`, in Python's
  positional order with keyword-only `short_empty_elements`.
- (#2549) `iter`, `find`, `findall`, `findtext`, and `iterfind` delegate to the
  root with the element signatures and lazy iterators. A leading `/` resolves
  from the root, as in CPython. An empty tree raises `ValueError` rather than
  returning empty results, so a missing parse is not mistaken for a missing
  path.
- Implement C14N 2.0 for whole documents over the supported XML input profile,
  with comment inclusion, whitespace trimming and sequential prefix
  rewriting. Keep source prefixes by default and order emitted namespace
  declarations by prefix and attributes by namespace URI and local name.
  The API returns Unicode text, with an optional borrowed `TextWriter`.
  C14N preserves literal PI and comment data and trims XML whitespace only.
  DTD expansion, QName-aware values and exclusion filters are outside this
  profile. Ordinary serialization keeps its existing output conventions.
- When constructing attributes by expanded name, reserve prefixes already in
  use on element and attribute names even if their binding was inherited.
  Generating a prefix must preserve every existing expanded name.
