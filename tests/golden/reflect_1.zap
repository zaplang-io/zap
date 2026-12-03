# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 5 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: reflect_attr_1731 ===
# Runtime-name getattr/setattr/hasattr over an `@reflect` type (epic #1724,
# issue #1731, decisions/lang/1724-any-type.md point 10). The attribute name is
# a runtime `str` and the value crosses the dynamic boundary as `Any`. A miss
# raises a catchable `AttributeError` (flat `⊂ Exception`).
@reflect
struct Point:
    float64 x
    float64 y
    str label

def c0_main():
    Point p = Point(1.0, 2.0, "origin")

    # getattr with a RUNTIME name (bound to a variable, not a literal), unboxed
    # to the field's static type.
    str fx = "x"
    print(getattr(p, fx) as float64)
    print(getattr(p, "label") as str)

    # hasattr: present (runtime and literal name) and absent.
    print(hasattr(p, "y"))
    print(hasattr(p, fx))
    print(hasattr(p, "z"))

    # setattr stores through the field table; read it back, and confirm the
    # literal-name field access sees the same mutation.
    setattr(p, "x", Any(10.0))
    setattr(p, "label", Any("moved"))
    print(getattr(p, "x") as float64)
    print(p.label)

    # Miss -> catchable AttributeError, by its own type and by the base.
    try:
        Any vz = getattr(p, "z")
        print(vz as float64)
    except AttributeError as e:
        print(e)
    try:
        setattr(p, "w", Any(0.0))
        print("unreachable")
    except Exception:
        print("base caught")

# === case: reflect_construct_build ===
# #1454 (E4 enabler): the reflect value-construction + field-write surface — the
# write-counterpart of `reflect.field` read (#1252). A `@derivable` generator
# zero-constructs a value of T with `reflect.construct(T)`, writes each field with
# `reflect.set_field(out, comptime f.index, …)` (which desugars to the ordinary
# field assignment `out.<name> = …`), then reads the fields back. This is the
# primitive a codec decoder builds on. (The generator returns a scalar rather than
# `Self` only to avoid an unrelated pre-existing gap in derived-method `Self`
# returns, #1455.)
@derivable(Build)
def _derive_build[T](T self, list[int64] src) -> int64:
    auto out = reflect.construct(T)
    comptime for f in reflect.type_info(T).fields:
        reflect.set_field(out, comptime f.index, src[comptime f.index])
    int64 total = 0
    comptime for f in reflect.type_info(T).fields:
        total = total + reflect.field(out, comptime f.index)
    return total

interface Build:
    def build(self, list[int64] src) -> int64

@derive(Build)
struct P:
    int64 x
    int64 y
    int64 z

def c1_main():
    auto seed = P(0, 0, 0)
    print(seed.build([10, 20, 30]))

# === case: reflect_construct_enum_and_nested ===
# #1603 + #1608: `reflect.construct` widenings that complete the DECODE side of a
# recursive library codec.
#   * #1603 — `reflect.construct(T)` zero-inits an ENUM-typed field to the enum's
#     first variant (an enum has no natural zero; the decoder overwrites it).
#   * #1608 — `reflect.construct` of a CONTAINER type builds a TYPED empty
#     collection (`list[E]()` / `dict[K,V]()` / `set[E]()`), so `auto acc =
#     reflect.construct(E)` pins the element type and a recursive decoder can
#     append into it. With #1604 (reflected type args) this lets a library codec
#     DECODE nested collections of arbitrary depth, round-tripping with encode.
#
# Gated by the CI LLVM-18 matrix (`zap ir` proves lowering locally).

def _rd_int(JsonValue v) -> int64:
    match v:
        case JsonValue.Int(i):
            return int64(i)
        case _:
            return 0

# Recursive element encoder (list nesting, scalar leaf).
def _enc[E](E x) -> str:
    if reflect.type_info(E).name == "int64":
        return json.dumps(JsonValue.Int(x))
    elif reflect.type_info(E).kind.name == "list":
        list[str] parts = []
        for y in x:
            parts.append(_enc[reflect.type_info(E).elem](y))
        return "[" + ",".join(parts) + "]"
    else:
        comptime.error("unsupported")

# Recursive element decoder: a scalar leaf, or a `list` built into a TYPED empty
# container (#1608) that recursion appends into.
def _dec[E](JsonValue v) -> E:
    if reflect.type_info(E).name == "int64":
        match v:
            case JsonValue.Int(i):
                return int64(i)
            case _:
                return 0
    elif reflect.type_info(E).kind.name == "list":
        auto acc = reflect.construct(E)
        match v:
            case JsonValue.Array(xs):
                for jv in xs:
                    acc.append(_dec[reflect.type_info(E).elem](jv))
            case _:
                pass
        return acc
    else:
        comptime.error("unsupported")

def _arr(dict[str, JsonValue] m, str k) -> JsonValue:
    if k in m:
        return m[k]
    return JsonValue.Array([])

@derivable(NEnc)
def _derive_nenc[T](T value) -> str:
    list[str] parts = []
    comptime for f in reflect.type_info(T).fields:
        parts.append(
            "\"" + f.name + "\":" + _enc[f.ty](reflect.field(value, comptime f.index)),
        )
    return "{" + ",".join(parts) + "}"

