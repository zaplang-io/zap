# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: xml_aws_shapes ===
# Golden fixture: the AWS shape features the xml module must EXPRESS (I#351,
# D-0083). Wrapped vs flattened lists, member-as-attribute (xmlAttribute),
# element renaming (locationName), and navigating a real AWS-style error document
# (both the <ErrorResponse> wrapper and the bare <Error> variants).
def c0_main():
    # Wrapped list: <Items><Item>..</Item>..</Items> — navigate wrapper then
    # find_all the members.
    auto wrapped = "<Bucket><Items><Item>a</Item><Item>b</Item></Items></Bucket>"
    auto w = xml.parse(wrapped)
    auto wi = w.find("Items").unwrap().find_all("Item")
    print(len(wi))  # 2
    print(wi[0].get_text())  # a
    print(wi[1].get_text())  # b

    # Flattened list: repeated <Item> siblings with no wrapper — find_all on the
    # parent returns every one.
    auto flat = "<Bucket><Item>x</Item><Item>y</Item><Item>z</Item></Bucket>"
    auto f = xml.parse(flat)
    auto fi = f.find_all("Item")
    print(len(fi))  # 3
    for it in fi:
        print(it.get_text())  # x, y, z

    # member-as-attribute (xmlAttribute): a value carried as an attribute, read
    # with get_attr and written with set_attr.
    auto obj = xml.element("Object")
    obj.set_attr("key", "photo.jpg")
    obj.set_text("")
    auto objs = xml.dumps(obj)
    print(objs)  # <Object key="photo.jpg"/>
    print(xml.parse(objs).get_attr("key").unwrap())  # photo.jpg

    # Element renaming (locationName): the caller controls the tag name.
    auto renamed = xml.element("CreateBucketConfiguration")
    auto loc = xml.element("LocationConstraint")
    loc.set_text("us-west-2")
    renamed.add_child(loc)
    print(xml.dumps(renamed))  # <CreateBucketConfiguration><LocationConstraint>us-west-2</LocationConstraint></CreateBucketConfiguration>

    # AWS query-protocol error: <ErrorResponse><Error><Code>/<Message>, with the
    # namespace inherited by the nested <Error>.
    auto errdoc = "<ErrorResponse xmlns=\"urn:aws\"><Error><Code>AccessDenied</Code><Message>denied</Message></Error><RequestId>abc</RequestId></ErrorResponse>"
    auto er = xml.parse(errdoc)
    auto err = er.find("Error").unwrap()
    print(err.namespace)  # urn:aws (inherited)
    print(err.find("Code").unwrap().get_text())  # AccessDenied
    print(err.find("Message").unwrap().get_text())  # denied
    print(er.find("RequestId").unwrap().get_text())  # abc

    # rest-xml bare <Error> variant (root is already the Error element).
    auto bare = "<Error><Code>NoSuchKey</Code><Message>missing</Message></Error>"
    auto be = xml.parse(bare)
    print(be.find("Code").unwrap().get_text())  # NoSuchKey
    print(be.find("Message").unwrap().get_text())  # missing

# === case: xml_cursor_gc_survive ===
# Golden fixture: the xml parser cursor must stay sound under the precise moving
# Immix collector (#2115). The cursor used to cache raw interior pointers into the
# source `str` (`lx->data` / `lx->nm` / `lx->vl`) in a pointer-free (untraced) leaf
# block. The prelude builder (`__xml_parse` / `__xml_build`) allocates on nearly
# every token while the cursor is live, so a safepoint between two cursor calls can
# evacuate the movable source — and once it does, the cached pointers dangle and
# the parser reads relocated / reclaimed memory. The fix makes the cursor a precise
# object that holds the source as a traced `ZapStr*` and locates slices by offset,
# so the collector keeps the source reachable (both collectors) and rewrites the
# reference on a move.
#
# Each scenario deliberately leaves the source reachable ONLY through the cursor
# (the `str` local is dead the moment `xml.parse` has opened its cursor), parses
# under allocation pressure, and verifies that every byte read back is intact. The
# totals are allocation-order- and schedule-independent, so the output is
# deterministic however the collector and scheduler interleave.

# Fragment the small-object heap so later collections have sparse source blocks to
# evacuate (that is what actually relocates the live source string mid-parse).
def churn(int64 n):
    int64 i = 0
    while i < n:
        auto g = [i, i + 1, i + 2, i + 3]
        i = i + 1

# Build a large document as a throwaway joined string (a "temporary str source").
def big_doc(int64 n) -> str:
    list[str] parts = ["<r>"]
    int64 i = 0
    while i < n:
        parts.append("<k>value-value-value</k>")
        i = i + 1
    parts.append("</r>")
    return "".join(parts)

# Parse a document whose source is reachable only through the cursor, then confirm
# every child survived relocation intact. Returns the number of corrupt children.
def parse_count_corrupt(str src) -> int64:
    auto r = xml.parse(src)
    int64 bad = 0
    for c in r.children:
        if c.name != "k":
            bad = bad + 1
        elif c.text != "value-value-value":
            bad = bad + 1
    return bad

# Build an entity-dense document: every text run and attribute value exercises the
# `has_ent` decode path, which re-derives the source pointer a SECOND time (after
# allocating its scratch buffer) — a distinct relocation window from the plain copy.
def esc_doc(int64 n) -> str:
    list[str] parts = ["<r>"]
    int64 i = 0
    while i < n:
        parts.append("<k a=\"x&lt;y&amp;z&#65;\">1 &lt; 2 &amp; 3 &#66; &#x43;</k>")
        i = i + 1
    parts.append("</r>")
    return "".join(parts)

def parse_esc_corrupt(str src) -> int64:
    auto r = xml.parse(src)
    int64 bad = 0
    for c in r.children:
        if c.get_attr("a").unwrap_or("") != "x<y&zA":
            bad = bad + 1
        elif c.text != "1 < 2 & 3 B C":
            bad = bad + 1
    return bad

# One coroutine: build + parse its own throwaway document and report corruption.
def worker(int64 n, channel[int64] out):
    out <- parse_count_corrupt(big_doc(n))

def c1_main():
    # Scenario A — the issue repro: a large document, source held only by the
    # cursor, parsed straight after fragmenting the heap so the parse's own
    # allocations evacuate the source.
    churn(100000)
    auto a = xml.parse(big_doc(30000))
    int64 abad = 0
    for c in a.children:
        if c.name != "k" or c.text != "value-value-value":
            abad = abad + 1
    print("A", len(a.children), abad)

    # Scenario B — heavier heap fragmentation before the parse, then two explicit
    # full collections, so a cycle is very likely to evacuate the live source while
    # the cursor still owns the only reference to it.
    churn(150000)
    gc.collect()
    int64 bbad = parse_count_corrupt(big_doc(20000))
    gc.collect()
    print("B", bbad)

    # Scenario C — entity-dense: the decode path's post-allocation source re-read.
    churn(50000)
    int64 cbad = parse_esc_corrupt(esc_doc(15000))
    print("C", cbad)

    # Scenario D — many coroutines parsing throwaway sources concurrently; constant
    # context switches + allocation keep collections frequent and catch a worker
    # mid-parse. Sum is order-independent.
    auto done = channel[int64](16)
    for k in range(8):
        spawn worker(4000, done)
    int64 dbad = 0
    for k in range(8):
        dbad = dbad + <-done
    print("D", dbad)

