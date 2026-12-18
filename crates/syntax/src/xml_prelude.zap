# xml (I#351, D-0085) — Experimental core XML DOM for the AWS rest-xml / query
# protocols. `XmlElement`/`XmlAttr` are compiler-known reference structs (like
# `JsonValue`); the tree build + serialize walk live in these prelude functions,
# which drive the `xml._lex_*` C tokenizer and the `_esc_*`/`_join` C helpers, so
# the runtime never depends on the DOM layout (design/0033-xml.md).
struct XmlAttr:
    str name
    str value

struct XmlElement:
    str name
    str namespace
    str text
    list[XmlAttr] attrs
    list[XmlElement] children

    def find(self, str name) -> Optional[XmlElement]:
        for c in self.children:
            if c.name == name:
                return Optional.Some(c)
        return Optional.None

    def find_all(self, str name) -> list[XmlElement]:
        list[XmlElement] out = []
        for c in self.children:
            if c.name == name:
                out.append(c)
        return out

    def get_attr(self, str name) -> Optional[str]:
        for a in self.attrs:
            if a.name == name:
                return Optional.Some(a.value)
        return Optional.None

    def get_text(self) -> str:
        return self.text

    def local_name(self) -> str:
        auto i = self.name.find(":")
        if i < 0:
            return self.name
        return self.name[i + 1:]

    def set_text(self, str t) -> XmlElement:
        self.text = t
        return self

    def set_attr(self, str name, str value) -> XmlElement:
        for a in self.attrs:
            if a.name == name:
                a.value = value
                return self
        self.attrs.append(XmlAttr(name=name, value=value))
        return self

    def add_child(self, XmlElement c) -> XmlElement:
        self.children.append(c)
        return self

# xml.element(name): a fresh empty element — the builder entry point.
def __xml_element(str name) -> XmlElement:
    list[XmlAttr] a = []
    list[XmlElement] c = []
    return XmlElement(name=name, namespace="", text="", attrs=a, children=c)

# Resolve a qualified name against the active namespace bindings.
def __xml_resolve_ns(bytes c, str nm, str cdef, dict[str, str] cpre) -> str:
    auto i = nm.find(":")
    if i < 0:
        return cdef
    auto uri = cpre.get(nm[0:i])
    if uri.is_none():
        xml._lex_fail(c, "unbound namespace prefix")
    return uri.unwrap_or("")

def __xml_next(bytes c) -> int64:
    auto kind = xml._lex_next(c)
    if kind < 0:
        xml._lex_fail(c, "invalid XML")
    return kind

# Build the element whose opening name is the current token.
def __xml_build(bytes c, str pdef, dict[str, str] ppre) -> XmlElement:
    str nm = xml._lex_name(c)
    list[XmlAttr] at = []
    set[str] seen = set[str]()
    auto k = __xml_next(c)
    while k == 2:
        auto name = xml._lex_name(c)
        if name in seen:
            xml._lex_fail(c, "duplicate attribute")
        seen.add(name)
        at.append(XmlAttr(name=name, value=xml._lex_value(c)))
        k = __xml_next(c)
    str cdef = pdef
    dict[str, str] cpre = ppre.copy()
    for a in at:
        if a.name == "xmlns":
            cdef = a.value
        elif a.name.startswith("xmlns:"):
            cpre[a.name[6:]] = a.value
    str ns = __xml_resolve_ns(c, nm, cdef, cpre)
    for a in at:
        if not a.name.startswith("xmlns:"):
            __xml_resolve_ns(c, a.name, "", cpre)
    list[XmlElement] ch = []
    list[str] tx = []
    if k == 3:
        k = __xml_next(c)
        while k != 6:
            if k == 5 or k == 7 or k == 9:
                tx.append(xml._lex_value(c))
            elif k == 1:
                ch.append(__xml_build(c, cdef, cpre))
            else:
                xml._lex_fail(c, "expected element content or a closing tag")
            k = __xml_next(c)
        if xml._lex_name(c) != nm:
            xml._lex_fail(c, "mismatched closing tag")
    elif k != 4:
        xml._lex_fail(c, "expected the end of a start tag")
    return XmlElement(name=nm, namespace=ns, text=xml._join(tx), attrs=at, children=ch)

# Parse exactly one document element surrounded by optional XML whitespace
# and miscellaneous markup. The C cursor consumes comments and PIs.
def __xml_parse(str s, int64 raw) -> XmlElement:
    auto c = xml._lex_new(s, raw)
    dict[str, str] pre = {"xml": "http://www.w3.org/XML/1998/namespace"}
    auto k = __xml_next(c)
    while k == 9:
        k = __xml_next(c)
    if k == 8:
        k = __xml_next(c)
        while k == 9:
            k = __xml_next(c)
    if k != 1:
        xml._lex_fail(c, "expected a document element")
    auto root = __xml_build(c, "", pre)
    k = __xml_next(c)
    while k == 9:
        k = __xml_next(c)
    if k != 0:
        xml._lex_fail(c, "unexpected content after the document element")
    return root

# Serialize one element (and its subtree) into the fragment list.
def __xml_dump(XmlElement e, list[str] out):
    out.append("<")
    out.append(e.name)
    for a in e.attrs:
        out.append(" ")
        out.append(a.name)
        out.append("=")
        out.append(xml._esc_attr(a.value))
    auto has_text = e.text != ""
    if len(e.children) == 0 and not has_text:
        out.append("/>")
        return
    out.append(">")
    if has_text:
        out.append(xml._esc_text(e.text))
    for ch in e.children:
        __xml_dump(ch, out)
    out.append("</")
    out.append(e.name)
    out.append(">")

# xml.dumps(e): deterministic serialization of an element tree.
def __xml_dumps(XmlElement e) -> str:
    list[str] parts = []
    __xml_dump(e, parts)
    return xml._join(parts)

