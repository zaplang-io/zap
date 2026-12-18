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
    str _kind = "element"

    def find(self, str name, Optional[dict[str, str]] namespaces = None) -> Optional[XmlElement]:
        for hit in self.iterfind(name, namespaces):
            return Optional.Some(hit)
        return Optional.None

    def find_all(self, str name, Optional[dict[str, str]] namespaces = None) -> list[XmlElement]:
        list[XmlElement] result = []
        for hit in self.iterfind(name, namespaces):
            result.append(hit)
        return result

    def findall(self, str path, Optional[dict[str, str]] namespaces = None) -> list[XmlElement]:
        return self.find_all(path, namespaces)

    def findtext(self, str path, Optional[str] default = None, Optional[dict[str, str]] namespaces = None) -> Optional[str]:
        auto element = self.find(path, namespaces)
        if element.is_none():
            return default
        return Optional.Some(element.unwrap().text)

    def iterfind(self, str path, Optional[dict[str, str]] namespaces = None) -> XmlPathIterator:
        auto steps = __xml_path(path, namespaces)
        return XmlPathIterator(steps, [XmlPathWork(XmlPathNode(node=self), 0)], {})

    def iter(self, str tag = "*") -> XmlElementIterator:
        return XmlElementIterator([XmlWalkFrame(node=self)], __xml_path_name(tag, None, False))

    def itertext(self) -> XmlTextIterator:
        return XmlTextIterator([XmlWalkFrame(node=self)])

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

    def get(self, str key, Optional[str] default = None) -> Optional[str]:
        auto value = self.get_attr(key)
        if value.is_some():
            return value
        return default

    def set(self, str key, str value):
        self.set_attr(key, value)

    def keys(self) -> list[str]:
        list[str] names = []
        for attr in self.attrs:
            names.append(attr.name)
        return names

    def items(self) -> list[(str, str)]:
        list[(str, str)] entries = []
        for attr in self.attrs:
            entries.append((attr.name, attr.value))
        return entries

    def del_attr(self, str name):
        auto query = __xml_lookup_name(name, None, True)
        for i in range(len(self.attrs)):
            auto attr = self.attrs[i]
            if __xml_matches(attr.name, attr.namespace, query):
                self.attrs.pop(i)
                return
        raise KeyError(name)

    def __len__(self) -> int64:
        return len(self.children)

    def __getitem__(self, int64 index) -> XmlElement:
        return self.children[index]

    def __setitem__(self, int64 index, XmlElement child):
        self.children[index] = child

    def __delitem__(self, int64 index):
        self.children.pop(index)

    def __iter__(self) -> XmlChildIterator:
        return XmlChildIterator(children=self.children)

    def append(self, XmlElement child):
        self.children.append(child)

    def insert(self, int64 index, XmlElement child):
        self.children.insert(index, child)

    def extend(self, list[XmlElement] children):
        self.children.extend(children)

    def remove(self, XmlElement child):
        for index in range(len(self.children)):
            if self.children[index] is child:
                self.children.pop(index)
                return
        raise ValueError("XML element is not a child")

    def clear(self):
        self.attrs.clear()
        self.children.clear()
        self.text = ""
        self.tail = ""

    def makeelement(self, str name, Optional[dict[str, str]] attrib = None) -> XmlElement:
        return __xml_element(name, attrib)

    def copy(self) -> XmlElement:
        auto cloned = __xml_copy_fields(self)
        cloned.children = self.children.copy()
        return cloned

    def deepcopy(self) -> XmlElement:
        auto root = __xml_copy_fields(self)
        dict[int64, XmlElement] copies = {}
        copies[id(self)] = root
        list[XmlElement] pending = [self]
        while len(pending) > 0:
            auto source = pending.pop()
            auto target = copies[id(source)]
            for child in source.children:
                auto identity = id(child)
                if identity not in copies:
                    copies[identity] = __xml_copy_fields(child)
                    pending.append(child)
                target.children.append(copies[identity])
        return root

struct XmlChildIterator:
    list[XmlElement] children
    int64 index = 0

    def __iter__(self) -> XmlChildIterator:
        return self

    def __next__(self) -> (XmlElement, bool):
        if self.index >= len(self.children):
            return (__xml_raw_element(""), False)
        auto child = self.children[self.index]
        self.index += 1
        return (child, True)

def __xml_copy_fields(XmlElement source) -> XmlElement:
    list[XmlAttr] attrs = []
    for attr in source.attrs:
        attrs.append(XmlAttr(name=attr.name, value=attr.value, namespace=attr.namespace))
    return XmlElement(name=source.name, namespace=source.namespace, text=source.text, attrs=attrs, children=[], tail=source.tail, _resolved_namespace=source._resolved_namespace, _kind=source._kind)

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