# === case: xml_parse ===
# Golden fixture: xml.parse + navigation (I#351, D-0083). Covers nested
# elements, attributes, default-namespace inheritance, prefixed names /
# local_name, text content, and entity decoding.
def c2_main():
    auto doc = "<Root xmlns=\"urn:ex\"><Item id=\"1\"><Name>Alice</Name></Item><Item id=\"2\"><Name>Bob</Name></Item></Root>"
    auto root = xml.parse(doc)
    print(root.name)  # Root
    print(root.namespace)  # urn:ex

    # First Item: attribute read + inherited namespace + nested text.
    auto first = root.find("Item").unwrap()
    print(first.get_attr("id").unwrap())  # 1
    print(first.namespace)  # urn:ex
    print(first.find("Name").unwrap().get_text())  # Alice

    # find_all returns every matching child (wrapped-list navigation).
    auto items = root.find_all("Item")
    print(len(items))  # 2
    for it in items:
        print(it.find("Name").unwrap().get_text())  # Alice, then Bob

    # A missing child / attribute is None, not a crash.
    if root.find("Nope").is_none():
        print("no-nope")

    # Prefixed names: local_name strips the prefix; the URI resolves from the
    # prefix binding and is inherited by the child.
    auto pdoc = "<r:Root xmlns:r=\"urn:r\"><r:Child>hi</r:Child></r:Root>"
    auto pr = xml.parse(pdoc)
    print(pr.name)  # r:Root
    print(pr.local_name())  # Root
    print(pr.namespace)  # urn:r
    auto ch = pr.find("r:Child").unwrap()
    print(ch.local_name())  # Child
    print(ch.namespace)  # urn:r

    # Entity decoding in text and attribute values.
    auto edoc = "<E a=\"x&lt;y&amp;z\">1 &lt; 2 &amp; 3 &#65; &#x42;</E>"
    auto e = xml.parse(edoc)
    print(e.get_attr("a").unwrap())  # x<y&z
    print(e.get_text())  # 1 < 2 & 3 A B

# === case: xml_roundtrip ===
# Golden fixture: xml build + dumps + round-trip determinism (I#351, D-0083).
# Builds a tree with the builder API, serializes it, reparses, and serializes
# again — the two serializations must be byte-identical. Also covers self-closing
# empty elements and text/attribute escaping.
def c3_main():
    auto root = xml.element("Config")
    root.set_attr("xmlns", "urn:s3")
    auto name = xml.element("Name")
    name.set_text("my-bucket")
    root.add_child(name)
    # An element with no text and no children serializes self-closing.
    root.add_child(xml.element("Versioning"))

    auto s1 = xml.dumps(root)
    print(s1)  # <Config xmlns="urn:s3"><Name>my-bucket</Name><Versioning/></Config>

    # Deterministic round-trip: dumps(parse(dumps(tree))) == dumps(tree).
    auto s2 = xml.dumps(xml.parse(s1))
    if s2 == s1:
        print("roundtrip-ok")

    # Text escaping: & < > are escaped; quotes are left as-is in text.
    auto m = xml.element("Msg")
    m.set_text("a < b & c > d")
    auto ms = xml.dumps(m)
    print(ms)  # <Msg>a &lt; b &amp; c &gt; d</Msg>
    print(xml.parse(ms).get_text())  # a < b & c > d

    # Attribute escaping: & < " are escaped inside the quoted value.
    auto e = xml.element("E")
    e.set_attr("v", "x<y&z\"w")
    auto es = xml.dumps(e)
    print(es)  # <E v="x&lt;y&amp;z&quot;w"/>
    print(xml.parse(es).get_attr("v").unwrap())  # x<y&z"w

    # set_attr replaces an existing attribute (no duplicate).
    auto d = xml.element("D")
    d.set_attr("k", "1")
    d.set_attr("k", "2")
    print(xml.dumps(d))  # <D k="2"/>

def rejects_xml(str source):
    try:
        xml.parse(source)
    except xml.ParseError as error:
        assert error.line >= 1
        assert error.column >= 0
        return
    raise AssertionError("malformed XML accepted")

def strict_xml():
    list[str] invalid = [
        "",
        "   ",
        "hello",
        "<a>",
        "<a><b>x</b>",
        "<a><b></a></b>",
        "<a></b>",
        "</x><a/>",
        "<a/><b/>",
        "<a/>junk",
        "junk<a/>",
        "<a b=\"1",
        "<a>x</a junk>",
        "<a><b>x</b></a",
        "<a b=1/>",
        "<a b/>",
        "<a b=\"1\"c=\"2\"/>",
        "<a b=\"1\" b=\"2\"/>",
        "<a b=\"<\"/>",
        "<1a/>",
        "< a/>",
        "<a>&</a>",
        "<a>&nbsp;</a>",
        "<a>x]]>y</a>",
        "<a><!-- x</a>",
        "<a><![CDATA[x</a>",
        "<r:a/>",
        "<a r:b='v'/>",
        "<a/",
        "<a / >",
        "<a//>",
        "<a b='x'/",
        "<a><b/",
        "<a x='1' / >",
        "&#32;<a/>",
        "<![CDATA[ ]]><a/>",
        "<a/><![CDATA[ ]]>",
    ]
    for source in invalid:
        rejects_xml(source)
    auto sample = "<root key='&amp;'><item>value</item></root>"
    for i in range(len(sample)):
        rejects_xml(sample[:i])
    assert xml.parse(sample).children[0].text == "value"
    try:
        xml.parse("<a>\n  </b>")
    except xml.ParseError as error:
        assert error.line == 2
        assert error.column == 4
        assert str(error).contains("mismatched closing tag")
    try:
        xml.parse("<x>")
    except ValueError:
        return
    raise AssertionError("ParseError must be a ValueError")

def xml_doctype():
    assert xml.parse("<!DOCTYPE r [<!ENTITY e '>]<ignored/>'>]><r/>").name == "r"
    assert xml.parse("<!DOCTYPE r [<!-- >]<ignored/> --><?test >]?>]><r/>").name == "r"
    assert xml.parse("<!DOCTYPE r SYSTEM 'file:///does-not-exist'><r/>").name == "r"
    assert xml.parse("<!DOCTYPE r PUBLIC 'example' 'https://invalid.example/dtd'><r/>").name == "r"
    rejects_xml("<!DOCTYPE r [<!ENTITY e 'abc'>")
    rejects_xml("<!DOCTYPE r [<!ENTITY e 'abc'>]><r>&e;</r>")
    rejects_xml("<!DOCTYPE r [<!ENTITY e SYSTEM 'file:///does-not-exist'>]><r>&e;</r>")
    rejects_xml("<!DOCTYPE r [<!ENTITY a 'abc'><!ENTITY b '&a;&a;'>]><r>&b;</r>")
    rejects_xml("<!DOCTYPE r><!DOCTYPE r><r/>")
    rejects_xml("<r><!DOCTYPE r></r>")

def xml_encoding():
    auto normalized = xml.parse(
        "<a k='one\r\ntwo\tthree\nfour&#13;&#09;&#10;'>one\r\ntwo\rthree<![CDATA[\rfour]]></a>",
    )
    assert normalized.text == "one\ntwo\nthree\nfour"
    assert normalized.get_attr("k").unwrap() == "one two three four\r\t\n"
    auto saved = xml.element("café")
    saved.set_text("x\ry\né 🌍")
    saved.set_attr("v", "x\ny\tz\r>")
    auto encoded = xml.dumps(saved)
    assert encoded == "<café v=\"x&#10;y&#09;z&#13;&gt;\">x&#13;y\né 🌍</café>"
    auto decoded = xml.parse(encoded)
    assert decoded.text == saved.text
    assert decoded.get_attr("v") == saved.get_attr("v")
    assert xml.parse("<a>&#000000000065;&#x00000000000041;&#x10FFFF;</a>").text.startswith(
        "AA",
    )
    for source in ["<a>&#0;</a>", "<a>&#1;</a>", "<a>&#xD800;</a>", "<a>&#x110000;</a>", "<a>&#X41;</a>", "<a>&#;</a>", "<a>&#xFFFE;</a>"]:
        rejects_xml(source)
    assert xml.parse(b"\xef\xbb\xbf<a/>").name == "a"
    assert xml.parse(b"\xff\xfe<\x00a\x00/\x00>\x00").name == "a"
    assert xml.parse(b"\xfe\xff\x00<\x00a\x00/\x00>").name == "a"
    assert xml.parse(b"<?xml version='1.0' encoding='ISO-8859-1'?><a>caf\xe9</a>").text == "café"
    assert xml.parse(b"<?xml version='1.0' encoding='ASCII'?><a>&#233;</a>").text == "é"
    for source in [b"<a>\xff</a>", b"<a>\xc0\xaf</a>", b"<a>\xed\xa0\x80</a>", b"<a>\x00</a>", b"\xff\xfe<", b"<?xml version='1.0' encoding='koi8-r'?><a/>", b"<?xml version='1.0' encoding='ASCII'?><a>\xe9</a>"]:
        try:
            xml.parse(source)
        except xml.ParseError:
            continue
        raise AssertionError("invalid XML encoding accepted")
    for source in [" <?xml version='1.0'?><a/>", "<a/><?XML?>", "<?xml standalone='yes'?><a/>", "<?xml version='1.0' standalone='invalid'?><a/>", "<×/>"]:
        rejects_xml(source)

