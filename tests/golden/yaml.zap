import yaml as y

# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 5 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: yaml_derive_optional ===
# Golden fixture: `@derive(Yaml)` round-trips a top-level `Optional[T]` field
# (#1514). Regression for the miscompile where an `Optional` field lowered to a
# call to a non-existent `Optional$T__to_yaml` — an unresolved external symbol
# that only the LLVM build caught, because `gen_yaml_to_method` recursed into the
# `Optional` aggregate as if it were a nested `@derive(Yaml)` struct.
#
# The fix gives Yaml parity with `@derive(Json)` (I#165 / D-0065): `to_yaml` emits
# `name: <inner>` when `Some` and `name: null` when `None`; `from_yaml` — which
# shares the JSON `from_json_value` decode core — maps an absent key or an
# explicit `null` back to `None`, so the field round-trips. Covers a scalar
# payload and a nested `@derive(Yaml)` struct payload, both `Some` and `None`.
@derive(Yaml)
struct Addr:
    str city
    int64 zip

@derive(Yaml)
struct Rec:
    str name
    Optional[int64] age
    Optional[Addr] addr

def c0_main():
    # Some scalar + Some nested struct: the scalar encodes inline, the struct as
    # an indented block.
    auto r = Rec(
        name="ada",
        age=Optional.Some(42),
        addr=Optional.Some(Addr(city="paris", zip=75001)),
    )
    print(r.to_yaml())
    auto v = Rec.from_yaml(r.to_yaml())
    print(v.name)  # ada
    print(v.age.unwrap())  # 42
    print(v.addr.unwrap().city)  # paris
    print(v.addr.unwrap().zip)  # 75001

    # None scalar + None nested struct: both emit `null`, decode back to `None`.
    auto r2 = Rec(name="bob", age=None, addr=None)
    print(r2.to_yaml())
    auto v2 = Rec.from_yaml(r2.to_yaml())
    print(v2.name)  # bob
    print(v2.age.is_none())  # True
    print(v2.addr.is_none())  # True

# === case: yaml_dump_load ===
# Golden fixture: yaml.dump -> yaml.load round-trip over the JsonValue DOM
# (I#149, D-0063). `dump` emits block YAML (nested mapping + a nested block
# sequence); re-`load`ing that text must reproduce the same values.

def c1_main():
    auto v1 = yaml.load(
        "name: svc\nport: 90\nnested:\n  flag: false\n  items:\n    - 1\n    - 2\n",
    )
    auto text = yaml.dump(v1)
    auto v2 = yaml.load(text)
    match v2:
        case JsonValue.Object(m):
            match m["name"]:
                case JsonValue.Str(s):
                    print(s)  # svc
                case _:
                    print("?")
            match m["port"]:
                case JsonValue.Int(i):
                    print(i)  # 90
                case _:
                    print("?")
            match m["nested"]:
                case JsonValue.Object(inner):
                    match inner["flag"]:
                        case JsonValue.Bool(b):
                            if b:
                                print(1)
                            else:
                                print(0)  # 0
                        case _:
                            print("?")
                    match inner["items"]:
                        case JsonValue.Array(xs):
                            print(len(xs))  # 2
                            match xs[1]:
                                case JsonValue.Int(i):
                                    print(i)  # 2
                                case _:
                                    print("?")
                        case _:
                            print("?")
                case _:
                    print("?")
        case _:
            print("notobject")

# === case: yaml_flow ===
# Golden fixture: yaml.load flow style (I#149, D-0063). The supported flow
# subset is JSON-compatible, so flow collections pass through the YAML->JSON
# transpiler verbatim and parse via the json tokenizer.

def c2_main():
    auto d = yaml.load("{\"a\": 1, \"b\": [10, 20, 30], \"c\": \"hi\"}")
    match d:
        case JsonValue.Object(m):
            match m["a"]:
                case JsonValue.Int(i):
                    print(i)  # 1
                case _:
                    print("?")
            match m["b"]:
                case JsonValue.Array(xs):
                    print(len(xs))  # 3
                    match xs[2]:
                        case JsonValue.Int(i):
                            print(i)  # 30
                        case _:
                            print("?")
                case _:
                    print("?")
            match m["c"]:
                case JsonValue.Str(s):
                    print(s)  # hi
                case _:
                    print("?")
        case _:
            print("notobject")

