# The `xml` module

Zap's dependency-free XML module handles document parsing, tree operations,
ElementPath searches, and deterministic output. See the [XML design](../design/0033-xml.md)
and [parity decision](../decisions/stdlib/2106-xml-parity.md).
The [follow-up decision](../decisions/stdlib/2530-2534-xml-document-and-stream-apis.md)
describes the document, target, pull and canonicalization APIs.

## Parse and navigate

```zap
auto root = xml.fromstring("<r xmlns:p='urn:example'><p:item id='1'>Book</p:item></r>")
auto item = root.find("{urn:example}item").unwrap()
print(item.get("id", default="unknown").unwrap())
print(item.text)
```

`xml.parse(s)`, `xml.fromstring(text)`, and `xml.XML(text)` take document
content as `str` or `bytes`. `fromstringlist(sequence)` joins string fragments.
`parse_file(source)` opens a path in binary mode. `load(source)` reads from a
caller-owned binary `File` at its current position.

The parser accepts one XML 1.0 root, optional comments and processing
instructions, and an optional DOCTYPE before the root. It validates matching
tags, names, attribute uniqueness, namespace bindings, and character references.
It skips DTD declarations without resolving them or fetching external resources.
Predefined and numeric references are decoded. Unknown references raise.
Whole-document and incremental byte parsing accept the following
case-insensitive encoding declaration names.

| Encoding | Declaration names |
| --- | --- |
| UTF-8 | `utf-8`, `utf8` |
| UTF-16 | `utf-16`, `utf-16le`, `utf-16be` |
| US-ASCII | `us-ascii`, `us_ascii`, `ascii` |
| ISO-8859-1 | `iso-8859-1`, `iso8859-1`, `iso_8859_1`, `latin-1`, `latin1`, `l1` |

A declaration name begins with a letter. For serialization, the codec
alias `646` selects US-ASCII and writes `us-ascii` in the declaration.
Windows-1252 (`cp1252`) is a separate codec outside this profile.
An unknown declaration raises `xml.ParseError` with code 18. A known
declaration that conflicts with the byte signature raises code 19.
Input newlines and literal attribute whitespace follow XML 1.0 normalization.

On malformed input, catch `xml.ParseError` (`ValueError`). The error
exposes `position` as a `(line, column)` tuple, the same coordinates as
`line` and `column` individually, an Expat-compatible category `code` for
recognized syntax failures, `msg` for the diagnostic detail, and `message`
for the detail and position together. Lines start at 1 and columns at 0.
Documents deeper than 256 elements raise the same exception.

An `XmlElement` exposes `name`, `namespace`, `text`, `tail`, `attrs`, and
`children`. An `XmlAttr` exposes `name`, `value`, and `namespace`. The
`name` fields keep the source spelling, including prefixes. `local_name()`
returns an element's name without its prefix. For `<p>a<b>x</b>c</p>`,
`p.text` is `"a"` and `b.tail` is `"c"`. Both fields default to `""`.

| API | Result |
| --- | --- |
| `find(path, namespaces=None)` | First match as `Optional[XmlElement]` |
| `find_all(path, namespaces=None)`, `findall(path, namespaces=None)` | Matches in document order |
| `findtext(path, default=None, namespaces=None)` | Match's direct text or the optional default |
| `iterfind(path, namespaces=None)` | Lazy iterator over matches |
| `iter(tag="*")` | Depth-first traversal including the starting element |
| `itertext()` | Nonempty text runs and descendant tails in document order |
| `get_attr(name, namespaces=None)`, `get(key, default=None)` | Attribute value as `Optional[str]` |

Relative ElementPath supports name steps, `*`, Clark names `{uri}local`
and wildcards, self `.`, parent `..`, child `/`, descendant `//`,
attribute existence and string comparisons, child existence and text
comparisons, `[.='text']` and inequality, one-based positions, `[last()]`,
and `[last()-n]`. Unsupported syntax raises `ValueError`. A namespace map
can bind query prefixes and map unprefixed element steps through the empty key.
By default bare names match raw spellings, preserving lookups on documents that
use a default namespace. Use `{}tag` to require no namespace.

## Build, modify, and copy trees

`xml.element(name, attrib=None)` and `xml.Element` create an element.
`xml.subelement(parent, name, attrib=None)` and `xml.SubElement` append
a new child and return it. `xml.iselement(element)` tests the element type.
Use Clark notation for new namespaced elements and attributes. The builder
emits local bindings and uses the fixed URI for the `xml` prefix.

Zap dicts have no fixed iteration order, so attributes passed together in
`attrib` can be stored in any order. Call `set` or `set_attr` once per
attribute when output order matters.

