# xml (I#351, D-0085) — Experimental core XML DOM for the AWS rest-xml / query
# protocols. `XmlElement`/`XmlAttr` are compiler-known reference structs (like
# `JsonValue`); the tree build + serialize walk live in these prelude functions,
# which drive the `xml._lex_*` C tokenizer and the `_esc_*`/`_join` C helpers, so
# the runtime never depends on the DOM layout (design/0033-xml.md).
struct XmlAttr:
    str name
    str value
    str namespace = ""

struct XmlNamespaceBinding:
    str prefix
    str uri

struct XmlElement:
    str name
    str namespace
    str text
    list[XmlAttr] attrs
    list[XmlElement] children
    str tail = ""
    bool _resolved_namespace = False
    str _kind = "element"

    def find(
        self,
        str path,
        Optional[dict[str, str]] namespaces = None,
    ) -> Optional[XmlElement]:
        for hit in self.iterfind(path, namespaces):
            return Optional.Some(hit)
        return Optional.None

    def find_all(
        self,
        str path,
        Optional[dict[str, str]] namespaces = None,
    ) -> list[XmlElement]:
        list[XmlElement] result = []
        for hit in self.iterfind(path, namespaces):
            result.append(hit)
        return result

    def findall(
        self,
        str path,
        Optional[dict[str, str]] namespaces = None,
    ) -> list[XmlElement]:
        return self.find_all(path, namespaces)

    def findtext(
        self,
        str path,
        Optional[str] default = None,
        Optional[dict[str, str]] namespaces = None,
    ) -> Optional[str]:
        auto element = self.find(path, namespaces)
        if element.is_none():
            return default
        return Optional.Some(element.unwrap().text)

    def iterfind(
        self,
        str path,
        Optional[dict[str, str]] namespaces = None,
    ) -> XmlPathIterator:
        auto steps = __xml_path(path, namespaces)
        return XmlPathIterator(steps, [XmlPathWork(XmlPathNode(node=self), 0)], {})

    def iter(self, str tag = "*") -> XmlElementIterator:
        return XmlElementIterator(
            [XmlWalkFrame(node=self)],
            __xml_path_name(tag, None, False),
        )

    def itertext(self) -> XmlTextIterator:
        return XmlTextIterator([XmlWalkFrame(node=self)])

    def get_attr(
        self,
        str name,
        Optional[dict[str, str]] namespaces = None,
    ) -> Optional[str]:
        auto query = __xml_lookup_name(name, namespaces, True)
        for attr in self.attrs:
            if __xml_matches(attr.name, attr.namespace, query):
                return Optional.Some(attr.value)
        return Optional.None

    def namespace_binding(self) -> Optional[XmlNamespaceBinding]:
        if self._kind == "namespace":
            return Optional.Some(XmlNamespaceBinding(prefix=self.name, uri=self.namespace))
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

    def _check_markup(self):
        if self._kind == "namespace":
            raise ValueError("XML namespace events cannot be used as markup")

    def add_child(self, XmlElement c) -> XmlElement:
        self.append(c)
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
        child._check_markup()
        self.children[index] = child

    def __delitem__(self, int64 index):
        self.children.pop(index)

    def __iter__(self) -> XmlChildIterator:
        return XmlChildIterator(children=self.children)

    def append(self, XmlElement subelement):
        subelement._check_markup()
        self.children.append(subelement)

    def insert(self, int64 index, XmlElement subelement):
        subelement._check_markup()
        self.children.insert(index, subelement)

    def extend(self, list[XmlElement] children):
        for child in children:
            child._check_markup()
        self.children.extend(children)

    def remove(self, XmlElement subelement):
        for index in range(len(self.children)):
            if self.children[index] is subelement:
                self.children.pop(index)
                return
        raise ValueError("XML element is not a child")

    def clear(self):
        self.attrs.clear()
        self.children.clear()
        self.text = ""
        self.tail = ""

    def makeelement(
        self,
        str tag,
        Optional[dict[str, str]] attrib = None,
    ) -> XmlElement:
        return __xml_element(tag, attrib)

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
        attrs.append(
            XmlAttr(name=attr.name, value=attr.value, namespace=attr.namespace),
        )
    return XmlElement(
        name=source.name,
        namespace=source.namespace,
        text=source.text,
        attrs=attrs,
        children=[],
        tail=source.tail,
        _resolved_namespace=source._resolved_namespace,
        _kind=source._kind,
    )

def __xml_local(str name) -> str:
    auto colon = name.find(":")
    if colon < 0:
        return name
    return name[colon + 1:]

def __xml_lookup_name(
    str query,
    Optional[dict[str, str]] namespaces,
    bool attribute,
) -> str:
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
        if attr.namespace == uri and __xml_local(attr.name) == local:
            return (attr.name, uri)
    for attr in node.attrs:
        if attr.name.startswith("xmlns:") and attr.value == uri:
            return (attr.name[6:] + ":" + local, uri)
    dict[str, str] no_bindings = {}
    auto prefix = __xml_dump_prefix(node, no_bindings)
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

def __xml_subelement(
    XmlElement parent,
    str name,
    Optional[dict[str, str]] attrib = None,
) -> XmlElement:
    auto child = __xml_element(name, attrib)
    parent.children.append(child)
    return child

def __xml_iselement[T](T element) -> bool:
    return isinstance(element, XmlElement)

# Resolve a qualified name against the active namespace bindings.
def __xml_resolve_ns(
    xml.Cursor c,
    str nm,
    str cdef,
    dict[str, str] cpre,
    int64 offset,
) -> str:
    auto i = nm.find(":")
    if i < 0:
        return cdef
    auto uri = cpre.get(nm[0:i])
    if uri.is_none():
        xml._lex_fail(c, "unbound namespace prefix", 27, offset)
    return uri.unwrap_or("")

def __xml_next(xml.Cursor c) -> int64:
    auto kind = xml._lex_next(c)
    if kind < 0:
        xml._lex_fail(c, "invalid XML", 2, -1)
    return kind

interface XmlParserTarget:
    def start(self, XmlElement element)
    def data(self, str text)
    def end(self, str name)
    def comment(self, str text)
    def pi(self, str target, str text)
    def close(self) -> XmlElement