# === case: yaml_load_config ===
# Golden fixture: yaml.load over a representative config (I#149, D-0063) — a
# block mapping with a nested mapping, a block sequence, scalars of every kind,
# and a comment. Asserts the shared JsonValue DOM the YAML->JSON transpiler
# builds (YAML 1.2 is a JSON superset, so `load` reuses JsonValue).

def describe(JsonValue v) -> str:
    match v:
        case JsonValue.Null:
            return "null"
        case JsonValue.Bool(b):
            return "bool"
        case JsonValue.Int(i):
            return "int"
        case JsonValue.Float(f):
            return "float"
        case JsonValue.Decimal(d):
            return "decimal"
        case JsonValue.Str(s):
            return "str"
        case JsonValue.Array(items):
            return "array"
        case JsonValue.Object(fields):
            return "object"

def c3_main():
    auto doc = yaml.load(
        "# service config\nname: web\nport: 8080\ndebug: true\nratio: 1.5\ntags:\n  - alpha\n  - beta\ndb:\n  host: localhost\n  pool: 5\n",
    )
    match doc:
        case JsonValue.Object(fields):
            match fields["name"]:
                case JsonValue.Str(s):
                    print(s)  # web
                case _:
                    print("?")
            match fields["port"]:
                case JsonValue.Int(i):
                    print(i)  # 8080
                case _:
                    print("?")
            match fields["debug"]:
                case JsonValue.Bool(b):
                    if b:
                        print(1)  # 1
                    else:
                        print(0)
                case _:
                    print("?")
            print(describe(fields["ratio"]))  # float
            print(describe(fields["tags"]))  # array
            match fields["tags"]:
                case JsonValue.Array(items):
                    print(len(items))  # 2
                    match items[0]:
                        case JsonValue.Str(s):
                            print(s)  # alpha
                        case _:
                            print("?")
                case _:
                    print("?")
            match fields["db"]:
                case JsonValue.Object(inner):
                    match inner["host"]:
                        case JsonValue.Str(s):
                            print(s)  # localhost
                        case _:
                            print("?")
                    match inner["pool"]:
                        case JsonValue.Int(i):
                            print(i)  # 5
                        case _:
                            print("?")
                case _:
                    print("?")
        case _:
            print("notobject")

# === case: yaml_load_gc_1799 ===
# #1799 — `yaml.load` shares the JSON tokenizer (it converts the YAML source to
# JSON text and drives the same cursor through the prelude DOM builders). So the
# same traced-source fix must hold for YAML: the (temporary) converted-JSON
# source must stay reachable and valid across any moving collection during the
# parse. We fragment the heap, load a block mapping with a nested string
# sequence, force collections around it, and read the decoded scalars back.

def churn(int64 n):
    for i in range(0, n):
        auto s = "yaml-churn-yaml-churn" + str(i)
        auto t = [s, s]


def c4_main():
    churn(60000)
    auto v = yaml.load("name: service\nitems:\n  - alpha\n  - beta\n  - gamma\n")
    gc.collect()
    churn(60000)
    gc.collect()
    match v:
        case JsonValue.Object(m):
            match m["name"]:
                case JsonValue.Str(s):
                    print(s)
                case _:
                    print("?")
            match m["items"]:
                case JsonValue.Array(xs):
                    print(len(xs))
                    match xs[1]:
                        case JsonValue.Str(s):
                            print(s)
                        case _:
                            print("?")
                case _:
                    print("?")
        case _:
            print("notobject")

# The YAML parser must enforce its container limit before building a DOM.
def yaml_nested(int64 n, str form) -> str:
    list[str] parts = []
    for i in range(n):
        if form == "compact":
            parts.append("- ")
        elif form == "mapping":
            parts.append("  " * i + "key:\n")
        else:
            parts.append("    " * i + "- key:\n")
    if form == "compact":
        parts.append("0")
    elif form == "mapping":
        parts.append("  " * n + "0")
    else:
        parts.append("    " * n + "0")
    return "".join(parts)

def yaml_depth_in_context():
    for n in [127, 128]:
        yaml.load(yaml_nested(n, "compact"))
        yaml.load(yaml_nested(n, "mapping"))
    yaml.load(yaml_nested(64, "sequence-mapping"))
    for s in [yaml_nested(129, "compact"), yaml_nested(129, "mapping"), yaml_nested(65, "sequence-mapping")]:
        bool caught = False
        try:
            yaml.load(s)
        except Exception:
            caught = True
        assert caught