def __xml_named_element(str name) -> XmlElement:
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

def __xml_element(str name, Optional[dict[str, str]] attrib = None) -> XmlElement:
    auto node = __xml_named_element(name)
    if attrib.is_some():
        for key, value in attrib.unwrap().items():
            node.set_attr(key, value)
    return node

def __xml_subelement(XmlElement parent, str name, Optional[dict[str, str]] attrib = None) -> XmlElement:
    auto child = __xml_element(name, attrib)
    parent.children.append(child)
    return child

def __xml_iselement(Any value) -> bool:
    return isinstance(value, XmlElement)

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

def __xml_put_open(XmlElement node, list[str] out, dict[str, str] inherited, bool short_empty, bool html) -> (bool, dict[str, str]):
    if node._kind == "comment":
        if node.text.contains("--") or node.text.endswith("-"):
            raise ValueError("invalid XML comment")
        out.append("<!--" + node.text + "-->")
        return (False, inherited)
    if node._kind == "pi":
        if not xml._valid_name(node.name) or node.name.lower() == "xml" or node.text.contains("?>"):
            raise ValueError("invalid XML processing instruction")
        auto target = node.name if node.text == "" else node.name + " " + node.text
        out.append("<?" + target + "?>")
        return (False, inherited)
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
    auto tag = node.name.lower()
    if node.namespace == "" and html and tag in {"area", "base", "basefont", "br", "col", "embed", "frame", "hr", "img", "input", "isindex", "link", "meta", "param", "source", "track", "wbr"}:
        out.append(">")
        return (False, bindings)
    if not html and short_empty and len(node.children) == 0 and node.text == "":
        out.append("/>")
        return (False, bindings)
    out.append(">")
    if node.text != "":
        if html and node.namespace == "" and (tag == "script" or tag == "style"):
            out.append(node.text)
        else:
            out.append(xml._esc_text(node.text))
    return (True, bindings)

def __xml_put_tail(XmlElement node, list[str] out):
    if node.tail != "":
        out.append(xml._esc_text(node.tail))

def __xml_dumps(XmlElement e, bool xml_declaration = False, bool short_empty_elements = True, str method = "xml") -> str:
    if method == "text":
        return __xml_all_text(e) + e.tail
    if method != "xml" and method != "html":
        raise ValueError("unknown XML serialization method " + method)
    auto html = method == "html"
    list[str] parts = []
    if xml_declaration and not html:
        parts.append("<?xml version='1.0' encoding='utf-8'?>\n")
    list[XmlDumpFrame] frames = []
    dict[str, str] base = {"xml": "http://www.w3.org/XML/1998/namespace"}
    auto open, bindings = __xml_put_open(e, parts, base, short_empty_elements, html)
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
            auto more, scope = __xml_put_open(child, parts, frame.bindings, short_empty_elements, html)
            if more:
                frames.append(XmlDumpFrame(node=child, bindings=scope))
            else:
                __xml_put_tail(child, parts)
    return xml._join(parts)

struct XmlWalkFrame:
    XmlElement node
    int64 next_child = 0
    bool entered = False

struct XmlElementIterator:
    list[XmlWalkFrame] _frames
    str _query

    def __iter__(self) -> XmlElementIterator:
        return self

    def __next__(self) -> (XmlElement, bool):
        while len(self._frames) > 0:
            auto frame = self._frames[-1]
            if not frame.entered:
                frame.entered = True
                if __xml_matches(frame.node.name, frame.node.namespace, self._query):
                    return (frame.node, True)
            elif frame.next_child == len(frame.node.children):
                self._frames.pop()
            else:
                if len(self._frames) >= 256:
                    raise ValueError("XML exceeds the maximum depth of 256 elements or contains a cycle")
                auto child = frame.node.children[frame.next_child]
                frame.next_child += 1
                self._frames.append(XmlWalkFrame(node=child))
        return (__xml_raw_element(""), False)

struct XmlTextIterator:
    list[XmlWalkFrame] _frames

    def __iter__(self) -> XmlTextIterator:
        return self

    def __next__(self) -> (str, bool):
        while len(self._frames) > 0:
            auto frame = self._frames[-1]
            if not frame.entered:
                frame.entered = True
                if frame.node._kind == "element" and frame.node.text != "":
                    return (frame.node.text, True)
            elif frame.next_child == len(frame.node.children):
                self._frames.pop()
                if len(self._frames) > 0 and frame.node.tail != "":
                    return (frame.node.tail, True)
            else:
                if len(self._frames) >= 256:
                    raise ValueError("XML exceeds the maximum depth of 256 elements or contains a cycle")
                auto child = frame.node.children[frame.next_child]
                frame.next_child += 1
                self._frames.append(XmlWalkFrame(node=child))
        return ("", False)

