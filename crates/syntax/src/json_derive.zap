# Built-in `@derive(Json)`, as a library `@derivable` codec (E5, #1558, epic
# #1551). `@derive(Json)` is sugar for deriving both `__JsonDeriveEncode` (an instance
# `to_json(self) -> str`) and `__JsonDeriveDecode` (an associated `from_json(str) ->
# Self`), each a single-method trait with its own generator. The generators are
# plain Zap over the source-accessible JSON DOM (`JsonValue`, `json.dumps` /
# `json.loads`) plus `reflect.*`; they replace the retired compiler codegen
# (`gen_json_*` / `gen_open_enum_json`) and reproduce it byte-for-byte.
#
# Injected into a module only when it routes a `@derive(Json)` (#1596), so a
# program that does not derive Json is unaffected.
#
# --- One codec, type-driven (#2256 / #2257). There is a SINGLE recursive
# (encode, decode) pair — `__json_enc` / `__json_dec` — that is the one source of
# truth for how every type maps to JSON: all integer widths, both float widths,
# `bool`, `str`, `bytes` (base64), `DateTime`, `list`, `dict`, `Optional`, and a
# nested derived struct / enum (through its own generator). The `__derive_json_to`
# / `__derive_json_from` field loops are THIN wrappers: for each field they call
# the codec on the field's type. `Optional` carries NO per-type knowledge — the
# codec just checks `is_some` and recurses into the payload — so every type the
# codec supports is automatically supported under `Optional` / `list` / `dict`,
# with no parallel allowlist to keep in sync.
#
# The one value a type alone does not fix is a `DateTime`'s wire form (epoch
# seconds vs ISO-8601), chosen per field by a `@json(timestamp=…)` attribute. The
# field loop reads that attribute and threads the chosen format into the codec as
# a plain `str tsfmt` argument (default `"epoch"`); the `DateTime` arm reads it.
# A `DateTime` reached under a `list` / `dict` has no field to carry the attribute,
# so the container arms recurse with the `"epoch"` default — a `list[DateTime]`
# therefore (de)serializes as epoch numbers, identical to a bare `DateTime` field
# with no attribute (#2256).

interface __JsonDeriveEncode:
    def to_json(self) -> str

interface __JsonDeriveDecode:
    def from_json(str s) -> Self

# --- DOM readers (plain helpers; no comptime, so they specialize normally).
# The DOM now carries every integer as an arbitrary-precision `bigint` (#1806).
# A fixed-width field narrows it here: within range this is exact, and a value
# that does not fit the field's width raises a catchable `ValueError` (from
# `int64(bigint)`) rather than silently returning a wrong number. (A uint64 field
# whose value exceeds int64 range is the one case this cannot represent — see the
# bigint↔unsigned note in the ADR; it raises rather than corrupt.)
def __json_rd_int(JsonValue v) -> int64:
    match v:
        case JsonValue.Int(i):
            return int64(i)
        case _:
            return 0

def __json_rd_str(JsonValue v) -> str:
    match v:
        case JsonValue.Str(x):
            return x
        case _:
            return ""

def __json_rd_bool(JsonValue v) -> bool:
    match v:
        case JsonValue.Bool(b):
            return b
        case _:
            return False

def __json_rd_float(JsonValue v) -> float64:
    return __json_as_float(v)

def __json_get(dict[str, JsonValue] m, str k) -> JsonValue:
    if k in m:
        return m[k]
    return JsonValue.Null

# --- The one recursive codec (#2256 / #2257). `tsfmt` selects a `DateTime`'s wire
# form (`"epoch"` default, or `"iso8601"`); it is read only by the `DateTime` arm
# and ignored by every other type, so a caller that cannot carry the per-field
# `@json(timestamp=…)` attribute (a `list` / `dict` element) passes `"epoch"`.
#
# Dispatch is a comptime-constant `if`/`elif` chain on `reflect.type_info(T)`: for
# each monomorphization exactly one arm is live and the rest are pruned, so a
# scalar instantiation never synthesizes a container op, and — crucially (#2233) —
# the `Optional`-only `is_some` / `unwrap` / `Some` / `None` of the `optional` arm
# are synthesized ONLY when `T` is actually an `Optional`.
# The encoder counts the JSON containers it has opened (`depth`). Like the JSON
# writer and reader it allows 128 levels; past that it raises ValueError
# instead of exhausting the native stack, which is also how a record graph that
# refers to itself ends (#1802).
def __json_enc_level(int64 depth):
    if depth >= 128:
        raise ValueError("json.dumps: nesting exceeds 128 or the value contains a circular reference")