def xml_deep(int64 depth, channel[bool] done):
    auto source = "<a>" * depth + "</a>" * depth
    try:
        assert xml.dumps(xml.parse(source)) == "<a>" * (depth - 1) + "<a/>" + "</a>" * (depth - 1)
    except xml.ParseError:
        done <- False
        return
    done <- True

def xml_depth():
    auto channel_result = channel[bool](2)
    spawn xml_deep(256, channel_result)
    spawn xml_deep(257, channel_result)
    assert <-channel_result != <-channel_result
    rejects_xml("<a>" * 20000 + "</a>" * 20000)
    list[str] parts = ["<r"]
    for i in range(512):
        parts.append(" xmlns:p" + str(i) + "='urn:p" + str(i) + "'")
    parts.append(">")
    parts.append("<p511:c/>" * 4096)
    parts.append("</r>")
    auto broad = xml.parse("".join(parts))
    assert len(broad.children) == 4096
    assert broad.children[-1].namespace == "urn:p511"
    auto cycle = xml.element("a")
    cycle.add_child(cycle)
    try:
        xml.dumps(cycle)
    except ValueError:
        return
    raise AssertionError("cyclic XML serialized")

def xml_mixed():
    auto source = "<p>before<b>inner<i/>next</b>between<c/>after</p>"
    auto tree = xml.parse(source)
    assert tree.text == "before"
    assert tree.children[0].text == "inner"
    assert tree.children[0].tail == "between"
    assert tree.children[0].children[0].tail == "next"
    assert tree.children[1].tail == "after"
    assert xml.dumps(tree) == source
    auto indented = "<a>\n  <b/>\n</a>"
    assert xml.dumps(xml.parse(indented)) == indented
    auto decorated = xml.parse("<p>a<b/>c<![CDATA[&]]>&lt;<!--skip-->é</p>")
    assert decorated.children[0].tail == "c&<é"
    auto built = xml.element("p").set_text("a")
    built.add_child(xml.element("b").set_text("x").set_tail("c"))
    assert xml.dumps(built) == "<p>a<b>x</b>c</p>"

def xml_namespaces():
    for source in ["<r xmlns:p='urn:x'><p:k p:a='1'/></r>", "<r xmlns:q='urn:x'><q:k q:a='1'/></r>"]:
        auto root = xml.parse(source)
        auto child = root.find("{urn:x}k").unwrap()
        assert child.get_attr("{urn:x}a").unwrap() == "1"
        dict[str, str] ns = {"lookup": "urn:x"}
        assert root.find("lookup:k", namespaces=ns).unwrap() is child
        assert child.get_attr("lookup:a", namespaces=ns).unwrap() == "1"
        auto moved = xml.element("new").add_child(child)
        assert xml.parse(xml.dumps(moved)).find("{urn:x}k").is_some()
    auto scopes = xml.parse(
        "<r xmlns='urn:d' xmlns:p='urn:p'><k p:a='1' a='2'/><k xmlns='' xmlns:p='urn:q'><p:k xml:lang='en'/></k></r>",
    )
    assert scopes.find("{urn:d}k").unwrap().get_attr("{}a").unwrap() == "2"
    auto lang = scopes.find("{}k").unwrap().find("{urn:q}k").unwrap()
    assert lang.get_attr("{http://www.w3.org/XML/1998/namespace}lang").unwrap() == "en"
    auto built = xml.element("{urn:build}node")
    built.set_attr("{urn:attribute}value", "content")
    auto result = xml.parse(xml.dumps(built))
    assert result.namespace == "urn:build"
    assert result.get_attr("{urn:attribute}value").unwrap() == "content"
    for source in ["<r xmlns:p=''/>", "<r xmlns:xml='urn:wrong'/>", "<r xmlns:xmlns='urn:wrong'/>", "<r xmlns:p='urn:x' xmlns:q='urn:x' p:a='1' q:a='2'/>"]:
        rejects_xml(source)

def xml_paths():
    auto root = xml.parse(
        "<r><g><b k='1'>a<i/>b</b><b k='2'><c>t</c></b><b/></g><g><b k='3'>z</b></g></r>",
    )
    assert root.find(".").unwrap() is root
    assert root.find("..").is_none()
    assert root.find("g/b/..").unwrap() is root.children[0]
    assert len(root.findall("g/b/..")) == 2
    assert len(root.findall("g/*")) == 4
    assert len(root.findall(".//b")) == 4
    assert len(root.findall(".//b[@k]")) == 3
    assert root.find(".//b[@k='2']").unwrap().children[0].text == "t"
    assert len(root.findall(".//b[@k!='2']")) == 2
    assert root.find(".//b[c]").unwrap().name == "b"
    assert len(root.findall(".//b[c='t']")) == 1
    assert len(root.findall(".//b[c!='t']")) == 0
    assert root.find(".//b[.='ab']").unwrap().text == "a"
    assert len(root.findall("g/b[2]")) == 1
    assert len(root.findall("g/b[last()]")) == 2
    assert len(root.findall("g/b[last()-1]")) == 1
    assert root.findtext("g/b/c").unwrap() == "t"
    auto quoted = xml.parse(
        "<r><g><b k='a/b'/><b k='x]y'/><b k='it[0]'/><b k='p=q'>q=r</b></g></r>",
    )
    for value in ["a/b", "x]y", "it[0]", "p=q"]:
        auto hits = quoted.findall("g/b[@k='" + value + "']")
        assert len(hits) == 1 and hits[0].get_attr("k").unwrap() == value
        assert len(quoted.findall(".//b[@k!=\"" + value + "\"]")) == 3
    assert len(quoted.findall(".//b[.='q=r']")) == 1
    assert root.findtext("missing").is_none()
    assert root.findtext("missing", default="fallback").unwrap() == "fallback"
    assert root.findtext("g/b[c]", default="fallback").unwrap() == ""
    auto namespaced = xml.parse(
        "<r><n:a xmlns:n='https://example.invalid/ns' n:x='v'/></r>",
    )
    assert len(namespaced.findall("{https://example.invalid/ns}*")) == 1
    assert len(namespaced.findall("{*}a")) == 1
    dict[str, str] ns = {"q": "https://example.invalid/ns"}
    assert namespaced.find("q:a[@q:x='v']", namespaces=ns).is_some()
    list[str] tags = []
    for node in root.iter("b"):
        tags.append(node.get_attr("k").unwrap_or("-"))
    assert ",".join(tags) == "1,2,-,3"
    list[str] pieces = []
    for piece in root.itertext():
        pieces.append(piece)
    assert "|".join(pieces) == "a|b|t|z"
    assert len(root.findall("missing/child")) == 0
    auto lazy = root.iterfind(".//b")
    auto first, found = lazy.__next__()
    assert found and first.get_attr("k").unwrap() == "1"
    for path in ["", "/g", "g///b", "g[b", "g[b[]]", ".//.", "g[@x=1]", "g[0]", "g[2:3]", "g|b", "{u"]:
        try:
            root.find(path)
        except ValueError:
            continue
        raise AssertionError("unsupported XML path was accepted")

def xml_mutation():
    auto root = xml.element(attrib={"id": "1", "other": "x"}, name="r")
    assert xml.iselement(root)
    assert not xml.iselement("r")
    # Dict iteration order is unspecified, so only `set` fixes attribute order.
    assert ",".join(sorted(root.keys())) == "id,other"
    assert len(root.items()) == 2
    auto ordered = xml.element("o")
    ordered.set("z", "1")
    ordered.set("a", "2")
    ordered.set("z", "3")
    assert ordered.keys() == ["z", "a"]
    assert ordered.items() == [("z", "3"), ("a", "2")]
    assert root.get("missing", default="fallback").unwrap() == "fallback"
    root.del_attr("other")
    root.set("id", "2")
    auto a = xml.SubElement(name="child", parent=root)
    auto b = xml.subelement(root, "child")
    assert len(root) == 2 and root[-1] is b
    root.remove(b)
    assert root[0] is a
    root.insert(0, b)
    root.extend([xml.Element("last"), xml.Element("extra")])
    root[-1] = xml.Element("new")
    del root[2]
    list[str] names = []
    for child in root:
        names.append(child.name)
    assert ",".join(names) == "child,child,new"
    auto shallow = root.copy()
    auto deep = root.deepcopy()
    shallow.set("id", "shallow")
    assert root.get("id").unwrap() == "2"
    a.set_text("changed")
    assert shallow[1].text == "changed"
    assert deep[1].text == ""
    root.set_text("root").set_tail("after")
    root.clear()
    assert len(root) == 0 and len(root.attrs) == 0 and root.text == "" and root.tail == ""
    assert len(shallow) == 3
    try:
        root.remove(a)
    except ValueError:
        try:
            root.del_attr("missing")
        except KeyError:
            return
    raise AssertionError("missing child or attribute did not raise")