def __xml_all_text(XmlElement node) -> str:
    list[str] parts = []
    for piece in node.itertext():
        parts.append(piece)
    return xml._join(parts)

struct XmlPredicate:
    str axis
    str name
    str op = ""
    str value = ""
    int64 position = 0

struct XmlPathStep:
    str axis
    str query
    list[XmlPredicate] predicates

def __xml_path_name(str name, Optional[dict[str, str]] namespaces, bool attribute) -> str:
    auto query = __xml_lookup_name(name, namespaces, attribute)
    auto local = query
    if query.startswith("{"):
        local = query[query.find("}") + 1:]
    if local == "*":
        return query
    if not xml._valid_name(local):
        raise ValueError("invalid XML path name " + name)
    return query

def __xml_predicate(str expression, Optional[dict[str, str]] namespaces) -> XmlPredicate:
    auto expr = expression.strip()
    if expr == "last()":
        return XmlPredicate(axis="position", name="", position=-1)
    if expr.startswith("last()-"):
        auto offset = expr[7:].strip()
        if not offset.isdigit():
            raise ValueError("invalid last() offset in XML path")
        auto distance = int64(offset)
        if distance == 9223372036854775807:
            raise ValueError("last() offset is too large")
        return XmlPredicate(axis="position", name="", position=-1 - distance)
    if expr.isdigit():
        auto position = int64(expr)
        if position < 1:
            raise ValueError("XML path positions start at 1")
        return XmlPredicate(axis="position", name="", position=position)
    int64 eq = 0
    bool in_uri = False
    while eq < len(expr):
        auto ch = expr[eq]
        if ch == "{":
            in_uri = True
        elif ch == "}":
            in_uri = False
        elif ch == "=" and not in_uri:
            break
        eq += 1
    auto name = expr[:eq].strip()
    auto op = ""
    auto value = ""
    if eq < len(expr):
        op = "="
        if name.endswith("!"):
            op = "!="
            name = name[:-1].strip()
        auto literal = expr[eq + 1:].strip()
        if len(literal) < 2:
            raise ValueError("XML path comparison requires a quoted string")
        auto quote = literal[0]
        if (quote != "'" and quote != "\"") or literal[-1] != quote or literal[1:-1].contains(quote):
            raise ValueError("invalid XML path string literal")
        value = literal[1:-1]
    if name == "." and op != "":
        return XmlPredicate(axis="text", name="", op=op, value=value)
    if name.startswith("@"):
        return XmlPredicate(axis="attr", name=__xml_path_name(name[1:], namespaces, True), op=op, value=value)
    return XmlPredicate(axis="child", name=__xml_path_name(name, namespaces, False), op=op, value=value)

def __xml_path(str path, Optional[dict[str, str]] namespaces) -> list[XmlPathStep]:
    if path == "" or path.startswith("/"):
        raise ValueError("XML path must be nonempty and relative")
    list[XmlPathStep] result = []
    int64 i = 0
    auto axis = "child"
    while i < len(path):
        auto start = i
        bool uri = False
        while i < len(path):
            auto ch = path[i]
            if ch == "{":
                uri = True
            elif ch == "}":
                uri = False
            elif not uri and (ch == "/" or ch == "["):
                break
            i += 1
        auto name = path[start:i]
        auto direction = axis
        if name == "." or name == "..":
            if axis == "descendant":
                raise ValueError("XML descendant step requires a name")
            direction = "self" if name == "." else "parent"
        else:
            name = __xml_path_name(name, namespaces, False)
        list[XmlPredicate] predicates = []
        while i < len(path) and path[i] == "[":
            if direction == "self" or direction == "parent":
                raise ValueError("XML predicates require a name step")
            i += 1
            start = i
            auto quote = ""
            uri = False
            while i < len(path):
                auto ch = path[i]
                if quote != "":
                    if ch == quote:
                        quote = ""
                elif ch == "{":
                    uri = True
                elif ch == "}":
                    uri = False
                elif not uri:
                    if ch == "'" or ch == "\"":
                        quote = ch
                    elif ch == "]":
                        break
                    elif ch == "[":
                        raise ValueError("nested XML path predicate")
                i += 1
            if i == len(path):
                raise ValueError("unclosed XML path predicate")
            predicates.append(__xml_predicate(path[start:i], namespaces))
            i += 1
        result.append(XmlPathStep(direction, name, predicates))
        if i < len(path):
            if path[i] != "/":
                raise ValueError("expected '/' in XML path")
            i += 1
            axis = "child"
            if i < len(path) and path[i] == "/":
                axis = "descendant"
                i += 1
            if i == len(path):
                result.append(XmlPathStep(axis, "*", []))
    return result