@derivable(NDec)
def _derive_ndec[T](str s) -> T:
    auto out = reflect.construct(T)
    dict[str, JsonValue] m = {}
    match json.loads(s):
        case JsonValue.Object(fields):
            m = fields
        case _:
            m = {}
    comptime for f in reflect.type_info(T).fields:
        if f.ty.kind.name == "list":
            reflect.set_field(out, comptime f.index, _dec[f.ty](_arr(m, f.name)))
        elif f.ty.name == "int64":
            reflect.set_field(out, comptime f.index, _rd_int(m[f.name]))
        elif f.ty.kind.name == "enum":
            # #1603: the enum field was zero-initialized by `reflect.construct`
            # (its first variant); a full enum decode is a codec concern, not this
            # reflect.construct proof — leave the constructed base.
            pass
        else:
            comptime.error("unsupported field")
    return out

interface NEnc:
    def nenc(self) -> str

interface NDec:
    def ndec(str s) -> Self

# #1608: nested-collection round-trip.
@derive(NEnc, NDec)
struct Grid:
    list[list[int64]] g

# #1603: a struct with an enum field must `reflect.construct` (zero-init the enum
# field to its first variant) and decode the rest.
enum Tag:
    A
    B
    C

@derive(NDec)
struct Holder:
    int64 n
    Tag t

def c2_main():
    # Nested-list round-trip: decode(encode(x)) recovers the structure.
    auto src = Grid([[1, 2], [3]])
    auto rt = Grid.ndec(src.nenc())
    print(rt.g[0][1] == 2)
    print(rt.g[1][0] == 3)
    print(len(rt.g) == 2)
    print(len(rt.g[0]) == 2)

    # A struct with an enum field decodes (the enum field zero-inits, #1603).
    auto h = Holder.ndec("{\"n\":5}")
    print(h.n == 5)
    match h.t:
        case Tag.A:
            print(True)
        case _:
            print(False)

# === case: reflect_construct_generic ===
# #1561: `reflect.construct(T)` where `T` resolves to a generic struct instance
# (`Pair[int64, str]`) zero-constructs that monomorphized instance — the generic
# counterpart of the non-generic `reflect.construct` (#1454/#1490). Each field is
# zero-built with the instance's type arguments substituted in (`A := int64`,
# `B := str`), so a decoder can build a generic-struct base before populating it.
#
# Gated by the CI LLVM-18 matrix (Docker/LLVM down; `zap ir` proves lowering).

@derivable(Mk)
def _derive_mk[T](str s) -> T:
    return reflect.construct(T)

interface Mk:
    def mk(str s) -> Self

struct Pair[A, B]:
    A a
    B b

def c3_main():
    # `Pair[int64, str]`: a -> 0 (int zero), b -> "" (str zero).
    auto p = _derive_mk[Pair[int64, str]]("")
    print(p.a == 0)
    print(p.b == "")
    # A second, distinct instantiation zero-builds independently.
    auto q = _derive_mk[Pair[str, int64]]("")
    print(q.a == "")
    print(q.b == 0)

# === case: reflect_params ===
# Golden fixture: function/callable parameter reflection (I#458, D-0089).
#
# #26/D-0036 shipped struct/type reflection and #457/D-0087 keyed it to functions;
# both expose only decorator/annotation names. #458 adds *signature* reflection —
# a function/callable's parameter names, declared types, defaults, and per-param
# annotations — the substrate FastAPI-style typed injection and `Depends(...)` DI
# need (fastzap#7). All queries are string-keyed like reflect_has/reflect_names:
# the owner is a function name (top-level `def`) or "Type.method".
#
#   reflect_params(owner)              -> comma-joined param names (decl order)
#   reflect_sig(owner)                 -> readable one-line signature
#   reflect_param_type(owner, p)       -> rendered declared type ("" if untyped)
#   reflect_param_has_default(owner,p) -> bool
#   reflect_param_annotations(owner,p) -> comma-joined annotation names ("" none)
#
# A *declared* annotation on a parameter (`@Inject` below) is recorded as
# reflectable metadata (the fn-level model, extended to params); the implicit
# `self` receiver is excluded.

annotation Inject:
    str service = ""

struct Svc:
    int64 n

    def handle(self, int64 id, str q = "x") -> int64:
        return id

def plain(int64 a, int64 b) -> int64:
    return a + b

def greet(str name, @Inject Svc dep, int64 times = 3) -> str:
    return name

def c4_main():
    # Plain function: names + signature, no defaults.
    print(reflect_params("plain"))
    print(reflect_sig("plain"))

    # Annotated + defaulted function.
    print(reflect_params("greet"))
    print(reflect_sig("greet"))
    print(reflect_param_type("greet", "name"))
    print(reflect_param_type("greet", "dep"))
    print(reflect_param_annotations("greet", "dep"))
    if reflect_param_has_default("greet", "times"):
        print("times has default")
    if not reflect_param_has_default("greet", "name"):
        print("name has no default")

    # Struct method: keyed "Type.method"; self excluded.
    print(reflect_params("Svc.handle"))
    print(reflect_sig("Svc.handle"))

    # Unknown owner / param: empty + false.
    print(reflect_params("missing"))
    if not reflect_param_has_default("greet", "nope"):
        print("nope not found")

def main():
    print("== case: reflect_attr_1731 ==")
    c0_main()
    print("== case: reflect_construct_build ==")
    c1_main()
    print("== case: reflect_construct_enum_and_nested ==")
    c2_main()
    print("== case: reflect_construct_generic ==")
    c3_main()
    print("== case: reflect_params ==")
    c4_main()