def xml_serialization():
    auto tree = xml.element("root")
    tree.append(xml.Comment("note"))
    tree.append(xml.ProcessingInstruction(target="check", text="mode='test'"))
    tree.append(xml.element("c").set_text("café 🌍"))
    tree.append(xml.element("empty"))
    assert xml.dumps(tree) == "<root><!--note--><?check mode='test'?><c>café 🌍</c><empty/></root>"
    assert xml.dumps(tree, method="text") == "café 🌍"
    assert xml.dumps(xml.element("br"), method="html") == "<br>"
    assert xml.dumps(xml.element("root"), short_empty_elements=False) == "<root></root>"
    assert xml.dumps(xml.element("root"), xml_declaration=True) == "<?xml version='1.0' encoding='utf-8'?>\n<root/>"
    assert str(xml.tostring(tree), "utf-8").contains("caf&#233; &#127757;")
    for encoding in ["utf-8", "utf-16", "utf-16le", "utf-16be", "latin-1", "ascii"]:
        auto output = xml.tostring(tree, encoding=encoding)
        assert xml.parse(output).findtext("c").unwrap() == "café 🌍"
    assert len(xml.tostringlist(tree)) == 1
    auto pretty = xml.parse("<r><child><leaf/></child><empty/></r>")
    xml.indent(tree=pretty, space=" ")
    assert xml.dumps(pretty) == "<r>\n <child>\n  <leaf/>\n </child>\n <empty/>\n</r>"
    assert xml.escape(data="<a>&>") == "&lt;a&gt;&amp;&gt;"
    assert xml.unescape("&amp;lt;&lt;&gt;") == "&lt;<>"
    assert xml.quoteattr("a\"b") == "'a\"b'"
    assert xml.quoteattr("a'\"b\n") == "\"a'&quot;b&#10;\""
    for comment in ["a--b", "ends-"]:
        try:
            xml.comment(comment)
        except ValueError:
            continue
        raise AssertionError("invalid XML comment accepted")
    for target in ["xml", "<pi", "a b"]:
        try:
            xml.PI(target)
        except ValueError:
            continue
        raise AssertionError("invalid XML PI accepted")
    try:
        xml.PI("target", "?>")
    except ValueError:
        return
    raise AssertionError("invalid XML PI data accepted")

def xml_stream():
    auto source = b"<?xml version='1.0'?><!DOCTYPE r [<!-- ]> -->]><r><b key='\xc3\xa9'>&amp;<![CDATA[\xf0\x9f\x8c\x8d]]></b>tail</r>"
    for boundary in range(len(source) + 1):
        auto p = xml.XMLPullParser(events=["start", "end"])
        p.feed(source[:boundary])
        auto first = p.read_events()
        p.feed(source[boundary:])
        auto root = p.close()
        first.extend(p.read_events())
        assert len(first) == 4
        assert first[0][0] == "start" and first[0][1].name == "r"
        assert first[1][0] == "start" and first[1][1].get_attr("key").unwrap() == "é"
        assert first[2][0] == "end" and first[2][1].text == "&🌍"
        assert first[3][0] == "end" and first[3][1] is root
        assert root[0].tail == "tail"
        assert len(p.read_events()) == 0
    auto bytewise = xml.XMLPullParser(events=["end"], retain_tree=False)
    for index in range(len(source)):
        bytewise.feed(source[index:index + 1])
    assert len(bytewise.close()) == 0
    assert len(bytewise.read_events()) == 2
    auto bad = xml.XMLPullParser()
    bad.feed(b"<r><a>")
    bool truncated = False
    try:
        bad.close()
    except xml.ParseError:
        truncated = True
    assert truncated

    auto dir = fs.mkdtemp()
    auto path = dir + "/test.xml"
    try:
        bool missing = False
        try:
            xml.parse_file(source=path)
        except FileNotFoundError:
            missing = True
        assert missing
        auto content = xml.XML(text="<a><b/></a>")
        assert xml.fromstringlist(sequence=["<a>", "<b/>", "</a>"]).find("b").is_some()
        xml.write(file=path, encoding="utf-8", element=content)
        assert xml.parse_file(path).find("b").is_some()
        with open(path, "rb") as handle:
            assert xml.load(source=handle).find("b").is_some()
        list[str] events = []
        auto reader = xml.iterparse(events=["start", "end"], source=path)
        for kind, node in reader:
            events.append(kind + ":" + node.name)
        assert ",".join(events) == "start:a,start:b,end:b,end:a"
        assert reader.root.unwrap().name == "a"
        os.remove(path)
    finally:
        os.rmdir(dir)

def xml_review_errors():
    for source, line, column, code in [("<a>\n  </b>", 2, 4, 7), ("<a/", 1, 0, 5), ("<a / >", 1, 4, 4), ("<a p:b='1'/>", 1, 3, 27), ("<a x='1' x='2'/>", 1, 9, 8), ("<a>x &missing;</a>", 1, 5, 11), ("<a>&#0;</a>", 1, 3, 14)]:
        bool caught = False
        try:
            xml.parse(source)
        except xml.ParseError as error:
            caught = True
            assert error.position == (line, column)
            assert error.line == line and error.column == column
            assert error.code == code
            assert error.msg != ""
            assert error.message.startswith(error.msg)
        assert caught

def xml_review_output():
    auto source = xml.parse(
        "<p:r xmlns:p='urn:main'><q:k xmlns:q='urn:other' p:attr='v'/><p:k/></p:r>",
    )
    str text = xml.tostring(
        encoding="unicode",
        default_namespace="urn:main",
        element=source,
    )
    assert text.startswith("<r ")
    assert text.contains("xmlns=\"urn:main\"")
    auto parsed = xml.parse(text)
    assert parsed.name == "r"
    assert parsed.find(path="{urn:main}k").is_some()
    assert parsed.find(path="{urn:other}k").unwrap().get_attr("{urn:main}attr").unwrap() == "v"
    assert xml.parse(xml.tostring(source, default_namespace="urn:main")).namespace == "urn:main"
    list[str] fragments = xml.tostringlist(
        source,
        "unicode",
        default_namespace="urn:main",
    )
    assert fragments == [text]
    auto dir = fs.mkdtemp()
    auto path = dir + "/default.xml"
    try:
        xml.write(file=path, element=source, default_namespace="urn:main")
        assert xml.parse_file(path).name == "r"
        os.remove(path)
    finally:
        os.rmdir(dir)
    bool invalid = False
    try:
        xml.tostring(xml.element("unqualified"), default_namespace="urn:main")
    except ValueError:
        invalid = True
    assert invalid
    auto br = xml.element("br").set_text("some <text>")
    br.append(subelement=xml.element("b").set_text("nested"))
    assert xml.dumps(br, method="html") == "<br>some &lt;text&gt;<b>nested</b>"
    dict[str, str] replace = {"\n": "<NL>", "\r": "<CR>", "\t": "<TAB>", "z": "Z"}
    assert xml.quoteattr(entities=replace, data="z\n\r\t") == "\"Z<NL><CR><TAB>\""
    auto runtime_encoding = "Unicode"
    bool computed_rejected = False
    try:
        xml.tostring(xml.element("a"), encoding=runtime_encoding)
    except ValueError as error:
        computed_rejected = str(error).contains("xml.dumps")
    assert computed_rejected