struct XmlPathNode:
    XmlElement node
    Optional[XmlPathNode] parent = None
    int64 slot = 0
    int64 depth = 1

    def child(self, int64 slot) -> XmlPathNode:
        if self.depth >= 256:
            raise ValueError("XML exceeds the maximum depth of 256 elements or contains a cycle")
        return XmlPathNode(self.node.children[slot], self, slot, self.depth + 1)

def __xml_path_compare(str actual, XmlPredicate predicate) -> bool:
    if predicate.op == "":
        return True
    if predicate.op == "=":
        return actual == predicate.value
    return actual != predicate.value

def __xml_path_accept(XmlPathNode hit, XmlPredicate predicate) -> bool:
    auto node = hit.node
    if predicate.axis == "attr":
        for attr in node.attrs:
            if __xml_matches(attr.name, attr.namespace, predicate.name) and __xml_path_compare(attr.value, predicate):
                return True
        return False
    if predicate.axis == "text":
        return __xml_path_compare(__xml_all_text(node), predicate)
    if predicate.axis == "child":
        for child in node.children:
            if __xml_matches(child.name, child.namespace, predicate.name):
                if predicate.op == "" or __xml_path_compare(__xml_all_text(child), predicate):
                    return True
        return False
    if hit.parent.is_none():
        return False
    auto siblings = hit.parent.unwrap().node.children
    int64 count = 0
    int64 position = 0
    for i in range(len(siblings)):
        auto sibling = siblings[i]
        if sibling.namespace == node.namespace and sibling.local_name() == node.local_name():
            count += 1
            if i == hit.slot:
                position = count
    auto wanted = predicate.position
    if wanted < 0:
        wanted = count + wanted + 1
    return position == wanted

def __xml_path_matches(XmlPathNode hit, XmlPathStep step) -> bool:
    if not __xml_matches(hit.node.name, hit.node.namespace, step.query):
        return False
    for predicate in step.predicates:
        if not __xml_path_accept(hit, predicate):
            return False
    return True

# The stack holds pending axis inputs. Each resume advances only as far as the
# next hit. Parent steps deduplicate by identity, as in ElementPath.
struct XmlPathWork:
    XmlPathNode hit
    int64 step
    int64 next_child = 0
    bool entered = False
    bool descending = False

struct XmlPathIterator:
    list[XmlPathStep] _steps
    list[XmlPathWork] _work
    dict[int64, set[int64]] _parents

    def __iter__(self) -> XmlPathIterator:
        return self

    def __next__(self) -> (XmlElement, bool):
        while len(self._work) > 0:
            auto work = self._work[-1]
            if work.step == len(self._steps):
                self._work.pop()
                return (work.hit.node, True)
            auto step = self._steps[work.step]
            if step.axis == "self" or step.axis == "parent":
                self._work.pop()
                if step.axis == "self":
                    self._work.append(XmlPathWork(work.hit, work.step + 1))
                elif work.hit.parent.is_some():
                    auto parent = work.hit.parent.unwrap()
                    if work.step not in self._parents:
                        self._parents[work.step] = set[int64]()
                    auto seen = self._parents[work.step]
                    auto identity = id(parent.node)
                    if identity not in seen:
                        seen.add(identity)
                        self._work.append(XmlPathWork(parent, work.step + 1))
            elif not work.entered:
                work.entered = True
                if work.descending and __xml_path_matches(work.hit, step):
                    self._work.append(XmlPathWork(work.hit, work.step + 1))
            elif work.next_child == len(work.hit.node.children):
                self._work.pop()
            else:
                auto child = work.hit.child(work.next_child)
                work.next_child += 1
                if step.axis == "descendant":
                    self._work.append(XmlPathWork(hit=child, step=work.step, descending=True))
                elif __xml_path_matches(child, step):
                    self._work.append(XmlPathWork(child, work.step + 1))
        return (__xml_raw_element(""), False)

def __xml_escape(str data, Optional[dict[str, str]] entities = None) -> str:
    auto escaped = data.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    if entities.is_some():
        for key, value in entities.unwrap().items():
            escaped = escaped.replace(key, value)
    return escaped

def __xml_unescape(str data, Optional[dict[str, str]] entities = None) -> str:
    auto text = data.replace("&lt;", "<").replace("&gt;", ">")
    if entities.is_some():
        for key, value in entities.unwrap().items():
            text = text.replace(key, value)
    return text.replace("&amp;", "&")