def __json_enc[T](T x, str tsfmt, int64 depth) -> str:
    if reflect.type_info(T).name == "int64":
        # Every integer width serializes as its exact decimal text (#1806). Going
        # through `str(x)` renders each width with its own signedness directly —
        # in particular a `uint64` above int64 range stays its true unsigned value
        # (the old `int64(x)` cast silently wrapped it to a negative). The result
        # is byte-identical to the retired `json.dumps(JsonValue.Int(x))` for
        # every value that path rendered correctly.
        return str(x)
    elif reflect.type_info(T).name == "int32":
        return str(x)
    elif reflect.type_info(T).name == "int16":
        return str(x)
    elif reflect.type_info(T).name == "int8":
        return str(x)
    elif reflect.type_info(T).name == "uint64":
        return str(x)
    elif reflect.type_info(T).name == "uint32":
        return str(x)
    elif reflect.type_info(T).name == "uint16":
        return str(x)
    elif reflect.type_info(T).name == "uint8":
        return str(x)
    elif reflect.type_info(T).name == "str":
        return json.dumps(JsonValue.Str(x))
    elif reflect.type_info(T).name == "bool":
        return json.dumps(JsonValue.Bool(x))
    elif reflect.type_info(T).name == "float64":
        return json.dumps(JsonValue.Float(x))
    elif reflect.type_info(T).name == "float32":
        return json.dumps(JsonValue.Float(float64(x)))
    elif reflect.type_info(T).name == "bytes":
        # `bytes` encodes as a base64 (standard alphabet, padded) JSON string,
        # the identical representation a top-level `bytes` field uses (#346 /
        # D-0086); carrying it here makes it composable under a container /
        # `Optional` the same way a scalar is (#2228 / #2230).
        return json.dumps(JsonValue.Str(base64.encode(x)))
    elif reflect.type_info(T).name == "DateTime":
        # The one type whose wire form is not a function of the type alone: epoch
        # seconds (a JSON number, the default) or an ISO-8601 string, selected by
        # the `tsfmt` the field loop threaded in from `@json(timestamp=…)` (#2228).
        # Under a `list` / `dict` there is no field attribute, so `tsfmt` is the
        # `"epoch"` default the container arm passes (#2256).
        if tsfmt == "iso8601":
            return json.dumps(JsonValue.Str(datetime.format(x)))
        else:
            return str(datetime.to_timestamp(x))
    elif reflect.type_info(T).kind.name == "optional":
        # `Optional` is transparent: unwrap and recurse on the payload. A nested
        # `Optional[Optional[T]]` has no unambiguous JSON encoding (absent / null /
        # `Some(None)` collapse), so it is a clean, self-describing reject; the
        # field loop rejects a field-level nested Optional with the field's span,
        # this backs it for a nested Optional reached under a container.
        if reflect.type_info(T).inner.kind.name == "optional":
            comptime.error("@derive(Json): unsupported Optional payload (nested Optional[Optional[T]])")
        if x.is_some():
            return __json_enc[reflect.type_info(T).inner](x.unwrap(), tsfmt, depth)
        else:
            # Element position (`list[Optional[T]]`): `None` is a JSON `null`. The
            # field-level `None` (which omits the key) is the field loop's job.
            return "null"
    elif reflect.type_info(T).kind.name == "list":
        __json_enc_level(depth)
        list[str] parts = []
        for y in x:
            parts.append(__json_enc[reflect.type_info(T).elem](y, "epoch", depth + 1))
        return "[" + ",".join(parts) + "]"
    elif reflect.type_info(T).kind.name == "dict":
        __json_enc_level(depth)
        list[str] entries = []
        for k, v in x.items():
            entries.append(json.dumps(JsonValue.Str(k)) + ":" + __json_enc[reflect.type_info(T).value](v, "epoch", depth + 1))
        return "{" + ",".join(entries) + "}"
    else:
        # A nested derived struct / enum: through its own generator. Two shapes have
        # no JSON mapping and are not supported; both are hard compile rejects, never
        # a silent mis-encode. `set[...]` is not reflectable (`reflect.type_info` has
        # no `set` shape) so it is refused by the `reflect.type_info(T)` query above
        # with a clean `ZAP7003`. A `tuple[...]` does not substitute into this generic
        # codec (a core mono limit on tuple type-args), so a tuple field fails to
        # compile with a type error rather than a one-line message — a follow-up once
        # tuple type-args monomorphize; both occur in zero generated clients.
        return __derive_json_to_at[T](x, depth)