def xml_review_stream():
    assert xml.parse("<!DOCTYPE r [<!ENTITY\tx 'y'><!ELEMENT\nr EMPTY>]><r/>").name == "r"
    auto parser = xml.XMLPullParser(retain_tree=False)
    parser.feed(
        b"<root><item><name>record</name></item><item><name>next</name></item></root>",
    )
    list[str] values = []
    for event, node in parser.read_events():
        if event == "end" and node.name == "item":
            values.append(node.findtext(path="name").unwrap())
    assert values == ["record", "next"]
    assert len(parser.close()) == 0

def xml_inherited_prefix_mutation():
    auto root = xml.fromstring(
        "<r xmlns:ns0='urn:old'><ns0:item/><bare ns0:a='x'/><ns0:both ns0:a='x'/></r>",
    )
    for child in root.children:
        child.set_attr("{urn:new}b", "y")
        auto detached = xml.fromstring(xml.dumps(child))
        assert detached.get_attr("{urn:new}b").unwrap() == "y"
        assert detached.namespace == ("" if child.name == "bare" else "urn:old")
        if child.name != "ns0:item":
            assert detached.get_attr("{urn:old}a").unwrap() == "x"
    root.children[1].set_attr("{urn:old}a", "updated")
    assert root.children[1].get("{urn:old}a").unwrap() == "updated"
    assert root.children[1].keys() == ["ns0:a", "xmlns:ns1", "ns1:b"]
    auto copy = xml.fromstring(xml.dumps(root))
    assert copy.find("{urn:old}item").is_some()
    assert copy.find("bare").unwrap().get_attr("{urn:old}a").unwrap() == "updated"
    assert copy.find("{urn:old}both").unwrap().get_attr("{urn:old}a").unwrap() == "x"

def xml_extended_pull_events():
    auto input = b"<?pre?><a xmlns:p='urn:p' xmlns='urn:d'>x<!--inner--><p:b xmlns:p='urn:q' xmlns=''/><?post raw&x?></a><!--after-->"
    list[str] kinds = ["start", "end", "start-ns", "end-ns", "comment", "pi"]
    auto parser = xml.XMLPullParser(events=kinds, retain_tree=False)
    list[str] events = []
    for i in range(len(input)):
        parser.feed(input[i:i + 1])
        for kind, payload in parser.read_events():
            auto binding = payload.namespace_binding()
            if binding.is_some():
                auto ns = binding.unwrap()
                events.append(kind + ":" + ns.prefix + "=" + ns.uri)
            else:
                events.append(kind + ":" + payload.name + ":" + payload.text)
    auto root = parser.close()
    assert len(root) == 0 and root.text == "x"
    assert events == ["pi:pre:", "start-ns:p=urn:p", "start-ns:=urn:d", "start:a:", "comment::inner", "start-ns:p=urn:q", "start-ns:=", "start:p:b:", "end:p:b:", "end-ns:=", "end-ns:p=urn:q", "pi:post:raw&x", "end:a:x", "end-ns:=urn:d", "end-ns:p=urn:p", "comment::after"]
    bool unknown = False
    try:
        xml.XMLPullParser(events=["comment", "invalid"])
    except ValueError:
        unknown = True
    assert unknown
    auto ns_parser = xml.XMLPullParser(events=["start-ns"])
    ns_parser.feed(b"<r xmlns:p='urn:p' xmlns='urn:d'/>")
    auto parent = ns_parser.close()
    for event, payload in ns_parser.read_events():
        assert event == "start-ns"
        bool not_child = False
        try:
            parent.append(payload)
        except ValueError:
            not_child = True
        assert not_child and len(parent) == 0
        for method in ["xml", "html", "text"]:
            bool not_markup = False
            try:
                xml.dumps(payload, method=method)
            except ValueError:
                not_markup = True
            assert not_markup
        # Direct mutation through the public children list still gets
        # validated by serialization.
        parent.children.append(payload)
        bool invalid_child = False
        try:
            xml.dumps(parent)
        except ValueError:
            invalid_child = True
        assert invalid_child
        parent.children.pop()
    auto mutable = xml.XMLPullParser(events=["start", "end-ns"])
    mutable.feed(b"<r xmlns:p='urn:p'>")
    mutable.read_events()[0][1].clear()
    mutable.feed(b"</r>")
    assert mutable.read_events()[0][1].namespace_binding().unwrap().uri == "urn:p"
    mutable.close()
    auto dir = fs.mkdtemp()
    auto path = dir + "/events.xml"
    try:
        with open(path, "wb") as file:
            file.write_bytes(input)
        list[str] seen = []
        for kind, payload in xml.iterparse(path, events=["comment", "pi", "start-ns"]):
            seen.append(kind + ":" + payload.name)
        assert seen == ["pi:pre", "start-ns:p", "start-ns:", "comment:", "start-ns:p", "start-ns:", "pi:post", "comment:"]
    finally:
        os.remove(path)
        os.rmdir(dir)

struct XmlGoldenTarget:
    list[str] calls
    str fail_on = ""
    str reenter = ""
    Optional[XmlParser] parser = None

    def record(self, str kind, str detail):
        self.calls.append(kind + detail)
        if self.fail_on == kind:
            raise KeyError("callback:" + kind)

    def start(self, XmlElement element):
        self.record("start", ":" + element.name)
        if self.reenter == "feed":
            self.parser.unwrap().feed(b"<never/>")
        elif self.reenter == "close":
            self.parser.unwrap().close()

    def data(self, str text):
        self.record("data", ":" + text)

    def end(self, str name):
        self.record("end", ":" + name)

    def comment(self, str text):
        self.record("comment", ":" + text)

    def pi(self, str target, str text):
        self.record("pi", ":" + target + ":" + text)

    def close(self) -> XmlElement:
        self.record("close", "")
        return xml.Element("result")

def xml_assert_parser_terminal(XmlParser parser):
    bool feed_rejected = False
    try:
        parser.feed(b"<second/>")
    except ValueError as error:
        feed_rejected = str(error).contains("closed")
    assert feed_rejected
    bool close_rejected = False
    try:
        parser.close()
    except ValueError as error:
        close_rejected = str(error).contains("closed")
    assert close_rejected

def xml_target_failures():
    for event in ["start", "data", "end", "comment", "pi", "close"]:
        auto target = XmlGoldenTarget(calls=[], fail_on=event)
        auto parser = xml.XMLParser(target=target)
        bool caught = False
        try:
            parser.feed(b"<?before note?><!--before--><root>body</root>")
            parser.close()
        except KeyError as error:
            caught = str(error).contains("callback:" + event)
        assert caught and target.calls[-1].startswith(event)
        xml_assert_parser_terminal(parser)
    for call in ["feed", "close"]:
        auto target = XmlGoldenTarget(calls=[], reenter=call)
        auto parser = xml.XMLParser(target=target)
        target.parser = Optional.Some(parser)
        bool rejected = False
        try:
            parser.feed(b"<root>body</root>")
        except ValueError as error:
            rejected = str(error).contains("callback")
        target.parser = Optional.None
        assert rejected and target.calls == ["start:root"]
        xml_assert_parser_terminal(parser)

struct XmlNamespaceRecorder:
    list[str] calls
    str fail_on = ""

    def start(self, XmlElement element):
        self.calls.append("start:" + element.name)

    def data(self, str text):
        self.calls.append("data:" + text)

    def end(self, str name):
        self.calls.append("end:" + name)

    def comment(self, str text):
        self.calls.append("comment:" + text)

    def pi(self, str target, str text):
        self.calls.append("pi:" + target)

    def close(self) -> XmlElement:
        return xml.Element("done")

    def start_ns(self, str prefix, str uri):
        self.calls.append("start_ns:" + prefix + "=" + uri)
        if self.fail_on == "start_ns":
            raise KeyError("start_ns")

    def end_ns(self, str prefix):
        self.calls.append("end_ns:" + prefix)
        if self.fail_on == "end_ns":
            raise KeyError("end_ns")