def __xml_quoteattr(str data, Optional[dict[str, str]] entities = None) -> str:
    auto text = __xml_escape(data, entities).replace("\n", "&#10;").replace("\t", "&#9;").replace("\r", "&#13;")
    if not text.contains("\""):
        return "\"" + text + "\""
    if not text.contains("'"):
        return "'" + text + "'"
    return "\"" + text.replace("\"", "&quot;") + "\""

def __xml_comment(str text = "") -> XmlElement:
    if text.contains("--") or text.endswith("-"):
        raise ValueError("invalid XML comment")
    auto node = __xml_raw_element("")
    node._kind = "comment"
    node.text = text
    return node

def __xml_pi(str target, str text = "") -> XmlElement:
    if not xml._valid_name(target) or target.lower() == "xml" or text.contains("?>"):
        raise ValueError("invalid XML processing instruction")
    auto node = __xml_raw_element(target)
    node._kind = "pi"
    node.text = text
    return node

def __xml_indent(XmlElement tree, str space = "  ", int64 level = 0):
    if level < 0:
        raise ValueError("XML indentation level must be nonnegative")
    list[XmlWalkFrame] frames = [XmlWalkFrame(node=tree)]
    while len(frames) > 0:
        auto frame = frames[-1]
        auto node = frame.node
        if not frame.entered:
            frame.entered = True
            if len(node.children) > 0:
                auto depth = level + len(frames) - 1
                auto child_indent = "\n" + space * (depth + 1)
                if node.text.strip() == "":
                    node.text = child_indent
                for i in range(len(node.children)):
                    auto child = node.children[i]
                    if child.tail.strip() == "":
                        child.tail = "\n" + space * depth if i == len(node.children) - 1 else child_indent
        elif frame.next_child == len(node.children):
            frames.pop()
        else:
            if len(frames) >= 256:
                raise ValueError("XML exceeds the maximum depth of 256 elements or contains a cycle")
            auto child = node.children[frame.next_child]
            frame.next_child += 1
            frames.append(XmlWalkFrame(node=child))

def __xml_serialization_encoding(str encoding) -> str:
    auto name = encoding.lower()
    if name == "utf8" or name == "utf-8":
        return "utf-8"
    if name == "ascii" or name == "us-ascii":
        return "us-ascii"
    if name == "latin1" or name == "latin-1" or name == "iso-8859-1":
        return "iso-8859-1"
    if name == "utf-16" or name == "utf-16le" or name == "utf-16be":
        return name
    raise ValueError("unsupported XML encoding " + encoding)

def __xml_encoded(str text, str encoding) -> bytes:
    if encoding == "utf-8":
        return text.encode()
    list[int64] data = []
    if encoding.startswith("utf-16"):
        if encoding == "utf-16":
            data.append(255)
            data.append(254)
        for char_text in text:
            auto cp = ord(char_text)
            if cp >= 65536:
                auto pair = cp - 65536
                __xml_utf16_word(data, 55296 + (pair >> 10), encoding == "utf-16be")
                cp = 56320 + (pair & 1023)
            __xml_utf16_word(data, cp, encoding == "utf-16be")
    else:
        auto limit = 127 if encoding == "us-ascii" else 255
        for char_text in text:
            auto cp = ord(char_text)
            if cp <= limit:
                data.append(cp)
            else:
                for digit in "&#" + str(cp) + ";":
                    data.append(ord(digit))
    return bytes(data)

def __xml_utf16_word(list[int64] data, int64 word, bool big_endian):
    auto low = word & 255
    auto high = word >> 8
    data.append(high if big_endian else low)
    data.append(low if big_endian else high)

def __xml_tostring(XmlElement element, str encoding = "us-ascii", str method = "xml", Optional[bool] xml_declaration = None, bool short_empty_elements = True) -> bytes:
    auto codec = __xml_serialization_encoding(encoding)
    auto declaration = xml_declaration.unwrap_or(codec != "us-ascii" and codec != "utf-8")
    auto content = __xml_dumps(element, False, short_empty_elements, method)
    if declaration and method == "xml":
        content = "<?xml version='1.0' encoding='" + codec + "'?>\n" + content
    return __xml_encoded(content, codec)

def __xml_tostringlist(XmlElement element, str encoding = "us-ascii", str method = "xml", Optional[bool] xml_declaration = None, bool short_empty_elements = True) -> list[bytes]:
    return [__xml_tostring(element, encoding, method, xml_declaration, short_empty_elements)]

def __xml_dump_stdout(XmlElement element):
    print(__xml_dumps(element))
