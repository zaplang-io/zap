# xml (I#351, D-0085) — Experimental core XML DOM for the AWS rest-xml / query
# protocols. `XmlElement`/`XmlAttr` are compiler-known reference structs (like
# `JsonValue`); the tree build + serialize walk live in these prelude functions,
# which drive the `xml._lex_*` C tokenizer and the `_esc_*`/`_join` C helpers, so
# the runtime never depends on the DOM layout (design/0033-xml.md).
struct XmlAttr:
    str name
    str value
    str namespace = ""

struct XmlElement:
    str name
    str namespace
    str text
    list[XmlAttr] attrs
    list[XmlElement] children
    str tail = ""
    bool _resolved_namespace = False

    def find(self, str name, Optional[dict[str, str]] namespaces = None) -> Optional[XmlElement]:
        auto query = __xml_lookup_name(name, namespaces, False)
        for child in self.children:
            if __xml_matches(child.name, child.namespace, query):
                return Optional.Some(child)
        return Optional.None

    def find_all(self, str name, Optional[dict[str, str]] namespaces = None) -> list[XmlElement]:
        auto query = __xml_lookup_name(name, namespaces, False)
        list[XmlElement] out = []
        for child in self.children:
            if __xml_matches(child.name, child.namespace, query):
                out.append(child)
        return out

    def get_attr(self, str name, Optional[dict[str, str]] namespaces = None) -> Optional[str]:
        auto query = __xml_lookup_name(name, namespaces, True)
        for attr in self.attrs:
            if __xml_matches(attr.name, attr.namespace, query):
                return Optional.Some(attr.value)
        return Optional.None

    def get_text(self) -> str:
        return self.text

    def local_name(self) -> str:
        return __xml_local(self.name)

    def set_text(self, str t) -> XmlElement:
        self.text = t
        return self

    def set_tail(self, str text) -> XmlElement:
        self.tail = text
        return self

    def set_attr(self, str name, str value) -> XmlElement:
        auto raw, uri = __xml_bind_attribute(self, name)
        if raw == "xmlns" or raw.startswith("xmlns:"):
            uri = "http://www.w3.org/2000/xmlns/"
        if raw == "xmlns" and not self.name.contains(":"):
            self.namespace = value
            self._resolved_namespace = True
        elif raw.startswith("xmlns:"):
            auto prefix = raw[6:] + ":"
            if self.name.startswith(prefix):
                self.namespace = value
                self._resolved_namespace = True
            for attr in self.attrs:
                if attr.name.startswith(prefix):
                    attr.namespace = value
        elif uri == "" and raw.contains(":"):
            auto colon = raw.find(":")
            auto prefix = raw[:colon]
            if prefix == "xml":
                uri = "http://www.w3.org/XML/1998/namespace"
            else:
                uri = self.get_attr("xmlns:" + prefix).unwrap_or("")
        for attr in self.attrs:
            if attr.name == raw:
                attr.value = value
                attr.namespace = uri
                return self
        self.attrs.append(XmlAttr(name=raw, value=value, namespace=uri))
        return self

    def add_child(self, XmlElement c) -> XmlElement:
        self.children.append(c)
        return self

def __xml_local(str name) -> str:
    auto colon = name.find(":")
    if colon < 0:
        return name
    return name[colon + 1:]

def __xml_lookup_name(str query, Optional[dict[str, str]] namespaces, bool attribute) -> str:
    if query.startswith("{"):
        auto end = query.find("}")
        if end < 1 or end == len(query) - 1:
            raise ValueError("invalid XML expanded name")
        return query
    if namespaces.is_some():
        auto bindings = namespaces.unwrap()
        auto colon = query.find(":")
        if colon >= 0:
            auto prefix = query[:colon]
            if prefix not in bindings:
                raise ValueError("unbound query namespace prefix " + prefix)
            return "{" + bindings[prefix] + "}" + query[colon + 1:]
        if not attribute and "" in bindings and query != "*":
            return "{" + bindings[""] + "}" + query
    return query

def __xml_matches(str raw, str uri, str query) -> bool:
    if query.startswith("{"):
        auto end = query.find("}")
        auto ns = query[1:end]
        auto local = query[end + 1:]
        return (ns == "*" or ns == uri) and (local == "*" or local == __xml_local(raw))
    return query == "*" or raw == query