# Optional namespace hooks, supplied as `XMLParser(namespace_target=...)`.
# start_ns precedes the element's start; end_ns follows its end in reverse
# declaration order, as the pull events do.
interface XmlNamespaceTarget:
    def start_ns(self, str prefix, str uri)
    def end_ns(self, str prefix)

def __xml_finish_text(XmlElement node, Optional[XmlElement] last_child, list[str] parts):
    if len(parts) == 0:
        return
    auto text = xml._join(parts)
    if last_child.is_none():
        node.text = text
    else:
        last_child.unwrap().tail = text
    parts.clear()

struct XmlBuildFrame:
    XmlElement node
    dict[str, str] prefixes
    str default_namespace
    set[str] seen
    list[str] text
    int64 name_offset
    list[int64] attr_offsets = []
    Optional[XmlElement] last_child = None
    list[XmlNamespaceBinding] namespaces = []

    def finish_text(self):
        __xml_finish_text(self.node, self.last_child, self.text)

    def bind(self, xml.Cursor cursor):
        bool copied = False
        auto xml_uri = "http://www.w3.org/XML/1998/namespace"
        auto xmlns_uri = "http://www.w3.org/2000/xmlns/"
        for index in range(len(self.node.attrs)):
            auto attr = self.node.attrs[index]
            if attr.name == "xmlns":
                if attr.value == xml_uri or attr.value == xmlns_uri:
                    xml._lex_fail(
                        cursor,
                        "invalid default XML namespace",
                        40,
                        self.attr_offsets[index],
                    )
                self.default_namespace = attr.value
                attr.namespace = xmlns_uri
            elif attr.name.startswith("xmlns:"):
                auto prefix = attr.name[6:]
                int64 code = 0
                if prefix == "xml" and attr.value != xml_uri:
                    code = 38
                elif prefix == "xmlns":
                    code = 39
                elif attr.value == "":
                    code = 28
                elif attr.value == xmlns_uri or prefix != "xml" and attr.value == xml_uri:
                    code = 40
                if code != 0:
                    xml._lex_fail(
                        cursor,
                        "invalid reserved XML namespace binding",
                        code,
                        self.attr_offsets[index],
                    )
                attr.namespace = xmlns_uri
                if not copied:
                    self.prefixes = self.prefixes.copy()
                    copied = True
                self.prefixes[prefix] = attr.value
        self.node._resolved_namespace = True
        self.node.namespace = __xml_resolve_ns(
            cursor,
            self.node.name,
            self.default_namespace,
            self.prefixes,
            self.name_offset,
        )
        set[str] expanded = set[str]()
        for index in range(len(self.node.attrs)):
            auto attr = self.node.attrs[index]
            if attr.namespace != xmlns_uri:
                auto offset = self.attr_offsets[index]
                attr.namespace = __xml_resolve_ns(
                    cursor,
                    attr.name,
                    "",
                    self.prefixes,
                    offset,
                )
                auto key = "{" + attr.namespace + "}" + __xml_local(attr.name)
                if key in expanded:
                    xml._lex_fail(
                        cursor,
                        "duplicate expanded attribute name",
                        8,
                        offset,
                    )
                expanded.add(key)

struct XmlBuildState:
    list[XmlBuildFrame] frames
    Optional[XmlElement] root = None
    bool has_doctype = False
    bool retain_tree = True
    Optional[list[str]] events = None
    Optional[list[(str, XmlElement)]] queue = None
    Optional[XmlParserTarget] target = None
    Optional[XmlNamespaceTarget] namespace_target = None

    def emit(self, str event, XmlElement node):
        if self.events.is_some() and event in self.events.unwrap():
            self.queue.unwrap().append((event, node))

    def save_namespaces(self, XmlBuildFrame frame):
        if self.namespace_target.is_none():
            if self.events.is_none():
                return
            auto events = self.events.unwrap()
            if "start-ns" not in events and "end-ns" not in events:
                return
        for attr in frame.node.attrs:
            if attr.namespace == "http://www.w3.org/2000/xmlns/":
                auto prefix = "" if attr.name == "xmlns" else attr.name[6:]
                frame.namespaces.append(XmlNamespaceBinding(prefix=prefix, uri=attr.value))

    def emit_namespaces(self, str event, XmlBuildFrame frame, bool reverse):
        if self.events.is_none() or event not in self.events.unwrap():
            return
        auto definitions = frame.namespaces
        for i in range(len(definitions)):
            auto binding = definitions[len(definitions) - i - 1 if reverse else i]
            auto payload = __xml_raw_element(binding.prefix)
            payload._kind = "namespace"
            payload.namespace = binding.uri
            self.emit(event, payload)

    def end(self, XmlBuildFrame frame):
        if self.target.is_some():
            self.target.unwrap().end(frame.node.name)
        if self.namespace_target.is_some():
            auto hooks = self.namespace_target.unwrap()
            auto definitions = frame.namespaces
            for i in range(len(definitions)):
                hooks.end_ns(definitions[len(definitions) - i - 1].prefix)
        self.emit("end", frame.node)
        self.emit_namespaces("end-ns", frame, True)
        self.frames.pop()
        # Keep an entire record available through its end event. Only completed
        # direct children of the document root are released.
        if self.target.is_none() and not self.retain_tree and len(self.frames) == 1:
            self.frames[0].node.children.pop()

    def accept(self, xml.Cursor c, int64 kind):
        if kind == 11 or kind == 12:
            auto event = "comment" if kind == 11 else "pi"
            if self.target.is_some():
                auto target = self.target.unwrap()
                if kind == 11:
                    target.comment(xml._lex_value(c))
                else:
                    target.pi(xml._lex_name(c), xml._lex_value(c))
            if self.events.is_some() and event in self.events.unwrap():
                auto node = __xml_raw_element("" if kind == 11 else xml._lex_name(c))
                node._kind = event
                node.text = xml._lex_value(c)
                self.emit(event, node)
            return
        auto count = len(self.frames)
        if count == 0:
            if kind == 9:
                return
            if kind == 8 and not self.has_doctype and self.root.is_none():
                self.has_doctype = True
                return
            if kind == 1 and self.root.is_none():
                auto node = __xml_raw_element(xml._lex_name(c))
                dict[str, str] prefixes = {
                    "xml": "http://www.w3.org/XML/1998/namespace",
                }
                self.frames.append(
                    XmlBuildFrame(
                        node,
                        prefixes,
                        "",
                        set[str](),
                        [],
                        xml._lex_offset(c),
                    ),
                )
                self.root = Optional.Some(node)
                return
            if kind == 0 and self.root.is_some():
                return
            auto code = 3 if kind == 0 else 9 if self.root.is_some() else 2
            xml._lex_fail(c, "expected exactly one document element", code, -1)
            return

        auto frame = self.frames[count - 1]
        if kind == 2:
            auto name = xml._lex_name(c)
            if name in frame.seen:
                xml._lex_fail(c, "duplicate attribute", 8, -1)
            frame.seen.add(name)
            frame.attr_offsets.append(xml._lex_offset(c))
            frame.node.attrs.append(XmlAttr(name=name, value=xml._lex_value(c)))
        elif kind == 3 or kind == 4:
            frame.bind(c)
            self.save_namespaces(frame)
            if self.namespace_target.is_some():
                auto hooks = self.namespace_target.unwrap()
                for binding in frame.namespaces:
                    hooks.start_ns(binding.prefix, binding.uri)
            if self.target.is_some():
                self.target.unwrap().start(__xml_copy_fields(frame.node))
            self.emit_namespaces("start-ns", frame, False)
            self.emit("start", frame.node)
            if kind == 4:
                self.end(frame)
        elif kind == 1:
            if count >= 256:
                xml._lex_fail(c, "XML exceeds the maximum depth of 256 elements", 2, -1)
            frame.finish_text()
            auto child = __xml_raw_element(xml._lex_name(c))
            if self.target.is_none():
                frame.node.children.append(child)
                frame.last_child = Optional.Some(child)
            self.frames.append(
                XmlBuildFrame(
                    child,
                    frame.prefixes,
                    frame.default_namespace,
                    set[str](),
                    [],
                    xml._lex_offset(c),
                ),
            )
        elif kind == 5 or kind == 7 or kind == 9:
            auto text = xml._lex_value(c)
            if self.target.is_some():
                self.target.unwrap().data(text)
            else:
                frame.text.append(text)
        elif kind == 6:
            if xml._lex_name(c) != frame.node.name:
                xml._lex_fail(c, "mismatched closing tag", 7, -1)
            frame.finish_text()
            self.end(frame)
        else:
            xml._lex_fail(
                c,
                "expected element content or a closing tag",
                3 if kind == 0 else 2,
                -1,
            )