def __json_dec[T](JsonValue v, str tsfmt) -> T:
    if reflect.type_info(T).name == "int64":
        return __json_rd_int(v)
    elif reflect.type_info(T).name == "int32":
        return int32(__json_rd_int(v))
    elif reflect.type_info(T).name == "int16":
        return int16(__json_rd_int(v))
    elif reflect.type_info(T).name == "int8":
        return int8(__json_rd_int(v))
    elif reflect.type_info(T).name == "uint64":
        return uint64(__json_rd_int(v))
    elif reflect.type_info(T).name == "uint32":
        return uint32(__json_rd_int(v))
    elif reflect.type_info(T).name == "uint16":
        return uint16(__json_rd_int(v))
    elif reflect.type_info(T).name == "uint8":
        return uint8(__json_rd_int(v))
    elif reflect.type_info(T).name == "str":
        return __json_rd_str(v)
    elif reflect.type_info(T).name == "bool":
        return __json_rd_bool(v)
    elif reflect.type_info(T).name == "float64":
        return __json_rd_float(v)
    elif reflect.type_info(T).name == "float32":
        return float32(__json_rd_float(v))
    elif reflect.type_info(T).name == "bytes":
        # Symmetric with encode: a base64 JSON string decodes back to the exact
        # bytes. A non-string JSON value base64-decodes `""` (→ empty bytes).
        return base64.decode(__json_rd_str(v))
    elif reflect.type_info(T).name == "DateTime":
        if tsfmt == "iso8601":
            return datetime.parse(__json_rd_str(v))
        else:
            return datetime.from_timestamp(__json_rd_int(v))
    elif reflect.type_info(T).kind.name == "optional":
        if reflect.type_info(T).inner.kind.name == "optional":
            comptime.error("@derive(Json): unsupported Optional payload (nested Optional[Optional[T]])")
        # Element position: a JSON `null` is `None`, anything else is `Some(decode)`.
        # The field loop handles a field-level `Optional` (absent key OR null → None).
        match v:
            case JsonValue.Null:
                return Optional.None
            case _:
                return Optional.Some(__json_dec[reflect.type_info(T).inner](v, tsfmt))
    elif reflect.type_info(T).kind.name == "list":
        auto acc = reflect.construct(T)
        match v:
            case JsonValue.Array(xs):
                for jv in xs:
                    acc.append(__json_dec[reflect.type_info(T).elem](jv, "epoch"))
            case _:
                pass
        return acc
    elif reflect.type_info(T).kind.name == "dict":
        auto dacc = reflect.construct(T)
        match v:
            case JsonValue.Object(fs):
                for k in fs.keys():
                    dacc[k] = __json_dec[reflect.type_info(T).value](fs[k], "epoch")
            case _:
                pass
        return dacc
    else:
        # Nested derived struct / enum (through its generator). `set[...]` /
        # `tuple[...]` are hard rejects, as in encode: set is refused by
        # `reflect.type_info` (clean `ZAP7003`), a tuple field fails to compile
        # (tuple type-args do not monomorphize into this codec). Zero live uses.
        return __derive_json_from[T](json.dumps(v))

# --- Encode: a struct to a field-ordered JSON object, or an open string enum to
# its name / carried value. Byte-identical to the retired built-in. Every field
# routes through the one codec (`__json_enc`); the only field-level special case
# is reading the `@json(timestamp=…)` attribute and threading it in as `tsfmt`.
@derivable(__JsonDeriveEncode)
def __derive_json_to[T](T value) -> str:
    return __derive_json_to_at[T](value, 0)