# Clark notation creates a local binding, so the element can be moved and
# serialized independently of any global prefix registry.
def __xml_bind_attribute(XmlElement node, str name) -> (str, str):
    if not name.startswith("{"):
        return (name, "")
    auto end = name.find("}")
    if end < 1 or end == len(name) - 1:
        raise ValueError("invalid XML expanded attribute name")
    auto uri = name[1:end]
    auto local = name[end + 1:]
    if uri == "":
        return (local, "")
    if uri == "http://www.w3.org/XML/1998/namespace":
        return ("xml:" + local, uri)
    if uri == "http://www.w3.org/2000/xmlns/":
        raise ValueError("use an xmlns declaration for the XMLNS namespace")
    for attr in node.attrs:
        if attr.name.startswith("xmlns:") and attr.value == uri:
            return (attr.name[6:] + ":" + local, uri)
    int64 i = 0
    while node.get_attr("xmlns:ns" + str(i)).is_some():
        i += 1
    auto prefix = "ns" + str(i)
    node.set_attr("xmlns:" + prefix, uri)
    return (prefix + ":" + local, uri)

def __xml_raw_element(str name) -> XmlElement:
    return XmlElement(name=name, namespace="", text="", attrs=[], children=[])

def __xml_element(str name) -> XmlElement:
    if not name.startswith("{"):
        return __xml_raw_element(name)
    auto end = name.find("}")
    if end < 1 or end == len(name) - 1:
        raise ValueError("invalid XML expanded element name")
    auto uri = name[1:end]
    auto local = name[end + 1:]
    if uri == "":
        return __xml_raw_element(local).set_attr("xmlns", "")
    if uri == "http://www.w3.org/2000/xmlns/":
        raise ValueError("XMLNS cannot be an element namespace")
    if uri == "http://www.w3.org/XML/1998/namespace":
        auto node = __xml_raw_element("xml:" + local)
        node.namespace = uri
        node._resolved_namespace = True
        return node
    return __xml_raw_element("ns0:" + local).set_attr("xmlns:ns0", uri)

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

struct XmlBuildFrame:
    XmlElement node
    dict[str, str] prefixes
    str default_namespace
    set[str] seen
    list[str] text

    def finish_text(self):
        if len(self.text) == 0:
            return
        auto text = xml._join(self.text)
        if len(self.node.children) == 0:
            self.node.text = text
        else:
            self.node.children[-1].tail = text
        self.text.clear()

    def bind(self, bytes cursor):
        bool copied = False
        auto xml_uri = "http://www.w3.org/XML/1998/namespace"
        auto xmlns_uri = "http://www.w3.org/2000/xmlns/"
        for attr in self.node.attrs:
            if attr.name == "xmlns":
                if attr.value == xml_uri or attr.value == xmlns_uri:
                    xml._lex_fail(cursor, "invalid default XML namespace")
                self.default_namespace = attr.value
                attr.namespace = xmlns_uri
            elif attr.name.startswith("xmlns:"):
                auto prefix = attr.name[6:]
                if prefix == "xmlns" or attr.value == "" or attr.value == xmlns_uri or (prefix == "xml") != (attr.value == xml_uri):
                    xml._lex_fail(cursor, "invalid reserved XML namespace binding")
                attr.namespace = xmlns_uri
                if not copied:
                    self.prefixes = self.prefixes.copy()
                    copied = True
                self.prefixes[prefix] = attr.value
        self.node._resolved_namespace = True
        self.node.namespace = __xml_resolve_ns(cursor, self.node.name, self.default_namespace, self.prefixes)
        set[str] expanded = set[str]()
        for attr in self.node.attrs:
            if attr.namespace != xmlns_uri:
                attr.namespace = __xml_resolve_ns(cursor, attr.name, "", self.prefixes)
                auto key = "{" + attr.namespace + "}" + __xml_local(attr.name)
                if key in expanded:
                    xml._lex_fail(cursor, "duplicate expanded attribute name")
                expanded.add(key)