def __xml_read_document(xml.Cursor cursor, XmlBuildState state):
    auto kind = __xml_next(cursor)
    while kind != 0:
        state.accept(cursor, kind)
        kind = __xml_next(cursor)
    state.accept(cursor, kind)

def __xml_parse(str s, int64 raw) -> XmlElement:
    auto state = XmlBuildState(frames=[])
    __xml_read_document(xml._lex_new(s, raw), state)
    return state.root.unwrap()

struct XmlDumpTag:
    bool has_body
    dict[str, str] bindings
    str close_name
    str source_default

struct XmlDumpFrame:
    XmlElement node
    XmlDumpTag tag
    int64 next_child = 0

def __xml_put_attr(str name, str value, list[str] out):
    out.append(" ")
    out.append(name)
    out.append("=")
    out.append(xml._esc_attr(value))

def __xml_dump_prefix(XmlElement node, dict[str, str] bindings) -> str:
    int64 index = 0
    while True:
        auto prefix = "ns" + str(index)
        bool occupied = prefix in bindings or node.name.startswith(prefix + ":")
        for attr in node.attrs:
            if attr.name.startswith(prefix + ":") or attr.name == "xmlns:" + prefix:
                occupied = True
        if not occupied:
            return prefix
        index += 1
    return ""

def __xml_put_open(
    XmlElement node,
    list[str] out,
    dict[str, str] inherited,
    bool short_empty,
    bool html,
    str default_namespace,
    str source_default,
) -> XmlDumpTag:
    node._check_markup()
    if node._kind == "comment":
        if node.text.contains("--") or node.text.endswith("-"):
            raise ValueError("invalid XML comment")
        out.append("<!--" + node.text + "-->")
        return XmlDumpTag(False, inherited, "", source_default)
    if node._kind == "pi":
        if not xml._valid_name(node.name) or node.name.lower() == "xml" or node.text.contains("?>"):
            raise ValueError("invalid XML processing instruction")
        auto target = node.name if node.text == "" else node.name + " " + node.text
        out.append("<?" + target + "?>")
        return XmlDumpTag(False, inherited, "", source_default)
    auto bindings = inherited
    bool copied = False
    for attr in node.attrs:
        if attr.name == "xmlns" or attr.name.startswith("xmlns:"):
            if attr.name == "xmlns":
                source_default = attr.value
                if default_namespace != "":
                    continue
            if not copied:
                bindings = inherited.copy()
                copied = True
            auto prefix = "" if attr.name == "xmlns" else attr.name[6:]
            bindings[prefix] = attr.value

    auto name = node.name
    auto colon = name.find(":")
    auto prefix = "" if colon < 0 else name[:colon]
    auto namespace = node.namespace
    bool needs_binding = node._resolved_namespace
    if default_namespace != "":
        if not node._resolved_namespace:
            namespace = source_default if colon < 0 else bindings.get(prefix).unwrap_or("")
        if namespace == "":
            raise ValueError("cannot use unqualified names with default_namespace")
        for attr in node.attrs:
            if attr.name != "xmlns" and not attr.name.contains(":"):
                raise ValueError("cannot use unqualified names with default_namespace")
        if namespace == default_namespace:
            name = __xml_local(name)
            prefix = ""
        elif colon < 0:
            prefix = __xml_dump_prefix(node, bindings)
            name = prefix + ":" + name
        needs_binding = True

    out.append("<")
    out.append(name)
    for attr in node.attrs:
        if attr.name != "xmlns" or default_namespace == "":
            __xml_put_attr(attr.name, attr.value, out)

    if default_namespace != "" and bindings.get("").unwrap_or("") != default_namespace:
        if not copied:
            bindings = inherited.copy()
            copied = True
        __xml_put_attr("xmlns", default_namespace, out)
        bindings[""] = default_namespace
    if needs_binding and bindings.get(prefix).unwrap_or("") != namespace:
        if not copied:
            bindings = inherited.copy()
            copied = True
        auto declaration = "xmlns" if prefix == "" else "xmlns:" + prefix
        __xml_put_attr(declaration, namespace, out)
        bindings[prefix] = namespace
    for attr in node.attrs:
        if attr.namespace != "" and attr.namespace != "http://www.w3.org/2000/xmlns/":
            auto attr_prefix = attr.name[:attr.name.find(":")]
            if bindings.get(attr_prefix).unwrap_or("") != attr.namespace:
                if not copied:
                    bindings = inherited.copy()
                    copied = True
                __xml_put_attr("xmlns:" + attr_prefix, attr.namespace, out)
                bindings[attr_prefix] = attr.namespace

    if not html and short_empty and len(node.children) == 0 and node.text == "":
        out.append("/>")
        return XmlDumpTag(False, bindings, "", source_default)
    out.append(">")
    auto tag = name.lower()
    if node.text != "":
        if html and namespace == "" and (tag == "script" or tag == "style"):
            out.append(node.text)
        else:
            out.append(xml._esc_text(node.text))
    auto close_name = name
    if html and namespace == "" and tag in {"area", "base", "basefont", "br", "col", "embed", "frame", "hr", "img", "input", "isindex", "link", "meta", "param", "source", "track", "wbr"}:
        close_name = ""
    return XmlDumpTag(True, bindings, close_name, source_default)