# The generator body, at a container depth (see `__json_enc_level`).
def __derive_json_to_at[T](T value, int64 depth) -> str:
    if reflect.type_info(T).kind.name == "enum":
        str out = "null"
        match value:
            case comptime vv in reflect.type_info(T).variants as payload:
                if len(vv.fields) == 0:
                    out = json.dumps(JsonValue.Str(vv.name))
                else:
                    out = json.dumps(JsonValue.Str(reflect.field(payload, comptime 0)))
        return out
    else:
        __json_enc_level(depth)
        list[str] parts = []
        comptime for f in reflect.type_info(T).fields:
            # The per-field `DateTime` wire form, read once and threaded into the
            # codec. Default `"epoch"`; `@json(timestamp="iso8601")` selects ISO-8601.
            # Computed for every field (the codec ignores it unless a `DateTime` is
            # reached, directly or directly under `Optional`).
            str tsfmt = "epoch"
            comptime for a in f.attrs:
                if a.name == "json":
                    comptime for arg in a.args:
                        if arg.is_named:
                            if arg.name == "timestamp":
                                tsfmt = arg.value
            if f.ty.kind.name == "optional":
                # A field-level `Optional`: omit the key when `None`, otherwise emit
                # the payload through the one codec. A nested `Optional[Optional[T]]`
                # payload is a clean reject (no unambiguous JSON form), pointed at the
                # field's declaration. `is_some` / `unwrap` are synthesized only in the
                # final `else` of this `optional`-guarded branch, never on a
                # non-Optional field (#2233).
                if f.ty.inner.kind.name == "optional":
                    comptime.error(f.span, "@derive(Json): unsupported Optional payload (nested Optional[Optional[T]])")
                else:
                    auto ov = reflect.field(value, comptime f.index)
                    if ov.is_some():
                        parts.append("\"" + f.name + "\":" + __json_enc[f.ty.inner](ov.unwrap(), tsfmt, depth + 1))
            else:
                parts.append("\"" + f.name + "\":" + __json_enc[f.ty](reflect.field(value, comptime f.index), tsfmt, depth + 1))
        return "{" + ",".join(parts) + "}"

# --- Decode: a JSON document to a struct (zero-construct + per-field set), or an
# open string enum (match the JSON string to a known variant, else Unknown). Every
# field routes through the one codec (`__json_dec`); a field-level `Optional`
# decodes an absent key OR an explicit JSON null to `None`, otherwise `Some(decode)`.
@derivable(__JsonDeriveDecode)
def __derive_json_from[T](str s) -> T:
    if reflect.type_info(T).kind.name == "enum":
        str nm = ""
        match json.loads(s):
            case JsonValue.Str(x):
                nm = x
            case _:
                nm = ""
        comptime for v in reflect.type_info(T).variants:
            if len(v.fields) == 0:
                if nm == v.name:
                    return reflect.construct_variant(T, comptime v.index)
        comptime for v in reflect.type_info(T).variants:
            if len(v.fields) == 1:
                return reflect.construct_variant(T, comptime v.index, nm)
        return reflect.construct_variant(T, comptime 0)
    else:
        auto out = reflect.construct(T)
        dict[str, JsonValue] m = {}
        match json.loads(s):
            case JsonValue.Object(fields):
                m = fields
            case _:
                m = {}
        comptime for f in reflect.type_info(T).fields:
            str tsfmt = "epoch"
            comptime for a in f.attrs:
                if a.name == "json":
                    comptime for arg in a.args:
                        if arg.is_named:
                            if arg.name == "timestamp":
                                tsfmt = arg.value
            if f.ty.kind.name == "optional":
                # An absent key OR an explicit JSON null leaves the field at the
                # `None` the zero-construct gave it; any other value is
                # `Some(decode payload)` through the one codec. A nested
                # `Optional[Optional[T]]` payload is the clean reject (symmetric with
                # encode). `Some` lives only in the final `else` of this guarded branch.
                if f.ty.inner.kind.name == "optional":
                    comptime.error(f.span, "@derive(Json): unsupported Optional payload (nested Optional[Optional[T]])")
                else:
                    auto jf = __json_get(m, f.name)
                    match jf:
                        case JsonValue.Null:
                            pass
                        case _:
                            reflect.set_field(out, comptime f.index, Optional.Some(__json_dec[f.ty.inner](jf, tsfmt)))
            else:
                reflect.set_field(out, comptime f.index, __json_dec[f.ty](__json_get(m, f.name), tsfmt))
        return out