struct XmlBuildState:
    list[XmlBuildFrame] frames
    Optional[XmlElement] root = None
    bool has_doctype = False

    def accept(self, bytes c, int64 kind):
        auto count = len(self.frames)
        if count == 0:
            if kind == 9:
                return
            if kind == 8 and not self.has_doctype and self.root.is_none():
                self.has_doctype = True
                return
            if kind == 1 and self.root.is_none():
                auto node = __xml_raw_element(xml._lex_name(c))
                dict[str, str] prefixes = {"xml": "http://www.w3.org/XML/1998/namespace"}
                self.frames.append(XmlBuildFrame(node, prefixes, "", set[str](), []))
                self.root = Optional.Some(node)
                return
            if kind == 0 and self.root.is_some():
                return
            xml._lex_fail(c, "expected exactly one document element")
            return

        auto frame = self.frames[count - 1]
        if kind == 2:
            auto name = xml._lex_name(c)
            if name in frame.seen:
                xml._lex_fail(c, "duplicate attribute")
            frame.seen.add(name)
            frame.node.attrs.append(XmlAttr(name=name, value=xml._lex_value(c)))
        elif kind == 3 or kind == 4:
            frame.bind(c)
            if kind == 4:
                self.frames.pop()
        elif kind == 1:
            if count >= 256:
                xml._lex_fail(c, "XML exceeds the maximum depth of 256 elements")
            frame.finish_text()
            auto child = __xml_raw_element(xml._lex_name(c))
            frame.node.children.append(child)
            self.frames.append(XmlBuildFrame(child, frame.prefixes, frame.default_namespace, set[str](), []))
        elif kind == 5 or kind == 7 or kind == 9:
            frame.text.append(xml._lex_value(c))
        elif kind == 6:
            if xml._lex_name(c) != frame.node.name:
                xml._lex_fail(c, "mismatched closing tag")
            frame.finish_text()
            self.frames.pop()
        else:
            xml._lex_fail(c, "expected element content or a closing tag")

def __xml_parse(str s, int64 raw) -> XmlElement:
    auto cursor = xml._lex_new(s, raw)
    auto state = XmlBuildState(frames=[])
    auto kind = __xml_next(cursor)
    while kind != 0:
        state.accept(cursor, kind)
        kind = __xml_next(cursor)
    state.accept(cursor, kind)
    return state.root.unwrap()

struct XmlDumpFrame:
    XmlElement node
    dict[str, str] bindings
    int64 next_child = 0

def __xml_put_attr(str name, str value, list[str] out):
    out.append(" ")
    out.append(name)
    out.append("=")
    out.append(xml._esc_attr(value))

def __xml_put_open(XmlElement node, list[str] out, dict[str, str] inherited) -> (bool, dict[str, str]):
    out.append("<")
    out.append(node.name)
    auto bindings = inherited
    bool copied = False
    for attr in node.attrs:
        if attr.name == "xmlns" or attr.name.startswith("xmlns:"):
            if not copied:
                bindings = inherited.copy()
                copied = True
            auto prefix = "" if attr.name == "xmlns" else attr.name[6:]
            bindings[prefix] = attr.value
        __xml_put_attr(attr.name, attr.value, out)
    if node._resolved_namespace:
        auto colon = node.name.find(":")
        auto prefix = "" if colon < 0 else node.name[:colon]
        if bindings.get(prefix).unwrap_or("") != node.namespace:
            if not copied:
                bindings = inherited.copy()
                copied = True
            auto declaration = "xmlns" if prefix == "" else "xmlns:" + prefix
            __xml_put_attr(declaration, node.namespace, out)
            bindings[prefix] = node.namespace
    for attr in node.attrs:
        if attr.namespace != "" and attr.namespace != "http://www.w3.org/2000/xmlns/":
            auto colon = attr.name.find(":")
            auto prefix = attr.name[:colon]
            if bindings.get(prefix).unwrap_or("") != attr.namespace:
                if not copied:
                    bindings = inherited.copy()
                    copied = True
                __xml_put_attr("xmlns:" + prefix, attr.namespace, out)
                bindings[prefix] = attr.namespace
    if len(node.children) == 0 and node.text == "":
        out.append("/>")
        return (False, bindings)
    out.append(">")
    if node.text != "":
        out.append(xml._esc_text(node.text))
    return (True, bindings)

def __xml_put_tail(XmlElement node, list[str] out):
    if node.tail != "":
        out.append(xml._esc_text(node.tail))

def __xml_dumps(XmlElement e) -> str:
    list[str] parts = []
    list[XmlDumpFrame] frames = []
    dict[str, str] base = {"xml": "http://www.w3.org/XML/1998/namespace"}
    auto open, bindings = __xml_put_open(e, parts, base)
    if open:
        frames.append(XmlDumpFrame(node=e, bindings=bindings))
    else:
        __xml_put_tail(e, parts)
    while len(frames) > 0:
        auto frame = frames[-1]
        if frame.next_child == len(frame.node.children):
            parts.append("</")
            parts.append(frame.node.name)
            parts.append(">")
            __xml_put_tail(frame.node, parts)
            frames.pop()
        else:
            if len(frames) >= 256:
                raise ValueError("XML exceeds the maximum depth of 256 elements or contains a cycle")
            auto child = frame.node.children[frame.next_child]
            frame.next_child += 1
            auto more, scope = __xml_put_open(child, parts, frame.bindings)
            if more:
                frames.append(XmlDumpFrame(node=child, bindings=scope))
            else:
                __xml_put_tail(child, parts)
    return xml._join(parts)