def __xml_put_tail(XmlElement node, list[str] out):
    if node.tail != "":
        out.append(xml._esc_text(node.tail))

def __xml_dumps(
    XmlElement e,
    bool xml_declaration = False,
    bool short_empty_elements = True,
    str method = "xml",
    str default_namespace = "",
) -> str:
    if default_namespace == "http://www.w3.org/XML/1998/namespace" or default_namespace == "http://www.w3.org/2000/xmlns/":
        raise ValueError("reserved URI cannot be used as default_namespace")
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
    auto root_tag = __xml_put_open(
        e,
        parts,
        base,
        short_empty_elements,
        html,
        default_namespace,
        "",
    )
    if root_tag.has_body:
        frames.append(XmlDumpFrame(node=e, tag=root_tag))
    else:
        __xml_put_tail(e, parts)
    while len(frames) > 0:
        auto frame = frames[-1]
        if frame.next_child == len(frame.node.children):
            if frame.tag.close_name != "":
                parts.append("</")
                parts.append(frame.tag.close_name)
                parts.append(">")
            __xml_put_tail(frame.node, parts)
            frames.pop()
        else:
            if len(frames) >= 256:
                raise ValueError(
                    "XML exceeds the maximum depth of 256 elements or contains a cycle",
                )
            auto child = frame.node.children[frame.next_child]
            frame.next_child += 1
            auto tag = __xml_put_open(
                child,
                parts,
                frame.tag.bindings,
                short_empty_elements,
                html,
                default_namespace,
                frame.tag.source_default,
            )
            if tag.has_body:
                frames.append(XmlDumpFrame(node=child, tag=tag))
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
                    raise ValueError(
                        "XML exceeds the maximum depth of 256 elements or contains a cycle",
                    )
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
                frame.node._check_markup()
                frame.entered = True
                if frame.node._kind == "element" and frame.node.text != "":
                    return (frame.node.text, True)
            elif frame.next_child == len(frame.node.children):
                self._frames.pop()
                if len(self._frames) > 0 and frame.node.tail != "":
                    return (frame.node.tail, True)
            else:
                if len(self._frames) >= 256:
                    raise ValueError(
                        "XML exceeds the maximum depth of 256 elements or contains a cycle",
                    )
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

def __xml_path_name(
    str name,
    Optional[dict[str, str]] namespaces,
    bool attribute,
) -> str:
    auto query = __xml_lookup_name(name, namespaces, attribute)
    auto local = query
    if query.startswith("{"):
        local = query[query.find("}") + 1:]
    if local == "*":
        return query
    if not xml._valid_name(local):
        raise ValueError("invalid XML path name " + name)
    return query

def __xml_position(str number) -> int64:
    int64 result = 0
    for char_text in number:
        auto digit = ord(char_text) - 48
        if digit < 0 or digit > 9 or result > (9223372036854775807 - digit) // 10:
            raise ValueError("invalid or out-of-range XML path position")
        result = result * 10 + digit
    return result