`set_text`, `set_tail`, `set_attr`, and `add_child` return the receiver
for chaining. `set`, `keys`, `items`, and `del_attr` follow attribute list
order. `len(e)`, iteration, single-index access, assignment, and deletion
operate on children. Use `e.children` for slices. `append`, `insert`,
`extend`, `remove`, and `clear` mutate the tree. Removal selects the exact
child object and raises `ValueError` for an absent child. `copy` copies the
attribute records and child list, while `deepcopy` also copies descendants.

## Serialize

`xml.dumps(e)` returns compact Unicode text. Its options include
`xml_declaration`, `short_empty_elements`, and `method` (`"xml"`,
`"html"`, or `"text"`). Use `tostring(element, encoding=...)` for bytes,
`tostringlist` for a list of fragments, `dump(elem)` for stdout, and
`write(element, file=...)` to write a path. A literal `encoding="unicode"`
selects `str` (or `list[str]` for `tostringlist`), and other encodings
select bytes. A computed `"unicode"` value raises `ValueError` that points to
`dumps`, which selects the Unicode API independently of a runtime encoding
value. The byte APIs default to US-ASCII with numeric
references for characters outside the encoding. `write(encoding="unicode")`
writes UTF-8 to the path.

`tostring`, `tostringlist`, and `write` accept `default_namespace`.
Elements in that namespace serialize without a prefix. Attributes preserve
their namespace prefixes. Unqualified names raise `ValueError` with this
option, as in ElementTree.
XML output preserves attribute list order. Empty elements use compact
`<tag/>`; a false `short_empty_elements` selects paired tags.

`indent(tree, space="  ", level=0)` mutates formatting whitespace.
`Comment(text)` and `ProcessingInstruction(target, text)` (also `PI`) make
explicit nodes. Serializing invalid delimiter content raises `ValueError`.
`escape(data, entities=None)`, `unescape`, and `quoteattr` implement the
basic SAX escaping helpers. XML serialization separately escapes attribute
tabs and newlines and text CRs for value-preserving round-trips.
Serialization raises `ValueError` for trees deeper than 256 elements, including
cycles.

## Work with a document

```zap
auto tree = xml.ElementTree(file="input.xml")
auto root = tree.getroot().unwrap()
root.set("version", "2")
tree.write(file="output.xml", encoding="utf-8", xml_declaration=True)
```

`ElementTree(element=None, file=None, *, stream=None)` can start with an
existing element, parse a path or read a binary stream. A successful read
replaces an element supplied to the constructor. An empty tree returns
`None` from `getroot()` and raises `ValueError` from `write()`.
`tree.parse(source=path)` and `tree.parse(stream=reader)` return the new root.
A failed read or parse leaves the previous root in place.

The positional arguments to `tree.write` are `file`, `encoding`,
`xml_declaration`, `default_namespace`, and `method`, in that order.
`short_empty_elements` and the alternative destination `stream` are
keyword-only. Borrowed binary streams, such as `File` and `io.BytesIO`,
remain open and are read or written at their current position.

## Canonicalize an XML document

`xml.canonicalize(xml_data=...)` takes decoded XML text. Use
`from_file=path` or `stream=reader` for XML bytes. The function returns
canonical text and also writes it to a caller-owned `TextWriter` if supplied
with `out=writer`. Examples include `io.StringIO` and a text-mode `File`.
Supply exactly one input. Parse and I/O errors propagate.

Canonical XML 2.0 output places visible namespace declarations before
attributes, orders declarations by prefix and attributes by namespace URI
and local name, expands empty elements to tag pairs, and emits canonical
character escapes. It preserves processing instructions and omits the XML
declaration and DOCTYPE. Use `with_comments=True` to include comments,
`strip_text=True` to trim XML whitespace while honoring `xml:space`, or
`rewrite_prefixes=True` to assign sequential prefixes by namespace URI.
The input parser skips DTD content, so DTD-derived default attributes and
entity replacement are outside the supported profile. QName-aware rewriting of
text or attribute values and ElementTree's exclusion filters are also outside
this profile. For ordinary serialization, use `xml.dumps` or `xml.tostring`.

## Process a stream

```zap
auto parser = xml.XMLPullParser(events=["start", "end"], retain_tree=False)
parser.feed(b"<r><item")
parser.feed(b"/>")
for event, node in parser.read_events():
    print(event, node.name)
parser.feed(b"</r>")
auto root = parser.close()
```

Pull parsers accept the same byte encodings as whole-document parsing.
`feed(data)` accepts arbitrary boundaries, including inside a BOM,
declaration, UTF-16 surrogate pair, or XML token. Invalid and incomplete
input raises `xml.ParseError`.

`read_events()` drains pending `(event, payload)` pairs. By default only
`end` is enabled. These are the available events.