def case_yaml_depth():
    yaml_depth_in_context()
    scope:
        spawn yaml_depth_in_context()
    print("depth limits passed")

def yaml_reject(str s):
    bool caught = False
    try:
        yaml.load(s)
    except yaml.YAMLError as e:
        assert len(e.problem) > 0
        assert e.problem == e.msg
        assert e.lineno >= 1 and e.colno >= 1
        caught = True
    assert caught

def case_yaml_parser():
    str document = "---\na: |-\n  first # data\n  second\nb: >+\n  one\n  two\n\nc: ['it''s', \"é\", plain,]\nd: {nested: [1, True, ~]}\n...\n"
    auto expected = json.loads(
        "{\"a\":\"first # data\\nsecond\",\"b\":\"one two\\n\\n\",\"c\":[\"it's\",\"é\",\"plain\"],\"d\":{\"nested\":[1,true,null]}}",
    )
    str bom = str(chr(65279))
    for eol in ["\n", "\r", "\r\n"]:
        assert yaml.load(document.replace("\n", eol)) == expected
        assert yaml.load((bom + document.replace("\n", eol)).encode()) == expected
        assert yaml.load(bom + document.replace("\n", eol)) == expected
    assert yaml.load(bom + "a: 1\r\nb: 2\rc: 3\n") == json.loads("{\"a\":1,\"b\":2,\"c\":3}")
    assert yaml.load(b"\xff\xfea\x00:\x00 \x001\x00") == json.loads("{\"a\":1}")
    assert yaml.load(b"\xfe\xff\x00a\x00:\x00 \x001") == json.loads("{\"a\":1}")
    assert yaml.load("--- {a: 1}\n...") == json.loads("{\"a\":1}")
    assert yaml.load("%YAML 1.2\n---\n'first': 1\n\"second\": 2") == json.loads("{\"first\":1,\"second\":2}")
    assert yaml.load("   # empty") == JsonValue.Null
    assert yaml.load("---\n...") == JsonValue.Null
    assert yaml.load("a:\n  - - 1\n    - 2\n  - 3\nb: 4") == json.loads("{\"a\":[[1,2],3],\"b\":4}")
    assert yaml.load("-   a: 1\n    don't: 2\n- -") == json.loads("[{\"a\":1,\"don't\":2},[null]]")
    assert yaml.load("x: 'one\n  two'\ny: \"one\n two\"\nz: one\n two\na: |2-\n  x\n") == json.loads("{\"x\":\"one two\",\"y\":\"one two\",\"z\":\"one two\",\"a\":\"x\"}")
    assert yaml.load("foo\nbar\n") == JsonValue.Str("foo bar")
    assert yaml.load("- |\n  x\n- y\n") == json.loads("[\"x\\n\",\"y\"]")
    assert yaml.load("a: it's # comment\nb: 6\" pipe # comment") == json.loads("{\"a\":\"it's\",\"b\":\"6\\\" pipe\"}")
    assert yaml.load("\"\\x41\\0\\a\\ \\N\\U0001F600\t\"") == JsonValue.Str("A" + str(chr(0)) + str(chr(7)) + " " + str(chr(133)) + "😀\t")
    assert yaml.load("{\n  \"emoji\": \"\\ud83d\\ude00\",\n  \"n\": [[], {}, 7]\n}") == json.loads("{\"emoji\":\"😀\",\"n\":[[],{},7]}")
    assert yaml.load("? a\n: 1\n'<<': x") == json.loads("{\"a\":1,\"<<\":\"x\"}")
    for s in ["a: 1\nb:2\nc: 3", "a: 1\nb\nc: 3", "- 1\n-2\n- 3", "a:\n    b: 1\n  c: 2", "  a: 1\nb: 2", "key value\nother: 1", "a: 1\n---\nb: 2", "a: 1\n...\nb: 2", "a: 'abc", "a: 'abc' junk", "a: \"x\", \"admin\": true", "- \"x\", \"y\"", "a: [1], \"admin\": true", "[unclosed", "{a: 1}tail", "a: &x 1\nb: *x", "a: *missing", "&x [*x]", "<<: {a: 1}", "a: !!str 1", "a: !!int '3'", "a: !!binary aGk=", "k: !!set {a, b}", "a: !Custom x", "!!python/object/apply:os.system [id]", "? [a]\n: 1", ": 1", "a: @x", "a: `x", "a: %x", "a: }", "a: ]", "a: ,x", "a: - b", "a: b: c", "%YAML 1.1\n---\na: 1", "a: |0\n  x"]:
        yaml_reject(s)
    try:
        yaml.load("ok: 1\nb: [é, }")
        assert False
    except yaml.YAMLError as e:
        assert e.lineno == 2 and e.colno == 8
    try:
        yaml.load(b"ok: 1\r\nb: \xff")
        assert False
    except yaml.YAMLError as e:
        assert e.lineno == 2 and e.colno == 4
    try:
        yaml.load("[")
        assert False
    except Exception:
        pass
    try:
        yaml.load("a: 1\nb: @x")
        assert False
    except yaml.YAMLError as e:
        assert e.problem == "found character that cannot start any token"
        assert str(e) == "found character that cannot start any token (line 2, column 4)"
        assert repr(e) == "YAMLError('found character that cannot start any token (line 2, column 4)')"
    assert str(yaml.YAMLError("custom")) == "custom"
    # JSON's surrogate pairs join wherever the JSON text sits.
    for s in ["a: \"\\ud83d\\ude00\"", "{\"a\": \"\\ud83d\\ude00\"}", "{\"a\": \"\\ud83d\\ude00\"} # comment"]:
        assert yaml.load(s) == json.loads("{\"a\":\"😀\"}")
    for s in ["a: \"\\ud83d\"", "a: \"\\ude00\"", "a: \"\\ud83d\\u0041\""]:
        yaml_reject(s)
    print("parser, encoding and errors passed")