# Indexing a str yields a char, which never equals a str literal, so the path
# scanners convert each character with str() before comparing it.
def __xml_predicate(
    str expression,
    Optional[dict[str, str]] namespaces,
) -> XmlPredicate:
    auto expr = expression.strip()
    if expr == "last()":
        return XmlPredicate(axis="position", name="", position=-1)
    if expr.startswith("last()-"):
        auto offset = expr[7:].strip()
        if not offset.isdigit():
            raise ValueError("invalid last() offset in XML path")
        auto distance = __xml_position(offset)
        if distance == 9223372036854775807:
            raise ValueError("last() offset is too large")
        return XmlPredicate(axis="position", name="", position=-1 - distance)
    if expr.isdigit():
        auto position = __xml_position(expr)
        if position < 1:
            raise ValueError("XML path positions start at 1")
        return XmlPredicate(axis="position", name="", position=position)
    int64 eq = 0
    bool in_uri = False
    while eq < len(expr):
        auto ch = str(expr[eq])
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
        auto quote = str(literal[0])
        if quote != "'" and quote != "\"" or not literal.endswith(quote) or literal[1:-1].contains(quote):
            raise ValueError("invalid XML path string literal")
        value = literal[1:-1]
    if name == "." and op != "":
        return XmlPredicate(axis="text", name="", op=op, value=value)
    if name.startswith("@"):
        return XmlPredicate(
            axis="attr",
            name=__xml_path_name(name[1:], namespaces, True),
            op=op,
            value=value,
        )
    return XmlPredicate(
        axis="child",
        name=__xml_path_name(name, namespaces, False),
        op=op,
        value=value,
    )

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
            auto ch = str(path[i])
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
        while i < len(path) and str(path[i]) == "[":
            if direction == "self" or direction == "parent":
                raise ValueError("XML predicates require a name step")
            i += 1
            start = i
            auto quote = ""
            uri = False
            while i < len(path):
                auto ch = str(path[i])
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
            if str(path[i]) != "/":
                raise ValueError("expected '/' in XML path")
            i += 1
            axis = "child"
            if i < len(path) and str(path[i]) == "/":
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
            raise ValueError(
                "XML exceeds the maximum depth of 256 elements or contains a cycle",
            )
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
                    self._work.append(
                        XmlPathWork(hit=child, step=work.step, descending=True),
                    )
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
    dict[str, str] overrides = entities.unwrap_or({})
    auto text = __xml_escape(data)
    text = text.replace("\n", overrides.get("\n").unwrap_or("&#10;"))
    text = text.replace("\r", overrides.get("\r").unwrap_or("&#13;"))
    text = text.replace("\t", overrides.get("\t").unwrap_or("&#9;"))
    for key, value in overrides.items():
        if key != "\n" and key != "\r" and key != "\t":
            text = text.replace(key, value)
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
                raise ValueError(
                    "XML exceeds the maximum depth of 256 elements or contains a cycle",
                )
            auto child = node.children[frame.next_child]
            frame.next_child += 1
            frames.append(XmlWalkFrame(node=child))

def __xml_serialization_encoding(str encoding) -> str:
    auto name = encoding.lower()
    if name == "utf8" or name == "utf-8":
        return "utf-8"
    if name in {"ascii", "us-ascii", "us_ascii", "646"}:
        return "us-ascii"
    if name in {"latin1", "latin-1", "iso-8859-1", "iso8859-1", "iso_8859_1", "l1"}:
        return "iso-8859-1"
    if name == "utf-16" or name == "utf-16le" or name == "utf-16be":
        return name
    if name == "unicode":
        raise ValueError(
            "encoding='unicode' must be a string literal to return str; use xml.dumps for text output",
        )
    raise ValueError("unsupported XML encoding " + encoding)

def __xml_encoded(str text, str encoding) -> bytes:
    if encoding == "utf-8":
        return bytes(text)
    auto data = bytearray()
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

def __xml_utf16_word(bytearray data, int64 word, bool big_endian):
    auto low = word & 255
    auto high = word >> 8
    data.append(high if big_endian else low)
    data.append(low if big_endian else high)

def __xml_tostring(
    XmlElement element,
    str encoding = "us-ascii",
    str method = "xml",
    Optional[bool] xml_declaration = None,
    bool short_empty_elements = True,
    Optional[str] default_namespace = None,
) -> bytes:
    auto codec = __xml_serialization_encoding(encoding)
    auto declaration = xml_declaration.unwrap_or(
        codec != "us-ascii" and codec != "utf-8",
    )
    auto content = __xml_dumps(
        element,
        False,
        short_empty_elements,
        method,
        default_namespace.unwrap_or(""),
    )
    if declaration and method == "xml":
        content = "<?xml version='1.0' encoding='" + codec + "'?>\n" + content
    return __xml_encoded(content, codec)

def __xml_tostring_unicode(
    XmlElement element,
    str encoding,
    str method = "xml",
    Optional[bool] xml_declaration = None,
    bool short_empty_elements = True,
    Optional[str] default_namespace = None,
) -> str:
    return __xml_dumps(
        element,
        xml_declaration.unwrap_or(False),
        short_empty_elements,
        method,
        default_namespace.unwrap_or(""),
    )

def __xml_tostringlist(
    XmlElement element,
    str encoding = "us-ascii",
    str method = "xml",
    Optional[bool] xml_declaration = None,
    bool short_empty_elements = True,
    Optional[str] default_namespace = None,
) -> list[bytes]:
    return [
        __xml_tostring(
            element,
            encoding,
            method,
            xml_declaration,
            short_empty_elements,
            default_namespace,
        ),
    ]

def __xml_tostringlist_unicode(
    XmlElement element,
    str encoding,
    str method = "xml",
    Optional[bool] xml_declaration = None,
    bool short_empty_elements = True,
    Optional[str] default_namespace = None,
) -> list[str]:
    return [
        __xml_tostring_unicode(
            element,
            encoding,
            method,
            xml_declaration,
            short_empty_elements,
            default_namespace,
        ),
    ]

def __xml_dump_stdout(XmlElement elem):
    print(__xml_dumps(elem))

def __xml_fromstringlist(list[str] sequence) -> XmlElement:
    return xml.parse(xml._join(sequence))

def __xml_load(File source) -> XmlElement:
    return xml.parse(source.read_bytes())

def __xml_parse_file(str source) -> XmlElement:
    with open(source, "rb") as stream:
        return __xml_load(stream)

def __xml_write_data(
    XmlElement element,
    str encoding,
    str method,
    Optional[bool] xml_declaration,
    bool short_empty_elements,
    Optional[str] default_namespace,
) -> bytes:
    auto codec = "utf-8" if encoding.lower() == "unicode" else encoding
    return __xml_tostring(element, codec, method, xml_declaration, short_empty_elements, default_namespace)

def __xml_write_bytes(BinaryWriter stream, bytes data):
    int64 position = 0
    while position < len(data):
        auto chunk = data[position:]
        auto count = stream.write_bytes(chunk)
        if count <= 0 or count > len(chunk):
            raise OSError("XML output stream returned an invalid write count")
        position += count

def __xml_write(
    XmlElement element,
    str file,
    str encoding = "us-ascii",
    str method = "xml",
    Optional[bool] xml_declaration = None,
    bool short_empty_elements = True,
    Optional[str] default_namespace = None,
):
    auto data = __xml_write_data(element, encoding, method, xml_declaration, short_empty_elements, default_namespace)
    with open(file, "wb") as stream:
        __xml_write_bytes(stream, data)