def xml_namespace_callbacks():
    auto doc = b"<a xmlns:p='urn:p' xmlns='urn:d'><p:b xmlns:p='urn:q' xmlns=''/><c/></a>"
    # Same order as CPython's target start_ns/end_ns, for every chunking.
    list[str] expected = [
        "start_ns:p=urn:p",
        "start_ns:=urn:d",
        "start:a",
        "start_ns:p=urn:q",
        "start_ns:=",
        "start:p:b",
        "end:p:b",
        "end_ns:",
        "end_ns:p",
        "start:c",
        "end:c",
        "end:a",
        "end_ns:",
        "end_ns:p",
    ]
    for step in [1, 2, 7, len(doc)]:
        auto recorder = XmlNamespaceRecorder(calls=[])
        auto parser = xml.XMLParser(target=recorder, namespace_target=recorder)
        int64 pos = 0
        while pos < len(doc):
            parser.feed(doc[pos:pos + step])
            pos += step
        assert parser.close().name == "done"
        assert recorder.calls == expected
    # Without namespace_target the target sees only element callbacks.
    auto plain = XmlNamespaceRecorder(calls=[])
    auto plain_parser = xml.XMLParser(target=plain)
    plain_parser.feed(doc)
    plain_parser.close()
    assert plain.calls == ["start:a", "start:p:b", "end:p:b", "start:c", "end:c", "end:a"]
    # A separate hook object works with the default TreeBuilder target.
    auto hooks = XmlNamespaceRecorder(calls=[])
    auto tree_parser = xml.XMLParser(namespace_target=hooks)
    tree_parser.feed(doc)
    auto root = tree_parser.close()
    assert root.namespace == "urn:d" and len(root) == 2
    assert hooks.calls == ["start_ns:p=urn:p", "start_ns:=urn:d", "start_ns:p=urn:q", "start_ns:=", "end_ns:", "end_ns:p", "end_ns:", "end_ns:p"]
    for hook in ["start_ns", "end_ns"]:
        auto failing = XmlNamespaceRecorder(calls=[], fail_on=hook)
        auto failing_parser = xml.XMLParser(target=failing, namespace_target=failing)
        bool raised = False
        try:
            failing_parser.feed(doc)
            failing_parser.close()
        except KeyError:
            raised = True
        assert raised and failing.calls[-1].startswith(hook)
        xml_assert_parser_terminal(failing_parser)

def xml_parser_text_and_encoding():
    # Decoded text ignores the declared encoding, as with CPython's str feeds.
    auto text_parser = xml.XMLParser()
    auto text = "<?xml version='1.0' encoding='latin-1'?><r>café 🌍</r>"
    for i in range(len(text)):
        text_parser.feed_text(text[i:i + 1])
    assert text_parser.close().text == "café 🌍"
    auto wide_decl = xml.XMLParser()
    wide_decl.feed_text("<?xml version='1.0' encoding='utf-16'?><r>x</r>")
    assert wide_decl.close().text == "x"
    auto pull = xml.XMLPullParser(events=["start"])
    pull.feed_text("<r a='é'>")
    assert pull.read_events()[0][1].get("a").unwrap() == "é"
    pull.feed_text("</r>")
    assert pull.close().get("a").unwrap() == "é"
    # An explicit encoding overrides the declaration for every chunking.
    auto latin = b"<?xml version='1.0' encoding='utf-8'?><r>caf\xe9</r>"
    for step in [1, 3, len(latin)]:
        auto override = xml.XMLParser(encoding="Latin-1")
        int64 pos = 0
        while pos < len(latin):
            override.feed(latin[pos:pos + step])
            pos += step
        assert override.close().text == "café"
    auto root = xml.Element("r").set_text("é🌍")
    for name in ["utf-16", "UTF-16LE", "utf-16-be"]:
        auto raw = xml.tostring(
            root,
            encoding=name.lower().replace("-be", "be").replace("-le", "le"),
        )
        auto wide = xml.XMLParser(encoding=name)
        for i in range(len(raw)):
            wide.feed(raw[i:i + 1])
        assert wide.close().text == "é🌍"
    auto utf8 = xml.XMLParser(encoding="utf8")
    utf8.feed(b"\xef\xbb\xbf<?xml version='1.0' encoding='latin-1'?><r>\xc3\xa9</r>")
    assert utf8.close().text == "é"
    # A codec strips only its own byte order mark.
    auto latin_bom = xml.XMLParser(encoding="latin1")
    bool bom_text = False
    try:
        latin_bom.feed(b"\xef\xbb\xbf<r/>")
        latin_bom.close()
    except xml.ParseError:
        bom_text = True
    assert bom_text
    auto ascii = xml.XMLParser(encoding="us-ascii")
    bool not_ascii = False
    try:
        ascii.feed(b"<r>\xe9</r>")
    except xml.ParseError as error:
        not_ascii = error.code == 4
    assert not_ascii
    bool unknown = False
    try:
        xml.XMLParser(encoding="cp1252")
    except LookupError as error:
        unknown = str(error).contains("cp1252")
    assert unknown
    # Inputs never mix, and the rejection does not fail the parser.
    auto mixed = xml.XMLParser()
    mixed.feed(b"<r>")
    bool mixed_text = False
    try:
        mixed.feed_text("x")
    except ValueError as error:
        mixed_text = str(error).contains("mix")
    assert mixed_text
    mixed.feed(b"</r>")
    assert mixed.close().name == "r"
    auto mixed_bytes = xml.XMLPullParser()
    mixed_bytes.feed_text("<r>")
    bool mixed_raw = False
    try:
        mixed_bytes.feed(b"</r>")
    except ValueError:
        mixed_raw = True
    assert mixed_raw
    mixed_bytes.feed_text("</r>")
    assert mixed_bytes.close().name == "r"
    auto explicit = xml.XMLParser(encoding="latin-1")
    bool explicit_text = False
    try:
        explicit.feed_text("<r/>")
    except ValueError as error:
        explicit_text = str(error).contains("explicit encoding")
    assert explicit_text
    explicit.feed(b"<r/>")
    assert explicit.close().name == "r"

def xml_comment_upper(str text) -> XmlElement:
    return xml.Element("note").set_text(text.upper())

def xml_pi_record(str target, str text) -> XmlElement:
    return xml.Element("pi", {"target": target}).set_text(text)

def xml_factory_failure(str text) -> XmlElement:
    raise KeyError("factory:" + text)

def xml_namespace_payload(XmlElement element) -> XmlElement:
    auto pull = xml.XMLPullParser(events=["start-ns"])
    pull.feed(b"<r xmlns:p='urn:p'/>")
    return pull.read_events()[0][1]

def xml_tree_builder_factories():
    auto builder = xml.TreeBuilder(
        comment_factory=xml_comment_upper,
        pi_factory=xml_pi_record,
        insert_comments=True,
        insert_pis=True,
    )
    auto parser = xml.XMLParser(target=builder)
    parser.feed(b"<!--outside--><r>a<!--c-->b<?t d?>e</r><?outside?>")
    auto root = parser.close()
    assert root.text == "a" and len(root) == 2
    assert root.children[0].name == "note" and root.children[0].text == "C"
    assert root.children[0].tail == "b"
    assert root.children[1].name == "pi" and root.children[1].get("target").unwrap() == "t"
    assert root.children[1].text == "d" and root.children[1].tail == "e"
    # Factories run only for retained nodes.
    auto dropped = xml.TreeBuilder(comment_factory=xml_factory_failure)
    auto quiet = xml.XMLParser(target=dropped)
    quiet.feed(b"<r><!--x--></r>")
    assert len(quiet.close()) == 0
    auto failing = xml.XMLParser(
        target=xml.TreeBuilder(
            comment_factory=xml_factory_failure,
            insert_comments=True,
        ),
    )
    bool factory_error = False
    try:
        failing.feed(b"<r><!--boom--></r>")
    except KeyError as error:
        factory_error = str(error).contains("factory:boom")
    assert factory_error
    xml_assert_parser_terminal(failing)
    # A factory cannot insert a namespace event payload as markup.
    auto bad = xml.XMLParser(
        target=xml.TreeBuilder(element_factory=xml_namespace_payload),
    )
    bool rejected = False
    try:
        bad.feed(b"<r/>")
    except ValueError as error:
        rejected = str(error).contains("namespace")
    assert rejected