| Event | Payload and order |
| --- | --- |
| `start`, `end` | The element. A start has attributes available. Its tail can arrive after its end. |
| `start-ns` | One event for each declaration in source order immediately before its element's start. |
| `end-ns` | One event for each declaration in reverse order immediately after its element's end. |
| `comment` | A comment node, with its contents in `text`. |
| `pi` | A processing-instruction node, with its target in `name` and its data in `text`. |

The namespace events expose `payload.namespace_binding().unwrap()`, an
`XmlNamespaceBinding` with `prefix` and `uri`. The empty prefix identifies a
default binding, and an empty URI identifies a default namespace undeclaration.
These payloads describe bindings. Adding one as a child or serializing it as
markup raises `ValueError`.
Comments and processing instructions can occur before, inside, or after the
root, and appear in source order without changing the pull parser's tree.

`close()` validates completion and returns the root.
`iterparse(source, events, retain_tree)` reads a path lazily and exposes
`root` after input ends. Call `close()` to release the file early.

To stream with bounded retained tree memory, pass `retain_tree=False` and
drain events after each feed. The builder detaches completed direct
children of the document root. Their end events still expose their entire
subtree, so a record handler can read nested fields before releasing it.
Memory scales with the current chunk, outstanding events, the largest
unfinished token, and the largest direct-child subtree.

## Push events to a target

`xml.XMLParser()` accepts byte chunks and returns the root from `close()`.
Pass `target=xml.TreeBuilder(insert_comments=True, insert_pis=True)` to keep
comments and processing instructions inside the root. Text before a retained
node stays with its parent or previous sibling. Text after the node becomes
its tail. An optional `element_factory` receives a fresh validated
`XmlElement` for each start tag and returns the element to put in the tree.
`insert_comments` and `insert_pis` are keyword-only. When driving
`TreeBuilder` directly, pair each `start` with an `end`, call `data` within
an open element, and call `close` once the single root is complete.

A custom target implements the structural `XmlParserTarget` interface.
`start(element)` receives a snapshot with resolved namespaces and attributes.
`data(text)` receives decoded content in order and may be called several
times between tags. `end(name)` receives the source name.
`comment(text)` and `pi(target, text)` receive markup inside and outside the
root. Implement either callback as a no-op when the data is unnecessary.
After successful validation the parser calls `close() -> XmlElement` on
the target and returns its result. Exceptions from any target callback
propagate unchanged. A finished or failed parser rejects further feeds and
close calls with `ValueError`. Calling `feed` or `close` from inside a
target callback also raises `ValueError`. If it propagates out of the
callback, the parser enters its failed state.

## Python differences

Zap uses optional return values for missing elements or attributes. It keeps
raw names and ordered namespace declarations and uses local bindings in place
of a process-wide namespace registry. `xml.ParseError` is a `ValueError`.
Its diagnostics are generated by Zap, so wording and exact columns can
differ from Expat. For example, Zap locates an unbound attribute prefix on
the attribute itself. Zap limits parse and output depth to 256 elements and
uses compact `<tag/>` where ElementTree emits `<tag />`.
An `attrib` dict does not set attribute order, because Zap dicts are unordered.
`parse` takes content and `parse_file` takes a path.

- `ElementTree.getroot()` returns an optional root. Call `iter`, `find`,
  `findall`, `findtext`, and `iterfind` on that root. Document-level
  delegation is tracked in [#2549](https://github.com/zaplang-io/zap/issues/2549).
  The document methods use a path or an explicit borrowed `stream=` argument.
- `XMLParser.feed` takes bytes. The parser uses the byte signature and
  declaration to determine encoding. Whole-document `fromstring` also accepts
  decoded text. `XMLParser` has no `encoding=` override.
- A typed parser target receives an element snapshot at start and returns an
  `XmlElement` at close. Pull events expose namespace declarations and
  withdrawals, including their binding in `end-ns`. Custom targets lack
  `start_ns` and `end_ns` callbacks. `TreeBuilder` uses built-in comment and
  PI factories. Text feeds, encoding overrides, namespace callbacks, and
  custom comment and PI factories are tracked in
  [#2548](https://github.com/zaplang-io/zap/issues/2548).
- `XMLPullParser.close()` returns the root. `canonicalize` always returns
  text, and its optional `out` must implement `TextWriter`.
- Canonicalization preserves the original prefix by default and preserves
  literal `&`, `<`, and `>` inside comments and processing-instruction data.
  CPython writes character references for those characters. Zap's `strip_text`
  trims space, tab, CR, and LF. CPython also trims Unicode whitespace such as NBSP. See [C14N 2.0 sections 4.6–4.8](https://www.w3.org/TR/xml-c14n2/).
