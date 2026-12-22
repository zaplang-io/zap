---
title: XML document, parser target, pull event and canonical output APIs
status: Accepted
issue: 2106
date: 2026-12-22
domain: stdlib
---

# XML document, parser target, pull event and canonical output APIs

This decision extends [the XML parity decision](2106-xml-parity.md)
for issues #2530 through #2534 and #2546.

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
  retention flags for interior comments and processing instructions. Targets
  consume byte feeds using the document's encoding. Text feeds, encoding
  overrides, namespace callbacks, and comment and PI factories are tracked
  in [#2548](https://github.com/zaplang-io/zap/issues/2548). DTD policy
  applies to every parser entry point.
- `ElementTree` stores an optional root. Its methods own path-based file
  handles for their duration and borrow caller-supplied binary streams.
  Parsing replaces the root after success. Writing applies the same encoding,
  namespace and serialization options as module-level `write`, in Python's
  positional order with keyword-only `short_empty_elements`. Search and
  traversal use the root. Document-level delegation is tracked in
  [#2549](https://github.com/zaplang-io/zap/issues/2549).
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