struct XmlElementTree:
    Optional[XmlElement] _root = None

    def getroot(self) -> Optional[XmlElement]:
        return self._root

    def _search_root(self) -> XmlElement:
        if self._root.is_none():
            raise ValueError("ElementTree has no root element")
        return self._root.unwrap()

    # ElementTree resolves a document-absolute path from the root, as
    # CPython does (without its FutureWarning).
    def _document_path(self, str path) -> str:
        return "." + path if path.startswith("/") else path

    def iter(self, str tag = "*") -> XmlElementIterator:
        return self._search_root().iter(tag)

    def find(
        self,
        str path,
        Optional[dict[str, str]] namespaces = None,
    ) -> Optional[XmlElement]:
        return self._search_root().find(self._document_path(path), namespaces)

    def findall(
        self,
        str path,
        Optional[dict[str, str]] namespaces = None,
    ) -> list[XmlElement]:
        return self._search_root().findall(self._document_path(path), namespaces)

    def findtext(
        self,
        str path,
        Optional[str] default = None,
        Optional[dict[str, str]] namespaces = None,
    ) -> Optional[str]:
        return self._search_root().findtext(self._document_path(path), default, namespaces)

    def iterfind(
        self,
        str path,
        Optional[dict[str, str]] namespaces = None,
    ) -> XmlPathIterator:
        return self._search_root().iterfind(self._document_path(path), namespaces)

    def parse(
        self,
        Optional[str] source = None,
        *,
        Optional[BinaryReader] stream = None,
    ) -> XmlElement:
        if source.is_some() == stream.is_some():
            raise ValueError("ElementTree.parse requires one path or stream")
        auto node = __xml_parse_file(source.unwrap()) if source.is_some() else xml.parse(stream.unwrap().read_bytes(-1))
        self._root = Optional.Some(node)
        return node

    def write(
        self,
        Optional[str] file = None,
        str encoding = "us-ascii",
        Optional[bool] xml_declaration = None,
        Optional[str] default_namespace = None,
        str method = "xml",
        *,
        bool short_empty_elements = True,
        Optional[BinaryWriter] stream = None,
    ):
        if file.is_some() == stream.is_some():
            raise ValueError("ElementTree.write requires one path or stream")
        if self._root.is_none():
            raise ValueError("cannot write an empty ElementTree")
        auto root = self._root.unwrap()
        if file.is_some():
            __xml_write(root, file.unwrap(), encoding, method, xml_declaration, short_empty_elements, default_namespace)
        else:
            auto data = __xml_write_data(root, encoding, method, xml_declaration, short_empty_elements, default_namespace)
            __xml_write_bytes(stream.unwrap(), data)

def __xml_element_tree(
    Optional[XmlElement] element = None,
    Optional[str] file = None,
    *,
    Optional[BinaryReader] stream = None,
) -> XmlElementTree:
    auto tree = XmlElementTree(_root=element)
    if file.is_some() or stream.is_some():
        tree.parse(file, stream=stream)
    return tree

struct XmlTreeFrame:
    XmlElement node
    list[str] parts = []
    Optional[XmlElement] last_child = None

    def add(self, XmlElement child):
        self.finish()
        self.node.append(child)
        self.last_child = Optional.Some(child)

    def finish(self):
        __xml_finish_text(self.node, self.last_child, self.parts)

struct XmlTreeBuilder:
    list[XmlTreeFrame] _frames
    Optional[fn(XmlElement) -> XmlElement] _element_factory
    bool _insert_comments
    bool _insert_pis
    Optional[fn(str) -> XmlElement] _comment_factory = None
    Optional[fn(str, str) -> XmlElement] _pi_factory = None
    Optional[XmlElement] _root = None
    bool _closed = False

    def start(self, XmlElement element):
        if self._closed or (len(self._frames) == 0 and self._root.is_some()):
            raise ValueError("TreeBuilder requires exactly one document element")
        auto node = element
        if self._element_factory.is_some():
            fn(XmlElement) -> XmlElement factory = self._element_factory.unwrap()
            node = factory(element)
        node._check_markup()
        if len(self._frames) == 0:
            self._root = Optional.Some(node)
        else:
            self._frames[-1].add(node)
        self._frames.append(XmlTreeFrame(node=node))

    def data(self, str text):
        if self._closed or len(self._frames) == 0:
            raise ValueError("TreeBuilder data requires an open element")
        self._frames[-1].parts.append(text)

    def end(self, str name):
        if self._closed or len(self._frames) == 0:
            raise ValueError("TreeBuilder end requires an open element")
        # A factory may rename an element. The XML parser validates source
        # closing names before delivering this callback.
        self._frames[-1].finish()
        self._frames.pop()

    # Comments and PIs outside the root are never retained, so their factories
    # run only for nodes that will be inserted.
    def comment(self, str text):
        if self._closed or not self._insert_comments or len(self._frames) == 0:
            return
        auto node = __xml_comment(text)
        if self._comment_factory.is_some():
            fn(str) -> XmlElement factory = self._comment_factory.unwrap()
            node = factory(text)
        self._frames[-1].add(node)

    def pi(self, str target, str text):
        if self._closed or not self._insert_pis or len(self._frames) == 0:
            return
        auto node = __xml_pi(target, text)
        if self._pi_factory.is_some():
            fn(str, str) -> XmlElement factory = self._pi_factory.unwrap()
            node = factory(target, text)
        self._frames[-1].add(node)

    def close(self) -> XmlElement:
        if self._closed or len(self._frames) != 0 or self._root.is_none():
            raise ValueError("TreeBuilder requires a complete document")
        self._closed = True
        return self._root.unwrap()

def __xml_tree_builder(
    Optional[fn(XmlElement) -> XmlElement] element_factory = None,
    *,
    Optional[fn(str) -> XmlElement] comment_factory = None,
    Optional[fn(str, str) -> XmlElement] pi_factory = None,
    bool insert_comments = False,
    bool insert_pis = False,
) -> XmlTreeBuilder:
    return XmlTreeBuilder(
        _frames=[],
        _element_factory=element_factory,
        _insert_comments=insert_comments,
        _insert_pis=insert_pis,
        _comment_factory=comment_factory,
        _pi_factory=pi_factory,
    )