def xml_document_search():
    auto empty = xml.ElementTree()
    for operation in ["iter", "find", "findall", "findtext", "iterfind"]:
        bool no_root = False
        try:
            if operation == "iter":
                empty.iter()
            elif operation == "find":
                empty.find("a")
            elif operation == "findall":
                empty.findall("a")
            elif operation == "findtext":
                empty.findtext("a")
            else:
                empty.iterfind("a")
        except ValueError as error:
            no_root = str(error).contains("no root")
        assert no_root
    auto tree = xml.ElementTree(
        element=xml.fromstring(
            "<r xmlns:n='urn:n'><a>1</a><b><a>2</a><n:c>3</n:c></b></r>",
        ),
    )
    list[str] tags = []
    for node in tree.iter():
        tags.append(node.name)
    assert tags == ["r", "a", "b", "a", "n:c"]
    list[str] only_a = []
    for node in tree.iter("a"):
        only_a.append(node.text)
    assert only_a == ["1", "2"]
    assert tree.find("a").unwrap().text == "1"
    assert tree.find("missing").is_none()
    # A document-absolute path starts at the root, as in CPython.
    assert tree.find("/a").unwrap().text == "1"
    assert tree.findtext("/b/a").unwrap() == "2"
    list[str] all_a = []
    for node in tree.findall(".//a"):
        all_a.append(node.text)
    assert all_a == ["1", "2"]
    dict[str, str] ns = {"x": "urn:n"}
    assert tree.findtext("b/x:c", namespaces=ns).unwrap() == "3"
    assert tree.findtext("b/{urn:n}c").unwrap() == "3"
    assert tree.findtext("nothing", default="fallback").unwrap() == "fallback"
    assert tree.findtext("nothing").is_none()
    assert len(tree.findall("b/missing")) == 0
    # iterfind and iter are lazy: they see mutations made before they advance.
    auto lazy = tree.iterfind("b/a")
    tree.find("b").unwrap().append(xml.Element("a").set_text("late"))
    list[str] seen = []
    for node in lazy:
        seen.append(node.text)
    assert seen == ["2", "late"]
    # A failed replacement parse keeps searching the previous root.
    bool failed = False
    try:
        tree.parse(stream=io.BytesIO(b"<broken>"))
    except xml.ParseError:
        failed = True
    assert failed and tree.findtext("a").unwrap() == "1"
    tree.parse(stream=io.BytesIO(b"<new><a>fresh</a></new>"))
    assert tree.findtext("a").unwrap() == "fresh"
    assert tree.find("b").is_none()

def xml_tree_builder_direct():
    auto builder = xml.TreeBuilder(insert_comments=True, insert_pis=True)
    bool data_without_element = False
    try:
        builder.data("stray")
    except ValueError:
        data_without_element = True
    assert data_without_element
    bool end_without_element = False
    try:
        builder.end("stray")
    except ValueError:
        end_without_element = True
    assert end_without_element

    builder.start(xml.Element("root"))
    builder.data("before")
    builder.comment("note")
    builder.data("between")
    builder.pi("target", "value")
    builder.data("after")
    bool incomplete = False
    try:
        builder.close()
    except ValueError:
        incomplete = True
    assert incomplete
    builder.end("root")
    bool second_root = False
    try:
        builder.start(xml.Element("second"))
    except ValueError:
        second_root = True
    assert second_root
    auto root = builder.close()
    assert root.text == "before" and len(root) == 2
    assert root.children[0].text == "note" and root.children[0].tail == "between"
    assert root.children[1].name == "target" and root.children[1].text == "value"
    assert root.children[1].tail == "after"
    bool already_closed = False
    try:
        builder.start(xml.Element("closed"))
    except ValueError:
        already_closed = True
    assert already_closed
    bool repeated_close = False
    try:
        builder.close()
    except ValueError:
        repeated_close = True
    assert repeated_close

def xml_target_factory(XmlElement node) -> XmlElement:
    node.set_attr("factory", "yes")
    return node

def xml_parser_targets():
    auto target = XmlGoldenTarget(calls=[])
    auto parser = xml.XMLParser(target=target)
    parser.feed(b"<!--before--><r>ab")
    parser.feed(b"<![CDATA[cd]]><?go now?><c/>ef</r><!--after-->")
    assert parser.close().name == "result"
    assert target.calls == ["comment:before", "start:r", "data:ab", "data:cd", "pi:go:now", "start:c", "end:c", "data:ef", "end:r", "comment:after", "close"]
    bool closed = False
    try:
        parser.feed(b"")
    except ValueError:
        closed = True
    assert closed
    auto tree = xml.TreeBuilder(
        element_factory=xml_target_factory,
        insert_comments=True,
        insert_pis=True,
    )
    auto builder_parser = xml.XMLParser(target=tree)
    builder_parser.feed(
        b"<!--outside--><r>A<!--kept-->B<?go now?>C<c/>D</r><?outside?>",
    )
    auto root = builder_parser.close()
    assert len(root) == 3 and root.text == "A"
    assert root.children[0].text == "kept" and root.children[0].tail == "B"
    assert root.children[1].name == "go" and root.children[1].tail == "C"
    assert root.children[2].get("factory").unwrap() == "yes" and root.children[2].tail == "D"
    assert root.get("factory").unwrap() == "yes"
    auto regular = xml.XMLParser()
    regular.feed(b"<r>A<!--dropped-->B<?dropped?>C</r>")
    assert regular.close().text == "ABC"
    auto missing = xml.XMLParser()
    missing.feed(b"<a>")
    bool truncated = False
    try:
        missing.close()
    except xml.ParseError as error:
        truncated = error.code == 3
    assert truncated

def xml_document_wrapper():
    auto tree = xml.ElementTree()
    assert tree.getroot().is_none()
    auto output = io.BytesIO()
    bool empty = False
    try:
        tree.write(stream=output)
    except ValueError:
        empty = True
    assert empty
    auto dir = fs.mkdtemp()
    auto path = dir + "/tree.xml"
    try:
        auto root = xml.Element("{urn:document}r").set_text("café 🌍")
        tree = xml.ElementTree(element=root)
        assert tree.getroot().unwrap().text == "café 🌍"
        tree.write(
            path,
            "utf-16be",
            True,
            "urn:document",
            "xml",
            short_empty_elements=False,
        )
        auto readback = xml.ElementTree(element=xml.Element("replaced"), file=path)
        assert readback.getroot().unwrap().namespace == "urn:document"
        assert readback.getroot().unwrap().text == root.text
        tree.write(stream=output, encoding="utf-8", short_empty_elements=False)
        output.seek(0)
        assert tree.parse(stream=output).text == root.text
        output.seek(0)
        assert output.read_bytes(6) == b"<ns0:r"
        auto borrowed = io.BytesIO(b"skip<new/>")
        borrowed.seek(4)
        assert tree.parse(stream=borrowed).name == "new"
        assert borrowed.tell() == 10
        bool malformed = False
        try:
            tree.parse(stream=io.BytesIO(b"<broken>"))
        except xml.ParseError:
            malformed = True
        assert malformed and tree.getroot().unwrap().name == "new"
        bool missing = False
        try:
            tree.parse(source=path + ".missing")
        except FileNotFoundError:
            missing = True
        assert missing and tree.getroot().unwrap().name == "new"
        bool invalid = False
        try:
            tree.write(file=path, stream=output)
        except ValueError:
            invalid = True
        assert invalid
        assert xml.ElementTree(file=path).getroot().unwrap().namespace == "urn:document"
        with open(path, "rb") as readonly:
            bool unwritable = False
            try:
                tree.write(stream=readonly)
            except io.UnsupportedOperation:
                unwritable = True
            assert unwritable
    finally:
        os.remove(path)
        os.rmdir(dir)