def case_yaml_schema():
    list[str] spellings = [
        "007",
        "0123",
        "010",
        "00",
        "-007",
        "+1",
        "+15551234567",
        "+1.5",
        "01.5",
        "1.",
        ".5",
        "-.5",
        "+.5",
        "1.e3",
        "0x1A",
        "0o17",
        "1e5",
        "0.1e1",
        "Null",
        "~",
        "TRUE",
        "False",
        "on",
        "Off",
        "Yes",
        "no",
        "0b101",
        "1_000",
        "12:30",
        "190:20:30",
        "2024-01-02",
        "2024-01-02T03:04:05Z",
        "tRuE",
        "0o8",
        "1e",
        "0X10",
        "-0x1",
    ]
    list[JsonValue] expected = json.loads("[7,123,10,0,-7,1,15551234567,1.5,1.5,1.0,0.5,-0.5,0.5,1000.0,26,15,100000.0,1.0,null,null,true,false,\"on\",\"Off\",\"Yes\",\"no\",\"0b101\",\"1_000\",\"12:30\",\"190:20:30\",\"2024-01-02\",\"2024-01-02T03:04:05Z\",\"tRuE\",\"0o8\",\"1e\",\"0X10\",\"-0x1\"]").as_array()
    for i in range(len(spellings)):
        assert yaml.load(spellings[i]) == expected[i]
        assert yaml.load("[" + spellings[i] + "]")[0] == expected[i]
    assert yaml.load("{1: a, true: b, null: c}") == json.loads("{\"1\":\"a\",\"true\":\"b\",\"null\":\"c\"}")
    assert yaml.load("0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF") == yaml.load("340282366920938463463374607431768211455")
    for s in [".nan", ".NaN", ".NAN"]:
        match yaml.load(s):
            case JsonValue.Float(f):
                assert math.isnan(f)
            case _:
                assert False
    for s in [".inf", "+.Inf", ".INF", "1e400"]:
        match yaml.load(s):
            case JsonValue.Float(f):
                assert math.isinf(f) and f > 0.0
            case _:
                assert False
    match yaml.load("-.Inf"):
        case JsonValue.Float(f):
            assert math.isinf(f) and f < 0.0
        case _:
            assert False
    print("core scalar schema passed")

def yaml_dump_rejects[T](T value):
    bool caught = False
    try:
        yaml.dump(value)
    except yaml.YAMLError as e:
        assert e.problem.startswith("yaml.dump: ")
        assert e.lineno == 0 and e.colno == 0
        caught = True
    assert caught