struct XmlPullParser:
    xml.Cursor _cursor
    XmlBuildState _state
    bool _closed = False
    bool _failed = False
    bool _pumping = False
    # "" until the first feed, then "bytes" or "text". The two never mix.
    str _input = ""
    bool _explicit_encoding = False

    def _accept_input(self, str kind):
        if self._closed or self._failed:
            raise ValueError("XML pull parser is closed")
        if self._input == "":
            if kind == "text":
                if self._explicit_encoding:
                    raise ValueError("decoded XML text cannot use an explicit encoding")
                xml._stream_encoding(self._cursor, 1)
            self._input = kind
        elif self._input != kind:
            raise ValueError("XML parser input cannot mix bytes and text")

    def _pump(self, bytes data, bool finished):
        if self._closed or self._failed:
            raise ValueError("XML pull parser is closed")
        if self._pumping:
            raise ValueError("XML parser cannot be fed from a callback")
        self._pumping = True
        try:
            xml._stream_feed(self._cursor, data, 1 if finished else 0)
            auto kind = __xml_next(self._cursor)
            while kind != 10:
                self._state.accept(self._cursor, kind)
                if kind == 0:
                    self._closed = True
                    return
                kind = __xml_next(self._cursor)
        except Exception as error:
            self._failed = True
            raise error
        finally:
            self._pumping = False

    def feed(self, bytes data):
        self._accept_input("bytes")
        self._pump(data, False)

    # Decoded text is parsed as UTF-8 whatever its XML declaration names.
    def feed_text(self, str text):
        self._accept_input("text")
        self._pump(bytes(text), False)

    def read_events(self) -> list[(str, XmlElement)]:
        auto pending = self._state.queue.unwrap()
        list[(str, XmlElement)] fresh = []
        self._state.queue = Optional.Some(fresh)
        return pending

    def close(self) -> XmlElement:
        self._pump(b"", True)
        return self._state.root.unwrap()

def __xml_pull_parser(
    Optional[list[str]] events = None,
    bool retain_tree = True,
) -> XmlPullParser:
    auto kinds = events.unwrap_or(["end"]).copy()
    for event in kinds:
        if event not in {"start", "end", "start-ns", "end-ns", "comment", "pi"}:
            raise ValueError("unknown XML event " + event)
    list[(str, XmlElement)] queue = []
    auto state = XmlBuildState(
        frames=[],
        retain_tree=retain_tree,
        events=Optional.Some(kinds),
        queue=Optional.Some(queue),
    )
    return XmlPullParser(_cursor=xml._stream_new(), _state=state)

struct XmlParser:
    XmlPullParser _parser
    XmlParserTarget _target

    def feed(self, bytes data):
        self._parser.feed(data)

    def feed_text(self, str text):
        self._parser.feed_text(text)

    def close(self) -> XmlElement:
        self._parser._pump(b"", True)
        return self._target.close()

# Codec modes shared with xml.inc.c (ZAP_XML_FORCE_*). Mode 1 is decoded text.
def __xml_stream_mode(str encoding) -> int64:
    auto name = encoding.lower()
    if name in {"utf-8", "utf8", "utf_8"}:
        return 2
    if name in {"utf-16", "utf16", "utf_16"}:
        return 3
    if name in {"utf-16le", "utf-16-le", "utf_16_le"}:
        return 4
    if name in {"utf-16be", "utf-16-be", "utf_16_be"}:
        return 5
    if name in {"latin1", "latin-1", "iso-8859-1", "iso8859-1", "iso_8859_1", "l1"}:
        return 6
    if name in {"ascii", "us-ascii", "us_ascii", "646"}:
        return 7
    raise LookupError("unknown XML encoding: " + encoding)

def __xml_parser(
    Optional[XmlParserTarget] target = None,
    *,
    Optional[str] encoding = None,
    Optional[XmlNamespaceTarget] namespace_target = None,
) -> XmlParser:
    XmlParserTarget selected = __xml_tree_builder()
    if target.is_some():
        selected = target.unwrap()
    auto cursor = xml._stream_new()
    if encoding.is_some():
        xml._stream_encoding(cursor, __xml_stream_mode(encoding.unwrap()))
    auto state = XmlBuildState(
        frames=[],
        target=Optional.Some(selected),
        namespace_target=namespace_target,
    )
    return XmlParser(
        _parser=XmlPullParser(
            _cursor=cursor,
            _state=state,
            _explicit_encoding=encoding.is_some(),
        ),
        _target=selected,
    )

struct XmlFileIterator:
    File _file
    XmlPullParser _parser
    list[(str, XmlElement)] _pending
    int64 _index = 0
    bool _closed = False
    Optional[XmlElement] root = None

    def __iter__(self) -> XmlFileIterator:
        return self

    def close(self):
        if not self._closed:
            self._closed = True
            self._file.close_()

    def __next__(self) -> ((str, XmlElement), bool):
        while self._index >= len(self._pending):
            if self._closed:
                return (("", __xml_raw_element("")), False)
            try:
                auto chunk = self._file.read_bytes(8192)
                if len(chunk) == 0:
                    self.root = Optional.Some(self._parser.close())
                    self.close()
                else:
                    self._parser.feed(chunk)
                self._pending = self._parser.read_events()
                self._index = 0
            except Exception as error:
                self.close()
                raise error
        auto event = self._pending[self._index]
        self._index += 1
        return (event, True)

def __xml_iterparse(
    str source,
    Optional[list[str]] events = None,
    bool retain_tree = True,
) -> XmlFileIterator:
    auto parser = __xml_pull_parser(events, retain_tree)
    return XmlFileIterator(_file=open(source, "rb"), _parser=parser, _pending=[])

def __xml_c14n_attribute(str value) -> str:
    return "\"" + value.replace("&", "&amp;").replace("<", "&lt;").replace("\"", "&quot;").replace("\t", "&#x9;").replace("\n", "&#xA;").replace("\r", "&#xD;") + "\""