def xml_canonical_output():
    # W3C C14N 2.0 examples 1–3 (PIs, comments, and document boundaries).
    auto w3c = "<?xml version='1.0'?>\n\n<?xml-stylesheet   href=\"doc.xsl\"\n   type=\"text/xsl\"   ?>\n\n<!DOCTYPE doc SYSTEM \"doc.dtd\">\n\n<doc>Hello, world!<!-- Comment 1 --></doc>\n\n<?pi-without-data     ?>\n<!-- Comment 2 -->\n\n<!-- Comment 3 -->"
    auto prolog = "<?xml-stylesheet href=\"doc.xsl\"\n   type=\"text/xsl\"   ?>\n"
    assert xml.canonicalize(xml_data=w3c) == prolog + "<doc>Hello, world!</doc>\n<?pi-without-data?>"
    assert xml.canonicalize(w3c, with_comments=True) == prolog + "<doc>Hello, world!<!-- Comment 1 --></doc>\n<?pi-without-data?>\n<!-- Comment 2 -->\n<!-- Comment 3 -->"
    # Namespace push-down and URI/local-name ordering as in W3C examples 7–8.
    auto a = "<d xmlns:x='urn:z' xmlns:y='urn:a'><x:e x:b='z' y:z='a' a='1' x:a='c' xmlns:unused='urn:unused'/></d>"
    auto b = "<d><x:e xmlns:y='urn:a' y:z='a' xmlns:x='urn:z' a='1' x:a='c' x:b='z'></x:e></d>"
    auto expected = "<d><x:e xmlns:x=\"urn:z\" xmlns:y=\"urn:a\" a=\"1\" y:z=\"a\" x:a=\"c\" x:b=\"z\"></x:e></d>"
    assert xml.canonicalize(a) == expected
    assert xml.canonicalize(b) == expected
    assert xml.dumps(xml.fromstring(a)).contains("xmlns:unused")
    # ElementTree differential cases for escapes, xml:space and prefix rewriting.
    assert xml.canonicalize("<r a='&gt;&#9;&#10;&#13;&quot;'>&gt;&amp;&#13;</r>") == "<r a=\">&#x9;&#xA;&#xD;&quot;\">&gt;&amp;&#xD;</r>"
    assert xml.canonicalize("<r xmlns='urn:u'><child xmlns=''/></r>") == "<r xmlns=\"urn:u\"><child xmlns=\"\"></child></r>"
    assert xml.canonicalize("<r> A <!-- drop --> B <k xml:space='preserve'> C <l xml:space='default'> D </l> E </k> F </r>", strip_text=True) == "<r>A  B<k xml:space=\"preserve\"> C <l xml:space=\"default\">D</l> E </k>F</r>"
    auto one = "<r xmlns:p='urn:ns'><p:c/></r>"
    auto two = "<r xmlns:q='urn:ns'><q:c/></r>"
    auto rewritten = "<n0:r xmlns:n0=\"\"><n1:c xmlns:n1=\"urn:ns\"></n1:c></n0:r>"
    assert xml.canonicalize(one, rewrite_prefixes=True) == rewritten
    assert xml.canonicalize(two, rewrite_prefixes=True) == rewritten
    # C14N emits the literal PI and comment data. XML-space trimming
    # preserves nonbreaking spaces.
    auto misc = "<a><?p a<b&c?><!--x<y&z--></a>"
    assert xml.canonicalize(misc, with_comments=True) == misc
    assert xml.canonicalize(misc) == "<a><?p a<b&c?></a>"
    auto nbsp_text = "<a>" + str(chr(160)) + "x" + str(chr(160)) + "</a>"
    assert xml.canonicalize(nbsp_text, strip_text=True) == nbsp_text
    auto buffer = io.StringIO()
    assert xml.canonicalize(stream=io.BytesIO(b"<r/>"), out=buffer) == "<r></r>"
    assert buffer.getvalue() == "<r></r>"
    bool invalid = False
    try:
        xml.canonicalize("<r>&missing;</r>")
    except xml.ParseError as error:
        invalid = error.code == 11
    assert invalid
    bool invalid_source = False
    try:
        xml.canonicalize("<r/>", from_file="ignored")
    except ValueError:
        invalid_source = True
    assert invalid_source

def xml_canonical_chunked():
    # The second start tag begins two bytes before the first 8192-byte
    # boundary, its attribute exceeds one chunk, and the tail spans another.
    auto head = "a" * 8184
    auto attr = "b" * 8200
    auto tail = "tail" * 3000
    auto partial = "<root>" + head + "<item val='" + attr + "'/>" + tail
    auto document = partial + "</root>"
    auto expected = "<root>" + head + "<item val=\"" + attr + "\"></item>" + tail + "</root>"
    auto reader = io.BytesIO(bytes(document))
    assert xml.canonicalize(stream=reader) == expected
    assert reader.tell() == len(document)
    auto writer = io.StringIO()
    bool truncated = False
    try:
        xml.canonicalize(stream=io.BytesIO(bytes(partial)), out=writer)
    except xml.ParseError as error:
        truncated = error.code == 3
    assert truncated and writer.getvalue() == ""

    auto dir = fs.mkdtemp()
    auto path = dir + "/canonical.xml"
    try:
        with open(path, "wb") as file:
            file.write_bytes(bytes(document))
        assert xml.canonicalize(from_file=path, out=writer) == expected
        assert writer.getvalue() == expected
        bool missing = False
        try:
            xml.canonicalize(from_file=path + ".missing")
        except FileNotFoundError:
            missing = True
        assert missing
    finally:
        os.remove(path)
        os.rmdir(dir)

def xml_stream_encodings():
    auto root = xml.Element("r").set_text("café 🌍")
    for alias in ["latin1", "ISO8859-1", "iso_8859_1", "l1", "us_ascii", "646"]:
        assert xml.fromstring(xml.tostring(root, encoding=alias, xml_declaration=True)).text == root.text
    for raw, code in [(b"<?xml version='1.0' encoding='cp1252'?><r/>", 18), (b"<?xml version='1.0' encoding='UTF-16'?><r/>", 19), (b"<?xml version='1.0' encoding='646'?><r/>", 30)]:
        bool whole = False
        try:
            xml.fromstring(raw)
        except xml.ParseError as error:
            whole = error.code == code
        assert whole
        auto rejected = xml.XMLPullParser()
        bool pull_error = False
        try:
            rejected.feed(raw)
        except xml.ParseError as error:
            pull_error = error.code == code
        assert pull_error
    for encoding in ["utf-16", "utf-16le", "utf-16be", "iso-8859-1", "us-ascii", "utf-8"]:
        auto raw = xml.tostring(root, encoding=encoding, xml_declaration=True)
        auto parser = xml.XMLPullParser()
        for index in range(len(raw)):
            parser.feed(raw[index:index + 1])
        assert parser.close().text == root.text
        assert parser.read_events()[0][1].text == root.text
    auto truncated = xml.XMLPullParser()
    truncated.feed(b"\xff\xfe<\0r\0>\0\x3c\xd8")
    bool short_scalar = False
    try:
        truncated.close()
    except xml.ParseError as error:
        short_scalar = error.code == 4 and error.position == (1, 3)
    assert short_scalar
    auto dir = fs.mkdtemp()
    auto path = dir + "/wide.xml"
    try:
        xml.write(root, path, encoding="utf-16be")
        auto reader = xml.iterparse(path)
        list[str] text = []
        for event, payload in reader:
            text.append(payload.text)
        assert text == [root.text]
        auto latin = b"<?xml version='1.0' encoding='latin1'?><r>caf\xe9</r>"
        with open(path, "wb") as file:
            file.write_bytes(latin)
        auto pull = xml.XMLPullParser()
        for i in range(len(latin)):
            pull.feed(latin[i:i + 1])
        assert pull.close().text == "café"
        assert xml.fromstring(latin).text == "café"
        text.clear()
        for event, payload in xml.iterparse(path):
            text.append(payload.text)
        assert text == ["café"]
    finally:
        os.remove(path)
        os.rmdir(dir)

def main():
    xml_stream_encodings()
    xml_canonical_output()
    xml_canonical_chunked()
    xml_document_wrapper()
    xml_parser_targets()
    xml_target_failures()
    xml_tree_builder_direct()
    xml_namespace_callbacks()
    xml_parser_text_and_encoding()
    xml_tree_builder_factories()
    xml_document_search()
    xml_extended_pull_events()
    xml_inherited_prefix_mutation()
    xml_review_errors()
    xml_review_output()
    xml_review_stream()
    xml_stream()
    xml_serialization()
    xml_mutation()
    xml_paths()
    xml_namespaces()
    xml_mixed()
    xml_depth()
    xml_encoding()
    xml_doctype()
    strict_xml()
    print("== case: xml_aws_shapes ==")
    c0_main()
    print("== case: xml_cursor_gc_survive ==")
    c1_main()
    print("== case: xml_parse ==")
    c2_main()
    print("== case: xml_roundtrip ==")
    c3_main()
