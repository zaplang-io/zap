# Zap Language Specification

**Version:** 0.3 (1.0 Stable set frozen — #206 / D-0076)
**Last updated:** 2026-10-27

This is the authoritative, examples-driven description of the Zap language.
Where this document and any implementation disagree, this document wins (until
amended). Significant changes go through a design doc in `design/` and are
recorded in `DECISIONS.md`. Unresolved items live in `OPEN-QUESTIONS.md`.

**Stability.** The 1.0 surface classification (Stable / Experimental / Internal)
is ratified by the spec-freeze audit (#206, D-0076); Appendix B carries the
per-section tier and `docs/STABILITY.md` §4.4 is the cross-surface source of
truth. The editorial `Version:` above is still `0.x` (the toolchain version in
`Cargo.toml` is authoritative, `docs/STABILITY.md` §2); it is reconciled to
`1.0` at the 1.0.0 **release** (#207), not at the freeze.

Zap is a statically typed, ahead-of-time compiled language with Python-like
readability, aimed at Python developers who need native performance.

---

## 1. Lexical structure

- **Encoding:** UTF-8 source. One file = one module; a directory = a package
  (D-0028).
- **Blocks:** indentation-based, like Python. A `:` introduces an indented
  block.
- **Comments:** `#` to end of line (no block comments). A docstring is a
  triple-quoted string as the first statement of a module/def.
- **Identifiers:** letters, digits, `_`; cannot start with a digit. A **leading
  `_`** marks a name private to its module (enforced, D-0028). Type keywords are
  reserved and cannot be identifiers.
- **Compilation unit:** whole-program AOT. Definitions may follow uses — **no
  forward declarations required** (D-0021).

### 1.1 Literals & line rules (Python-style, D-0041)

- **Integers:** `42`, `0x2A`, `0o52`, `0b101010`, with `_` grouping
  (`1_000_000`).
- **Floats:** `3.14`, `.5`, `1.`, `1e10`, `1.5e-3`.
- **Complex:** imaginary suffix `j` (`3 + 4j`).
- **Strings:** `'...'` and `"..."` are both strings; `'''...'''` / `"""..."""`
  are multiline; prefixes `r"..."` (raw), `b"..."` (bytes), `f"..."`
  (interpolation), and `rb`/`rf`; Python escape sequences.
- **Char:** no dedicated literal — obtain a `char` from `s[0]` or `char(...)`.
- **Lines:** newline ends a statement; `\` continues a line; lines continue
  implicitly inside `()` / `[]` / `{}`; `;` may separate statements on one line.
- **Indentation:** spaces, consistent per block; no tab/space mixing.

## 2. Program entry (D-0021, D-0090)

A compiled Zap program runs from `def main()`. Executable statements are not
allowed at module scope, in either the entry module or imported modules; move
them into `main` (or another function). A bare, non-f-string string literal as
the first statement is a module docstring and is allowed at module scope
(D-0041). The grammar accepts statements in module position, but the compiler
rejects executable ones semantically.

```python
"""Example program."""

def greet():
    print("hello from Zap")

def main():
    greet()
```

Definitions may follow uses because the whole program is AOT-compiled; no
forward declarations are required (D-0021).

This is invalid because the call is an executable module-scope statement:

```python
print("hello from Zap")
```

## 3. Declarations (D-0003)

A declaration is **exactly** one of these two forms:

```python
int64 count = 0          # explicit type
auto name = "zap"        # inferred type (statically typed)
```

Reassignment uses no type and no `auto`:

```python
count = count + 1
```

**Chained assignment** (#594) binds one value to several targets at once:

```python
a = b = c = 0        # c? no — the right-hand side is evaluated once and
                     # assigned to a, then b, then c (left to right)
xs[0] = y = compute()   # targets may be names, subscripts, or fields
```

The right-hand side is evaluated **exactly once** and assigned to every target
in left-to-right order (Python semantics). Each target is an ordinary
single-assignment lvalue and, exactly like a plain reassignment, must already be
a declared binding — chained assignment never introduces a binding (that stays
the type-first / `auto` declaration above).

Bindings are **mutable by default** (D-0006); `const` makes one immutable:

```python
const f64 PI = 3.14159
```

A `const` cannot be reassigned, augmented (`+=`), or otherwise rebound after its
declaration; doing so is a compile error (ZAP3017). This holds for a `const`
anywhere — a local, or a module-level one (below).

### 3.1 Module-level persistent state (D-0112, epic #661)

A binding declaration may also appear at **module top level**, giving the module
persistent state. Both the immutable `const` form (#658 Phase 1) and the
**mutable** form (#662 Phase 2) are available:

```python
const int64 LIMIT = 100               # immutable (const)
const dict[str, int64] WEIGHTS = {"a": 1, "b": 2}
const auto PI = 3.14159               # `auto` infers the type from the initializer

int64 counter = 0                     # mutable — reassignable and mutable
list[int64] log = []
auto total = 0                        # mutable with inferred type
```

- **Scalars and reference/heap types** are both allowed, for `const` and mutable
  bindings alike (a reference-typed module binding is a permanent GC root).
- Each is **evaluated once, before `main`**, in import-topological order across
  modules (a module's state initializes after every module it imports, reusing
  the acyclic module graph of D-0081) and in source order within a module. A
  later binding's initializer may read an earlier module binding or call a
  function; a reference to a not-yet-initialized one is an error.
- Each is a **module member**: reachable from another module as `module.NAME`
  unless it is `_`-private (D-0028/D-0081).
- A **mutable** module binding may be **reassigned** (`=`, `+=`) and **mutated**
  (container contents) from any function; the value persists for the process
  lifetime. There is **no `global` keyword** (unlike Python): a bare assignment
  to a name that resolves to a module binding reassigns that binding in place
  (Zap's static lexical scoping, D-0021/D-0090). To introduce a function-local
  of the same name instead, declare it (`auto x = ...` / `T x = ...`). A `const`
  module binding cannot be reassigned (ZAP3017).

Concurrency follows the light Go/Python model of epic #661: a mutable module
binding is shared, **unsynchronized, and never implicitly locked**. `const` is
the safe default; `Atomic[T]`/`Mutex`/concurrent collections are the tools for
shared mutable state. This model is kept honest by an **advisory** surface —
never a dialect — described in §12.1: the `@shareable` marker and the static
sharing lint (ZAP5125), with the runtime `--race` detector (D-0114, #665) as the
dynamic backstop.

Only a **single-name** module-level binding is admitted. A module-level
tuple-destructuring declaration (`T a, b = expr`) is rejected (ZAP3018) — declare
each binding on its own line. Loose executable statements at module scope remain
rejected (ZAP3014/ZAP3016); only module bindings — and a leading module
docstring — are admitted.

## 4. Types

### 4.1 Scalars (value semantics — copied on assign/pass, D-0023)

| Type | Notes |
|---|---|
| `int64` (default int), `int32` | **signed**; overflow **wraps** (D-0005, D-0019) |
| `uint8`, `uint16`, `uint32`, `uint64` | **unsigned**; overflow **wraps** (#552) |
| `usize` | pointer-width **unsigned** (64-bit on supported targets, #552) |
| `float64`/`f64`, `float32`/`f32` | IEEE floating point |
| `bool` | `True` / `False` |
| `char` | a Unicode scalar (codepoint) |
| `bigint` | arbitrary-precision signed integer (D-0019) |
| `complex` | pair of IEEE-754 `float64` components (D-0019) |

Short aliases `i32`, `i64`, `f32`, `f64` are available, and the Python-facing
names `int` (a synonym for `int64`, I#581) and `float` (a synonym for
`float64`) are accepted wherever a type is written — `int x = 0` is `int64 x = 0`
— just as in Python. Signed integers default to `int64`.

**Unsigned integers (#552, D-0019 amendment).** `uint8`/`uint16`/`uint32`/
`uint64` (short spellings `u8`/`u16`/`u32`/`u64`) and the pointer-width `usize`
are the deliberate systems/C-interop surface (Python has no unsigned ints).
Overflow wraps (two's complement), they print as unsigned decimal (`uint64`
values above `INT64_MAX` print their true magnitude), and `>>` is a logical
shift. There is **no implicit conversion between signed and unsigned** — a mixed
operation is a compile error (`ZAP4015`) — so convert one side explicitly first.
Implicit widening is allowed only up the fixed-width unsigned tower
(`uint8`→`uint64`); `usize` converts only explicitly (its width is
platform-dependent). There is no unsigned literal suffix: `uintN(x)` / `usize(x)`
produce unsigned values. `usize` is the canonical pointer-width name; `size_t`
is only the C mapping target at the FFI boundary (`@repr(c)`, #542), never a Zap
alias. Unsigned arithmetic promotes to `uint64` and wraps at 2^64 — a narrower
result needs an explicit `uintN(...)` cast, exactly as `int32` arithmetic
promotes to `int64`.

**Conversions (D-0020):** widening is implicit (`int32→int64`, `int→float`,
`uint8→uint64`); narrowing that can lose data is explicit (`int32(x)`,
`int64(y)`, `uint8(x)`); every signed↔unsigned crossing is explicit. An
out-of-range or negative value wraps under a C reinterpret/truncate cast
(`uint8(-1) == 255`, `int64(uint64(-1)) == -1`).

**`bigint`.** Integer literals outside the signed `int64` range have type
`bigint`; smaller integer literals default to `int64`. `bigint(x)` converts an
integer or truncates a finite float toward zero. `int64(x)` / `int32(x)` convert
back and raise an overflow error when the value does not fit. `float64(x)`
converts to the nearest representable binary floating-point value. `+`, `-`,
`*`, `//`, `%`, and `**` preserve arbitrary precision; `/` returns `float64`.
Comparisons are exact. Negative `//` and `%` follow Python floor-division
semantics (the remainder has the divisor's sign). Text passed to `bigint()` must
contain at least one digit after any sign, base prefix and separators.

**`complex`.** `2j` and `3.5j` are imaginary literals. `complex()` is zero;
`complex(x)` converts a real numeric value (or copies a complex value), and
`complex(real, imag)` constructs from two real numbers. `+`, `-`, `*`, `/`, and
`**` are supported. `==` and `!=` compare both components; ordering comparisons
are invalid. `bool(z)` is false only when both components are zero. `str(z)` and
`print(z)` use the form `(real±imagj)` with `%g`-style decimal component
formatting, such as `(1+2j)`. The components read back as `float64` through
`z.real` and `z.imag`; `z.conjugate()` (alias `z.conj()`) negates the imaginary
part, `abs(z)` is the `float64` magnitude, and `z.angle(deg=False)` is the
`float64` phase in radians (degrees when `deg=True`) — matching Python
(`z.real` / `z.imag` / `z.conjugate()` / `abs(z)`) and `cmath.phase` /
`numpy.angle` (#2153). A lossy numeric conversion of a complex value —
`float64(z)`, `int64(z)`, and the other `intN`/`floatN`/`uintN` casts — is a
**type error** (`ZAP4024`), matching Python's `float(z)` `TypeError`; read the
real part explicitly with `z.real` instead (#2352).

### 4.2 Strings & bytes (D-0025)

`str` is **immutable, UTF-8**. Indexing, slicing and `len` are
**codepoint-based** (Python semantics), with an ASCII fast path; iteration
yields `char`, and `len(s)` is the Unicode codepoint count — not the byte length.

`bytes` is an **immutable byte sequence** (ticket #337), a distinct type from
`str`. It shares `str`'s length-prefixed, GC-managed buffer but its operations
are **byte-based**: `len(b)` is the byte count, `b[i]` is an `int64` byte value
in `0..=255` (not a `char`), a slice `b[lo:hi:step]` is `bytes`, and **iterating
a `bytes` yields each byte as an `int64` in `0..=255`** in order (#1349) — a
`for` loop, comprehension, or splat over `bytes` binds integers, not `char`s
(byte-wise, not codepoint-wise). Because a `bytes` is a sequence of small
integers, `sum(b)` reduces its byte values to an `int64` (optional start),
`sorted(b)` returns a `list[int64]` of the byte values ascending, and `x in b`
is membership — an `int` (or `bool`) left operand tests byte-value membership
and raises a catchable `ValueError` outside `0..=255` (#2679), a `bytes`,
`bytearray` or `bytesview` left operand tests subsequence membership (#1355,
#2700); `bytearray` and `bytesview` follow the same rule. `==`/`!=`
and ordering are byte-wise; `b1 + b2` concatenates. Construct it with the
`b"..."` literal (its content is the UTF-8 encoding of the escaped text — there
is no `\xNN` escape yet, so arbitrary non-UTF-8 bytes use `bytes([...])`),
`bytes(s)` / `s.encode()` (UTF-8 encode; `s.encode(encoding, errors)` and
`bytes(s, encoding, errors)` for ascii / latin-1, #2519), `bytes([…])` (from a
`list` of ints in `0..=255`), or `bytes()` (empty). `str(b, "utf-8")` decodes
the bytes, raising `UnicodeDecodeError` on invalid input (#1459, #2523);
one-argument `str(b)` renders the `b'…'` repr (#2178). Encoding codecs live in the `base64` and `hex` modules (§8). String
slices are cheap **views** (strings are immutable).

```python
auto s = "héllo"
print(s[0])          # 'h'  (a char)
print(s[1:3])        # "él" (a view)
for ch in s:
    print(ch)
auto raw = s.encode()  # UTF-8 bytes (a `bytes` value)
print(raw[0])          # 104   (a byte, as int64)
print(str(raw, "utf-8"))  # "héllo" (UTF-8 decode)
auto blob = bytes([0, 255, 16])
print(sum(blob))      # 271  (byte values reduced to int64)
print(sorted(blob))   # [0, 16, 255]  (a list[int64])
print(255 in blob)    # True   (int: byte-value membership)
print(b"TC" in b"UTC")  # True  (bytes: subsequence membership)
for b in blob:        # iterate bytes (int64 in 0..=255), in order
    print(b)         # 0, then 255, then 16
```

### 4.3 Reference types (shared — passed by reference, D-0023)

```python
auto xs = list[int64]([1, 2, 3])
auto m  = dict[str, int64]({"a": 1, "b": 2})
auto a  = array[f64]([1, 2, 3])          # dense numeric, SIMD (design/0002)
auto h  = heap[int64]()                  # min-heap priority queue (D-0057; comparator optional)
auto st = {1, 2, 3}                       # set[int64] — a brace set literal
auto e  = set[int64]()                    # empty set[int64] (there is no empty-set literal)
auto u  = set([1, 1, 2])                  # set[int64] {1, 2} — dedup from any iterable
auto cs = set("aab")                      # set[char] of the unique codepoints
```

A `{...}` brace display is a **set literal** (`{1, 2, 3}`) unless its first
element is followed by `:`, which makes it a dict; **empty `{}` is the empty
dict** (there is no empty-set literal — build one with a constructor such as
`set[T]()`). `set` is Stable (D-0076, graduated #608/#609).

**Set constructors (D17, #609).** `set[T]()` builds an empty `set[T]`, parallel
to `heap[T]()` / `channel[T]()`. `set(iterable)` builds a set of an iterable's
**deduplicated** elements (its element type is the iterable's), mirroring
Python's `set(xs)`; `set[T](iterable)` is the same with the element type stated
explicitly. The operand may be any iterable — a list, another set, a `dict`
(its keys), a `range`, or a `str` (its codepoints). `set()` with no argument is
rejected: an empty set has no element type to infer, so write `set[T]()`.

**Ordered-set constructors (#983, #2591).** `oset[T]()` and `oset[T]([])` each
build a fresh empty ordered set of type `oset[T]`. Both typed set constructors
also accept untyped empty iterables such as `()` and empty comprehensions
(#2594, #2603). A populated `oset[T](iterable)` keeps the first occurrence of
each element in iteration order.

**Unpacking in displays (`*` / `**`, #598).** A `*expr` inside a list, set, or
tuple display splices an iterable's elements in place, and a `**expr` inside a
dict display merges another `dict[K, V]`'s entries:

```python
auto xs = [1, 2, 3]
auto ys = [0, *xs, 4, *xs]       # [0, 1, 2, 3, 4, 1, 2, 3]
auto s  = {*xs, 10}              # set[int64] {1, 2, 3, 10}
auto t  = (0, *(1, 2), 9)        # (0, 1, 2, 9) — a tuple splat must be a tuple
auto a  = {"x": 1}
auto b  = {"y": 2, **a, "x": 9}  # {"y": 2, "x": 9} — later entries win
```

Multiple splats and ordinary elements may be mixed freely. The spliced
operand's element type must match the display's element type, and a dict merge's
key/value types must match the display's (type-first; ZAP5123 otherwise). A
`*`-splat into a **tuple** display requires a statically-sized tuple operand, so
the result tuple's arity stays known; a list/set splat accepts any iterable. A
dict `**`-merge copies the operand's entries, so a key set by a later entry (a
pair or a later merge) overrides an earlier one — Python's last-wins semantics.
This reuses the spread machinery introduced for starred call arguments (#597).

(Tuples are **value** aggregates, not reference types — see §4.8.)

`None` (D-0014) is the null value for reference types; scalars are not nullable.
Member access on `None` throws (D-0007). A bare `None` where the expected type
cannot hold it — a scalar, a named-constant enum or a `value struct`, in any
typed position (argument, binding, return, field or element store, collection
display element, tuple field, enum variant payload, conditional branch,
parameter or field default) — is a compile error at the `None` (ZAP4101,
#2606); declare the type `Optional[T]` to allow it.

### 4.4 Structs & methods (D-0015)

Composite types are **structs** with methods. **Composition only — no
inheritance.** Methods are **inline** `def`s with an explicit `self` (D-0050).

```python
struct Point:
    f64 x
    f64 y

    def norm(self) -> f64:
        return sqrt(self.x*self.x + self.y*self.y)

auto p = Point(x=3.0, y=4.0)
print(p.norm())       # 5.0
```

Struct instances are reference types (D-0023). A **`value struct`** is the
opt-in **value type** — copied, laid out inline, no heap header — for hot
aggregates (D-0051); a plain `struct` stays a reference type. Full OO (classes +
inheritance) is deferred.

A struct with no `__str__`/`__repr__`/`@derive(Repr)` renders through the Display
protocol's default field-wise form `TypeName(field=value, …)` in `print`, `str`,
f-strings, and the REPL (§9.4, D-0124).

### 4.5 Interfaces (D-0016)

Interfaces are **structural** and satisfied **implicitly**, but conformance is
checked **at compile time** — a missing or misspelled method is a compile error.

```python
interface Shape:
    def area(self) -> f64

struct Circle:
    f64 r
    def area(self) -> f64:
        return 3.14159 * self.r * self.r

Shape s = Circle(r=2.0)   # OK: Circle structurally satisfies Shape
print(s.area())
```

Conformance is by method set over **any type**, not structs only (#731): an
`enum` — tier-1 or tier-3 — that declares every method an interface requires
conforms and is usable as an interface value, dispatching dynamically. A tier-3
enum boxes its tagged-struct pointer; a tier-1 enum boxes its scalar tag into a
small heap cell. Methods are also callable directly on a tier-1 enum value.

```python
interface Node:
    def rank(self) -> int

enum Expr:                 # tier-3 (data-carrying)
    Lit(int v)
    Add(int l, int r)
    def rank(self) -> int:
        return 1

Node n = Expr.Add(l=1, r=2)   # OK: the enum satisfies Node
print(n.rank())
```

### 4.6 Enums (D-0018 tier 1, D-0046 tier 3)

**Tier 1** — named-constant enums: a distinct type, optional explicit values,
`.name`, iterable; an unboxed integer value.

```python
enum Color:
    RED
    GREEN = 10
    BLUE

auto c = Color.GREEN
print(c.name)         # "GREEN"
print(c)              # Color.GREEN   (Display protocol, §9.4 / D-0124)
```

An explicit value may be reused as an alias. The first declaration for a value
is its canonical name: `.name` returns that name and iteration yields that value
once, in the position of its first declaration. A pass-only enum body declares
an empty enum; iterating it runs zero times. Accessing `.name` on an enum value
whose discriminant is not declared raises a runtime error.

**Tier 3 (D-0046)** — data-carrying variants (sum types) with type-first named
payload fields; a tagged **value** (copied by value), with a GC pointer inserted
only for recursive or oversized fields. Constructed qualified (named or
positional); destructured by `match` (positional or named), with exhaustiveness.

```python
enum Shape:
    Circle(f64 r)
    Rect(f64 w, f64 h)
    Unit

auto sh = Shape.Circle(r=2.0)
match sh:
    case Shape.Circle(r):      area = 3.14159 * r * r
    case Shape.Rect(w=w, h=h): area = w * h
    case Shape.Unit:           area = 1.0
```

Generic enums (`enum Optional[T]: Some(T v); None`) ship today, monomorphized at
compile time (D-0017, I#154). Methods on an enum are allowed (D-0046). The
prelude `Optional[T]` (D-0065) is the canonical optional type (Python
`typing.Optional`).

`Optional[T]` values compare with `==`/`!=` **structurally** (`None == None`;
`Some(x) == Some(y)` iff `x == y`; a `Some` is never equal to a `None`) and with
the ordering operators `<` `<=` `>` `>=` as a **total order with `None` before
every `Some`** (`None < Some(_)`; `Some(x) OP Some(y)` is `x OP y`), matching
Rust's `Option<T>` and **deliberately diverging from Python**, which raises
`TypeError` when ordering `None` against a value (#1368). `T` must support the
corresponding operator (`==` for equality, ordering for `<` etc.); a bare
payload on the right compares as if wrapped (`opt == 7` is `opt == Some(7)`).

A bare value of type `T` lifts to `Some(T)` wherever an `Optional[T]` is
expected (#1265), and the lift is applied **once per layer** of a nested
`Optional`: `Optional[Optional[int64]] x = 5` is `Some(Some(5))`, in every
type-contextual position (arguments, defaults, bindings, returns, fields,
collection elements). A literal `None` is the **outermost** `None`. An
`Optional[T]` *value* is never re-wrapped into `Optional[Optional[T]]` — that is
a compile error (#1452); write `Optional.Some(v)` to build the inner layer
explicitly (#2568). Unlike Python's `typing`, which flattens
`Optional[Optional[T]]` to `Optional[T]`, Zap keeps the layers distinct, so
`Some(None)` and `None` are different values.

An `Optional[T]` value has none of `T`'s fields or methods: `p.name`,
`p.name = v` and `p.hi()` on an `Optional[P]` are compile errors (ZAP4102,
#2606). Reach the payload with `match` (`case Some(v): v.name`),
`.unwrap()` / `.unwrap_or(d)`, or narrowing (`if p is not None:`, or an early
`return` on `p is None`, #2175), after which `p.name` is allowed. The
`Optional` enum's own methods (`is_some`, `is_none`, `unwrap`, `unwrap_or`,
...) are called directly. This is where Zap's `Optional` matches Rust, Swift
and Kotlin, and differs from a plain reference type, which can hold `None`
without `Optional` (D-0014) and raises `NullReferenceError` when dereferenced
(#1489).

### 4.7 Generics (D-0017)

Built-in containers are generic today (`list[T]`, `dict[K,V]`, `set[T]`,
`array[T]`).

Native floating-point values are currently unsupported as direct `list`, `dict`
(key or value), `set`, `heap`, or `channel` elements (`ZAP4027`). Integer, boolean,
character, string/bytes, enum, and supported reference/aggregate element types
retain their existing storage rules; tuple and struct fields may be floats.
Use `array[f64]` for dense floating-point data. `array` dtypes have the narrower
Experimental contract in §15. A `complex` **value** element (a `list`, `dict`
value, or `channel` element) is supported (#928) — stored as a heap `complex`,
rendered `(re±imj)`, read back as `complex`; `complex` as a hashed dict/set *key*
and `bigint` collection elements remain unsupported.
User-defined generic functions, structs, and enums are monomorphized. A
generic struct or enum instance specializes a method body when compiled code
references it through a call, an implicit protocol operation, or an interface
table. Source-level checking applies to every declaration. Diagnostics from
specialization or lowering are reported when that body is specialized, including
diagnostics unrelated to the type arguments. Growing polymorphic recursion can
exceed the compiler's specialization limits and produces a located error.
A generator method on a concrete instance returns an iterator over its yielded
values and fills omitted arguments before constructing the iterator state.
Generator defaults follow the same scoping rule as other defaults (#2596).

An associated function on a generic struct or enum can use explicit owner
arguments, as in `Box[int64].make(3)`. A bare call such as `Box.make(3)` can
infer the owner arguments from the call arguments or the declared destination.

```python
def map[T, U](xs: list[T], f: fn(T) -> U) -> list[U]:
    ...
```

### 4.8 Tuples (D-0019, D-0049)

Fixed-arity, heterogeneous, **immutable** by-value aggregates.

```python
auto t = (1, "two", 3.0)      # (int64, str, f64)
auto one = (42,)              # 1-tuple needs the trailing comma; () is empty
print(t[0])                   # access by COMPILE-TIME-CONSTANT index -> 1
print(t[-1], t[len(t) - 1])   # a folded constant; negative counts from the end
print(t[True:])               # slice bounds fold too -> ("two", 3.0)
                              # t[i] with a runtime i is a compile error
auto (a, b, c) = t            # positional destructuring
auto (first, *rest) = xs      # single *rest captures the remainder (a tuple)
(x, y) = (y, x)               # swap

def divmod(int64 a, int64 b) -> (int64, int64):
    return a // b, a % b      # multiple return IS tuple return
auto (q, r) = divmod(17, 5)
```

Compared element-wise by `==`; `v, ok = <-ch` (D-0031) is this same
destructuring. Not a reference type; no heap header unless boxed.

A fixed tuple satisfies a `Comparable` generic bound when all its fields
satisfy it, recursively for nested tuples. Ordered comparisons are
lexicographic over equal layouts. See the [fixed tuple ordering decision](decisions/lang/2059-tuple-ordering-and-remaining-ops.md).

A tuple of hashable elements is itself **hashable** (D-0122): it may be used as a
dict key or a set element — `{(1, 2): 7}`, `dict[(int64, str), int64]`, the set
literal `{(1, 2)}`, and nested tuples — with structural hash/equality over its
elements (CPython parity). A tuple containing an unhashable element (a `float`, a
nested `list`/`dict`/`set`, or a struct lacking `__hash__`/`__eq__`) is rejected
at compile time (`ZAP6001`), never an internal compiler error. The typed empty
**collection constructor** takes the same composite element/key types as the
literal and annotation forms (D-0123): `set[(int64, int64)]()` is accepted, as is
any valid element type expression; a `heap[(..)]()` of an unordered tuple and a
`channel[(..)]()` of a value aggregate remain clean coded rejects.

An **`Optional[T]`** (for hashable `T`) is also hashable and usable as a dict key
or set element (D-0123, CPython parity): `None` and a present value are both
hashable, `None` compares equal only to another `None`, and a present value
delegates to `T`'s hash/equality — `dict[Optional[int64], str]` with both a value
key and a `None` key works, and a bare `None` literal is accepted in key position
(`d[None]`, `None in d`). An `Optional` of an unhashable `T` (e.g.
`Optional[float]`) is rejected at compile time (`ZAP6001`), never an ICE.

**Element kinds of the hashed and ordered containers (#2600, #2611-#2613,
#2635).** A function value is not hashable: it is not a dict key or a `set` /
`oset` element, bare (`set[fn(int64) -> int64]`, `dict[fn() -> str, V]`) or
inside a tuple / `Optional` / value-struct key, and is rejected at the type
(`ZAP4024`); it has no identity or hash yet. A `heap[T]` element must be
orderable, so `heap[fn(..)]` is `ZAP4024`. An `oset[T]` has no interface
element: `oset[Hashable]` is `ZAP4024` (use `set[Hashable]`). These rules
apply to every written type, including a constructor's type argument, which
resolves exactly as an annotation does: `list[list[int64]]()`,
`set[(int64, str)]()`, `dict[str, fn(int64) -> int64]()` and
`list[tuple[str, int64]]()` (the fixed tuple `(str, int64)`, #2618) are typed
with their full element type, so every store into them is checked. See the
[collection element kinds decision](decisions/lang/2600-collection-element-kinds.md).

**Collection-method arguments (#2601, #2614-#2616).** A `dict.get(k, default)`,
`setdefault(k, default)` or `pop(k, default)` default, and a
`list` / `deque` `count` / `index` / `remove` probe, is checked by the
element-store rule: an `int` widens into a `float64` value, a bare payload
fills an `Optional[V]` value (`dict[str, Optional[int64]].get(k, 5)`), a bare
`None` fills an `Optional` and is `ZAP4101` for a non-nullable value, and a
callable is checked by signature. A `lambda` is typed by its expected `fn`
type at every typed position; a parameter-count mismatch is `ZAP4001` at the
lambda (#2616).

#### Variadic `tuple[T]` (#1461)

Distinct from the fixed heterogeneous tuple above, **`tuple[T]`** (the `tuple`
keyword with a single type argument) is a **dynamic-length, homogeneous,
immutable** sequence — the type Python's `tuple(iterable)` returns. `(A, B)` stays
the fixed form; `tuple[T]` / `tuple(iterable)` is the variadic one.

```python
auto t  = tuple([1, 2, 3])        # tuple[int64], from any iterable
auto t2 = tuple(range(3))         # (0, 1, 2)
tuple[int64] e = tuple[int64]()   # empty; tuple[int64](xs) is the typed form
print(t[0], t[-1], len(t))        # runtime index (negative ok), len
for x in t: ...                   # iterate
print(t)                          # repr: (1, 2, 3) ; (7,) ; ()
```

It is **immutable** (no element assignment, no `append`) and a GC-managed
reference type like `list`. The full sequence surface is supported: indexing
(`t[i]`, runtime, negative allowed) and slicing (`t[a:b:c]` → a `tuple[T]`),
iteration and `len`, element-wise `==` / `!=`, lexicographic `< <= > >=`
(shorter-is-less on a common prefix), and concatenation `t + u` → a fresh
`tuple[T]`. Its repr is the Python-tuple form `(1, 2, 3)` / `(1,)` / `()`.

A `tuple[T]` is **hashable** — usable as a `dict` key or `set` member
(`d[tuple(path)]`, `set[tuple[int64]]`) — when its element is a directly-hashable
scalar (`int*`/`bool`/`char`/`f64`/a tier-1 enum) or `str`/`bytes`; the hash folds
the element hashes so a same-content tuple built separately hits the same entry.
A `tuple[T]` whose element is itself an aggregate (a nested `tuple`/`list`/…) is
not hashable yet, reported cleanly rather than as an ICE.

### 4.9 Transparent type aliases (D-0105, #606)

A **type alias** gives an existing type a second name. It is **transparent**: it
introduces no new nominal type (use `struct`/`enum` for that), and resolves to
its target everywhere a type is resolved, with the **same identity**. The alias
and its target are therefore fully interchangeable.

```python
type Count = int64
type Row    = (int64, str)         # the tuple type is the parenthesized form
type Pair[T] = (T, T)              # generic alias
type Boxed[T] = Box[T]             # alias to a user generic type

def double(Count n) -> Count:      # Count IS int64
    return n + n
list[Row] rows = []                # Row IS (int64, str); usable as an element
def mk() -> Pair[int64]:           # Pair[int64] IS (int64, int64)
    return (1, 2)
```

`type` is a **soft keyword**: it is recognized as the alias introducer only at
item start, immediately before an identifier, and stays an ordinary identifier
everywhere else. A generic alias's target may reference its type parameters;
generic aliases are expanded during monomorphization alongside user generics
(§4.7), so `Pair[int64]` becomes `(int64, int64)` and `Boxed[int64]` becomes the
`Box[int64]` instance. An alias that expands back to itself (`type A = B; type B
= A`) is rejected with `ZAP4090` rather than looping. Union aliases
(`type J = A | B`) depend on anonymous union types and are not part of this
feature.

## 5. Operators & expressions

- Arithmetic `+ - * / // % **`; **`/` is true division** (float), **`//` is
  floor division** (D-0024). `@` is matrix multiply (PEP 465), defined for
  arrays (§15); it shares `*`'s precedence. `**` over integers with a
  **compile-time-constant negative exponent** promotes to `f64`, matching
  CPython (`2 ** -1` is `0.5`; `0 ** -1` raises `ZeroDivisionError`); a
  non-negative exponent keeps the wrapping-int64 result (D-0019), and a
  *runtime*-valued negative exponent cannot change the static type, so it stays
  integer and raises `ValueError` (decisions/lang/2177-int-pow-negative-exponent.md).
- Comparison `== != < <= > >=`; `==` is built-in for scalars and strings —
  collections and user types **define their own equality** (D-0024).
- Set equality and subset ordering compare membership. Dict equality compares
  keys and their corresponding values. Numeric keys and set elements compare
  across types by exact value (#2590). This includes the numeric values of
  booleans, character codepoints, and fieldless enum discriminants. Fixed tuple
  keys compare recursively by field using the same numeric and text rules.
  Keys are disjoint when their builtin types cannot match or when their fixed
  tuples differ in arity or have disjoint corresponding fields. Collections
  with disjoint key types compare equal only when both are empty. User struct,
  Optional, variadic tuple, and existential `Hashable` keys require the same
  declared key type for comparison operators. The empty set is a subset of
  every set. The `issubset`, `issuperset`, and `isdisjoint` methods use the same
  key rules and can widen either input to `Hashable` or a compatible exception
  key type (#2604).
- Membership `in` / `not in` (D-0024, #593): `x in xs` tests whether `x` is a
  member of `xs` (a collection element, a `dict` key, or a substring of a
  `str`); the result is a strict `bool`. `x not in xs` is its negation —
  identical operand rules and result — and means exactly `not (x in xs)`. `in`
  participates in Python-style comparison chaining (below); `not in` does not.
- Identity `is` / `is not` (D-0110, #611): `a is b` tests **reference
  identity** — whether both operands are the same allocation — and the result is
  a strict `bool`. This is distinct from `==` (value / `__eq__` equality): two
  distinct reference-struct allocations with equal fields are `==`-equal but not
  `is`-equal. `x is None` / `x is not None` is the empty-variant / null check,
  consistent with `== None` and `match case None`. Operands must be reference
  types — a plain `struct` (D-0023), a `list`/`dict`/`set`/`heap`, a `channel`,
  or `Optional[T]`; a value type or scalar is a **compile error** (ZAP4073, or
  ZAP4074 for `is None` on a never-None value), which directs the user to `==`.
  Unlike `not in`, `is` / `is not` **do** participate in comparison chaining
  (below), so `a is b == c` is one chained comparison.
- Boolean `and`, `or`, `not`; **truthiness** is Python-style (empty/zero/`None`
  falsy) *and* strict `bool` is allowed (D-0022). `and`/`or` **short-circuit**
  left-to-right: the right operand is evaluated only when the left does not
  already decide the result (`a and b` skips `b` when `a` is falsy; `a or b`
  skips `b` when `a` is truthy), so guard idioms like `i < len(xs) and xs[i]`
  never evaluate the guarded side-effecting operand when the guard fails. The
  result is a strict `bool` (the surviving operand's truthiness).
- Bitwise `& | ^ ~ << >>` (on signed integers).
- Regex bind `=~` / `!~` and in-place `~=` (D-0010).
- Channel send/receive `ch <- v` / `<-ch` (D-0031).
- **Operator overloading (D-0047):** user types overload operators by defining
  **dunder methods** (`__add__`, `__eq__`, `__getitem__`, `__call__`, `__hash__`,
  …) that satisfy compiler-known structural interfaces (`Add`, `Eq`, `Index`,
  …), checked at compile time. Equality is `__eq__` (`!=` derived); ordering is a
  single `__cmp__` (the four relational operators derived). `@derive(Eq, Ord,
  Hash, Repr)` generates them field-by-field. `+=` derives from the binary
  operator; in-place `__iadd__`-family methods are reserved, implementation
  deferred. Iteration (`__iter__`) is specified separately.

**Walrus assignment-expression `(name := expr)` (#600, epic #614 D8):** the one
form that *binds and yields* in a single step. It evaluates `expr` exactly once,
binds `name` by inference (like `auto`) in the **lexically enclosing** scope, and
itself evaluates to that value — so the name is usable after the construct it
appears in. This is the capability `auto` cannot express: a binding introduced
where a statement cannot go. Zap permits the walrus only inside parentheses — as
part of an `if`/`while` condition or a comprehension `if` filter:

```python
while (line := read()) != "":   # `line` re-bound each iteration, live afterward
    use(line)
if (n := len(xs)) > 10:         # `n` usable in the body and after the `if`
    print(n)
kept = [y for x in xs if (y := f(x)) > 0]   # `y` binds in the enclosing scope
                                            # (PEP 572), live after the comp
```

A walrus target inside a comprehension binds in the scope containing the
(outermost) comprehension, not in the comprehension's own iteration scope. `:=`
is deliberately **not** a declaration shorthand: a bare statement `a := 10` is
rejected — it would duplicate `auto a = 10` and fight the single declaration
form (D-0003) — so introduce a binding with `auto` or a typed declaration.

## 6. Control flow

```python
if x > 0:
    print("pos")
elif x == 0:
    print("zero")
else:
    print("neg")

while n > 0:
    n = n - 1

for i in range(0, 10):
    print(i)

for item in xs:
    print(item)
```

**Range values (#1872).** A `range` expression can be saved as an immutable
arithmetic sequence. For example, `auto evens = range(0, 10, 2)` supports
`len(evens)`, `evens[-1]`, and `for x in evens` without materializing a list.
Subscripts yield `int64`. An out-of-range subscript raises `IndexError`, a
zero step raises `ValueError`, and a length exceeding `int64` raises
`OverflowError` when an operation needs the length. A slice `r[a:b:k]` is a
new `range`, as in CPython (`range(10)[2:8:2]` is `range(2, 8, 2)`, #2662):
the slice resolves against `len(r)` like every sequence slice, a zero step
raises `ValueError`, and a result bound or step outside `int64` raises
`OverflowError`. A range renders as `range(start, stop[, step])` in `print`,
`str`, `repr` and f-strings (#2692). See the
[range value decision](decisions/lang/1872-range-values.md) and
[the capability table](decisions/lang/2637-capability-table.md).

**Iteration protocol (D-0048):** `for x in obj` desugars to `it = obj.__iter__();
while (v, ok) = it.__next__(); ok: ...`. A user type is iterable by defining
`__iter__` + a comma-ok `__next__(self) -> (T, bool)` (exception-free, preferred);
a Python-style `__next__ -> T` raising `StopIteration` is also accepted for
porting. Generators (`yield`), built-in collections, `str`, and channels all use
this one protocol; comprehensions and `in`-fallback do too.
A loop such as `for name, value in obj` can unpack a statically known tuple
element from a struct iterator. The simple names must match the tuple's arity.

**`iter()` / `next()` (explicit iterator access, #1382, D-0048):** `iter(x)`
returns an explicit iterator over `x` and is idempotent on an iterator (an
`Iterator[T]` stays itself; an `Iterable[T]` yields its `Iterator[T]`). `next(it)`
steps the iterator and raises a catchable `StopIteration` at exhaustion, while
`next(it, default)` returns `default` at exhaustion and never raises — both built
on the comma-ok `__next__` internally, so `for` and the `default` form keep the
hot path exception-free. `next(iter(xs))` is statically the exact element type.
The iterator is a single-pass, live **view** (container reference + cursor), not a
snapshot. `iter()` accepts a protocol iterator (a generator, a generator
expression, or a user type implementing `__iter__` / `__next__`) and, over any
**built-in iterable container** — `list` / `set` / `heap` / `deque` / `oset` /
`tuple[T]` / `dict` (keys) / `str` → `char` / `bytes` → `int64` / `range` →
`int64` (the same containers `for` iterates; an `array` is indexed/vectorized, not
iterated through this protocol) — a precise **reified iterator** carrying the
container's exact element type, so `next(iter(xs))` is the exact `T`. The reified
iterator is a typed synthesized generator (`iter(c)` is `(x for x in c)`) and
yields in the same order `for x in c` does: sequences (`list`/`str`/`bytes`/
`range`) in order against the live length, `deque` left-to-right, `oset` in
insertion order, `heap` in priority (min-first) order, while `dict`/`set`
iteration order is unspecified.

**`map()` / `filter()` (#1390):** `map(func, *lists)` applies `func` across one or
more lists, stopping at the shortest, producing a `list[R]` where `R` is `func`'s
return type; `filter(pred, list)` produces a `list[T]` of the elements for which
`pred` is truthy, preserving the element type. Both **materialize to a `list`**
(matching `reversed`), so they compose with `for`, `list(...)`, and `sum(...)` and
bind to a `list[...]` directly. Strictly-lazy adapters (no intermediate list),
other iterables beyond `list`, closure / method-value callees, and the
`filter(None, xs)` keep-truthy convenience are documented follow-ups.

**pass** (#591) is a no-op statement accepted anywhere a statement is expected —
a function body, any branch of `if`/`elif`/`else`, `for`/`while` (and their
`else`), `with`, `try`/`except`/`finally`, `scope`, and as the explicit spelling
of an empty `struct`/`enum` body. It lowers to nothing. `pass` is a contextual
statement-position word, not a reserved keyword (Appendix A): it is the no-op
statement only when it stands alone as a statement, and remains usable as an
ordinary identifier in every other position.

**del** (#595) removes a **collection element** through a subscript target:

```python
del d[key]       # remove a dict entry by key
del xs[i]        # remove a list element by index (negatives count from the end)
del b[i]         # remove a bytearray byte by index (#2669)
del xs[lo:hi]    # remove a range of a list or bytearray (#2683)
del xs[::2]      # remove every selected index of an extended slice
```

A slice `del` follows Python: a unit slice removes a contiguous range, an
extended slice removes each selected index with no length rule, an empty
selection is a no-op, and a zero step raises a catchable `ValueError`. Only
`list` and `bytearray` take it; an immutable sequence, a `deque`, a `dict`,
a `set` and a numeric `array` are located compile errors.

It is scoped to subscript targets and reuses the collection's own storage
operation, so its behavior matches element *access*: a missing dict key is a
no-op (matching the current non-raising dict read `d[k]`; a real `KeyError` is
tracked under #22), while an out-of-range list index raises the same catchable
`IndexError` as a read `xs[i]`. Deleting a binding (`del name`) is **not**
supported. Like `pass`, `del` is a contextual statement-position word, not a
reserved keyword (Appendix A): it is the removal statement only when immediately
followed by another identifier (`del d…`), and stays an ordinary identifier
everywhere else.

**do-while** (bottom-tested; body runs once before the test, D-0039):

```python
do:
    line = read()
    process(line)
while line != ""          # trailing while (no colon) closes the do block
```

**match-case** — Python-style structural pattern matching (D-0040): literals,
capture, wildcard `_`, or-patterns, guards, sequence/tuple/struct patterns, and
**qualified value patterns** — a bare dotted name with no parentheses
(`case Color.RED:`, `case Day.SAT:`, `case Shape.Unit:`) matches a tier-1 enum
constant or a payload-free variant by value (a single undotted name is a
capture, not a value pattern).
Matches on `enum` scrutinees are checked for exhaustiveness at compile time.
Tuple patterns require matching arity; list patterns require matching length.
One `*rest` may appear anywhere in either pattern: it captures the middle as a
tuple or a fresh list, respectively, and allows an empty remainder. Nested
patterns test fields recursively. Bindings belong to their arm; if its guard
fails, matching continues with the next arm. A guarded or refutable payload
pattern does not by itself cover its entire enum variant.

A pattern may carry a trailing **`as` capture** — `case <pattern> as name:`
(D11, #603). It matches the inner pattern and, on success, binds `name` to the
*whole* matched value, typed as the scrutinee for that arm; the inner pattern
still destructures, so nested captures bind alongside the `as` name
(`case [x, y] as pair:` binds `pair`, `x`, and `y`; `case Point(x=0) as origin:`
binds `origin`). The `as` binds the entire or-pattern, so `case 1 | 2 | 3 as n:`
is `(1 | 2 | 3) as n`. The capture is in scope in the arm body and in the arm's
guard (`case [x, y] as pair if len(pair) == 2:`). `name` must be a single plain
identifier — never `_` (drop the `as` to discard the value) and never a dotted
name (ZAP2021). An `as` capture does not change which enum variants its arm
covers for exhaustiveness.

```python
match command:
    case "quit":
        stop()
    case ["move", direction]:
        move(direction)
    case Point(x=0, y=y):
        on_axis(y)
    case [x, y] as pair if len(pair) == 2:
        both(pair, x, y)
    case n if n > 100:
        big(n)
    case _:
        unknown()
```

**Conditional compilation — `when target.*` (I#139, D-0079; Experimental).**
A compile-time `when` selects code by the build target. The compiler evaluates
each arm's predicate against the active target and keeps only the first match
(or the `else`); the other arms are **dead arms** — parsed, so they must be
well-formed, but never name-resolved, type-checked, or lowered, so an arm
written for another target cannot break the build ("dead-arm skip"). It is
block-level (declaration/import and statement position) and introduces no new
scope: the surviving arm's declarations land in the enclosing module/block. The
v1 predicates are `target.arch == .x86_64|.aarch64`, `target.os ==
.linux|.windows|.macos`, and `target.has(.<feature>)` for a **compile-time**
feature baked into the build via `--target-feature` (distinct from runtime CPU
detection). Boolean combinators are not in v1. This is the portable guard for
the opt-in `arch.*` intrinsics (a later phase of D-0079): an off-target intrinsic
import is a hard error, and `when` is how a program writes both paths.

```python
when target.os == .windows:
    def path_sep() -> str:
        return "\\"
else:
    def path_sep() -> str:
        return "/"

# Later phases add an off-target-import-guarded `arch.*` intrinsic module; a
# program selects the right one the same way:
when target.arch == .x86_64:
    import arch.x86_64 as a           # (a later phase adds the arch module)
elif target.arch == .aarch64:
    import arch.aarch64 as a
```

In Phase 1 the architecture/OS come from the host the compiler runs on (Zap
builds natively; cross-target selection via `--target` arrives with
cross-compilation in a later phase). `--target-feature <name>` is repeatable and
makes `target.has(.name)` true in the build.

## 7. Functions, lambdas, generators (D-0026)

```python
def add(int64 a, int64 b) -> int64:
    return a + b

auto inc = lambda x: x + 1        # lambda

def count(int64 n):               # generator
    auto i = 0
    while i < n:
        yield i
        i = i + 1
```

Parameters are type-first (`TYPE name`); return type follows `->`.

**Default arguments (D-0038)** read like a declaration; required params precede
defaulted ones, and defaults are evaluated **per call** (a fresh value each
time, so mutable defaults like `[]` are safe — no Python once-at-def bug):

```python
def connect(str host, int64 port = 8080, bool tls = False) -> Conn:
    ...
connect("localhost")                 # port=8080, tls=False
```

**Keyword arguments** — any parameter may be passed by name; positional args
precede keyword args at a call site:

```python
connect("localhost", tls=True)
connect(host="localhost", port=80)
```

**Argument evaluation order (I#1922)** — a call's argument expressions are
evaluated **left to right in the order they are written**, regardless of which
parameter each binds to; the resulting values are only then placed into their
parameter slots. So in `h(y=f(), x=g())` the side effects of `f()` run before
`g()`, even though `x` precedes `y` in the declaration (matching CPython). This
holds for every call form — free functions, methods, generic and
interface-bounded calls, `*`/`**` spreads, the `**`-collector, and built-in
module calls — and determines which argument's exception propagates when more
than one can raise (the first-written one). An omitted parameter's **default**
(D-0038) is evaluated per call **after** every explicit argument, in parameter
order.

**Keyword-only parameters (D-0095, I#496)** — a bare `*` separator in the
parameter list makes every parameter after it keyword-only: it may only be
supplied by name at a call site, never positionally (Python semantics). A
keyword-only parameter may be required or carry a default, and the `*` appears
at most once and must be followed by at least one parameter:

```python
def open(str path, *, bool create = False, int64 mode) -> File:
    ...
open("a", mode=0)                    # create defaults to False
open("a", create=True, mode=0)       # by name, in any order
# open("a", True, 0)                 # error: create/mode are keyword-only
# open("a")                          # error: required keyword-only `mode` omitted
```

**Positional-only parameters (D-0104, I#602)** — a bare `/` separator in the
parameter list makes every parameter *before* it positional-only: it may only be
supplied positionally at a call site, never by name (Python semantics; the mirror
of the keyword-only `*`). The `/` appears at most once, must follow at least one
parameter, and must come before any `*`. Parameters after `/` (and before any
`*`) stay positional-or-keyword:

```python
def f(int64 x, int64 y, /, int64 z) -> int64:
    return x + y + z
f(1, 2, 3)                           # all positional
f(1, 2, z=3)                         # z (after `/`) may be passed by name
# f(x=1, y=2, z=3)                   # error: x/y are positional-only
```

**Variadics** — homogeneous, Java-style `TYPE... name`, received as a list:

```python
def sum_all(int64... nums) -> int64:
    auto total = 0
    for n in nums:
        total = total + n
    return total
sum_all(1, 2, 3)                     # 6
```

**Keyword-collector `**kwargs` (#601)** — a trailing `V **name` parameter
collects any extra keyword arguments into a homogeneous `dict[str, V]`, where
`V` is the declared value type (the key is always `str`). It is the mirror of
the positional variadic: at most one, always the last parameter, and it carries
neither a default nor the `...` marker. The body uses it as an ordinary dict:

```python
def tally(int64 base, int64 **counts) -> int64:
    auto total = base
    for k in counts.keys():
        total = total + counts[k]
    return total
tally(0, a=1, b=2, c=3)              # 6  (a/b/c collected into counts)
```

Fully heterogeneous Python kwargs (mixed value types) remain out of scope for
v1; model those through `pyobject`/interop.

**Starred call arguments `f(*args, **kwargs)` (#597)** — at a call site, `*expr`
unpacks an iterable into positional arguments and `**expr` unpacks a
`dict[str, V]` into keyword arguments. Python argument order holds: positionals,
then `*`, then keywords, then `**`.

```python
auto xs = [1, 2, 3]
sum_all(*xs)                          # 6   (list spread into the variadic)
sum_all(10, *xs)                      # 16  (fixed arg then spread)
auto p = (3, 4)
dist(*p)                              # tuple expands into fixed x, y
auto d = {"a": 1, "b": 2}
tally(0, **d)                         # dict spread into **counts

def forward(int64... args, int64 **opts) -> int64:
    return sum_all(*args) + tally(0, **opts)   # the forwarding idiom
```

Because Zap is statically typed with fixed arity, a statically-sized **tuple**
expands elementwise into fixed parameters, but a runtime-length `*list`/`*set`
can only feed a `TYPE... name` variadic, and `**dict` can only feed a
`V **name` collector — spreading an unknown-length value into fixed parameters
is rejected (ZAP5122). In this version spreads are supported in calls to named
functions, with at most one `*` and one `**` per call.

## 8. Comprehensions & slicing (D-0026)

```python
auto squares = [x*x for x in range(10)]
auto evens   = [x for x in xs if x % 2 == 0]
auto lookup  = {k: v*2 for k, v in items}
auto uniq    = {x % 3 for x in xs}        # set comprehension -> set[int64]

auto head = xs[0:3]       # list slice -> a copy (D-0030)
auto view = a[0:3]        # array slice -> a view (D-0030)
```

A list, set, dict, or generator comprehension takes **any number of `for`
clauses with interleaved `if` filters** (#599). Nested `for` clauses iterate in
Python's left-to-right, outer-to-inner order, and each `if` filters the clauses
to its left (it is evaluated inside the loop of the `for` it follows, before the
next clause runs):

```python
auto prod  = [x*y for x in xs for y in ys if x != y]
auto pairs = [(i, j) for i in range(3) for j in range(3) if i < j]
auto grid  = {x: y for x in xs if x > 0 for y in ys}
```

A single `for` clause with an optional `if` keeps its earlier behavior
unchanged; the general form desugars to nested loops with each filter at its
clause's level.

### 8.1 Generator expressions (#596, D-0026)

A **generator expression** `(elem for CLAUSES)` uses the same clause grammar as
a comprehension but is written with parentheses and is **lazy**: it evaluates to
an `Iterator` (§6.x, D-0048) that yields each `elem` on demand rather than
building a collection, so it holds no intermediate list and can be consumed once.

```python
auto g     = (x*x for x in xs if x > 0)   # a lazy Iterator, not a list
auto total = sum(x*x for x in range(5))   # summed without materializing a list
for y in (f(x) for x in xs):              # iterated one element at a time
    ...
```

A generator expression's loop variables live only inside the generator (they do
not leak into the enclosing scope, exactly like a comprehension); a walrus in a
filter still binds the enclosing scope. As the sole argument of a call it needs
no parentheses of its own — `sum(x for x in xs)` — but with any other argument
it must be parenthesized: `f((x for x in xs), y)`. It desugars to an anonymous
generator function (`yield`-based, I#67) whose parameters are the captured free
variables, so it reuses the one iteration protocol. A genexpr nested directly
inside another genexpr (`(v for v in (w for w in xs))`) is the "nested
generators" case I#67 deferred — one generator driving a second across its own
`yield` — and is not supported yet; iterate the inner one through an
intermediate `for` or a materialized collection instead.

## 9. Strings: operations, methods, interpolation

### 9.1 Operations (ticket #284, D-0025)

`str` indexing, slicing, iteration and `len` are **by Unicode codepoint**;
`s[i]` yields a `char`, a slice yields a `str`, iteration yields `char`, and
`len(s)` is the codepoint count (so `len("héllo") == 5`, #374/B6). Comparison
is content-based (`==`/`!=`) and lexicographic by codepoint (`< <= > >=`, which
for UTF-8 equals byte order). `+` concatenates; `in` tests for a substring.

```python
auto s = "Hello, World"
print(ord(s[0]))         # 72   (s[i] -> char; ord(char) -> int)
print(s[7:])             # "World"   (slice -> str; Python bounds, negatives, step)
print(s[::-1])           # "dlroW ,olleH"
print("abc" < "abd")     # True
for c in s:              # iterate codepoints (char)
    pass
if "World" in s:         # substring membership
    pass
```

`char` is a Unicode scalar (an `i32`). Conversions: `ord(c)` → codepoint `int`;
`chr(n)` / `char(n)` → the `char` for codepoint `n` (a non-scalar `n` is a
`ValueError`); `str(c)` → the one-codepoint string; `str(n)`/`str(x)` renders an
int, float, bool, char or str.

A `char` compares with a `str` **by value**, as the one-codepoint string it
renders to (#2541, decisions/lang/2541-char-str-value-comparison.md), so ported
Python behaves the same: `s[i] == "/"`, `"a" <= c <= "z"`, `c in "abc"`,
`c in list_of_str`, `"/" in set_of_char` and `match c: case "/":` all compare by
value (`c == "ab"` is `False`). A `char` against a number compares its codepoint
(`c == 47`). A `match` literal that can never equal the scrutinee (`case "ab"`
on a `char`, `case "1"` on an `int`) is a compile error (ZAP4099).
Containers follow (#2559): `set[char] == set[str]`, `dict` keys and values,
`oset`, set subset ordering and fixed tuples (`(s[0], 1) == ("a", 1)`) compare by
value, as the same containers of one-character strings do in Python. Fixed
tuples of different layouts compare field by field; different lengths are
unequal, and a tuple that is a prefix of another sorts first.

Value ⇄ string conversion builtins (#285/#282, D-0026):

| Builtin | Result | Notes |
|---|---|---|
| `str(x)` | `str` | renders an int/float/bool/char/str; `bytes` renders its `b'…'` repr (#2178); `str(b, encoding, errors="strict")` decodes (utf-8 / ascii / latin-1; unknown codec → `LookupError`, strict failure → `UnicodeDecodeError`, #1459, #2523); user types → Display protocol, #274 |
| `bytes(x)` | `bytes` | `bytes()` empty · `bytes(str)` UTF-8 encode · `bytes(str, encoding, errors="strict")` encode (#2519) · `bytes(list[int])` each byte `0..=255` (#337) |
| `int(s)` | `int64` | parses a decimal integer; raises a catchable `ValueError` on a malformed string (#456) |
| `float(s)` | `float64` | parses a float; faults on a malformed string (also converts a number/bool) |
| `bool(x)` | `bool` | Python truthiness: a number/char is false at zero, a str false when empty, a bool is itself |
| `format(x, spec)` | `str` | renders `x` through the format spec (§9.3); `spec` is a string literal in v1 |

`int(x)` also converts a number to `int64`; `float(x)` converts a number/bool
to `float64`. `int`/`float` are the string-**parsing** conversions; the
width-specific numeric casts (`int32`/`int64`/`float32`/`float64`, D-0020) do
not parse strings.

For the immutable base-10 `Decimal` type (#1849), `int(d)` truncates into
`bigint`, `float(d)` converts to `float64`, and `bool(d)` is false exactly at
zero of either sign. Integer conversion of infinity raises `OverflowError`,
while conversion of NaN raises `ValueError`. `round(d)` returns a half-even `bigint`, and `round(d, ndigits)` returns
a Decimal at the requested scale. See the
[Decimal methods and bounds](decisions/stdlib/1849-decimal-parity.md).

For the immutable rational `Fraction` type, `int(f)` truncates to `bigint`,
`float(f)` rounds the exact quotient to binary64, and `bool(f)` is false
exactly at zero. `round(f)` returns a half-even `bigint`. With an explicit place
count, `round(f, ndigits)` returns a Fraction.
[Fraction methods and bounds](decisions/stdlib/1838-fractions-parity.md).

> `len(s)` currently returns the **byte** length (it equals the codepoint count
> for ASCII). A codepoint-based `len(str)` is pending the `str`/`bytes`
> representation split (#284). The reachable byte view for byte-level work (e.g.
> SigV4 percent-encoding) is `s.encode()`, the UTF-8 `bytes` (#2519).

### 9.2 Methods (ticket #284)

String operations are **methods on `str`** (there is no `strings` module):

| Method | Result | Notes |
|---|---|---|
| `s.upper()` / `s.lower()` | `str` | ASCII case in v1 |
| `s.strip()` / `s.lstrip()` / `s.rstrip()` | `str` | ASCII whitespace |
| `s.split(sep)` | `list[str]` | non-empty `sep` |
| `sep.join(parts)` | `str` | `parts : list[str]` |
| `s.find(sub)` / `s.index(sub)` | `int` | codepoint index; `find` → -1, `index` raises when absent |
| `s.rfind(sub)` / `s.rindex(sub)` | `int` | last-match codepoint index (#1630); `rfind` → -1, `rindex` raises when absent; empty `sub` → `len(s)` |
| `s.replace(old, new)` | `str` | all occurrences |
| `s.startswith(p)` / `s.endswith(p)` / `s.contains(sub)` | `bool` | |
| `s.encode(encoding="utf-8", errors="strict")` | `bytes` | utf-8 / ascii / latin-1; unknown codec → `LookupError`, unencodable character → `UnicodeEncodeError` (#2519) |

The position- and character-oriented methods operate in **codepoints**, not
UTF-8 bytes, consistent with indexing, slicing and `len` (#1638): `find`/`index`
and `rfind`/`rindex` return codepoint indices; `count("")` is `len(s) + 1`;
`expandtabs` advances one column per codepoint; char-set `strip`/`lstrip`/
`rstrip` trim whole codepoints (so the result is always valid UTF-8);
`translate` keys its `dict[str, str]` by whole codepoint; and `ljust`/`rjust`/
`center` repeat a one-codepoint `fill` (a `fill` that is not exactly one
codepoint raises a catchable `TypeError`, #1648). ASCII classification (`is*`)
and case folding remain ASCII-only in v1.

### 9.3 Interpolation (f-strings, #285/D-0026)

An f-string `f"...{expr[!conv][:spec]}..."` interpolates expressions. Each
replacement field holds a full Zap expression; `{{` and `}}` are literal
braces. A field with no spec renders via `str(expr)` (so `str(n)` and `f"{n}"`
produce byte-identical text), and a field with a `:spec` renders via
`format(expr, "spec")`. An f-string lowers to the concatenation of its literal
runs and formatted fields.

```python
auto n = 5
auto x = 3.14159
print(f"there are {n} items ({n*2} halves)")
print(f"{n:04d} {n:#x}")        # 0005 0x5
print(f"{x:.2f}")               # 3.14
print(f"%{255:02X}")            # %FF   (byte -> percent-encoding, SigV4)
```

**Format mini-language** (`spec`, a subset of Python's): `[[fill]align][sign]["#"]["0"][width]["." precision][type]`.

| Field | Meaning |
|---|---|
| `fill`+`align` | `<` left, `>` right, `^` center, `=` pad after the sign; `fill` is any char |
| `sign` | `+` always, `-` negatives only (default), space for a leading space on non-negatives |
| `#` | alternate form — `0b`/`0o`/`0x` prefix on int types |
| `0` | zero-pad to `width` (sign-aware) |
| `width` | minimum field width (counted in bytes; exact for ASCII) |
| `.precision` | float decimal places, or a string truncation length (codepoints) |
| `type` | int `b`/`o`/`x`/`X`/`d`, float `e`/`E`/`f`/`F`/`g`/`G`, string `s` |

A **user type or container** renders through the Display protocol (§9.4): a
struct, tier-1 enum, tuple, or `list`/`dict`/`set` with no spec renders in an
f-string field exactly as `str(expr)` and `print(expr)` do.

v1 limitations (documented): the `!r`/`!a` conversions are not accepted (only
`!s`; Zap draws no `repr`/`str` quoting distinction — §9.4); a field cannot
contain a string delimited by the same quote as the f-string (use the other
quote); nested `{...}` inside a spec, and non-ASCII `fill` characters, are not
supported; `format`'s spec must be a string literal. A malformed field is
`ZAP2017`; an invalid spec is `ZAP4026`.

### 9.4 Value rendering (the Display protocol, #274/D-0124)

Every value renders to text through **one** protocol, shared by `print(x)`,
`str(x)`, f-string fields, the REPL, and doctests — so all four produce
byte-identical text for the same value. Built-in scalars render as expected
(numbers, `True`/`False`, `Optional[T]` as its payload or `None`).

**The `str`/`repr` distinction.** As in Python, a leaf `str`/`char`/`bytes`
renders differently at the top level vs. nested:

- Top level of `print`/`str`/an f-string field: a string renders **unquoted**
  (`hello`).
- Nested as a struct field, container element, or tuple element: a string
  renders **quoted** (`'a'`), `bytes` as `b'…'`, a `char` as `'c'`.

Every other value type (numbers, `bool`, enums, structs, tuples, containers)
renders identically in both positions.

**User types and containers:**

- A **reference struct** or **exception value** whose value is `None` renders
  as `None` in both `str` and `repr` contexts, including nested fields and
  elements. Rendering skips field access, the exception message and
  user-defined renderers for that value (#2572).
- A **struct** with no renderer gets the **default field-wise form**
  `TypeName(field=value, …)` — no opt-in required; fields render recursively
  (nested structs, tuples, enums, containers, `Optional`, scalars), strings
  quoted (`Point(name='ada')`).
- A **tier-1 enum** renders its qualified canonical variant name,
  `EnumName.VARIANT`.
- A **tier-3 data-carrying enum** (D-0046) renders structurally:
  `EnumName.Variant(field=value, …)` for a data-carrying variant (fields always
  labelled, each rendered quoted-when-string: `Shape.Circle(r=2.0)`) and
  `EnumName.Variant` for a payload-free variant (`Shape.Unit`). A recursive enum
  (`Expr.Add(l=…, r=…)`) renders recursively.
- A **tuple** renders the Python form `(v0, v1, …)` (a one-element tuple keeps
  its trailing comma, `(v0,)`).
- A **`list`/`dict`/`set`** renders the Python form `[v0, v1]` / `{k0: v0, …}` /
  `{v0, v1}`, with elements/keys/values quoted-when-string; the **empty forms**
  are Python-exact: `[]`, `{}` (empty dict), and `set()` (an empty set is never
  `{}`). Containers nest and carry structs/tuples/enums.
- **Overrides:** a hand-written `__str__` (preferred) or `__repr__`, or
  `@derive(Repr)`, overrides the default (D-0047); `@derive(Repr)` recurses
  through all field types and, like the default, now renders a `str` field
  **quoted**.

```python
struct Point:
    int64 x
    int64 y

auto p = Point(x=1, y=2)
print(p)                       # Point(x=1, y=2)
print(str(p))                  # Point(x=1, y=2)   (identical)
print(f"pt={p}")               # pt=Point(x=1, y=2)
print([1, 2, 3])               # [1, 2, 3]
print(["a", "b"])              # ['a', 'b']        (elements quoted)
print({"k": 1})                # {'k': 1}
print("a")                     # a                 (bare string unquoted)
print(Shape.Circle(r=2.0))     # Shape.Circle(r=2.0)   (tier-3 enum, #706)
print(Shape.Unit)              # Shape.Unit            (payload-free variant)

Drawable d = Point(x=1, y=2)   # a concrete struct behind an interface
print(d)                       # Point(x=1, y=2)       (interface value, #707)
```

An **interface value** renders as its concrete type would (#707): the render
dynamically dispatches through the interface's itable to the concrete type's
renderer, exactly as an interface method call dispatches (D-0016). Only structs
sit behind an interface today (interface conformance is structural over structs),
so the tier-1/tier-3 enum, tuple, and container renderers are reached through the
interface as the concrete struct's fields.

**Deferred (never silent, a #274 follow-up):** the recursive **cycle guard** — the
default renderer recurses with **no cycle guard** (see limitations). No
object-identity/address form (`<TypeName @ 0x…>`) is provided.

**Known limitations (v1).** The renderer recurses with **no cycle guard**, so a
cyclic object graph would recurse without bound — as a hand-written recursive
`__repr__` would (CPython guards only built-in containers). A cycle is not yet
constructible through the supported surface (a self-referential `Optional[Self]`
field does not lower; container back-edges need rebinding a container into
itself), so the guard stays latent. A quoted string's escaping is ASCII-focused:
non-printable non-ASCII codepoints are not escaped.

## 10. Errors & exceptions (D-0007, D-0029)

Unchecked exceptions; nothing is ever forced to be caught.

```python
try:
    raise ValueError("bad integer")
except TypeError:
    print("wrong kind of error")
except ValueError as e:
    print("recovering:", e)  # e is the exception message (a str)
finally:
    cleanup()
```

- `raise` throws; built-in faults (divide-by-zero, index-out-of-range, `None`
  access) also throw.
- `except` catches (optionally); `finally` always runs, including during
  unwinding.
- Uncaught exceptions unwind to the top of the coroutine and terminate with a
  stack trace. Exception types form a Python-like hierarchy.
- Built-in exception types are `BaseException`, `Exception`, `ValueError`,
  `TypeError`, `LookupError`, `IndexError`, `KeyError`, `ArithmeticError`,
  `ZeroDivisionError`, `RuntimeError`, `StopIteration`, `Cancelled`,
  `ScopeTimeout`, `ExceptionGroup`, `TimeoutError`, `AssertionError`, `EOFError`,
  `MemoryError`, `OSError`, `FileNotFoundError`, `NullReferenceError`, and
  `RegexError`.
  `IndexError` and `KeyError`
  derive from `LookupError`; `ZeroDivisionError` derives from `ArithmeticError`;
  `FileNotFoundError` derives from `OSError`; `RegexError` derives from
  `ValueError`; those
  intermediate types derive from `Exception`. `Cancelled` derives directly from
  `BaseException`, so `except Exception` does not suppress cancellation.
  `ScopeTimeout` (raised to the caller when a `scope(timeout=…)` deadline expires)
  derives from `Exception` and so is catchable by `except Exception`. `TimeoutError`
  (raised when a socket read exceeds the per-park deadline set by
  `net.set_read_timeout` or the whole-operation budget set by
  `net.set_read_deadline`) likewise derives from `Exception`, and is distinct from
  a clean EOF (an empty `net.recv` result) so a server can tell an idle/read
  timeout apart from a peer close. `OSError` is the generic operating-system / I/O
  error base and derives from `Exception`; across the `os` / `fs` / `io` surface an
  errno-driven failure raises `OSError`, and a missing path raises
  `FileNotFoundError`, so a caller can select defaults for an absent file without a
  prior existence check (a missing executable passed to `process` likewise raises
  `FileNotFoundError`). A failure to obtain entropy from the operating-system
  CSPRNG — backing `crypto.random_bytes`/`token_hex`/`token_urlsafe`/`randbelow`/
  `choice` and `uuid.uuid1`/`uuid4`/`uuid7`/`nanoid` — also raises `OSError`, and
  the raising call releases any scratch it holds and discards any partially-filled
  buffer, so the result is never observable and no allocation is leaked on the
  failure path (#1600). A **bounded or temporary** allocation failure
  raises a catchable `MemoryError` (#882, #1581, #1598, #1600): the arena
  `cap`/heap-OOM path, and the bounded temp-buffer wrappers (`str.expandtabs` /
  `str.translate` / `str.format_map`, `http.url`, `crypto.token_urlsafe`, and the
  stable `list.sort` / `sorted` scratch buffers) that build a sized result and can
  fail their backing `malloc`/`realloc` (a failed wrapper releases any sibling
  scratch it already holds before unwinding). `MemoryError` descends directly from `Exception`, so
  `except MemoryError` and `except Exception` both catch it, and `finally` / `with`
  cleanup runs on the unwind path. A failure of the **GC's own infrastructure**
  allocation — the collector's block/large-object maps, the `ZAP_GC_HEAP_LIMIT`
  caps, or a general heap exhaustion observed at an unrooted allocation site — is
  **not** recoverable and stays a clean fail-stop: the runtime prints
  `zap: out of memory` and `abort()`s rather than unwinding (unwinding there would
  itself need to allocate and would traverse unrooted temporaries; D-0119,
  decisions/lang/1581-memoryerror-reconciliation.md). Bad caller
  input (an invalid `io.open` mode, an empty path) raises `ValueError`.
  `NullReferenceError` is the catchable type for a null (non-`Optional`)
  reference dereference — a null field read/store, method receiver, index base,
  or for-iteration base (#1489) — and derives from `Exception`; its message is a
  located string (the source location, plus the field name and owning type when
  known, e.g. `null dereference reading field 'name' of 'Node' at foo.zap:7`).
  `RegexError` is the dedicated type for a regex failure (an uncompilable pattern
  or a bad replacement-group reference, §14) and derives from `ValueError`, so a
  bad pattern is caught by `except RegexError`, by `except ValueError`, and by
  `except Exception`; its message carries the PCRE2 diagnostic.
  The remaining listed leaf types derive from `Exception`; `Exception` derives
  from `BaseException`.
- `raise E(message)` constructs a typed built-in exception. Raising a string is
  shorthand for raising `Exception(message)`. A typed `except E` catches `E`
  and its subclasses; clauses are tested in source order. A bare `except` is a
  catch-all and must be last. In `except E as e`, `e` is the message string.
- A user-defined exception is a `struct` marked `@exception` (#1278). Only an
  `@exception` struct may be raised (`raise MyError(message)`, one string
  message) or named in an `except` clause; raising or catching a plain struct is
  a compile error (ZAP5139 / ZAP5140). An `@exception` type derives from the
  built-in `Exception` (so `except Exception` still catches it) and retains its
  identity when propagated. `@exception(Parent)` additionally groups the struct
  under another `@exception` struct, forming a catchable **family**: `except
  Parent` then catches the member (and every sibling), while a more specific
  clause earlier in source order still wins. The parent is itself an ordinary
  raiseable `@exception` (a family root is not a distinct kind), families may be
  multi-level, and each member has at most one parent (an acyclic forest). The
  marker adds only a catch-family edge — no field or method inheritance (general
  inheritance is the deferred Full-OO epic #66).
- `raise E(message) from cause` chains an explicit cause (D-0103). The `cause`
  is recorded on the raised exception; when `cause` is a caught exception it is
  stored as that exception (keeping its type and any further cause), otherwise a
  `str` cause is wrapped in `Exception`. In a handler, `e.cause` reads the
  explicit cause's message (an empty str when there is none). An uncaught
  chained exception renders a two-section traceback — the cause's own section,
  the line `The above exception was the direct cause of the following
  exception:`, then the new exception's section — matching CPython's explicit
  (`raise ... from`) chain. `from` is a contextual word, not a reserved keyword,
  so it remains usable as an ordinary identifier.
- A bare `raise` (no operand) inside an `except` handler re-raises the exception
  currently being handled, preserving its type and identity — the canonical
  Python re-raise (#657, D-0116). It re-throws the very object the handler
  caught, so a `ValueError` re-raised from an `except Exception` handler is
  still caught by an enclosing `except ValueError` (and `except E as e` then
  bare `raise` re-raises that same `e`). The innermost active exception is
  re-raised: a bare `raise` in a nested handler re-raises that nested handler's
  exception. Unlike Python, which defers an out-of-context bare `raise` to a
  runtime `RuntimeError: No active exception to re-raise`, Zap tracks the active
  exception lexically and per function and rejects the impossible cases at
  compile time (ZAP6002): a bare `raise` in a `try` body, in an `else`/`finally`
  that is not handling an exception, at top level, or in a function merely
  *called* from a handler (Zap does not implement Python's dynamic,
  cross-call-frame re-raise in v1). Full traceback preservation across the
  re-raise rides on the green-stack unwinder (I#475) and is a follow-up; type
  and value/identity are preserved today.

### 10.1 `except*` — exception-group handling (D-0129, #605)

A `scope:` that collects two or more concurrent child failures re-raises them as
an aggregate `ExceptionGroup` (§12, D-0045). `except*` handles such a group
declaratively — the Python 3.11 construct, with Zap's bare-for-single rule:

```python
try:
    scope:
        spawn fetch(a)          # raises TimeoutError
        spawn parse(b)          # raises ValueError
except* TimeoutError as timeouts:
    for m in timeouts.exceptions:   # eg is always a GROUP; iterate its messages
        log_retry(m)
except* ValueError as values:
    report(values)
```

- A `try` is **all-`except` or all-`except*`** — the two forms cannot be mixed
  (`ZAP3001`). An `except*` clause **requires a type**; a bare catch-all
  `except*:` is rejected (`ZAP3001`).
- Each `except*` clause peels the sub-exceptions of the in-flight group matching
  its type (subclasses included) into a **sub-`ExceptionGroup`**, binds `as NAME`
  to that group (always a group, even for a single match), and runs its handler.
  Unlike plain `except` (first-match-only), **every** `except*` clause whose type
  matches some sub-exception runs, in source order.
- A **bare** (non-group) exception is matched as a **one-element group**, so a
  single failure caught by `except* E` behaves uniformly — `try/except E` (single
  failure) and `except*` (fan-out) coexist.
- After the last clause the **unmatched remainder auto-re-raises**: nothing when
  all sub-exceptions were handled, the single survivor **bare** (so a plain
  enclosing `except E` still catches it, keeping bare-for-single), or a fresh
  `ExceptionGroup` when two or more remain.
- The `ExceptionGroup` type is retained: `except ExceptionGroup as eg` still
  catches a whole group, and `eg.exceptions` yields the sub-exception messages as
  a `list[str]` for manual inspection (iteration). Sub-exceptions are kept in a
  stable, sorted-by-message order, so group rendering and `.exceptions` agree
  regardless of coroutine scheduling.
- A handler that itself raises replaces the in-flight group and abandons the
  remainder (mirroring plain `except`); `finally` still runs.

## 11. Resource cleanup (D-0027)

Context managers and `try/finally` (no Go-style `defer`):

```python
with open("f.txt") as fh:
    process(fh)         # fh is closed on block exit, even on exception
```

## 12. Concurrency (D-0008, D-0013, D-0031–D-0034)

Lightweight coroutines + channels (CSP) on an M:N scheduler.

```python
auto ch = channel[int64]()        # unbuffered (rendezvous)
auto bch = channel[int64](100)    # buffered, capacity 100

spawn worker(ch)                  # launch a coroutine (fire-and-forget)

ch <- 42                          # send
auto v = <-ch                     # receive
auto w, ok = <-ch                 # comma-ok receive
close(ch)

select:
    case v = <-ch:
        handle(v)
    case bch <- 1:
        sent()

scope:                            # structured concurrency (D-0044)
    spawn producer(ch)
    spawn consumer(ch)
    # dedent joins both; a child's failure cancels siblings and re-raises

spawn detached metrics_flusher()  # daemon: opts out of all scopes (D-0044)
```

- **Channels (D-0031):** unbuffered by default; `(capacity)` makes it buffered;
  `close`, comma-ok receive, and `select` for multiplexing.
- **Sync primitives (D-0032):** `Mutex`, `RLock`, `RWMutex`, `WaitGroup`,
  `Once`, `Event`, `Semaphore`, `Condition` and atomics. Lock guards release
  on block exit. WaitGroup can join fire-and-forget coroutines and supports
  timed waits in seconds.
- **Blocking queues:** the bundled `queue` module offers typed FIFO, LIFO
  and priority queues with deadlines, task completion and shutdown. See the
  [sync and queue decisions](decisions/stdlib/2060-sync-parity.md).
- **Cancellation (D-0033; surface D-0044):** structured concurrency — a `scope:`
  block owns the coroutines spawned inside it and joins them at the dedent; a
  child failure cancels siblings and re-raises (an aggregate `ExceptionGroup` if
  several fail, D-0045), which `except*` can split by type (§10.1, D-0129). `scope(timeout=<ms>, on_error=OnError.Cancel|Wait)`
  adds a deadline and selects the failure policy (D-0094). The `timeout` value is a
  **nonnegative integer number of milliseconds** — no unit suffix and no `Duration`
  type (`_` digit separators are allowed, e.g. `timeout=30_000`); a negative value
  raises `ValueError`, and zero cancels immediately. At expiry, cancellation reaches
  owned children (including nested scopes and parked channel and synchronization waits);
  `finally`/`with` run and the scope awaits them. After draining, the scope raises
  **`ScopeTimeout`** to its caller — an `Exception` subtype carrying the deadline and
  the complete set of coroutines still outstanding at the deadline (each by name and
  what it was parked on). A recorded child failure takes precedence over the
  timeout. `timeout`, `on_error`, and `cancel_on` are orthogonal: none caps or
  references another. On a `timeout` deadline, `grace` is an optional
  integer-millisecond **cooperative-drain window** after which a child that still
  has not drained is **severed** — detached and leaked like `spawn detached` (never
  force-unwound or freed), surfaced to stderr / the coroutine dump — and the scope
  raises `ScopeTimeout` with the process still alive (#825, D-0142). A bare
  `scope(timeout=T)` with no `grace` severs immediately (implicit grace 0); the
  deadline join never hangs and never force-exits the process. Process hard exit is
  reserved for the `cancel_on` signal-shutdown path (`grace` there is the
  hard-exit deadline, measured from the first such signal). A severed orphan has no
  happens-before join edge to the caller, so reading its partial state is a bounded
  race (D-0141). Completion before the deadline disarms the timer. Cancellation
  remains cooperative; CPU loops must `checkpoint()`. `spawn detached <call>` opts
  out of scope ownership (daemon; Go exit semantics). The children receive `Cancelled`,
  which is outside `Exception`.
- **Spawn call forms (D-0118):** `spawn` accepts three callable forms — a named
  function (`spawn worker(ch)`), a user-struct method call
  (`spawn server.handle(conn)`), and a first-class function value (`spawn f(x)`,
  where `f` is a variable, field, or expression of `fn(...)->...` type — a bound
  lambda, a closure, or a function value). Arguments and the receiver/closure are
  captured **eagerly in the parent** (so capture cannot race the child, D-0034). All
  forms take **positional arguments only** — no keyword, spread, or default
  filling. A bare lambda *literal* operand (`spawn (lambda: log(x))()`) is a compile
  error (`ZAP5076`): a lambda has no type without a function-typed context, so bind
  it to a name first (`auto log_it = lambda: log(x); spawn log_it()`). Keyword/spread
  arguments, an arity mismatch, and a non-callable operand are also `ZAP5076`.
- **Memory model (D-0034):** data-race-free programs are sequentially
  consistent; data races are bugs.

### 12.1 Concurrency-safety surface: `@shareable` + the sharing lint (D-0113, #664)

Module-level mutable state (§3.1) is shared across coroutines **unsynchronized**.
Zap keeps the light model honest with an **advisory** surface that is *never* a
dialect: the same program compiles whether or not you heed it.

```python
@shareable                         # a trusted assertion: safe under sharing
struct Registry:
    Mutex guard
    dict[str, int64] entries

Registry reg = Registry(...)       # mutable global of a @shareable type — no warning

int64 hits = 0                     # mutable global of a plain type
def bump():
    hits += 1                      # warning[ZAP5125]: shared mutable access
    hits += 1  # noqa              # suppressed at this one site
```

- **`@shareable`** marks a `struct` as safe under concurrent shared access. It is
  a **trusted, unverified** claim — the compiler does not prove it — takes no
  arguments, and is reflectable: `reflect_has(T, "shareable")`.
- **The built-in concurrency primitives carry it implicitly:** `Atomic`, `Mutex`,
  `WaitGroup`, `Once`, and the `concurrent` collections `Counter`/`Queue`. The
  lint applies **one uniform rule** to user and built-in types alike — there is
  no separate hardcoded allowlist.
- **The sharing lint (`ZAP5125`, a warning)** fires at each read or write of a
  **mutable** module global whose type is **not `@shareable`**. A `const` global
  **never** warns (it cannot race); a mutable global of a `@shareable` type is
  silent. Accesses inside the single-threaded module-init pre-pass, and names
  shadowed by a local, do not warn.
- **Suppress one site** with a trailing `# noqa` (all codes on the line) or
  `# noqa: ZAP5125` (specific codes). Line-based, warning-only.
- **Policy:** `zap build/run/ir --warnings-as-errors` (alias `-Werror`) makes any
  surviving warning fatal, for CI. Off by default; it never changes what the
  language accepts.

The lint is advisory; a data race is still a bug (§12 memory model). The
*dynamic* backstop is the runtime **data-race detector**, `zap run/test --race`
(alias `-race`): a test-time diagnostic (D-0114, #665) that catches real races
the lint cannot see statically. It is a **Zap-native happens-before / vector-
clock** detector (not LLVM/Clang ThreadSanitizer, which assumes pthreads and
`malloc` rather than Zap's user-space coroutines and GC heap). It instruments
exactly the ZAP5125 set — a mutable, non-`@shareable` module global — so an
`Atomic`/`Mutex`/`@shareable`-guarded version is clean, and reports an
unsynchronized racing access with a source location. It is off by default and
**never** changes what the language accepts, only whether accesses are checked
at run time. The detector is now **live** (slices 1–3, #677/#678/#679): under
`--race` each coroutine carries a vector clock, each synchronization object a
release/acquire clock, and each instrumented global shadow state. The
happens-before edges now live are:

- **spawn** — parent → child at creation;
- **`Mutex`** — `unlock` (release) → `lock` (acquire);
- **channels** — a send → the matching receive, for both an unbuffered/rendezvous
  hand-off and a buffered one (through the ring-buffer slot);
- **`WaitGroup`** — every `done()` → a `wait()` that returns;
- **`Once`** — the winner's `once_end` → every other caller's `once_begin` return;
- **`Atomic`** — clean by exemption (a `@shareable` cell is not instrumented).

A conflicting access with no ordering edge is reported — naming the global, each
access's coroutine and source span — and the process exits non-zero. The report
is diagnostic output (not a stabilized surface). The detector is correct under
`ZAP_MAXPROCS>1` (true parallelism; validated across the fixture set). Still
tracked as follow-ups under #665: the **main/native thread's own accesses** are
untracked (a genuine main-vs-coroutine race is missed; races between spawned
coroutines are caught), **shared heap objects** beyond module globals are a
split-out slice-4 phase (#684), and full **multi-frame stack traces** await the
I#475 green-stack unwinder.

## 13. Modules, imports, visibility (D-0028, D-0052)

```python
import math                    # a Zap module (logical name)
import datetime as dt          # aliasing
import jsonlib, boto           # multiple on one line
import (jsonlib, boto as b)    # grouped form, per-item alias
import python "numpy" as np    # CPython interop (design/0003)
```

One file = one module; a directory = a package. Everything is public **except**
names starting with `_`, which are private and enforced at compile time.

**Name resolution and built-ins (#2458).** A bare name resolves as in Python:
first to the enclosing callable's local (a parameter, a variable, a loop target,
a `with`/`except`/pattern binding, a lambda parameter or comprehension
variable), then to the module's own top-level definition, then to the
built-in. A program's top-level function, variable, struct, enum, interface or
type alias named like a built-in (`len`, `open`, `close`, `range`, `print`,
...) therefore shadows it for every use in that module: calls, function values,
`key=` arguments, `for` headers, f-string fields, annotations and patterns. A
local shadows a built-in inside its scope, and calling a local whose type can
never be called (`int64 len = 3; len(x)`) is a compile error (ZAP4100). A
program name that matches a runtime seam (`zap_*`) or a prelude function
(`new_counter`) shadows it the same way and never replaces it for the calls the
compiler or the stdlib make. The stdlib always reaches the real built-ins
(decisions/lang/2458-program-names-shadow-builtins.md).

**Packaging (D-0052).** Dependencies are declared in **`zap.toml`** and pinned in
**`zap.lock`**; the resolver is **MVS** (minimal version selection, Go-style —
reproducible, no dependency-hell), and sources are **decentralized** (VCS URL +
semver tag, checksum-verified; no central registry). Source uses clean logical
names that `zap.toml` maps to a source + version. A project-local,
env-var-activated **`zenv`** (`source zenv/activate`) isolates both the Zap
module cache and a nested Python venv at **`zenv/venv`** (which the embedded
CPython uses), for a fully reproducible environment.

**Optional registry (D-0027, experimental).** On top of the decentralized model
there is an *additive* static-file package registry: a fourth `registry` source
resolved through an HTTPS/`file://` index of names → versions → `zap1:`
checksums, verified client-side against the same tree hash a `git`/`path` pin
uses. The CLI covers both ends: `zap publish` packages the current project and
appends its index line + archive to a **static index** (today a local/`file://`
index; an `https://` index needs the hosted authenticated write API, which is
gated on the org move); `zap search <query>` lists packages in a local index and
`zap info <name>` shows a package's published versions, checksums and yank state
from any static index. `zap login` stores a bearer token outside the repo for
the (gated) hosted write path. These verbs are **experimental** (the 1.0 CLI
surface is frozen, D-0076, so they are additive). Full design in
`design/0027-registry.md`.

### 13.1 C foreign-function interface — surface syntax (experimental, FFI-1 / #541)

Zap calls existing C libraries through a plain, link-time **C FFI** (the Rust
`extern "C"` / Go cgo / Zig model — not a plugin ABI), so a C-backed package
binds the library once instead of reimplementing the wire protocol. The full
design, including the GC/scheduler boundary contract, is in
`docs/design/c-ffi.md`; it ships **Experimental** (STABILITY.md §1.5/§4). This
section specifies only the **surface syntax** (FFI-1); the type/ABI mapping and
`@repr(c)` (FFI-2 / #542) and the codegen boundary (FFI-3 / #543) land later, so
in FFI-1 the blocks **parse and are carried but have no semantic effect** — the
front end accepts and otherwise ignores them.

Raw foreign declarations live in an `extern "<abi>":` block of **bodyless**
`def` declarations (type-first, D-0003); linkage lives in a `link:` block:

```python
extern "c":
    def sum_of_squares(int64 n) -> int64
    def PQconnectdb(cstr dsn) -> cptr[PGconn]
    def PQstatus(cptr[PGconn] conn) -> int32
    def PQfinish(cptr[PGconn] conn) -> void

link:
    system "pq"               # link a system library  (-lpq)
    # static "pq"             # link a static archive   (libpq.a)
    # source "csrc/shim.c"    # compile + link vendored C source
    # pkg_config "libpq"      # probe pkg-config for cflags + libs (FFI-7a)
    # when target.os == .linux: system "rt"   # target-guarded (FFI-7a)
```

- The ABI string names the calling convention. FFI-1 accepts only `"c"`; any
  other ABI string is a diagnostic (`ZAP2022`), reserving future ABIs. A
  missing or non-string ABI is likewise rejected.
- An `extern` `def` is a **declaration only** — its implementation lives in the
  linked C library — so it carries no body; a trailing `:` body is a diagnostic
  (`ZAP2023`).
- A `link` directive is one of `system "name"`, `static "name"`,
  `source "path"`, or (FFI-7a / #2322) `pkg_config "mod"` /
  `cflags_from_pkg_config "mod"`, optionally preceded by a one-line
  `when target.os == .<os>:` / `when target.arch == .<arch>:` guard; an unknown
  directive keyword, a non-string argument, or a `target.has(...)` feature guard
  is a diagnostic (`ZAP2024`). An empty `extern`/`link` block is rejected
  (`ZAP2025`). The directives are **inert in FFI-1 but active from FFI-7**
  (§13.7): they emit real link inputs at build time.
- The FFI type vocabulary `cstr`, `cptr[T]`, `cvoid`, `void`, and the `c_*`
  platform aliases (`c_int`, `c_long`, `c_size`, `c_char`) appears in a
  signature as an **ordinary type expression** with no special meaning in
  FFI-1; the type/ABI mapping is FFI-2 (§4 of `docs/design/c-ffi.md`).
- C-compatible aggregates use a `@repr(c)` decorator (parsed through the
  ordinary decorator machinery; its C-layout meaning is FFI-2).

`extern`, `link`, and the directive words `system`/`static`/`source`/
`pkg_config`/`cflags_from_pkg_config` (and `when` as a link guard) are
**contextual keywords**: they are recognized only in these block slots and stay
ordinary identifiers everywhere else.

### 13.2 C FFI — type & ABI mapping and `@repr(c)` (experimental, FFI-2 / #542)

FFI-2 gives the FFI **type vocabulary** meaning in the type system and adds the
`@repr(c)` C-ABI struct layout (`docs/design/c-ffi.md` §4). The FFI type names
resolve as ordinary type expressions **anywhere** — a plain declaration, a `def`
signature, or inside an `extern "c":` block. An `extern` block stays
**non-callable**: FFI-2 resolves and checks the signature types but binds no
callable function (the call boundary + GC pinning are FFI-3 / #543).

| Zap | C | Notes |
|---|---|---|
| `int8`/`int16`/`int32`/`int64`, `uint8`…`uint64` | `int8_t`…`uint64_t` | fixed-width |
| `c_int`, `c_long`, `c_size`, `c_char` | `int`, `long`, `size_t`, `char` | platform aliases → `int32`/`int64`/`usize`/`int8` (LP64: x86-64 / aarch64) |
| `float32` / `float64` | `float` / `double` | |
| `bool` | `_Bool` | 1 byte |
| `cptr[T]` | `T*` | raw, **non-GC** pointer |
| `cvoid` / `cptr[cvoid]` | `void` / `void*` | opaque |
| `cstr` | `const char*` | NUL-terminated |

- The `c_*` names are **aliases** — spellings of the matching fixed-width scalar,
  with no new type identity. They are the platform-width mapping targets (C `long`
  is 64-bit, `size_t` pointer-width unsigned) on the supported targets; other ABIs
  (e.g. Windows LLP64) are out of scope.
- `cptr[T]`, `cstr`, and `cvoid` are **raw C pointers / the C `void`**, distinct
  from every Zap reference type. A C pointer is **non-GC** (the collector never
  traces it) and takes part in **no implicit conversion** with a Zap type, so a Zap
  `str`/`bytes`/reference never silently crosses the boundary; marshalling helpers
  are FFI-3. `cptr[T]` needs exactly one pointee type (a bare `cptr` is an error);
  a C pointer cannot be stored in a Zap `list`/`dict`/`set`/`channel`.
- A **C-compatible aggregate** uses the `@repr(c)` decorator on a `struct`:

  ```python
  @repr(c)
  struct Timespec:
      int64 tv_sec
      int64 tv_nsec
  ```

  `@repr(c)` makes the struct a **C-ABI value aggregate**: fields laid out in
  declared order with the target's natural C padding/alignment, passed and returned
  by value. It confers this value-aggregate representation whether or not the struct
  is also written `value struct` (a plain reference struct, D-0023, has a heap
  header and an unspecified layout, unsuitable for C). Every field must be a C-ABI
  type — a fixed-width integer, a `c_*` alias, `float32`/`float64`, `bool`, `char`,
  a raw pointer (`cptr[T]`/`cstr`), an I#173 C bitfield, or a **nested `@repr(c)`
  struct** (embedded inline at the field's offset, #2224). A GC reference (`str`,
  `bytes`, a collection, `Optional[...]`, a class instance) or a non-`@repr(c)`
  struct is rejected, so the aggregate holds no GC pointers and stays a collector
  leaf; an inline nested `@repr(c)` member is itself a leaf, so nesting preserves
  the invariant. A `@repr(c)` struct that contains itself by value is rejected
  (infinite size) — use a `cptr[...]` back-edge for a recursive C type.
  `@repr(...)` accepts only the `c` keyword. (Passing a `@repr(c)` aggregate across
  the C boundary **by value** is still a tracked follow-up, #2225; within Zap the
  nested layout is emitted and its fields are read/written in place.)

### 13.3 C FFI — call boundary + `pin` (experimental, FFI-3 / #543)

FFI-3 makes an `extern "c"` function **callable**. A call uses the function's bare
C name (never module-mangled) and type-checks its arguments against the declared C
signature, exactly like a free function:

```python
extern "c":
    def PQconnectdb(cstr dsn) -> cptr[PGconn]
    def PQstatus(cptr[PGconn] conn) -> int32
    def PQfinish(cptr[PGconn] conn) -> cvoid

auto conn = PQconnectdb(dsn)       # a direct C call at a GC-safe boundary
```

- Every `extern "c"` call is a **direct** C call wrapped in a GC-safe boundary
  (the FFI-0 / #540 syscall bracket): the calling thread becomes a safepoint for
  the duration — its last Zap frame is the collector's root set, the C frames
  opaque — and hands off its scheduler processor, so a blocking C call does not
  stall other coroutines. A C function cannot raise a Zap exception.
- A signature may use only **C-boundary types**: the fixed-width integers, `usize`,
  `float32`/`float64`, `bool`, `char`, the `c_*` aliases, and the raw pointers
  `cptr[T]`/`cstr`/`cvoid`. A Zap GC value (`str`, `bytes`, a collection,
  `Optional[...]`, a tuple, a class instance) may **not** cross directly — pass a
  `cptr`/`cstr`, or pin it (below). A `@repr(c)` struct may cross **by value**
  (#2225) — codegen classifies it per the platform C ABI (x86-64 SysV eightbyte
  INTEGER/SSE + MEMORY; aarch64 AAPCS HFA / GPR pairs / indirect) and emits the
  coerced register / `byval` / `sret` form — or by pointer (`cptr[T]`). A
  non-boundary type is rejected (`ZAP5145`).

To hand a Zap heap buffer's address to C, **pin** it for the duration with a
`with` region, so the moving collector neither relocates nor frees it:

```python
bytes buf = read_some_bytes()
with pin(buf) as p:
    c_write(fd, p.ptr, p.len)      # p.ptr : cptr[cvoid], p.len : int64
```

`pin(x)` accepts a `bytes`, `str`, or `bytearray` (for a `bytearray` its separate
contiguous data buffer is pinned; numeric-`array` marshalling is a later ticket);
a non-pinnable operand is rejected (`ZAP5146`). The buffer is
unpinned automatically at block exit on **every** path, including an exception
unwinding out of the region, so a pin is never leaked. A pointer C retains past the
call is held through a rooted handle (FFI-4); a C resource is freed by a finalizer
on its Zap wrapper (`PQfinish`-style, reusing ticket #92). Dereferencing a `cptr`
and the raw `extern` layer are **unsafe** — the safe wrapper upholds the pin/root
rules and exposes only safe Zap types.

The C-FFI surface ships **Experimental** (STABILITY.md §1.5/§4).

### 13.4 C FFI — memory & lifetimes (experimental, FFI-4 / #544)

FFI-4 adds the user-facing memory/lifetime surface over the FFI-3 runtime: the
`ffi` module and one further with-head intrinsic, `with leaf(n)`.

**Retained handle.** A Zap pointer C keeps across a safepoint is rooted and pinned
through a handle:

```python
auto h = ffi.root(obj)     # obj stays live AND fixed while C holds it
# ... C retains obj across calls ...
h.release()                # explicit; idempotent (a second release is a no-op)
```

`ffi.root(obj)` returns a `Handle`; `h.release()` drops the root, and if the handle
is itself collected first its finalizer releases it (a dropped handle leaks
nothing). The root table is dynamically grown and its ids are **generation-tagged**,
so a stale or double `release` never frees a reused slot's later occupant.
`ffi.unroot(id)` is the low-level form.

**Atomic-leaf buffer.** A fresh buffer handed to C that holds no Zap pointers:

```python
with leaf(1024) as b:      # b : Leaf; b.ptr : cptr[cvoid], b.len : int64
    c_read(fd, b.ptr, b.len)
```

`leaf(n)` allocates a zeroed, pointer-free buffer of `n` bytes, pinned for the
block (and freed on every exit path like `pin`). The collector never scans it, so a
pointer-shaped value C writes into it is not falsely retained. A non-int size is
rejected (`ZAP5148`).

**String marshalling.** `ffi.to_cstr(s)` copies a `str`/`bytes` into a fresh
NUL-terminated buffer (an embedded NUL raises `ValueError`; empty → `"\0"`), pinned
for the call; `ffi.from_cstr(p)` copies a C `const char*` into a GC `str` (a NULL
pointer raises `ValueError`). Raw C pointer types interconvert at the boundary, so a
pinned `to_cstr` result passes to a `cstr` parameter; a bare `str`/`bytes` still may
not cross implicitly. A `cptr`/`cstr` from C is C-owned — Zap never frees it.

**Finalizer-backed C resources.** `ffi.on_finalize(obj, free_fn, raw)` registers a
declared `extern "c"` free function to run exactly once, with the wrapped `cptr`,
when `obj` is collected (RAII-via-GC, reusing ticket #92). A malformed `ffi.*` call
is `ZAP5147`. `with pin(...)` additionally accepts a `bytearray` (its separate
contiguous data buffer pinned as a `(ptr, len)` borrow). `ffi.on_finalize` is the
accepted v1 finalizer surface; a `@c_free` decorator is a possible future
ergonomic sugar, not in v1. `with pin(...)` also borrows a **contiguous numeric
`array[T]`** as a `(ptr, len)` pair — `p.ptr` the first element's typed base,
`p.len` the element count — for every supported dtype including `complex128`
(whose `(re, im)` f64-pair element is byte-identical to C99 `double _Complex`,
#2237/#2247); a non-contiguous/strided view raises a catchable `ValueError`
(§4 of `docs/design/c-ffi.md`).

### 13.5 C FFI — errors to typed exceptions (experimental, FFI-5 / #545)

The raw `extern "c"` call returns its raw code unwrapped (the `-sys` layer is
unsafe by design); an **opt-in safe wrapper** translates a C failure signal into a
Zap typed exception, per call site:

```python
fd = ffi.checked(open(cpath, flags))             # -1 + errno  -> OSError family
h  = ffi.checked(fopen(cpath, cmode))            # NULL + errno -> OSError family
n  = ffi.checked(some_call(x), fails=0)           # custom int sentinel + errno
m  = ffi.checked(other(x), fails_negative=true)   # fails when return < 0
rc = ffi.checked_code(sqlite3_open(cpath, out), ok=0)  # returned code (no errno)
n2 = ffi.checked(some_call(x), errcheck=failed)   # user predicate decides failure
db = ffi.checked_code(sqlite3_open(cpath, out), ok=0, strerror=sqlite3_errstr)
```

`ffi.checked(call [, fails=N | fails_negative=true])` raises on the failure
sentinel (default: `-1` for a signed-int return, NULL for a pointer return) and
otherwise returns the raw value. `errno` maps as the os/fs surface does —
`ENOENT` → `FileNotFoundError`, every other errno → `OSError`, message
`"<fn>: <strerror>"`. `ffi.checked_code(call, ok=N)` treats the integer return as
an error code and raises `OSError` (`"<fn>: error code <rc>"`) when it is not `ok`
(default `0`), reading no errno. `errno` is captured at the boundary **before**
`exitsyscall` can clobber it; the raise unwinds an enclosing `with pin` / `try`.
Malformed calls are `ZAP5149`–`ZAP5152`.

Two opt-in extensions (FFI-5 follow-up, #2241) act only AFTER the boundary, so the
errno gap-capture is unaffected. `ffi.checked(call, errcheck=pred)` replaces the
built-in sentinel with a user predicate — a bare top-level `def` (non-capturing)
taking the return value and returning `bool`; it is mutually exclusive with
`fails=`/`fails_negative=` and still raises the errno family. `ffi.checked_code(
call, ok=N, strerror=fn)` renders the `OSError` message with a library's own
domain text; `fn` is a bare `extern "c"` `(int) -> cstr` mapper (`gai_strerror`,
`sqlite3_errstr`, …) called on the failure path through the normal FFI-0 boundary
bracket. Malformed uses are `ZAP5153`–`ZAP5155`.

A third opt-in form (FFI-5 follow-up, #2244) covers a C API that reports failure
through an **out-parameter** — an `int*` argument the caller passes by address —
rather than through the return value:

```python
status: int32 = 0
data = ffi.checked_out(parse(src, ffi.out(status)), code=status, ok=0)
# status != 0  ->  OSError "parse: error code <status>"
```

`ffi.out(var)` marks which argument is the out-param; `var` must be a bare local
of a fixed-width integer type, and `code=` names that same variable. The status
lives in caller-owned memory that `exitsyscall` never clobbers, so — unlike the
errno convention — it is simply read back AFTER the boundary and compared to `ok`
(an integer literal, default `0`); no errno gap-capture is involved. On mismatch
`ffi.checked_out` raises `OSError` (`"<fn>: error code <status>"`); `errno=True`
instead maps the out-param code through the errno hierarchy (`ENOENT` →
`FileNotFoundError`, else `OSError`), and `strerror=fn` renders a library-domain
message exactly as on `ffi.checked_code` (the two are mutually exclusive). The raw
return value flows out unchanged on success. Malformed uses are `ZAP5157`
(the `ffi.out` marker), `ZAP5158` (the `checked_out` surface), and `ZAP5159`
(`errno=`/`strerror=` conflict). A dedicated `FFIError ⊂ OSError` subtype and a
programmatic `OSError.errno`/`.code` attribute remain tracked follow-ups.

### 13.6 C FFI — callbacks C→Zap (experimental, FFI-6 / #546)

A non-capturing Zap function is handed to a C library as a callback through the
`cfn` C function-pointer type; state crosses C's `void*` userdata as a rooted
handle, recovered inside the callback:

```python
extern "c":
    def install(cfn[(c_int, int64) -> c_int] cb, int64 userdata) -> cvoid

def on_event(c_int code, int64 userdata) -> c_int:
    EventCtx ctx = ffi.from_handle(userdata)   # recover the rooted object
    ctx.events = ctx.events + 1
    return 0

ctx = EventCtx(0)
auto h = ffi.root(ctx)
install(on_event, h._id)                       # C may invoke on_event, on any thread
```

`cfn[(A, B) -> R]` is a bare C-ABI code address, **strictly disjoint** from a Zap
`fn(...) -> ...` value (the two never convert in either direction); its callback
signature's parameter and return types must be C-ABI, and it appears only in an
`extern "c"` signature. The signature inside the brackets is the `fn`-less arrow
form (`zap fmt` renders it that way; the `fn`-prefixed spelling also parses). Only
a **bare top-level `def`** (non-capturing by construction) or an **`extern "c"`
function's own address** coerces to a `cfn` — a `lambda`, a local closure value, a
bound method, or a signature mismatch is rejected (`ZAP5160`/`ZAP5161`). A `def` is
handed to C through a synthesized C-ABI reverse-boundary trampoline; an `extern`
fn through its raw symbol.

Userdata is a Zap object rooted with `ffi.root(obj)` (§13.4); its generation-tagged
handle **id** (`h._id`, an `int64` — ABI-compatible with a C `void*` on LP64) is
the token handed to C. Inside the callback, `ffi.from_handle(token) -> T` recovers
the object (`ZAP5162` for misuse); a stale, released, or reused-slot id raises a
catchable `ValueError` rather than reading a different object (the generation tag).
The recovered type `T` is fixed by the binding; the FFI layer is unsafe (§11), so
it is the programmer's assertion.

The callback body is the §13.3 boundary **run in reverse**: the trampoline
registers the (possibly C-spawned) thread as a GC mutator and makes it active
before any Zap heap access, and marks it GC-safe on the way back to C — so a
callback fired on a thread the runtime has never seen is sound under both
collectors (precise Immix and Boehm). In v1 a callback runs with **no scheduler P**
(it may allocate, compute and raise, but not schedule heavy work); a
capturing-closure `cfn` trampoline (#2259) is a tracked follow-up.

An **uncaught Zap exception** reaching the callback boundary cannot unwind across
the C frame. By default the trampoline **aborts** (`zap_ffi_cb_abort`). Wrapping the
coercion `ffi.callback(f, on_uncaught=<sentinel>)` (FFI-6b / #2260) instead catches
the exception at the landing pad, marks the thread GC-safe, and returns `<sentinel>`
to C, so the C library's error path runs and the program continues. The sentinel is
type-checked against the `cfn` return at the coercion site — an integer literal for
an integer return, `0`/NULL for a pointer return, omitted for a `void` callback — and
must be a compile-time literal (`ZAP5169` otherwise); a bare callback name keeps the
abort default. The caught exception is dropped silently in v1.

### 13.7 C FFI — build & linking (experimental, FFI-7 / #547)

The `link:` block (§13.1), inert in FFI-1, is **active** from FFI-7: its
directives emit real link inputs onto the toolchain's existing C link line (the
one that already links the `zaprt` runtime).

- `system "x"` links a system library (`-lx`).
- `static "x"` statically links a **vendored** archive, resolved under the
  declaring package's own source directory as `libx.a` (or, when the value ends
  in `.a`, as that literal relative path).
- `source "x.c"` compiles the vendored C file with the same C toolchain that
  builds `zaprt` and links the resulting object.
- `pkg_config "mod"` (FFI-7a-0 / #2322) runs `pkg-config --cflags --libs mod` at
  build time; the validated `--cflags` (`-I`/`-D`) are fed to the vendored-C
  compiles and the validated `--libs` (`-L`/`-l`) to the link.
  `cflags_from_pkg_config "mod"` takes only the validated `--cflags`.
- A one-line **target guard** `when target.os == .<os>:` / `when target.arch ==
  .<arch>:` (FFI-7a-0 / #2322) may precede any directive, which is then active
  only on a matching host target (the D-0079 predicate surface, os/arch only).

Link directives are a **build concern and emit no IR**. They are resolved and
validated where the declaring module's path is known (the module linker): a
`source`/`static` path is rewritten to an absolute, in-package path, and a
program — or an imported `<lib>-sys` package — links against them.

For safety (a `link:` block can invoke the builder's C compiler and linker), a
`source`/`static` path **must be relative and stay within the declaring
package's own source directory** — no absolute path, no `..` escape (`ZAP5166`,
file/archive not found is `ZAP5163`/`ZAP5164`) — and a `system`/`static` library
**name must be a bare library token** (`ZAP5165`); a `pkg_config` module name is
validated the same way, and the flags it emits are validated to the bounded
`-I`/`-D`/`-L`/`-l` set (an out-of-set flag or an unresolvable module is a build
error).

Beyond the declarative `link:` block, a package may declare an **executable
`build.zap`** that *computes* its link inputs (FFI-7a-2 / #2324): a `build =
"<script>.zap"` manifest key names a script defining `def build(buildkit.BuildCtx
ctx):` (importing the bundled `buildkit` module) that declares inputs on the
context — `link_system`, `link_archive`, `compile_source`, `add_cflag`,
`generated_source(rel, content)` — and may probe pkg-config via
`ctx.probe_pkg_config(name) -> {found, cflags, libs}`. The script is
**compute-only** (it never spawns the toolchain and performs no ambient I/O) and
runs **confined**: the compiler module-links and JIT-compiles it unconfined, then
applies the build-time sandbox (FFI-7a-1 / #2323 — read: the package tree + a
probe dir; write: one output dir) and calls it. Its declared inputs are validated
to the same bounds as the `link:` block and folded into the same
probe/compile/link path; pkg-config is run by the compiler out-of-sandbox and fed
back over a filesystem channel to a fixpoint loop. It is **first-party only**: a
materialized dependency that declares `build` fails the build, citing the #2325
trust model (running a dependency's script is deferred until then). Linux-only,
inheriting the sandbox; a macOS backend is deferred. The C-backed-package
convention is two
layers: `<lib>-sys` (raw `extern` + `link:` + vendored C, explicitly **unsafe**)
and `<lib>` (the safe wrapper). Honored by `zap build`/`zap run`; see
`docs/design/c-ffi.md` §10.

### 13.8 C FFI — per-library allocator hooks (experimental, FFI-8 / #548)

Many C libraries let the caller supply their allocator (OpenSSL
`CRYPTO_set_mem_functions`, SQLite `SQLITE_CONFIG_MALLOC`, zlib `zalloc`/`zfree`,
…). `ffi.allocator()` returns an `Allocator`, an **accounted, system-`malloc`-backed
passthrough** context whose `.opaque()` token is handed to such a library's own
registration API so that library's allocations route through a single choke point:

```zap
auto a = ffi.allocator()
a.set_limit(64 * 1024 * 1024)   # optional soft byte cap on outstanding allocations
zap_sqlite_install(a.opaque())  # register with the library (its opaque/pAppData)
...
print(a.live_bytes())           # outstanding bytes; also .total_bytes(), .allocations()
```

- The allocator is a **passthrough**, not the moving GC: it hands C
  `max_align_t`-aligned memory with the usual `free`/content-preserving `realloc`
  semantics (every allocation carries a 16-byte size header), while tracking
  live/total bytes and the allocation count. `.set_limit(n)` caps outstanding bytes;
  an allocation past the cap returns NULL — the C library's own out-of-memory path —
  and nothing raises across the boundary. `set_limit(0)` is unlimited.
- Registration is two-tier, both on the shipped `cfn` (§13.6) + `link:` (§13.7)
  surfaces. **Tier 1:** declare the runtime canonical shims (`zap_ffi_c_malloc`,
  `zap_ffi_c_free`, `zap_ffi_c_realloc`, `zap_ffi_c_calloc`) as `extern "c"` and pass
  them by bare name to a plain-shape hook API (extern-name → `cfn`, no trampoline;
  they use a process-global default context). **Tier 2:** for a library whose hook
  ABI differs (int sizes, an `opaque` argument, debug `file`/`line` args), a thin
  vendored C adapter (`link: source`, including the shipped `zap_ffi_alloc.h`) matches
  the exact ABI and forwards to the runtime primitives `zap_ffi_alloc`/`_free`/
  `_realloc`/`_calloc`/`_usable`, carrying the per-`Allocator` context through the
  library's own `opaque`/`pAppData` channel.
- An allocator hook body is **always C** (a tier-1 runtime shim or a tier-2 vendored
  adapter): a Zap `def` is rejected as a hook, because a C library may invoke the hook
  before the runtime is initialised, while holding its own allocator lock, on an
  async/signal path, or on a thread the collector has never seen — contexts in which
  re-entering the GC (which a Zap `cfn` body would do) is unsound. `ffi.allocator()`
  misuse is `ZAP5167`; `Allocator.set_limit` misuse is `ZAP5168`.
- The GC-tracked / segregated-arena allocator target (routing C allocations into a
  non-moving region beside the heap) is the experimental **FFI-11 (#551)**,
  described in §13.9. See `docs/design/c-ffi.md` §9.

### 13.9 C FFI — experimental arena-backed C allocator (FFI-11 / #551)

The one sound form of routing C memory *through the GC* under the precise collector:
a trusted leaf library's allocations go into a scope-bound, **non-moving**,
bulk-freed arena (the #553 / D-0158 `with arena(...)` region) instead of system
`malloc`. `a.c_allocator()` on an arena handle returns a `CArena`:

```zap
with arena(cap = 64 * 1024 * 1024) as a:   # the scope-bound non-moving region (§…)
    auto ca = a.c_allocator()               # an arena-backed C allocator context
    zap_zlib_install(ca.opaque())           # register with the library (its opaque/pAppData)
    ...                                     # the library allocates INTO the arena
    print(ca.reserved_bytes())              # cumulative bytes drawn; also .allocations()
# arena close -> every library allocation is bulk-freed here
```

- Registration reuses §13.8's two-tier convention: a tier-2 vendored C adapter
  (`link: source`, including the shipped `zap_ffi_arena.h`) forwards the library's
  hooks to the runtime primitives `zap_ffi_arena_alloc`/`_free`/`_realloc`/`_calloc`/
  `_usable`, carrying the `ca.opaque()` context through the library's own
  `opaque`/`pAppData` channel. Allocations are 16-aligned; `free` is a **no-op** (the
  region is bulk-freed at block exit); a `realloc`-grow copies into a fresh arena
  block; the arena's `cap` bounds total reservation (past it a hook returns NULL — the
  library's OOM path — and nothing raises across the boundary).
- **Leaf/opaque contract:** the arena is never scanned by the collector, so C must
  **not** store the sole surviving reference to a live Zap object in arena memory (to
  retain a Zap object across a safepoint, C uses the FFI-4 `ffi.root` handle table).
  A `CArena` is region-bound to its arena and may not escape the block (the `@scoped`
  escape rule, `ZAP5129`/`ZAP5131`).
- **Eligibility:** sound only for a library allocating synchronously, on the calling
  coroutine's own thread, inside the block — an async/background/pre-init allocator
  must use §13.8's system-`malloc` passthrough. `a.c_allocator()` misuse is `ZAP5173`.
- The precise collector model is **unchanged** (it reuses the shipped non-moving arena
  on both collectors). The fully-general conservatively-scanned C arena and the global
  `malloc` redirect (musl-only) are tracked #539 follow-ups. See
  `docs/design/c-ffi.md` §9 option 3 + Appendix A.

## 14. Regular expressions (D-0010)

Perl-style literals with PCRE2; `m`/`s` prefixes required. Full details in
`design/0001-perl-regex.md`. An invalid pattern or a bad replacement-group
reference raises a catchable `RegexError` (a subclass of `ValueError`) carrying
the PCRE2 diagnostic (#1566, #1582); because it derives from `ValueError`, an
existing `except ValueError` handler keeps catching it unchanged.

```python
if line =~ m/\bfoo\d+\b/:
    ...
auto cleaned = raw =~ s/\s+/ /g       # returns a new string
name ~= s/^\s+|\s+$//g                # in-place shorthand
if line =~ m/(?<year>\d{4})-(?<month>\d{2})/ as mt:
    print(mt.year, mt["month"])
```

## 15. Numeric arrays (D-0011)

The current **Experimental** surface is dense, **N-dimensional** numeric arrays
with SIMD element-wise kernels. An array carries a **static rank** (`ndim`, part
of its type) and a row-major shape. This is the supported subset of the
longer-term N-D design in `design/0002-arrays.md`.

| Surface | Supported now |
| --- | --- |
| Dtypes | floats `f32`/`f64`, signed `i8`/`i16`/`i32`/`i64`, unsigned `u8`/`u16`/`u32`/`u64`, `bool`, and `complex` (dense `complex128`: a 16-byte `(re, im)` f64 pair; `a[i]` is a complex scalar) |
| Construction | A positional list literal, flat (`array[f64]([1, 2.5])`, 1-D) or **nested rectangular** (`array[f64]([[1, 2], [3, 4]])`, N-D); empty / zero-axis literals are allowed |
| Constructors | `zeros[T](shape)`, `ones[T](shape)`, `full[T](shape, v)` (shape = an int or a tuple literal); `arange[T](start, stop[, step])`; `linspace[T](start, stop, num)` |
| Elementwise math | `math.sqrt`/`exp`/`log`/`sin`/`cos`/`tan`/`fabs` applied to an array map over it, returning a new float array (`f32`→`f32`, else `f64`) |
| Access | One integer index per axis. A *full* index `m[i, j]` is a scalar get/set; a *partial* index `m[i]` is a rank-reduced **view**. Indices are in-bounds and nonnegative |
| Shape | `a.ndim` (rank), `a.shape` (a `tuple[int64; ndim]`), `a.size` (total elements); `len(a)` is the first axis |
| Arithmetic | Element-wise `+`, `-`, `*`, `/`; two arrays **broadcast** (right-align shapes, stretch size-1 axes, extend rank). `/` is **true division** (always a float result) |
| Scalar broadcast | `a + n`, `a - n`, `a * n`, `a / n`; and scalar-on-left `n + a`, `n * a`, `n - a`, `n / a` (shape preserved) |
| Reduction | `sum(a)` over **all** elements, or the methods `a.sum()`/`a.min()`/`a.max()`/`a.mean()`/`a.prod()`; an optional `a.sum(axis=k)` collapses one axis to a rank-(n-1) array. `sum`/`min`/`max`/`prod` keep the dtype, `mean` is a float |
| Slicing | Views that alias the parent: contiguous `a[lo:hi]`, stepped/reversed `a[::2]` / `a[::-1]`, N-D axis-0 windows `m[lo:hi]`, and a sliced axis in a multi-axis index `m[:, j]` (per-axis strides) |
| Linear algebra | `a @ b` (matrix multiply, PEP 465) / `dot(a, b)` / in-place `a @= b` on 1-D & 2-D arrays: 1-D·1-D → scalar dot, 2-D·2-D → matrix, mixed → vector |
| Shape ops | `a.reshape(d…)` and `a.transpose()` / `a.T` are views; `a.flatten()` is a 1-D copy; `concatenate([…], axis=)` / `stack([…], axis=)` build new arrays |
| Membership | `x in a` is NumPy's `(a == x).any()` over every element, for a real scalar `x` (integer, float or `bool`); an array `x` is a compile error — write `any(a == b)` |
| Masks | Element-wise comparisons `a > 3` / `a == b` give an `array[bool]`; combine with `&` `\|` `^` `~`. An array in a boolean context (`if a:`, `and`/`or`, `lo < a < hi`) raises — use `.any()`/`.all()` (follow-up) or a mask |
| Advanced indexing | `a[mask]` (boolean) and `a[idx]` (integer array) gather a fresh **copy**; `a[mask]=`/`a[idx]=`/`m[idx, 0:1]=` write the selected elements with NumPy broadcasting (#2686). Multiple index arrays and mixed `a[1:3, idx]` broadcast and follow NumPy's transpose rule. Out-of-bounds → `IndexError` |
| Selection | `where(cond, x, y)` picks element-wise with broadcasting (`x`/`y` may be scalars); `where(cond)` returns the index arrays of the true cells |

Mixed array dtypes promote by NumPy NEP-50 (a float operand forces the widest
float; same-signedness integers take the wider; mixed signed/unsigned take the
signed type that holds both, `u64`-with-signed falling back to `f64`); arithmetic
on two boolean arrays yields `uint8`. A weak integer scalar keeps the array dtype
and a weak float scalar keeps a float array's width (else `f64`). Integer dtypes
wrap modulo 2^width. Two arrays **broadcast** (NumPy rules:
right-align shapes, stretch size-1 axes, and extend the lower-rank operand with
leading 1s; the result takes the larger rank and the larger aligned dim). Shapes
that cannot broadcast together raise a catchable `ValueError` ("array shape
mismatch") before the kernel reads the buffers. Both the equal-shape and the
broadcast element-wise kernels are vectorized along the innermost axis (#896) —
a performance detail with no effect on results.

Division `/` is NumPy **true division**: the result dtype is always a float, so
an all-integer division lifts to `f64` (`array[i64] / 2 → f64`) while a float
operand keeps its width (`array[f32] / 2 → f32`). A zero divisor follows
IEEE-754 — `x/0 → ±inf`, `0/0 → nan` — and does **not** raise (unlike scalar
`/`, which raises `ZeroDivisionError`); array arithmetic follows NumPy, which
warns but does not raise. Floor division `//` and modulo `%` are not yet
supported on arrays.

Reductions (`sum`/`min`/`max`/`mean`/`prod`) reduce the whole array to a scalar,
or — with `axis=k` — one axis, giving a rank-(n-1) array (on a rank-1 array
`axis=0` is the scalar reduction). `sum`/`min`/`max`/`prod` keep the dtype (an
integer product wraps per width); `mean` is a float (`f32` source → `f32`, else
`f64`). Empty reductions are defined for `sum` (`0`), `prod` (`1`), and `mean`
(`nan`); `min`/`max` on an empty array, and an out-of-range `axis`, raise a
catchable `ValueError`. Reductions are vectorized (multiple accumulators, #911):
a performance detail only — integer reductions are bit-identical at any size and
every `axis=` reduction keeps its per-element accumulation order, while a
floating-point whole-array (or last-axis) `sum`/`prod`/`mean` may differ from a
strict left-to-right fold within IEEE-754 reassociation tolerance.

Slices are **views** (per-axis strides): a stepped `a[::2]`, reversed `a[::-1]`,
an N-D axis-0 window `m[lo:hi]` (rank-preserving), and a sliced axis inside a
multi-axis index `m[:, j]` all share the parent buffer, so a write through the
view is visible through the parent. A zero step is an error. Arithmetic over a
strided operand transparently compacts it to a contiguous copy first.

**Complex arrays** (`array[complex]`, #938) are dense `complex128`: each element a
16-byte `(re, im)` f64 pair, and `a[i]` a `complex` scalar (rendered `(re±imj)`).
They are constructed from `complex` literals, or from real / integer literals
promoted to complex (imaginary part 0, as `np.array([1, 2], dtype=complex)`).
Element-wise `+`/`-`/`*`/`/` (array⊗array of equal shape, or array⊗scalar with a
real or complex scalar), unary negation, `a.conj()` / `a.conjugate()` (→ a
complex array) and `a.abs()` (→ an `f64` array of magnitudes), and real⊗complex
promotion (a real operand against a complex one yields a complex result) all apply
element-wise. Element-wise `==` / `!=` yield an `array[bool]` mask (exact equality
of both lanes; a `nan` lane compares unequal), array⊗array or array⊗scalar.
Reductions `sum` / `prod` / `mean` apply whole-array (→ a scalar `complex`) and
per-axis (`axis=`, → an `array[complex]`). Matrix products `@` / `dot` cover the
1-D·1-D complex dot (→ a scalar `complex`, with **no** conjugation — `numpy.dot` /
`@` semantics) and the 2-D (and mixed 1-D/2-D) complex matrix product, including a
real operand against a complex one (#938). Complex arrays have **no ordering**, so
`< <= > >=` and `min` / `max` are rejected, as `sort` / `argsort` reject complex.
In this increment complex element-wise / comparison ops require equal shapes
(dim-stretch broadcasting is a follow-up), and stacked (rank > 2) complex `@` is
not yet supported.

The real and imaginary parts read back as `array[f64]` of the same shape (N-D
and strided inputs included) through `a.real` and `a.imag`, and `a.angle(deg=False)`
gives the per-element phase (radians, or degrees when `deg=True`) — unblocking
the common `fft.ifft(x).real` / `linalg.eig` consumption of complex results
(#2153). These are **copies**, not NumPy's writable views: writing into the
result does not change the source array. On a real-dtype array `.real` is the
array itself and `.imag` is a zeros array of the same dtype, as NumPy does.

A lossy complex→real dtype **cast** is rejected, not performed: `array[f64](a)`
on an `array[complex]` is a type error (`ZAP4028`) that steers to `a.real`
(which is exactly the real-lane `array[f64]` NumPy's `astype(float)` yields).
This diverges from NumPy, which performs the cast and emits a `ComplexWarning`;
Zap requires the explicit `.real` so the dropped imaginary part is unambiguous
at the source. There is no `a.astype(dtype)` method (a general per-array
dtype-conversion feature is a separate follow-up) (#2352).

`import fft` computes fast Fourier transforms over numeric Zap arrays with
vendored PocketFFT (#929, #2141). `fft`, `ifft`, `rfft`, and `irfft` take
`(a, n=None, axis=-1, norm=None)` and work on arrays of any rank. `fft2`,
`ifft2`, `fftn`, and `ifftn` take `(a, s=None, axes=…, norm=None)`. The
two-axis forms default to the last two axes and the N-D forms to all axes.
`s` and `axes` accept integer tuples or lists. With `axes=None` and a supplied
`s`, the axes are the trailing `len(s)` dimensions. Negative axes count from
the end. A repeated axis is transformed once per occurrence.

A requested length crops the axis or pads it with zeros. In `s`, `-1` uses
the input length on that axis. `rfft` uses the real part of its input and returns
`n//2 + 1` complex bins along the transform axis. `irfft` returns a real array
and defaults to length `2 * (bins - 1)`. Specify `n` to recover an odd length.
Complex transforms always return `array[complex]`. With `axes=()`, Zap
preserves the shape and values and promotes real inputs to complex. NumPy
preserves the input dtype for an empty axis list.

`rfft2`, `irfft2`, `rfftn`, and `irfftn` take the multi-axis parameters above.
The last axis listed is the real-transform axis and the other selected axes
receive complex transforms. `irfft2` and `irfftn` infer an even real length
on that axis unless `s` specifies the length. The real N-D transforms require
at least one axis. `hfft` and `ihfft` use the one-axis parameters for signals
with Hermitian symmetry in the input or output, respectively. `hfft` returns
a real array and defaults to `2 * (bins - 1)` points. `ihfft` returns
`n//2 + 1` complex bins. `fftshift(x, axes=None)` shifts the zero-frequency
bin to the center and `ifftshift` reverses the shift even on odd lengths.
They accept one integer axis or a sequence of integer axes, default to all
axes, and preserve the input shape and dtype.

Normalization accepts `"backward"` (the default for `None`), `"forward"`,
and `"ortho"`; it divides the inverse, the forward, or both directions by
the length, length, or square root of the length, respectively, on each axis.
`fftfreq(n, d=1.0)` and `rfftfreq(n, d=1.0)` return `f64` sample frequencies.
Nonpositive transform lengths, out-of-range axes, mismatched lengths of
`s` and `axes`, zero sample spacing, and invalid computed normalization
strings raise `ValueError`. Invalid normalization literals are checked at
compile time.

`import random` also provides a NumPy-compatible array `Generator` (#930/#931)
that is **bit-for-bit** with NumPy: `random.default_rng(seed)` returns a handle
whose draws reproduce `numpy.random.default_rng(seed).<method>(...)`
value-for-value (PCG64 bit generator + NumPy `SeedSequence` seeding + the ziggurat
/ rejection distribution algorithms). This coexists with the module-level xoshiro
`random` (D-0056); the handle-taking form is selected by passing a `Generator` as
the first argument. Following Zap's stdlib convention for stateful handles, the
operations are free functions on the handle rather than methods: `random.random
(g)`, `random.uniform(g, lo, hi)`, `random.integers(g, lo, hi, endpoint=…)`,
`random.normal(g, loc=…, scale=…)` / `standard_normal(g)`, `exponential` /
`standard_exponential`, `gamma` / `standard_gamma`, `beta`, `poisson(g, lam)`,
`binomial(g, n, p)`, `choice(g, n, replace=…, p=…)` (over an int population),
`shuffle(g, a)` (in place), and `permutation(g, x)`. Omitted values and explicit
`None` select the defaults for `default_rng`'s seed (entropy), draw size (scalar),
and `choice` probabilities (uniform). An integer size produces a 1-D array and
a tuple size produces an N-D array in row-major draw order (#2363). The distributions follow NumPy's exact algorithms
(Lemire-bounded integers, 256-region ziggurat for normal/exponential, PTRS/BTPE
for poisson/binomial, Floyd sampling for `choice`), with the ziggurat tables
vendored from NumPy (BSD-3).

The module-level scalar generator and `random.Random(seed=None)` share the
same operation signatures. Each instance owns its state.
`random.SystemRandom()` selects the OS entropy source for these operations.
`default_rng` returns a distinct nominal NumPy Generator. The
[scalar random contract](decisions/stdlib/1814-random-parity.md) specifies the
seed forms, state snapshots, distributions, and argument types.

Numeric arrays sort with `a.sort()` / `sort(a)` and `a.argsort()` / `argsort(a)`
(#932), matching `numpy.sort` / `numpy.argsort` (this is the array sort, not
`list.sort`). `a.sort()` sorts in place (returning nothing); `sort(a)` returns a
sorted copy; `argsort` returns an `array[i64]` of indices. An `axis=` keyword
selects the axis (default the last; `None` flattens to a 1-D result), and a
`kind=` keyword chooses the algorithm: the default is an **unstable** own
introsort (`"quicksort"` / `"heapsort"`), and `"stable"` / `"mergesort"` select a
**stable** sort (LSD radix for integer dtypes, mergesort for floats). NaNs sort
to the end and `-0.0 == +0.0`. The sorted values match NumPy for any kind; the
argsort index order among equal keys matches NumPy only for the stable kind
(ties keep input order). Complex arrays have no ordering and are rejected.

Searching and selection over numeric arrays (#934) match NumPy: `searchsorted(a,
v, side=)` binary-searches a sorted `a` (`v` a scalar or an array; `side` `"left"`
default or `"right"`); `unique(a, return_index=, return_inverse=, return_counts=)`
returns the sorted unique values (NaNs collapse to one), or a tuple `(values[,
index][, inverse][, counts])` when any `return_*` is set; `argmin`/`argmax(a,
axis=)` return the first-occurrence index of the min/max (a flattened scalar
without `axis`, else a rank-(n-1) index array) and propagate NaN (the first NaN's
index wins); and `partition`/`argpartition(a, kth, axis=)` quickselect so the
`kth` element (an int or a sequence) lands in its final sorted position with
smaller elements before and larger after. These exist as methods (`a.argmin()`,
`a.searchsorted(v)`, `a.partition(kth)` in place, …) and builtins. Partition's
non-`kth` order is implementation-defined; complex arrays are rejected.

Large unstable sorts auto-dispatch to a SIMD accelerator (#933): on x86-64 the
vendored Intel x86-simd-sort (AVX2 / AVX-512), on aarch64 Google Highway vqsort
(NEON), selected at runtime by CPU feature (the shared detection facility) and
overridable with `ZAP_ACCEL` (`native` forces the own kernel). It covers the
default (unstable) `sort`/`argsort` over contiguous arrays of the common numeric
dtypes above a size threshold; small, strided, stable, or other-dtype sorts and
CPUs without the ISA use the own kernel. This is a performance choice only — a
sort is a permutation, so results are identical to the own kernel and NumPy.

The `@` operator (PEP 465) and `dot(a, b)` are matrix multiplication on 1-D and
2-D arrays: 1-D · 1-D is a scalar dot product, 2-D · 2-D a matrix product, and a
mixed 1-D/2-D operand is promoted to a row/column with its singleton axis
dropped (2-D · 1-D and 1-D · 2-D yield a 1-D vector). The result dtype follows
NEP-50; a shape mismatch on the contracted axis raises `ValueError`. `@=` is the
in-place form. `@` is defined only for arrays — on any other type it is an
ordinary "no such operator" error — and batched (≥ 3-D) matmul is not yet
supported. The kernel is chosen automatically (#904): an own blocked+SIMD floor
(#913) by default, or a BLAS gemm for large float products when a provider is
linked, overridable with `ZAP_ACCEL` (`auto` / `native` / `fast`) and the BLAS
pool pinned to the CPU budget (`ZAP_ACCEL_THREADS`, default container-aware
MAXPROCS). Integer products always use the exact own kernel; a large float
product via BLAS matches the own kernel only within floating-point tolerance
(BLAS reassociates), as NumPy's BLAS-backed `@` does.

`import linalg` provides LAPACK-backed linear algebra over numeric arrays
(#926), compared against `numpy.linalg` (Python-parity epic #2132):
`linalg.solve(a, b)` (solve `a @ x == b`), `linalg.inv(a)`, and `linalg.det(a)`.
A matrix operand must be a numeric **array** — a non-array argument (`int`,
`str`, a nested `list`, a `complex` scalar) is rejected at check time with a
spanned `ZAP4024` (#2133), and a complex array is rejected at lowering (real
kernels only; #2134/#938). Integer input promotes to `f64`; results are `f64`,
except integer `matrix_power` (kept exact in its integer dtype) and the dtype of
`matrix_transpose`/`diagonal` (preserved) — `f32` input is widened to `f64`, a
recorded decision (decisions/stdlib/2142-linalg-dtype.md). `det` is computed from
the LU pivots in split (mantissa, exponent) form, so it does not overflow or
underflow when the true value is representable (#2135). A zero-size (`0×0` etc.)
matrix returns NumPy's result without calling LAPACK (`det` is `1.0`; the rest
return empty arrays, #2138).

A numerical failure — a singular matrix, a non-positive-definite `cholesky`, a
non-square/wrong-rank operand, a non-convergent iteration, or non-finite (inf/NaN)
input to an eigensolver — raises **`linalg.LinAlgError`**, a subclass of
`ValueError` mirroring `numpy.linalg.LinAlgError` (#2139,
decisions/stdlib/2139-linalg-error.md); `except ValueError` still catches it.
Operand *alignment* mismatches (`solve`/`lstsq` a-b shapes) stay a plain
`ValueError`, as in NumPy.

**Decompositions** (#927, #2144): `linalg.cholesky(a, upper=False)` returns the
lower factor `L` (`a = L @ L.T`), or the upper `U = Lᵀ` with `upper=True`.
`linalg.qr(a)` returns `(Q, R)` in NumPy's reduced mode. `linalg.svd(a,
full_matrices=True, compute_uv=True)` returns `(U, S, Vt)`; the default is
**full** `U` (m×m) / `Vt` (n×n) (NumPy's default, reversing the earlier reduced
default — recorded in STABILITY), with `full_matrices=False` for the reduced
form. `compute_uv=False` is redirected to `linalg.svdvals(x)` and
`hermitian=True` to `linalg.eigh` (recorded,
decisions/stdlib/2144-linalg-decomp-options.md). `linalg.eigvals`/`eig` are the
general eigensolvers (`array[complex]` output); `linalg.eigh(a, UPLO="L")` /
`eigvalsh(a, UPLO="L")` are the symmetric ones (real, ascending), reading the
lower triangle by default or the upper with `UPLO="U"`. Factor/eigenvector signs
are gauge-ambiguous; eigenvalues, singular values and shapes are well-defined.

**Least squares / pseudo-inverse** (#928, #2137): `linalg.lstsq(a, b,
rcond=None)` uses NumPy 2.0's default cutoff `eps·max(M, N)`; `linalg.pinv(a,
rcond=1e-15, rtol=None, hermitian=False)`.

**Norms** (#928, #2136, #2146): `linalg.norm(x, ord=None, axis=None,
keepdims=False)` — vector orders `0` (non-zero count), `1`, `2`, `±math.inf`,
`p`; matrix orders `1`/`-1`, `±math.inf`, `2`/`-2`, and the strings `"fro"` /
`"nuc"`; a NaN propagates, an empty vector with `±inf` order raises. An integer
or 2-tuple `axis` makes the result an array of per-slice norms. Also
`linalg.vector_norm(x, axis=None, keepdims=False, ord=2)` and `matrix_norm(x,
ord="fro", keepdims=False)`.

**Inspection** (#2148): `slogdet(a)` → `(sign, logabsdet)`; `matrix_rank(A,
tol=None, hermitian=False, rtol=None)`; `cond(x, p=None)`; `trace(x, offset=0)`
(exact `i64` for an integer matrix); `diagonal(x, offset=0)`; `svdvals(x)`.

**Products / tensor ops** (#2150, decisions/stdlib/2150-linalg-products.md):
`matmul`, `outer`, `vecdot`, `tensordot` (axes 1/2), `multi_dot`, `cross`,
`matrix_transpose`, `vdot`, `inner`, `kron`, `tensorsolve`, `tensorinv`, and a
bounded `einsum(subscripts, a[, b])` (one or two 1-D/2-D operands, no ellipsis /
broadcasting / N-D).

**Stacked** (#2140, decisions/stdlib/2140-linalg-stacked.md): `@`/`dot`/`matmul`
over equal-rank N-D stacks, and `det`/`inv` over a stack of matrices (`det` of a
stack is an array). General matmul broadcasting and the remaining stacked solvers
are a tracked follow-up.

`matrix_power(a, p)` raises a square matrix to an integer power; a negative power
of an *integer* matrix raises `LinAlgError`. `linalg` requires a BLAS/LAPACK
provider (normal builds ship one); a provider-less build raises a catchable error.

Shape ops reshape the N-D view. `a.reshape(d0, d1, …)` takes positional dims
(one may be `-1`, inferred) and is a view when the source is contiguous, else a
copy; `a.transpose()` / `a.T` reverse all axes as a view (a stride permutation);
`a.flatten()` is a fresh 1-D row-major copy. `concatenate([a, …], axis=k)` joins
same-rank arrays along an existing axis (other dims must match) and `stack([a,
…], axis=k)` joins same-shape arrays along a new axis (rank + 1); both are fresh
copies. A size/shape/axis fault raises a catchable `ValueError`.

Element-wise comparisons (`a > 3`, `a == b`, with scalar broadcast) produce an
`array[bool]` **mask**; `&`, `|`, `^` combine masks and `~` inverts one. Because
the truth value of a multi-element array is ambiguous, an array in a boolean
context — `if a:`, `a and b`, `not a`, or a chained `lo < a < hi` — raises a
catchable `ValueError`. A mask indexes: `a[mask]` applies to the leading axes and
returns a fresh 1-D (or rank-reduced) **copy** of the selected elements, and
`a[mask] = v` writes the selected elements in place. Integer-array
indexing `a[idx]` gathers along axis 0 (result shape `idx.shape + a.shape[1:]`, a
copy; negative indices wrap, out-of-bounds raises `IndexError`), and `a[idx] = v`
writes the gathered elements (duplicate indices resolve last-write-wins). A multi-axis subscript may
mix scalars, slices, and index arrays (`a[1:3, idx]`, `a[i, j]`): the index
arrays broadcast together and the result follows NumPy's layout rule (the
broadcast axes sit at the advanced block when its axes are contiguous, else at
the front). `where(cond, x, y)` selects element-wise with broadcasting (`x`/`y`
may be scalars); `where(cond)` returns a tuple of the true cells' index arrays.
Advanced indexing always copies (unlike a slice view).

A bare `array[T]` type annotation denotes a rank-1 array; N-D values arise
through inference (`auto`). List-variable/iterable `array[T]` construction,
a fully dynamic-rank (runtime-tuple) constructor shape, element-wise unary
negation and integer-array (non-mask) bitwise operations, floor division
`//`/modulo `%`, `keepdims` reductions, and explicit N-D type annotations
are unsupported. Semantic or lowering diagnostics reject these forms.

A **region store** writes through the view a read of the same subscript builds
(#2671, #2682, #2685): `a[i:j:k] = v`, `m[:, 0] = v`, `m[1, ::2] = v` and the
whole-row `m[0] = v`, plus their `OP=` forms. As in NumPy the region keeps its
shape, a numeric scalar fills it, and an array broadcasts to it (trailing axes
align, a size-1 axis stretches, leading size-1 axes of the value are dropped).
A shape that does not broadcast raises a catchable `ValueError`. Values cast to
the target dtype: a float truncates into an integer dtype, and a bool is
`v != 0`. The value is read in full before the store, so `a[1:] = a[:-1]`
shifts correctly. A list value is a compile error: wrap it as `array[T](xs)`.

An **advanced-index store** (#2686, #2689, #2690) writes through any subscript
with an index array or a mask among its parts: `a[idx] = v`, `a[mask] = v`,
`m[idx, 0:1] = v`, `m[0, idx] = v`, `m[idx, jdx] = v`, `m[:, mask] = v`, and
their `OP=` forms. It writes exactly the elements a read of the same subscript
selects, in the same order. A scalar fills them, and an array broadcasts to
the selection's shape (a mismatch raises `ValueError`). Every index is checked
before anything is written (`IndexError`), and a mask must match the axes it
consumes (`IndexError`, #2691). The value is read in full first, a duplicate
index is written in order (the last write wins), and values cast as for a
region store. `a[idx] += v` reads the selection once, so a duplicate index is
combined once, as in NumPy. A slice of an index array used as an index
(`a[idx[0:2]]`) is that index array (#2696).

```python
auto a = array[f64]([1, 2, 3])
auto c = a + 1.0
auto window = a[1:3]      # contiguous 1-D view
window[0] = 9.0          # a[1] is now 9.0

auto m = array[i64]([[1, 2, 3], [4, 5, 6]])
print(m.shape, m.ndim)   # (2, 3)-style tuple, 2
auto x = m[1, 2]         # 6 (full index -> scalar)
auto row = m[0]          # rank-1 view [1, 2, 3]; row[0] = 9 writes m[0, 0]
auto s = sum(m)          # 21 (reduces every element)
auto b = m + array[i64]([10, 20, 30])  # broadcast (3,) across rows -> (2, 3)
```

---

## 16. Decorators & annotations (D-0036)

Unified `@`-syntax metaprogramming in two kinds, applicable to functions,
methods, structs, fields, variables, and parameters. **Compile-time-first**
(generates real, type-checked code at zero runtime cost) with optional runtime
reflection. Full details in `design/0004-decorators.md`.

**Annotations** — declarative metadata:

```python
annotation Column:
    str name = ""
    bool primary = False

@Table(name="users")
struct User:
    @Column(name="id", primary=True)
    int64 id
```

**Decorators** — behavioral / generative (`before`/`after` or general `wrap`;
may take arguments). A `decorator` body declares hooks: the `before(ctx)` /
`after(ctx, result)` convenience pair, or the general `wrap(call)`. `ctx`
exposes `ctx.name` (the decorated function's name). Applying a behavioral
decorator generates a wrapper **with the decorated function's exact signature
preserved** (the "`@wraps` is automatic" contract) at compile time, visible via
`zap expand` (D-0108, epic #651):

```python
decorator traced:
    def before(ctx):
        print("enter", ctx.name)
    def after(ctx, result):
        print("exit", ctx.name, result)

@traced
def fetch(str url) -> str:
    ...
```

The general **`wrap(call)`** form replaces the whole call. Its body is a nested
`def inner(*args):` (confined to the decorator-body parser — not a general
nested-`def`) followed by `return inner`; the inner body is inlined into the
generated wrapper and `call(*args)` becomes a typed call of the original:

```python
decorator retry(int64 times):
    def wrap(call):
        def inner(*args):
            for i in range(times):
                try:
                    return call(*args)
                except Exception as e:
                    if i == times - 1:
                        raise e
        return inner

@retry(times=3)
def fetch(str url) -> str:
    ...
```

`*args` is a **compile-time forwarding template, not a runtime value**: it may
only appear as `call(*args)`, which forwards the decorated function's exact
typed parameters (so the wrapper keeps that exact signature). Reading/indexing
`*args`, using `call` as a value, mixing `wrap` with `before`/`after`, or
omitting `return inner` are stable errors (ZAP5052/ZAP5054). When the inlined
body is not provably return-terminating (e.g. `retry`'s loop), an implicit
`raise RuntimeError(...)` fall-through guard is appended so the wrapper
type-checks. A `wrap` stacks with other decorators bottom-up like any wrapper.
(An `args`-keyed `memoize` is not expressible by `wrap` alone: it needs
persistent cross-call state. The built-in **`@cache`** supplies exactly that,
over a module-level dict — see below.)

**Field decorators** — construction-time defaults (per-instance), validation,
and derive-driven codegen (pydantic-style, zero runtime cost):

```python
@derive(Json)
struct Signup:
    @default(now())
    DateTime created
    @validate(max_len=50)
    str name
```

Multiple decorators stack bottom-up. `zap expand` shows the generated code.

**Built-ins (v1):** `@derive(...)`, `@default`, `@validate`, `@range` (all
compile-time code generation, D-0101), **`@deprecated`** (I#472, D-0109),
**`@shareable`** (I#664, D-0113), and **`@cache`** (I#666, D-0115).
`@deprecated(msg?)` is a function/method
decorator that generates no code but emits a non-fatal **use-site warning**
(`ZAP5124`) at every call site of the decorated callable — the mechanism for
retiring a Stable surface with notice (STABILITY.md §5). An optional message is
appended (`@deprecated("use X")`). **`@shareable`** is a no-argument marker on a
`struct` asserting it is safe under concurrent shared access (a trusted,
unverified claim); it generates no code, is reflectable via
`reflect_has(T, "shareable")`, and drives the sharing lint (§12.1).

**`@cache`** memoizes a free function by its argument tuple. It is expanded —
before type-checking, and so `zap expand`-visible — into ordinary, type-checked
Zap over a **module-level dict** (never a hidden compiler store, a hard rule):

```python
@cache
def fib(int64 n) -> int64:
    return n if n < 2 else fib(n - 1) + fib(n - 2)
```

generates a `@derive(Hash, Eq)` key-struct (the typed argument tuple, as a named
struct), a `@shareable` store struct holding a `Mutex` handle and the memo
`dict`, an immortal module global, and a wrapper that returns a cached hit or
computes-and-stores a miss — so the body runs exactly once per distinct argument
tuple. The miss result is computed *outside* the lock (so a recursive `@cache`
function cannot self-deadlock, and recursion goes through the memoizing wrapper);
the lock guards only the dict bookkeeping, matching `functools.lru_cache`. v1
takes no arguments and is **unbounded for the process lifetime** — a documented
memory cost, since the global is an immortal GC root (D-0115), not an eviction
policy. The key must be **value-hashable**: in v1 every parameter is an integer,
`bool`, or `str`. A **reference type** (a `struct`/`enum`, or a collection) is
**rejected** (`ZAP5056`), not silently keyed by identity — identity keying would
miss on equal-but-distinct arguments and give no benefit while looking correct.
The function must also return a value, and `@cache` is a free-function decorator
in v1; otherwise `ZAP5056`. It stacks bottom-up with other decorators.

**Not in the v1 set (I#472/D-0109):** `@inject` is **declined for core** —
dependency injection is a framework concern, served by reflection-driven
`Depends(...)` adapters (D-0089/D-0092), not a core decorator; there is no
planned core `@inject`. It stays reserved and is rejected with a dedicated
diagnostic (`ZAP5055`) that redirects to `Depends(...)`.

**Request-source parameter injection (`@request_source`, #959/D-0198).** The
reflection-driven handler adapter also injects **request-derived** parameters,
the FastAPI-canonical way, without coupling the language to any one framework.
A framework marks its extraction resolvers with the core `@request_source`
annotation — a top-level `fn(Request, str, …) -> T` taking the framework value,
the source key, and any extra marker arguments. A handler then declares a
sourced parameter as a default that **calls** such a resolver —
`str id = Path()`, `int64 n = Num()`, `str q = Query("default")`. At the
`@app.get` decoration site the adapter resolves each by synthesizing
`T p = Resolver(req, "p", <marker args…>)`, drops the parameter from the
`fn(Request) -> Response` seam, and tail-calls the handler — composing with
`Depends(...)` in the same signature. The core recognizes only the
`@request_source` annotation (never the resolver names `Path`/`Query`/…), so the
source vocabulary is entirely framework-defined. The parameter's declared type
flows into the synthesized call, so a non-`str` source is typed and coerced by
the resolver; a sourced parameter needs the handler's pass-through `Request`
(else `ZAP5048`), and request-source injection is a **handler-adapter** facility
— a `@request_source` parameter inside a `Depends` provider is rejected in v1
(`ZAP5048`). No new grammar: a function decorator and an ordinary parameter
default.

## 17. Toolchain & CLI (D-0053)

One user-facing tool, **`zap`** (the `zapc` compiler becomes internal):

```
zap run <file> | zap run      # run a single file, or the project (zap.toml)
zap build                     # build project -> native binary (target/)
#   run/build/ir also accept --warnings-as-errors (alias -Werror): make surviving
#   warnings fatal, for CI; off by default and never changes what compiles (D-0113)
#   run/build/ir/test also accept --race (alias -race): enable the runtime
#   data-race detector (test-time diagnostic, off by default; D-0114, #665)
zap test [--watch] [--json] [--race]   # run tests; --watch re-runs (targeting changed paths); --json for agents; --race under the detector
zap test --doc [path]         # run docstring examples (doctests, #234) through the REPL engine
zap test --doc [path]         # run docstring examples (doctests, #234) through the REPL engine
zap fmt                       # canonical formatter (D-0037)
zap doc [--format html|md|json] [--out <dir>] [--private]  # render API docs (I#232/233)
zap new <name> | zap init     # scaffold a project
zap add <dep> | zap remove    # manage deps (zap.toml + zap.lock, D-0052)
zap zenv create               # project env (activate via `source zenv/activate`)
zap expand                    # show @derive/decorator-generated code
zap ir <file>                 # dump ZIR (diagnostic)
zap mcp                       # MCP server for coding agents (syntax/compile/test)
zap repl                      # interactive REPL (JIT, I#159)
zap lsp                       # language server over JSON-RPC stdio (I#229)
zap playground [--port N]     # local web playground: editor + sandboxed server-side run (I#238)
zap inspect <pid>             # stacks / GC+memory stats / (later) profile of a running process
zap explain <ZAPnnnn>         # explain a diagnostic's stable error code (I#157/F1)
zap version | zap help
```

**`zap repl` (I#159).** An interactive read-eval-print loop. Each entry is
compiled and executed through the real `AST → ZIR → LLVM` backend in one
long-lived process via an in-process LLVM MCJIT, so REPL code has **identical
semantics to compiled code** (same monomorphization, value-struct layout,
exceptions, Immix GC) rather than a second interpreter. Session `let`/binding
values (including floats, I#252) persist across entries in runtime slots, and
top-level `def`/`type`/`enum`/interface declarations persist too, so a helper
defined in one entry is usable in later ones (I#252). A trailing expression is
auto-printed (a user value with no `__str__`/`__repr__`/`@derive(Repr)` renderer
prints a `<TypeName>` placeholder; the general `repr` protocol is a follow-up); a
compile error (`ZAPnnnn`) or an uncaught runtime exception is reported and the
session continues. An interactive terminal gets line editing and persistent
history (`~/.zap_history`); piped stdin uses a plain reader. Meta-commands:
`:type <expr>`, `:reset`, `:help`, `:quit`. The same session engine backs
runnable doc examples (#234) and the web playground (#238). See
design/0025-repl.md.

**Error codes (I#157/F1).** Every diagnostic carries a stable `ZAPnnnn` code
(`ZAP` + four digits; the leading digit is the phase/category — lex `1`, parse
`2`, name `3`, type `4`, semantic `5`, back end `6`). The code — not the
human-readable message, which may change — is the machine-parseable identifier
tools and coding agents key off; it is rendered as `error[ZAPnnnn]: …` on the
CLI and as a `code` field on the `zap mcp` / `--json` diagnostic surface, and
`zap explain <ZAPnnnn>` prints its documented meaning. The #206 spec-freeze audit
(D-0076) ratifies the Stable code set: every non-meta code's documented *meaning*
is **Stable**; the meta band (`ZAP0001` ICE, `ZAP0002` not-yet-implemented) is
excluded; message **text** is never stable (STABILITY.md §3.4).

**Testing (D-0054).** Tests use a **`@test`** annotation suite (`@test`,
`@before`/`@after`, `@before_all`/`@after_all`, `@parametrize`, `@skip`/`@skip_if`,
`@expect_raises`) built on decorators (D-0036). Assertions use a plain **`assert`**
statement with power-assert diagnostics (failure prints the expression and operand
values); `with expect_raises(E):` checks exceptions. Tests live inline
(`@test`, compiled only under `zap test`) or in `*_test.zap` / `tests/`, and
resolve imports through the **same** module resolution as the build (D-0052) — no
test-only import path. Docstrings are triple-quoted first statements (D-0041),
Google-style (summary + `Args`/`Returns`/`Raises`).

**Doctests (D-0074).** A fenced ```` ```zap ```` block in a docstring is a
runnable example. `zap test --doc [path]` extracts every such block under `path`
and runs it through the REPL `Session` engine (#159) — identical semantics to
compiled code, no second executor — checking it against its `#`-comment
directives: `# => <line>` for expected stdout (a trailing bare expression
auto-prints), `# raises: <substr>` for an uncaught runtime exception, and
`# error: ZAPnnnn` for an expected compile error; a block with no directive must
compile and run clean. Each example runs in a fresh session, so first-cut
examples are self-contained (they cannot yet call the item they document by name;
that waits on cross-module session loading, I#252). Doctests reuse the `@test`
report surface (human + `--json`), exit non-zero on any failure, and are
codegen-gated like `zap run`. See design/0025-repl.md §Reuse and D-0074.

**Playground (D-0075).** `zap playground` starts a local web UI (an editor page
and a `POST /run` endpoint) that compiles and runs a snippet server-side through
the same REPL `Session` engine (#159) and shows its stdout, auto-printed value,
and `ZAPnnnn` diagnostics. Because the WASM target is post-1.0, a snippet cannot
run in the browser; the server executes untrusted native code, so **each request
runs in its own short-lived worker process** (`zap playground-worker`) under
resource limits (CPU, address space, file size, no core) with the parent
enforcing a per-snippet time budget (an `alarm` armed after startup), an output
cap, and a cap on concurrent workers. A hard fault in a snippet kills only its
worker — the server reports it and stays up — and no two requests share a heap,
GC, or scheduler. It binds `127.0.0.1` by default; true filesystem/network
denial (an OS sandbox) is deployment hardening required before any public
exposure. Share links are stateless (the snippet is encoded in the URL
fragment). Codegen-gated like `zap run`. See design/0026-playground.md.

**`zap mcp` (D-0055)** is the agent interface: it serves the language
reference/grammar/examples (so LLMs write correct Zap without a training corpus),
does fast **parse + type-check** validation (no full build), maintains a compact
**code-graph** of the project (token-efficient context for agents), and runs
**targeted** tests — all with structured output.

## 18. Standard library & runtime (D-0056, D-0057, D-0058)

A curated **"Go-plus"** standard library in three tiers.

**Built-ins** (no import): `print`/`len`/`range`/`assert`; the scalar and
container types incl. **`heap`**; enums; structs + `@derive`. String operations
are **methods on `str`** (there is no `strings` module), regex is built-in
**operator** syntax (`=~`/`!~`/`~=`, §14 — not a module), and the core
containers (`list`/`dict`/`set`/`heap`/`deque`/`oset`) are built in.
The `collections` module provides `Counter`, `defaultdict`, `OrderedDict`,
and `ChainMap` and exposes the same built-in deque as `collections.deque`.
See [the collections decision](decisions/stdlib/1753-collections-parity.md)
for constructor, mutation, iteration, and error contracts.

**Bundled std** imported whole by flat short name (`import datetime`; there is
**no `from X import Y`**). The modules shipped today
(`crates/sema/src/modules/`): `io`, `fs`, `os`, `sys`, `process`, `math`,
`random`, `time`, `datetime`, `json`, `logging`, `argparse`, `collections`,
`bisect`, `sync`, `signal`, `gc`, `runtime` — **Stable**; `crypto`, `base64`,
`hex`, `net`, `http`, `tls`, `zlib`, `gzip`, `yaml`, `threading`, `concurrent`,
`url` — **Experimental**
(STABILITY.md §4.4). The `concurrent` module (D-0078) adds a lock-free `Counter`
and an unbounded MPSC `Queue[T]` built on `Atomic[T]`; concurrency lives in the
type name (no new syntax), and a reference-payload `Queue[T]` inherits the open
aarch64 evacuation caveat (I#223). CSV is a **`@derive(Csv)`** (`to_csv`/`from_csv`), not a module; `testing`
is the **`@test`** annotation framework (§17), not an importable module.

The `logging` module's typed emitter, logger, handler, and record contracts
are defined in [the logging decision](decisions/stdlib/1897-logging-parity.md).

The `gzip` module provides one-shot compression, concatenated-member
decompression, and bounded binary and UTF-8 text file streams. A qualified
`except gzip.BadGzipFile` handles malformed gzip framing. See the
[gzip surface and stream contract](decisions/stdlib/2091-gzip-parity.md).

**`datetime` formatting (#286).** A `DateTime` renders as ISO-8601 extended via
`datetime.format(dt)`; `datetime.strftime(dt, fmt)` (equivalently the 2-arg
`datetime.format(dt, fmt)`) renders a custom format with a Python-faithful
`strftime` directive set — `%Y %y %m %d %H %I %M %S %p %j %A %a %B %b %Z %z %%`,
built directly from the numeric fields. `DateTime` is naive (it carries no
zone), so `%Z`/`%z` expand to the empty string, as in Python; a literal `Z` in
the format (e.g. `"%Y%m%dT%H%M%SZ"`) is emitted verbatim. This produces the
SigV4 `X-Amz-Date` (`%Y%m%dT%H%M%SZ`) and credential-scope (`%Y%m%d`) stamps,
HTTP `Date`, and similar, from a UTC `DateTime` without run-time string slicing.

**`base64` / `hex` codecs (#337).** Transfer encodings over `bytes`/`str`.
`base64.encode(data)` (standard, padded) plus `encode_nopad`, `urlsafe_encode`
and `urlsafe_encode_nopad` cover the standard and URL-safe alphabets with and
without `=` padding; `base64.decode(s)` and `base64.urlsafe_decode(s)` return
`bytes` and skip ASCII space, tab, CR and LF. A final group may omit all
padding. If any padding is present, it must be complete and terminal. A
one-character final group, misplaced padding and trailing data raise
`ValueError`. The standard decoder rejects `-` and `_`; the URL-safe
decoder also accepts `+` and `/`.

`base64.b64encode(s, altchars=None)` accepts bytes and returns padded bytes.
`base64.b64decode(s, altchars=None, validate=False)` accepts bytes or ASCII
text and returns bytes. Both accept a two-byte `altchars` override for `+/`.
The default decoder discards non-alphabet octets and stops at valid terminal
padding. Strict validation rejects non-alphabet octets (including whitespace),
misplaced padding, and trailing data. Both require complete padding for a
partial final group and raise `ValueError` on invalid input.

The `standard_b64encode(s)` and `standard_b64decode(s)` forms use the
standard alphabet. `urlsafe_b64encode(s)` uses `-_`, and
`urlsafe_b64decode(s)` accepts either alphabet with the same padding and
discard policy as `b64decode`. `encodebytes(s)` and `decodebytes(s)` accept
bytes. `encodebytes` emits a newline after each group of up to 76 encoded
characters, including the last nonempty line, and `decodebytes` uses the
default standard decoder. All these functions return bytes.

The RFC 4648 `b16encode(s)`, `b32encode(s)`, and `b32hexencode(s)` functions
encode bytes to uppercase bytes. The matching decoders accept bytes or ASCII
text. `b16decode(s, casefold=False)`, `b32decode(s, casefold=False, map01=None)`,
and `b32hexdecode(s, casefold=False)` reject lowercase by default and accept
it with `casefold=True`. Base32 decoders require complete padding. When
`map01` is supplied as a one-byte value, standard Base32 maps `0` to `O` and
`1` to that value (usually `I` or `L`). Base32hex treats digits as part of the
alphabet. Invalid input raises `ValueError`.

Ascii85, Git Base85 and ZeroMQ Z85 round out the family. The Ascii85 options
are keyword-only: `a85encode(b, *, foldspaces=False, wrapcol=0, pad=False,
adobe=False)` and `a85decode(b, *, foldspaces=False, adobe=False,
ignorechars=b" \t\n\r\x0b")`. Ascii85 encodes four zero bytes as `z` and
can encode four spaces as `y` with `foldspaces=True`. Adobe decoding requires
a terminal `~>` and accepts an optional opening `<~`. Ascii85 and
`b85encode(b, pad=False)` can explicitly pad the input with zero bytes.
`b85decode(b)`, `z85encode(b)` and `z85decode(b)` take one argument.
Invalid digits, overflowing groups and one-character final groups raise
`ValueError` in all three decoders.

`hex.encode(data[, sep[, bytes_per_sep]])` returns lowercase `str`.
`hex.decode(data)` returns `bytes` and requires a contiguous, even-length
sequence of `[0-9a-fA-F]` digits. Both accept `str`, `bytes`, `bytearray`, and
`bytesview`. Text input supplies its UTF-8 bytes, and a view supplies its
window. `crypto.hex` and `crypto.unhex` share these behaviors.

`sep` and `bytes_per_sep` also bind by keyword. A supplied separator must be
one ASCII character in a `str` or `bytes` value (invalid values raise
`ValueError`). The signed 64-bit group size defaults to `1`. Positive values
count from the right, negative values count from the left, and `0` disables
grouping. An omitted separator disables grouping; supplying `bytes_per_sep`
without a separator is a compile error, since grouping needs a delimiter.
Malformed strict decode input raises a catchable `ValueError`.

`bytes.hex()`, `bytearray.hex()`, and `bytesview.hex()` share the encoder
and its optional positional or keyword grouping arguments. `bytes.fromhex(s)`
and `bytearray.fromhex(s)` take one positional `str` and construct the indicated
type. They skip ASCII space, tab, LF, CR, vertical tab, and form feed around
and between complete byte pairs. A split pair, incomplete pair, or non-hex
character raises `ValueError`.

Together with `crypto` (SHA-256/HMAC over `str`/`bytes`), these cover request-body, checksum
and SigV4 payload-hashing needs.

**`http` client (#104, #280).** The plaintext/TLS HTTP/1.1 client verbs
`http.get(url)`, `http.post(url, body)` and `http.request(method, url, body)`
each take an **optional trailing `dict[str, str]` of request headers** —
`http.get(url, headers)`, `http.post(url, body, headers)`,
`http.request(method, url, body, headers)` — sent on the wire. A
caller-supplied `Content-Type` overrides the default `text/plain`; the
transport-managed `Host`, `Content-Length` and `Connection` headers are always
computed by the client and any same-named map entry is ignored (so the request
carries exactly one). The method, URL and every header name/value are validated
before anything is dialed or sent (#1973): a CR, LF or NUL in a header value, a
non-token method or header name, or a space/control character in the URL raises
a catchable `ValueError` — so attacker-influenced input cannot inject an extra
header line or split the request (and an embedded NUL cannot truncate the
method/URL/host). The response is an opaque handle read back with
`http.status(resp) -> int64`, `http.header(resp, name) -> str` (case-insensitive,
`""` when absent) and `http.body(resp) -> str`. `http.put` / `patch` (with a
body) and `http.delete` / `head` / `options` (bodiless) are the remaining verbs
(#2002), each with the same optional trailing `headers` / `timeout` surface; and
`http.request(method, url)` may omit the body. `http.body_bytes(resp) -> bytes`
returns the response body as `bytes` beside the `str` `http.body` (#2001): its
`len()` is the true byte count, whereas the `str` accessor's `len()` counts code
points, so a binary body (bytes `>= 0x80`, embedded NUL, an image or gzip stream)
is measured and round-tripped correctly through the `bytes` accessor. The
server-side `http.respond`
(#104) likewise takes an **optional trailing `dict[str, str]` of response
headers** — `http.respond(conn, status, body, headers)` (#279) — written on the
wire; a caller-supplied `Content-Type` overrides the default `text/plain`, while
the server-managed `Content-Length` and `Connection: close` are always computed
and any same-named map entry is ignored. Response header names/values are
validated the same way as request headers (#1973): a CR/LF/NUL or non-token name
raises a catchable `ValueError` before any byte is written, so a response header
cannot be injected or the response split. `http.read_request(conn)` parses a
request off a connection into an opaque handle read back with
`http.method(req) -> str`, `http.path(req) -> str`,
`http.req_version(req) -> str` (the request-line HTTP version token, e.g.
`"HTTP/1.1"`; `""` for an HTTP/0.9-style line with no version — #486),
`http.req_header(req, name) -> str` (case-insensitive, `""` when absent),
`http.req_headers(req) -> list[(str, str)]` (every received header as a
`(name, value)` pair in received order, duplicate names preserved as separate
pairs, names verbatim — the enumeration counterpart of the case-insensitive
by-name `req_header`, #960) and
`http.req_body(req) -> str` (with `http.req_body_bytes(req) -> bytes` the
byte-accurate twin, #2001, for a binary request body). Both `http.read_request` and `http.respond` accept
**either** a plaintext `net` connection **or** a TLS connection from
`tls.accept` (both are the one opaque connection handle) — the request parser and
response writer drive the connection through a transport seam, reading/writing
over `SSL_read`/`SSL_write` for a TLS conn and `recv`/`send` for a plaintext one,
so an HTTPS server terminates TLS through the same `http` surface (#556). Both
read deadlines apply uniformly over either transport: the per-park timeout
(`net.set_read_timeout`) bounds each wait-for-readiness, and the whole-operation
budget (`net.set_read_deadline`, #567) bounds an entire `http.read_request`
(headers + body) regardless of byte pacing — so a slow-dribble (slowloris) client
that keeps resetting the per-park clock is still cut off with a catchable
`TimeoutError`. The two compose: with both set, each park waits the nearer of the
per-park timeout and the whole-op deadline. `http` is **Experimental**
(STABILITY.md §4.4).

**`net` UDP datagram sockets (#991, epic #985).** Connectionless `SOCK_DGRAM`
sockets over the same opaque handle and the same netpoller as the TCP streams,
matching Python's `socket` (`SOCK_DGRAM`) / Go's `net`.
`net.udp_socket() -> sock` creates an unbound IPv4 (`AF_INET`) datagram socket
and `net.udp_socket6() -> sock` an IPv6 (`AF_INET6`) one (the family is fixed at
construction — Zap exposes no `AF_*` constants). `net.udp_bind(sock, host, port)`
binds a local address (`port 0` → OS-assigned ephemeral, read back with the
shared `net.port(sock)`; an empty host is the wildcard). `net.sendto(sock, data,
host, port) -> int64` sends one datagram and returns the bytes sent;
`net.recvfrom(sock, n) -> (data, host, port)` receives one datagram (payload up
to `n` bytes, any excess discarded) together with the numeric sender IP and
port. `net.udp_connect(sock, host, port)` records a default peer so the ordinary
`net.send` / `net.recv` work on the datagram socket (connected UDP). The shared
`net.port`, `net.set_read_timeout`, `net.set_read_deadline`,
`net.set_deadline_ns` and `net.close_conn` apply to a UDP socket unchanged — a
bounded `net.recvfrom` with no datagram waiting raises `TimeoutError`, exactly as
`net.recv` does, and a zero-length datagram is a valid empty payload (not EOF).
A bind/send/connect whose address family does not match the socket's family
raises a catchable error. The datagram payload is `str` (as `net.recv` /
`net.send` already are), not Python `bytes`. `net` remains **Experimental**
(STABILITY.md §4.4).

**`net` DNS resolution (#992, epic #985).** An explicit name-resolution surface
so code can resolve a name itself (pre-resolve, cache, pick a family,
health-check by IP) instead of only resolving implicitly inside `net.connect`;
matches Go's `net.LookupHost` / `LookupIP` / `LookupAddr` and Python's
`socket.getaddrinfo` / `gethostbyname`. `net.lookup_host(name) -> list[str]`
returns every address (A + AAAA) as a numeric IP string; `net.lookup_ipv4(name)`
and `net.lookup_ipv6(name)` restrict to one family (Zap exposes no `AF_*`
constants, so the family is selected by the function name). `net.lookup_addr(ip)
-> list[str]` is the reverse (PTR) lookup of a numeric IP — an empty list when
the address has no reverse record (distinct from a malformed `ip`, which raises
`ValueError`). Resolution runs on the platform resolver bracketed so a real DNS
query parks the coroutine (a numeric input resolves without network I/O); a
resolve failure raises a catchable error. The returned IP strings feed the
existing `net.connect(ip, port)` / `net.connect_ip_deadline(ip, port,
deadline_ns)` directly, so pre-resolution + a bounded numeric dial compose
without an opaque addrinfo handle. `net` remains **Experimental** (STABILITY.md
§4.4).

**`net` Unix domain sockets (#993, epic #985).** AF_UNIX local IPC over a
filesystem socket path, matching Python's `socket` (`AF_UNIX`) and Go's `net`
(`"unix"` / `"unixgram"`). *Stream:* `net.listen_unix(path) -> listener` binds +
listens and `net.connect_unix(path) -> conn` dials an AF_UNIX `SOCK_STREAM`
socket; both reuse the TCP `net.accept` / `net.recv` / `net.send` /
`net.close_conn` / `net.close_listener` and the read deadlines unchanged.
*Datagram:* `net.unixgram_socket()` creates an unbound AF_UNIX `SOCK_DGRAM`
socket, `net.unixgram_bind(sock, path)` binds it to receive,
`net.sendto_unix(sock, data, path) -> int64` sends one datagram, and
`net.recvfrom_unix(sock, n) -> (data, path)` receives one with the sender's
bound path (`""` for an unbound sender). All run non-blocking on the netpoller
like the INET transports. Only filesystem pathnames are supported (Linux
abstract-namespace names are rejected); `listen_unix` fails if `path` already
exists (remove a stale socket file first, as in Python/Go). `net.port` on a
Unix-domain socket raises `ValueError` — it has no port (#1159). Unix sockets are
**POSIX-only** — the Windows build raises a catchable "not supported" error.
`net.peer_cred(sock) -> (uid, gid, pid)` (#1143) reads the connecting peer's
user/group/process id off a connected Unix-domain socket (verified via
`getsockname`, so it works on both a `connect_unix` client and an `accept`ed
server connection); a non-Unix socket raises `ValueError`. It is **Linux-only**
for now (via `SO_PEERCRED`) — macOS/BSD and Windows raise a catchable "not
supported" error, with the macOS/BSD path (`getpeereid`/`LOCAL_PEERPID`) a
follow-up. `net` remains **Experimental** (STABILITY.md §4.4).

**`net` socket options (#994, epic #985).** Named setters/getters for the common
socket options, in the same explicit-name style as the rest of `net` (no
`SO_*`/level constants, so no generic `setsockopt`); matches the intent of
Python's `socket.setsockopt` and Go's `SetNoDelay`/`SetKeepAlive`/
`SetReadBuffer`/`SetWriteBuffer`. *Setters* (the on/off ones take a `bool`, the
buffers an `int64` byte count): `net.set_reuseaddr(sock, on)` (`SO_REUSEADDR`),
`net.set_reuseport(sock, on)` (`SO_REUSEPORT`, raising where the platform lacks
it), `net.set_nodelay(sock, on)` (`TCP_NODELAY`, disable Nagle),
`net.set_keepalive(sock, on)` (`SO_KEEPALIVE`), `net.set_recv_buffer(sock,
nbytes)` (`SO_RCVBUF`), `net.set_send_buffer(sock, nbytes)` (`SO_SNDBUF`).
*Getters:* `net.get_nodelay(sock)` / `net.get_keepalive(sock)` return `bool`;
`net.get_recv_buffer(sock)` / `net.get_send_buffer(sock)` return `int64` (the OS
value, which may be rounded up or doubled from what was set). A setsockopt/
getsockopt failure (for example a TCP-level option on a non-TCP socket) raises a
catchable error. Set address-reuse options on an unbound socket (e.g.
`net.udp_socket`) before the matching bind; `TCP_NODELAY` and the buffer sizes
apply to an established connection. `net` remains **Experimental** (STABILITY.md
§4.4).

UDP multicast (#1142) is joined with `net.join_multicast(sock, group)` and left
with `net.leave_multicast(sock, group)` (default interface), and the senders'
`net.set_multicast_ttl(sock, hops)` (0..255) and `net.set_multicast_loopback(sock,
on)` control how far outgoing multicast propagates and whether this host receives
its own. All four dispatch on the socket's family (IPv4 via `udp_socket`, IPv6 via
`udp_socket6`), and the group literal must parse in that family; a malformed group
or an out-of-range TTL is a `ValueError`. An explicit-interface selector is a
follow-up.

Keepalive *timing* (#1141) is tuned with `net.set_keepalive_idle(sock, seconds)`
(idle before the first probe), `net.set_keepalive_interval(sock, seconds)`
(between probes) and `net.set_keepalive_count(sock, count)` (failed probes before
the connection is dropped), with `net.get_keepalive_idle` / `_interval` /
`_count` returning the `int64` current values; enable `set_keepalive(sock, True)`
first. A non-positive value is a `ValueError`. On POSIX these are the per-knob
`TCP_KEEPIDLE`/`TCP_KEEPALIVE`, `TCP_KEEPINTVL` and `TCP_KEEPCNT` options. On
Windows (#1157) `set_keepalive_idle` / `_interval` route to the
`SIO_KEEPALIVE_VALS` ioctl, which sets both times together (so setting one keeps
the other's last value, Windows default if unset) and enables keepalive;
`set_keepalive_count` and all three getters raise a catchable "not supported"
error there (no probe-count knob, no symmetric read).

**`tls` client + server (#147, #488).** TLS over OpenSSL on the netpoller.
*Client (#147):* `tls.connect(host, port)` verifies the certificate chain
against the system trust store **and** the hostname (on by default);
`tls.connect_insecure(host, port)` is the loudly-named opt-out (never the
default). *Client contexts (#560):* for private CAs or mutual TLS, a per-connection
client context — mirroring Python's `ssl` module — carries its own trust roots and
an optional client certificate, fully isolated from other connections (its own
`SSL_CTX`, no process-global `SSL_CERT_FILE`/`SSL_CERT_DIR` mutation).
`tls.create_default_context()` preloads the system trust store (verify + hostname
on; the *augment* base), while `tls.SSLContext()` starts with an **empty** trust
store (trusts only what is loaded; the *replace* base). `tls.load_verify_locations(ctx,
cafile[, capath])` **additively** adds CA trust and `tls.load_cert_chain(ctx,
certfile[, keyfile])` adds a client certificate(-chain) + private key for mutual
TLS. Dial with a context via the optional trailing argument `tls.connect(host,
port, ctx)` — SNI and the hostname identity are still checked against `host`, so a
context is reusable across hosts. Bad CA/cert/key paths or a mismatched key pair
raise a catchable error with full resource cleanup. *Server (#488):* `tls.listen(host, port, cert_path, key_path)` loads a
certificate(-chain) and private key from **PEM files on disk** into a server
context and binds host:port (port `0` → OS-assigned ephemeral, read back with
`tls.port(listener) -> int64`); `tls.accept(listener)` accepts a socket, runs the
**server-side** handshake over the netpoller and returns a conn — the **same
opaque handle** the client produces, callable in a loop (one conn per accept).
`tls.close_listener(listener)` closes a listener, which makes a coroutine parked
in `tls.accept` **raise**, exactly as `net.close_listener` unblocks `net.accept`
(the graceful-shutdown contract). Both ends share `tls.send(conn, data) ->
int64`, `tls.recv(conn, n) -> str` and `tls.close_conn(conn)` (`close` is the
reserved channel-close token, so sockets spell it `close_conn` / `close_listener`,
as in `net`). A `tls.recv` honors the read deadlines set by `net.set_read_timeout`
/ `net.set_read_deadline` on the conn, raising a catchable `TimeoutError` exactly
as plaintext `net.recv` does (#566). `http` routes `https://` through the client
with verification on. `tls` is **Experimental** (STABILITY.md §4.4).

**`url` — `encoding/url` percent-encoding (#335).** RFC-3986 percent-encoding and
decoding over raw UTF-8 bytes, plus the AWS-query canonicalization variant used
by SigV4. A `str`'s bytes are its UTF-8 encoding, so every function encodes
byte-by-byte and is multibyte-correct. The surface:
`url.quote(s) -> str` leaves the **unreserved** set (`A-Z a-z 0-9 - . _ ~`,
RFC-3986 §2.3) as-is and encodes every other byte (including `/` and space,
which becomes `%20`, never `+`) as `%XX` with **UPPERCASE** hex — this is exactly
the SigV4 URI-encode, so it is the primitive the signer applies to query
keys/values and single path segments; `url.quote_path(s) -> str` is the same but
leaves `/` unescaped (a whole path), so a SigV4 CanonicalURI is
`url.quote_path(path)` for S3 and the double-encoded
`url.quote_path(url.quote_path(path))` for every other service;
`url.unquote(s) -> str` is the exact inverse (`%XX` back to a byte; a bare `+`
stays literal and a malformed/truncated escape passes through unchanged), and
`url.unquote_plus(s) -> str` additionally maps `+` -> space for
`application/x-www-form-urlencoded` values. `url.encode_query(d: dict[str,str])
-> str` builds `k=v&…` with each key/value `quote`-encoded in the dict's
(unspecified) iteration order, and `url.canonical_query(d: dict[str,str]) -> str`
is the SigV4 **CanonicalQueryString**: each key/value `quote`-encoded, the pairs
sorted by encoded key then value and joined with `&`. `url` is **Experimental**
(STABILITY.md §4.4).

**`xml` — XML documents (D-0085, #2106).** The bundled module parses
XML 1.0 into a mixed-content tree and exposes namespace-aware ElementPath,
deterministic serialization, file adapters, and UTF-8 pull parsing.
Malformed input raises `xml.ParseError` with a line and column. See the
[XML module guide](docs/XML.md) for signatures and limits.

**Official packages** via the package manager (`sqlite3`, `email`, …).
The concurrency model replaces Python threading/multiprocessing; the
`threading` compat module and `import python` (interop) are rare relief valves.

**`heap[T]` (D-0057)** is a min-heap by default. `cmp="max"` selects
max-heap ordering. It supports `push`, `pop`, `peek`, `replace`, `pushpop`,
`copy`, `clear`, `extend`, `remove`, membership, and priority-order
snapshots. Elements include orderable fixed tuples. The `heap` namespace
provides stable `nlargest` and `nsmallest` over iterables and lazy `merge`
over sorted inputs. See the [heap parity contract](decisions/stdlib/1873-heap-parity.md).

**Signals & runtime diagnostics (D-0058, #2083).** `signal.notify(sig)`
delivers typed `Signal` values over a coalescing channel. `signal.stop(ch)`
removes the subscription. `@on_signal(sig)` registers a detached handler, and
`scope(cancel_on=[sig], grace=ms)` enables cooperative cancellation with an
optional hard-exit deadline. The last subscription restores the previous or
runtime-default disposition. Fault signals print a crash diagnostic. See the
[signal decision](decisions/stdlib/2083-signal-parity.md) for registration,
platform availability, and timer semantics.

### Time clocks, sleep, and calendar conversions

`time.perf_counter()` shares the monotonic clock. `process_time()` and
`thread_time()` count CPU time for the process and current OS thread,
respectively. The corresponding `_ns` calls return `int64`. Seconds calls
return `float64`. The clock ID family (`clock_gettime`, `clock_gettime_ns`,
`clock_getres`) accepts the target's native IDs. Unavailable `CLOCK_*`
attributes and failed native calls raise `OSError`. `get_clock_info(name)`
returns a `ClockInfo` with `implementation`, `monotonic`, `adjustable` and
`resolution`. It accepts `time`, `monotonic`, `perf_counter`, `process_time`
and `thread_time`. An unknown name raises `ValueError`.

`sleep`, `seconds`, `millis`, and `micros` accept real numbers.
`sleep_ns`, `nanos`, and `since` require integers. The unit constructors
truncate fractional nanoseconds toward zero. Negative sleep lengths and NaN
raise `ValueError`. Infinity and lengths beyond signed 64-bit nanoseconds
raise `OverflowError`. `sleep(0)` is a coroutine checkpoint.

`gmtime([seconds])` and `localtime([seconds])` return `StructTime` with
calendar, weekday, year-day, DST, zone, and offset fields. Floating timestamps
are floored. `mktime(t)` converts local civil time to seconds and uses
`tm_isdst` when resolving ambiguous times. `asctime([t])` and
`ctime([seconds])` render the fixed C-locale layout. `timezone` and
`altzone` count seconds west of UTC. `tzname` is a pair of abbreviations
and `daylight` is 0 or 1. `tzset()` reloads the target library's zone rules.

`strftime(fmt[, t])` defaults to local time. `strptime(text[, fmt])`
defaults to `"%a %b %d %H:%M:%S %Y"`. Its missing fields default to
1900-01-01 at midnight and an unknown DST state. Its C-locale directives
include the week, ordinal date, timezone, and composite forms from Python's
`time` module. A mismatch or unconsumed input raises `ValueError`.
See the [time parity decision](decisions/stdlib/1881-time-parity.md).

## Appendix A — Reserved words (provisional)

`def`, `return`, `if`, `elif`, `else`, `while`, `do`, `for`, `in`, `range`,
`match`, `when`, `break`, `continue`, `auto`,
`const`, `True`, `False`, `None`, `and`, `or`, `not`, `is`, `raise`, `try`, `except`,
`finally`, `with`, `as`, `yield`, `lambda`, `assert`, `spawn`, `scope`, `channel`,
`select`, `case`, `close`, `struct`, `interface`, `enum`, `annotation`,
`decorator`, `import`, `python`, `m`, `s`
(contextual, before a delimiter; `detached` is likewise contextual, only after
`spawn`; `extern`/`link` and the C-FFI linkage words `system`/`static`/`source`
are contextual too, recognized only in an `extern`/`link` block slot — §13.1,
FFI-1 / #541; `pass` and `del` are also contextual statement-position words, not
reserved — see §6), and the type keywords (`int32`, `int64`,
`float32`, `float64`, `i32`, `i64`, `f32`, `f64`, `bool`, `char`, `str`,
`bytes`, `bigint`, `complex`, `list`, `dict`, `set`, `heap`, `array`).

## Appendix B — Status & 1.0 stability tier of sections

Tier is the ratified 1.0 classification (#206 / D-0076; see `docs/STABILITY.md`
§4.4): **S** Stable (frozen for 1.x — a valid Stable program keeps compiling and
keeps its specified behavior), **E** Experimental (shipped, not promised, may
change), **I** Internal (no contract). Sections marked **S** are **frozen for
1.0**.

| Section | Status | Tier |
|---|---|---|
| Declarations, scalars, functions, control flow | Locked | **S** |
| Strings, conversions, value/reference semantics | Locked | **S** |
| Structs, interfaces, enums (tier 1 + tier 3 sum types) | Locked | **S** |
| Generics (incl. bounds) | Locked (D-0064) | **S** |
| First-class function values + closures | Locked (D-0067) | **S** |
| Concurrency model + surface (`select`, `scope:`, `spawn detached`) | Locked (D-0031/D-0044/D-0045) | **S** |
| Sync primitives + `Atomic[T]` | Locked (D-0032/D-0066) | **S** |
| Coroutine-local context (`ContextVar[T]`/`ContextToken`) | Provisional (#1237) | **E** |
| Exceptions, resource cleanup (`with` / context managers) | Locked (D-0069) | **S** |
| Modules & visibility | Locked | **S** |
| Regex | Locked (design 0001) | **S** |
| Function args: defaults, keyword, variadics | Locked (D-0038) | **S** |
| Decorators & annotations core | Locked (D-0036, design/0004) | **S** |
| do-while, match-case | Locked (D-0039, D-0040) | **S** |
| Numeric arrays / SIMD | Locked design, promotion open | **E** |
| `set` type (literals, comprehensions, `set[T]()`/`set(iterable)` ctors) | Locked (#608/#609, D16/D17) | **S** |
| C-style bitfields on `value struct` | Locked (D-0068) | **E** |
| `when target.*` conditional compilation | Shipped Phase 1 (D-0079) | **E** |
| C FFI `extern`/`link` surface syntax | Surface only (FFI-1 / #541) | **E** |
| `**kwargs` arbitrary named args | Deferred (D-0038) | n/a |

### Absolute socket deadlines and cancellation (#558, #559; D-0099)

`net.set_deadline_ns(conn, deadline_ns)` installs an absolute CLOCK_MONOTONIC
nanosecond bound shared by reads and writes over a TCP or TLS connection.
Calculate it from `time.monotonic_ns()`. Zero clears it; negative values raise
ValueError. Unlike `set_read_timeout` and `set_read_deadline` (relative
milliseconds), this bound persists across calls and partial writes. The nearest
configured bound wins; expiration raises TimeoutError, distinct from EOF.
Configure before I/O; clearing does not revoke an already parked wait's bound.

`net.connect_ip_deadline(ip, port, deadline_ns)` is a bounded numeric-address
TCP dial. `tls.connect_resolved(hostname, ip, port, deadline_ns)` uses one budget
for the numeric TCP dial and verified TLS handshake, retaining hostname/SNI and
system trust verification. IPv4/IPv6 literals only on the address parameter;
DNS resolution is a separate prerequisite and is not covered by these APIs.
Existing named connects retain synchronous resolution. A zero dial deadline
is unbounded, a negative deadline or invalid numeric IP/port is ValueError. Both
bounded dials name the deadline argument `deadline_ns` and accept it by keyword
(#1158).

`net.connect_deadline(host, port, deadline_ns)` (#1138) is the **hostname-aware**
bounded TCP dial: unlike `connect_ip_deadline`, it accepts a DNS name, and the
one absolute monotonic-ns `deadline_ns` covers the whole operation — name
resolution and every resolved-address attempt — so a caller can bound a
lookup-plus-dial under a single budget. Expiry raises `TimeoutError`, distinct
from a DNS-resolve failure, a connect failure, and `Cancelled`; a zero deadline
is unbounded, a negative one is `ValueError`. `getaddrinfo` has no portable
mid-call cancellation, so resolution is bounded at its boundary (a hung resolver
is observed when it returns); the deadline is otherwise enforced before
resolution and per address attempt.

Scoped cancellation wakes parked TCP/TLS I/O and raises Cancelled after native
operation scratch and partial connections are cleaned. A scope waits for its
children's finally cleanup. Existing established connections/listeners remain
caller-owned; close in finally. Cancellation/timeout does not imply that no
bytes or side effects reached the peer, so do not automatically replay them.

TLS socket writes, including OpenSSL alert/shutdown writes, suppress SIGPIPE per
socket. Peer failures remain catchable transport errors without changing the
application's process-wide signal dispositions.
