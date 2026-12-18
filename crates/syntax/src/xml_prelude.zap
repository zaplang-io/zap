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
    str tail = ""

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

    def set_tail(self, str text) -> XmlElement:
        self.tail = text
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
        for attr in self.node.attrs:
            if attr.name == "xmlns":
                self.default_namespace = attr.value
            elif attr.name.startswith("xmlns:"):
                if not copied:
                    self.prefixes = self.prefixes.copy()
                    copied = True
                self.prefixes[attr.name[6:]] = attr.value
        self.node.namespace = __xml_resolve_ns(cursor, self.node.name, self.default_namespace, self.prefixes)
        for attr in self.node.attrs:
            if not attr.name.startswith("xmlns:"):
                __xml_resolve_ns(cursor, attr.name, "", self.prefixes)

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
                auto node = __xml_element(xml._lex_name(c))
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
            auto child = __xml_element(xml._lex_name(c))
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
    int64 next_child = 0

def __xml_put_open(XmlElement node, list[str] out) -> bool:
    out.append("<")
    out.append(node.name)
    for attr in node.attrs:
        out.append(" ")
        out.append(attr.name)
        out.append("=")
        out.append(xml._esc_attr(attr.value))
    if len(node.children) == 0 and node.text == "":
        out.append("/>")
        return False
    out.append(">")
    if node.text != "":
        out.append(xml._esc_text(node.text))
    return True

def __xml_put_tail(XmlElement node, list[str] out):
    if node.tail != "":
        out.append(xml._esc_text(node.tail))

def __xml_dumps(XmlElement e) -> str:
    list[str] parts = []
    list[XmlDumpFrame] frames = []
    if __xml_put_open(e, parts):
        frames.append(XmlDumpFrame(node=e))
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
            if __xml_put_open(child, parts):
                frames.append(XmlDumpFrame(node=child))
            else:
                __xml_put_tail(child, parts)
    return xml._join(parts)
