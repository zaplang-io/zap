# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: comptime_early_return_fold ===
# #1686: a comptime-folded early `return` must not drag the statements that
# textually followed the folded `if` into the taken path. The supported
# specialization returns immediately; the fallback `raise` / side effect that
# came after the `if` is unreachable there and must not run. The unsupported
# specialization still reaches that fallback.

# Supported type returns its value; unsupported raises. In `resolve$str` the
# trailing `raise` must be dropped, so the supported call returns cleanly.
def resolve[T](T value) -> T:
    if reflect.type_info(T).name == "str":
        return value
    raise ValueError("unsupported")

# A side effect (not a raise) after the early return: it must not run on the
# supported path, and must run on the fallback path.
def describe[T](T value) -> str:
    if reflect.type_info(T).name == "str":
        return "supported"
    print("fallback-ran")
    return "unsupported"

def c0_main():
    # Supported: returns "ok", prints no fallback side effect.
    print(resolve("ok"))
    # Supported describe: "supported", and "fallback-ran" must NOT appear.
    print(describe("hi"))
    # Unsupported describe: side effect runs, then "unsupported".
    print(describe(5))
    # Unsupported resolve raises; caught here.
    try:
        auto n = resolve(7)
        print(n)
    except ValueError:
        print("caught")

# === case: comptime_for_fields ===
# Golden fixture: the `comptime for` surface over `reflect.type_info(T).fields`
# (E2/E3 compile-time reflection, #1298 / epic #1296). The loop is
# compile-time-unrolled over `Point`'s two declared fields, and each
# `reflect.field(p, comptime f.index)` desugars to a typed, unboxed field access
# (`p.x` / `p.y`). So this prints the two field values in declaration order —
# the same on every arch/GC. End-to-end proof that the parsed comptime surface
# runs through sema, mono unrolling, lowering and codegen.
struct Point:
    int64 x
    int64 y

def c1_main():
    auto p = Point(10, 20)
    comptime for f in reflect.type_info(Point).fields:
        print(reflect.field(p, comptime f.index))

# === case: comptime_kind_guard ===
# Golden fixture: a `@derive` generator that guards on a field's comptime kind
# and would abort with `comptime.error` on an unsupported (nested-struct) field
# (#1330). `Flat` has only primitive fields, so the `f.ty.kind.name == "struct"`
# guard is comptime-false for every field and prunes away (the guarded
# `comptime.error` is dead), leaving the generator to print each field. This
# exercises the wired comptime surface end-to-end: `comptime for` + a
# comptime-constant `if` resolved at specialization time + registry-backed
# `f.ty.kind` + `reflect.field`.

@derivable(Ser)
def _derive_ser[T](T value):
    comptime for f in reflect.type_info(T).fields:
        if f.ty.kind.name == "struct":
            comptime.error(f.span, "Ser: nested struct field unsupported")
        print(reflect.field(value, comptime f.index))

interface Ser:
    def ser(self)

@derive(Ser)
struct Flat:
    int64 a
    int64 b

def c2_main():
    auto x = Flat(10, 20)
    x.ser()

# === case: comptime_recursive_element_codec ===
# #1604: a derive generator can recurse into a container's ELEMENT type through
# a generic helper. Two comptime capabilities this proves, both over a plain
# generic helper (not just the top-level `@derivable` body):
#   1. `reflect.type_info(E)` resolves a type parameter `E` bound to a CONTAINER
#      (`list[int64]`), so a kind dispatch `if reflect.type_info(E).kind.name ==
#      "list"` folds and prunes in the helper (needs the full-type substitution,
#      not a name-only one).
#   2. `reflect.type_info(E).elem` resolves as an explicit TYPE ARGUMENT, so the
#      helper can recurse at the element type: `_enc_elem[reflect.type_info(E).elem](y)`.
#
# Together these let a library codec handle NESTED collections (`list[list[T]]`,
# `dict[str, list[T]]`, `list[dict[str, T]]`) of arbitrary depth — the built-in
# `@derive(Json)` nested-collection surface (#1533) — which a non-recursive
# generator cannot. This golden exercises the ENCODE direction (ordered, so the
# output bytes are deterministic). Gated by the CI LLVM-18 matrix.

# A recursive element encoder: a scalar leaf, or a `list` / `dict` that recurses
# into its element / value type named via `reflect.type_info(E).elem` / `.value`.
def _enc_elem[E](E x) -> str:
    if reflect.type_info(E).name == "int64":
        return json.dumps(JsonValue.Int(x))
    elif reflect.type_info(E).kind.name == "list":
        list[str] parts = []
        for y in x:
            parts.append(_enc_elem[reflect.type_info(E).elem](y))
        return "[" + ",".join(parts) + "]"
    elif reflect.type_info(E).kind.name == "dict":
        list[str] entries = []
        for k, v in x.items():
            entries.append(
                json.dumps(JsonValue.Str(k)) + ":" + _enc_elem[reflect.type_info(E).value](v),
            )
        return "{" + ",".join(entries) + "}"
    else:
        comptime.error("unsupported element type")

@derivable(NestEnc)
def _derive_nestenc[T](T value) -> str:
    list[str] parts = []
    comptime for f in reflect.type_info(T).fields:
        parts.append(
            "\"" + f.name + "\":" + _enc_elem[f.ty](reflect.field(value, comptime f.index)),
        )
    return "{" + ",".join(parts) + "}"

interface NestEnc:
    def nestenc(self) -> str

@derive(NestEnc)
struct N:
    list[list[int64]] grid
    dict[str, list[int64]] groups
    list[dict[str, int64]] rows

def c3_main():
    auto n = N([[1, 2], [3]], {"a": [4, 5]}, [{"x": 7}])
    # Nested arrays/objects recurse to arbitrary depth, in list order.
    print(
        n.nestenc() == "{\"grid\":[[1,2],[3]],\"groups\":{\"a\":[4,5]},\"rows\":[{\"x\":7}]}",
    )
    # A deeper nesting: list[list[list[int64]]] via a struct field.
    auto d = Deep([[[1], [2, 3]], [[4]]])
    print(d.nestenc() == "{\"cube\":[[[1],[2,3]],[[4]]]}")

@derive(NestEnc)
struct Deep:
    list[list[list[int64]]] cube

def main():
    print("== case: comptime_early_return_fold ==")
    c0_main()
    print("== case: comptime_for_fields ==")
    c1_main()
    print("== case: comptime_kind_guard ==")
    c2_main()
    print("== case: comptime_recursive_element_codec ==")
    c3_main()