def case_yaml_dump():
    list[str] strings = [
        "a: b",
        "#x",
        "x #y",
        " a ",
        "- a",
        "[a]",
        "{a}",
        "\"a\"",
        "'a'",
        "don't",
        "a: 1\nadmin",
        "true",
        "123",
        "null",
        "*a",
        "&a",
        "!a",
        "%a",
        "@a",
        "|",
        ">",
        "with\ttab",
        "",
        "hé😀",
        "x" * 1200,
    ]
    for cp in [0, 31, 127, 128, 132, 133, 134, 159, 8232, 8233, 65279, 65534, 65535]:
        strings.append(str(chr(cp)))
    for s in strings:
        JsonValue scalar = JsonValue.Str(s)
        JsonValue mapping = JsonValue.Object({s: scalar})
        JsonValue sequence = JsonValue.Array([scalar, mapping])
        for v in [scalar, mapping, sequence]:
            assert yaml.load(yaml.dump(v)) == v
            assert yaml.load(yaml.dump(v, default_flow_style=True)) == v
            assert yaml.load(yaml.dump(v, allow_unicode=True, indent=4)) == v
    auto v = yaml.load("{z: é, a: [one, two], b: {}}")
    assert yaml.dump(v, allow_unicode=True, indent=4, explicit_start=True, explicit_end=True) == "---\n\"a\":\n    - \"one\"\n    - \"two\"\n\"b\": {}\n\"z\": \"é\"\n...\n"
    assert yaml.dump(v, default_flow_style=True) == "{\"a\": [\"one\", \"two\"], \"b\": {}, \"z\": \"\\xE9\"}\n"
    assert yaml.load(yaml.dump(v, sort_keys=False)) == v
    auto wrapped = JsonValue.Str(
        "repeated word  with   spaces,  é 😀 and a second line\n",
    )
    assert "\\\n" in yaml.dump(wrapped, width=12)
    assert yaml.load(yaml.dump(wrapped, width=12)) == wrapped
    assert yaml.dump(JsonValue.Float(1e100)) == "1.0e+100\n"
    assert yaml.dump(JsonValue.Float(1e-7)) == "1.0e-07\n"
    assert yaml.load("1.0e-07") == JsonValue.Float(1e-7)
    # The shared JSON encoder's failures are reported as YAML errors.
    yaml_dump_rejects(math.nan)
    yaml_dump_rejects([1.0, math.inf])
    yaml_dump_rejects({"x": -math.inf})
    list[float64] unbounded = [math.inf]
    yaml_dump_rejects(unbounded)
    try:
        yaml.dump({"x": math.inf})
        assert False
    except yaml.YAMLError as e:
        assert e.problem == "yaml.dump: float value must be finite"
    try:
        yaml.dump({"a": 1, "b": decimal.Decimal("0.1")})
        assert False
    except yaml.YAMLError as e:
        assert "Decimal has no YAML core type" in e.problem
    assert yaml.dump((1, "a", 2.5)) == "- 1\n- \"a\"\n- 2.5\n"
    assert yaml.dump(yaml.load(".nan")) == ".nan\n"
    assert yaml.dump(yaml.load(".inf")) == ".inf\n"
    assert yaml.dump(yaml.load("-.inf")) == "-.inf\n"
    for n in [0, 10]:
        bool bad_indent = False
        try:
            yaml.dump(JsonValue.Null, indent=n)
        except yaml.YAMLError:
            bad_indent = True
        assert bad_indent
    list[JsonValue] recursive = []
    auto cycle = JsonValue.Array(recursive)
    recursive.append(cycle)
    try:
        yaml.dump(cycle)
        assert False
    except yaml.YAMLError as e:
        assert "circular reference" in e.problem
    auto tree = yaml.load(yaml_nested(128, "compact"))
    assert yaml.load(yaml.dump(tree)) == tree
    try:
        yaml.dump(JsonValue.Array([tree]))
        assert False
    except yaml.YAMLError as e:
        assert "nesting exceeds" in e.problem
    print("dump round-trips and limits passed")

def yaml_parse_any[T](T source) -> JsonValue:
    return yaml.load(stream=source)