struct XmlCanonicalFrame:
    str name
    dict[str, str] bindings
    bool preserve

struct XmlCanonicalTarget:
    bool with_comments
    bool strip_text
    bool rewrite_prefixes
    list[XmlCanonicalFrame] frames
    list[str] output
    list[str] text
    dict[str, str] prefixes
    Optional[XmlElement] root = None

    def _flush(self):
        if len(self.text) == 0:
            return
        auto value = xml._join(self.text)
        self.text.clear()
        if self.strip_text and not self.frames[-1].preserve:
            value = value.strip(" \t\r\n")
        self.output.append(xml._esc_text(value).replace("&#13;", "&#xD;"))

    def _prefix(self, str name, str uri) -> str:
        if uri == "http://www.w3.org/XML/1998/namespace":
            return "xml"
        if self.rewrite_prefixes:
            return self.prefixes[uri]
        auto colon = name.find(":")
        return "" if colon < 0 else name[:colon]

    def _misc(self, str node):
        self._flush()
        if len(self.frames) == 0 and self.root.is_some():
            self.output.append("\n")
        self.output.append(node)
        if self.root.is_none():
            self.output.append("\n")

    def start(self, XmlElement element):
        self._flush()
        dict[str, str] bindings = {"": "", "xml": "http://www.w3.org/XML/1998/namespace"}
        auto preserve = False
        if len(self.frames) != 0:
            bindings = self.frames[-1].bindings.copy()
            preserve = self.frames[-1].preserve
        else:
            self.root = Optional.Some(element)

        list[(str, str, int64)] attributes = []
        set[str] used_uris = {element.namespace}
        for i in range(len(element.attrs)):
            auto attr = element.attrs[i]
            if attr.namespace != "http://www.w3.org/2000/xmlns/":
                auto local = __xml_local(attr.name)
                attributes.append((attr.namespace, local, i))
                used_uris.add(attr.namespace)
                if attr.name == "xml:space":
                    preserve = attr.value == "preserve"
        attributes.sort()
        if self.rewrite_prefixes:
            list[str] sorted_uris = []
            for uri in used_uris:
                sorted_uris.append(uri)
            sorted_uris.sort()
            for uri in sorted_uris:
                if uri != "http://www.w3.org/XML/1998/namespace" and uri not in self.prefixes:
                    self.prefixes[uri] = "n" + str(len(self.prefixes))

        auto prefix = self._prefix(element.name, element.namespace)
        auto local = __xml_local(element.name)
        auto name = local if prefix == "" else prefix + ":" + local
        dict[str, str] declarations = {prefix: element.namespace}
        list[(str, str)] serialized = []
        for uri, attr_local, i in attributes:
            auto attr = element.attrs[i]
            auto attr_name = attr_local
            if uri != "":
                auto attr_prefix = self._prefix(attr.name, uri)
                declarations[attr_prefix] = uri
                attr_name = attr_prefix + ":" + attr_local
            elif self.rewrite_prefixes:
                declarations[self.prefixes[uri]] = uri
            serialized.append((attr_name, attr.value))
        self.output.append("<" + name)
        list[str] declared_prefixes = []
        for declared_prefix in declarations:
            declared_prefixes.append(declared_prefix)
        declared_prefixes.sort()
        for declared_prefix in declared_prefixes:
            auto uri = declarations[declared_prefix]
            auto inherited = bindings.get(declared_prefix)
            if inherited.is_none() or inherited.unwrap() != uri:
                auto key = "xmlns" if declared_prefix == "" else "xmlns:" + declared_prefix
                self.output.append(" " + key + "=" + __xml_c14n_attribute(uri))
                bindings[declared_prefix] = uri
        for attr_name, value in serialized:
            self.output.append(" " + attr_name + "=" + __xml_c14n_attribute(value))
        self.output.append(">")
        self.frames.append(XmlCanonicalFrame(name=name, bindings=bindings, preserve=preserve))

    def data(self, str value):
        self.text.append(value)

    def end(self, str name):
        self._flush()
        auto frame = self.frames.pop()
        self.output.append("</" + frame.name + ">")

    def comment(self, str text):
        if self.with_comments:
            self._misc("<!--" + text + "-->")

    def pi(self, str target, str text):
        self._misc("<?" + target + ("" if text == "" else " " + text) + "?>")

    def close(self) -> XmlElement:
        return self.root.unwrap()

def __xml_canonical_stream(BinaryReader stream, XmlParserTarget target):
    auto parser = __xml_parser(Optional.Some(target))
    auto chunk = stream.read_bytes(8192)
    while len(chunk) != 0:
        parser.feed(chunk)
        chunk = stream.read_bytes(8192)
    parser.close()

def __xml_canonicalize(
    Optional[str] xml_data = None,
    *,
    Optional[TextWriter] out = None,
    Optional[str] from_file = None,
    Optional[BinaryReader] stream = None,
    bool with_comments = False,
    bool strip_text = False,
    bool rewrite_prefixes = False,
) -> str:
    auto sources = (1 if xml_data.is_some() else 0) + (1 if from_file.is_some() else 0) + (1 if stream.is_some() else 0)
    if sources != 1:
        raise ValueError("canonicalize requires exactly one of xml_data, from_file, and stream")
    auto canonical = XmlCanonicalTarget(
        with_comments=with_comments,
        strip_text=strip_text,
        rewrite_prefixes=rewrite_prefixes,
        frames=[],
        output=[],
        text=[],
        prefixes={},
    )
    XmlParserTarget target = canonical
    if xml_data.is_some():
        auto cursor = xml._lex_new(xml_data.unwrap(), 0)
        auto state = XmlBuildState(frames=[], target=Optional.Some(target))
        __xml_read_document(cursor, state)
    elif from_file.is_some():
        with open(from_file.unwrap(), "rb") as file:
            __xml_canonical_stream(file, target)
    else:
        __xml_canonical_stream(stream.unwrap(), target)
    auto text = xml._join(canonical.output)
    if out.is_some():
        out.unwrap().write(text)
    return text