def case_yaml_streams():
    auto docs = yaml.safe_load_all(stream="---\n...\n--- { a: 1 }\n---\n- 2\n")
    assert len(docs) == 3
    assert docs[0] == JsonValue.Null and docs[1] == json.loads("{\"a\":1}") and docs[2] == json.loads("[2]")
    assert len(yaml.load_all("# empty\n")) == 0
    assert yaml.dump_all([]) == ""
    assert yaml.safe_load(stream="a: 1") == docs[1]
    assert yaml.safe_load(s="a: 1") == docs[1]
    assert yaml.safe_dump(v=docs[1]) == yaml.dump(docs[1])
    auto native = {"count": 3, "port": 80}
    assert yaml.load(y.safe_dump(data=native)) == json.loads("{\"count\":3,\"port\":80}")
    assert yaml.load(yaml.dump({"answer": 42})) == json.loads("{\"answer\":42}")
    assert yaml.load(yaml.dump(None)) == JsonValue.Null
    auto text = io.StringIO("skip")
    text.seek(4)
    yaml.dump_all(stream=text, documents=docs, explicit_end=True)
    text.seek(4)
    assert yaml.load_all(text) == docs
    auto binary = io.BytesIO()
    yaml.safe_dump_all(docs, binary, explicit_start=True)
    binary.seek(0)
    assert yaml.safe_load_all(binary) == docs
    with fs.temp_file(binary=True) as binary_file:
        yaml.dump(docs[1], stream=binary_file)
        binary_file.seek(0)
        assert yaml.load(binary_file) == docs[1]
    with fs.temp_file() as temp:
        yaml.dump(docs[1], stream=temp)
        temp.flush()
        with open(temp.name, "r") as f:
            assert yaml.safe_load(io.reader(f.fileno())) == docs[1]
        with open(temp.name, "r") as f:
            assert yaml.safe_load(io.lines(io.reader(f.fileno()))) == docs[1]
        # A reader keeps its type when it is passed by keyword, unwrapped from an
        # Optional, or passed through a generic function.
        with open(temp.name, "r") as f:
            assert yaml.load(stream=io.reader(f.fileno())) == docs[1]
        with open(temp.name, "r") as f:
            assert yaml.safe_load(stream=io.reader(f.fileno())) == docs[1]
        with open(temp.name, "r") as f:
            assert yaml.load_all(stream=io.reader(f.fileno())) == [docs[1]]
        with open(temp.name, "r") as f:
            assert yaml.safe_load_all(stream=io.reader(f.fileno())) == [docs[1]]
        with open(temp.name, "r") as f:
            Optional[io.Reader] unwrapped = Optional.Some(io.reader(f.fileno()))
            assert yaml.load(unwrapped.unwrap()) == docs[1]
        with open(temp.name, "r") as f:
            Optional[io.Reader] matched = Optional.Some(io.reader(f.fileno()))
            match matched:
                case Optional.Some(r):
                    assert yaml.load(r) == docs[1]
                case _:
                    assert False
        with open(temp.name, "r") as f:
            list[io.Reader] readers = [io.reader(f.fileno())]
            assert yaml_parse_any(readers[0]) == docs[1]
        assert yaml_parse_any(b"a: 1") == docs[1]
    bool caught = False
    try:
        yaml.load_all("--- ok\n--- [")
    except yaml.YAMLError as e:
        assert e.lineno == 2 and e.colno == 6
        caught = True
    assert caught
    print("multi-document and stream APIs passed")

@derive(Yaml)
struct YamlSpecialValues:
    float64 reading
    Optional[float64] other
    str label
    list[str] names
    dict[str, float64] keyed

def case_yaml_derived_scalars():
    str unusual = "left" + str(chr(133)) + str(chr(0)) + str(chr(65534)) + "😀"
    auto src = YamlSpecialValues(
        math.inf,
        Optional.Some(-math.inf),
        unusual,
        [unusual],
        {unusual: math.nan},
    )
    auto decoded = YamlSpecialValues.from_yaml(src.to_yaml())
    assert decoded.reading == math.inf
    assert decoded.other.unwrap() == -math.inf
    assert decoded.label == unusual and decoded.names[0] == unusual
    assert math.isnan(decoded.keyed[unusual])
    print("derived YAML round-trips passed")

def main():
    print("== case: yaml_derive_optional ==")
    c0_main()
    print("== case: yaml_dump_load ==")
    c1_main()
    print("== case: yaml_flow ==")
    c2_main()
    print("== case: yaml_load_config ==")
    c3_main()
    print("== case: yaml_load_gc_1799 ==")
    c4_main()
    case_yaml_depth()
    case_yaml_parser()
    case_yaml_schema()
    case_yaml_dump()
    case_yaml_streams()
    case_yaml_derived_scalars()
