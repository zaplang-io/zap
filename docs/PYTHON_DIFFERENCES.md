# Zap vs. Python: differences

Zap is designed to be **Python-readable**: most Python code reads the same in
Zap, and the common constructs — f-strings, comprehensions, `list`/`dict`/`set`
displays, `try`/`except`/`finally`, `match`/`case`, slicing, generators — mean
what a Python programmer expects. Zap is, however, a statically typed,
ahead-of-time compiled language (Rust front end, LLVM back end, a C runtime), so
some of Python's surface is spelled differently and some of it is deliberately
absent.

This document is written from the **final-goal** point of view: it assumes the
whole roadmap is eventually implemented, and describes the language as it is
meant to end up. It has two parts:

- **[Part A — Left out](#part-a--features-intentionally-left-out)**: Python
  features Zap will **not** have, and why.
- **[Part B — Spelled differently](#part-b--features-that-differ-syntactically)**:
  capabilities Zap keeps but writes with different syntax.

A short **[deferred, not omitted](#deferred-not-omitted)** note separates the
two, a **[largely the same](#largely-the-same)** section lists what needs no
translation, and a short **[standard-library behavior
differences](#standard-library-behavior-differences)** section notes where a
stdlib function deviates from its closest CPython equivalent.

References of the form `#NNN` are tracking issues in
[`zaplang-io/zap`](https://github.com/zaplang-io/zap); `D-00NN` are design
decisions recorded in `design/`, and `§N` are sections of [`SPEC.md`](../SPEC.md).

---

## Part A — Features intentionally left out

These are Python constructs Zap deliberately does **not** provide. Each is a
consequence of a design pillar, not an unfinished corner, so none has an "add
it" tracking issue.

### `global` / `nonlocal`

Zap uses **static, lexical scoping** and does not allow executable statements at
module scope, but it **does** have module-level state — both immutable `const`
and mutable bindings, initialized once before `main` (SPEC §3.1, D-0112, epic
#661). What it has no need for is the `global` and `nonlocal` *keywords*. Because
scoping is static and lexical, a bare assignment to a name that resolves to a
module-level binding reassigns that binding in place — there is no Python-style
"assignment inside a function implicitly creates a local" rule to opt out of, so
no `global` declaration is needed. (To introduce a function-local that shadows a
module binding, you *declare* it: `auto x = ...`.) There is likewise no
enclosing-function cell for `nonlocal` to reach (SPEC §13; D-0021/D-0090):
closures capture by value, and shared state is a module binding or an explicit
object.

```python
# Python — `global` opts the function out of creating a local
count = 0
def tick():
    global count
    count += 1
```
```python
# Zap — a module-level mutable binding; no `global` keyword needed
int64 count = 0
def tick():
    count += 1            # reassigns the module binding (static lexical scope)
```

One consequence has no Python analogue: Python coroutines/threads serialize
through the GIL, so a shared mutable global is at least atomic per bytecode.
Zap's coroutines are **genuinely concurrent and unsynchronized** (the light
model, #661), so a shared mutable global can race. Zap therefore ships an
**advisory sharing lint** (`ZAP5125`, D-0113/#664): a read or write of a mutable
module global whose type is not `@shareable` warns — the example above warns on
`count += 1`. A `const` global never warns; mark a type `@shareable` (a trusted
assertion, like asserting a type is `Sync` in Rust — but *unverified*), or use an
`Atomic`/`Mutex`/concurrent collection, to silence it. Suppress one site with a
`# noqa` comment (closest to flake8's `# noqa`, though here it is a *compiler*
pragma, not a third-party linter's). A team can make the lint — and every other
warning — fatal in CI with `zap build --warnings-as-errors` (off by default);
unlike Python's `-W error`, this is a build-exit policy only and never changes
what the language accepts.

### Annotated-assignment statements (`x: int = 0`)

Zap has exactly **one** declaration form: type-first (`int64 x = 0`, or
`auto x = 0` with inference), D-0003. Python's annotated-assignment
`x: int = 0` would be a redundant second spelling of the same thing — and an
ambiguous one next to type-first declarations — so it is not part of the
language. (Bare annotations without a value, `x: int`, likewise have no place:
a declaration always binds.)

### `from M import name`, `import *`, relative and lazy imports

Imports are **explicit and qualified** by design. You import a module and then
reach its members through it (`import math` then `math.sqrt(x)`); there is no
`from math import sqrt`, no `from M import *`, no relative `from . import x`, and
no lazy/conditional import statement (GRAMMAR `import_item` note; D-0028/D-0052;
SPEC §13). This keeps every name's origin visible at its use site and keeps
module resolution reproducible and decentralized (MVS). Aliasing is available
(`import a.b as c`) and imports may be grouped (`import (a, b as c)`).

A built-in stdlib module is a single logical module with **no importable
submodules** (the one exception is the architecture-intrinsics family,
`import arch.x86_64` / `import arch.aarch64`). A dotted import under a stdlib
name — `import math.nonsense`, `import os.path`, `import collections.abc`,
`import xml.etree.ElementTree` — is therefore a compile error at the import line,
not a silently-accepted no-op (#2078). Access members through the flat module
name instead (`import os` then `os.path_join(...)`, say). The stdlib name also
**takes precedence over a same-named local module tree** (D-0081): with a local
`math/helper.zap`, `import math.helper` is the same error, and the diagnostic
says to rename the local tree so its leading segment is not a stdlib name.

### `async` / `await`, `async for` / `async with`, async comprehensions

Zap's concurrency is **CSP-style coroutines** on an M:N scheduler, with
structured concurrency (`scope:`), `spawn` / `spawn detached`, channels, and
`select` (SPEC §12; D-0031/D-0044). Because every function can suspend on the
scheduler, there are **no function colors** — no split between "sync" and
"async" functions — so `async`/`await` and their `async for` / `async with` /
async-comprehension variants are unnecessary and are not in the language. This
model replaces Python's `threading`/`asyncio`/`multiprocessing` surface
(SPEC §18). See **Part B** for how the concurrency surface is written.

> A much-deferred, purely cosmetic idea — allowing `await` as a **readability
> synonym** for awaiting a spawned handle, with *no* new semantics and *no*
> function coloring — is tracked as **#610**. It is explicitly **not** a
> committed async feature; it would only ever be sugar over the existing
> coroutine model.

### Metaclasses and dynamic class bodies

Even once full object orientation lands (classes + inheritance are deferred, not
omitted — see below), Zap will **not** have **metaclasses** or **dynamically
executed class bodies**. Types are resolved and laid out at compile time; a type
definition is declarative, not a block of code that runs to build a class
object. Compile-time code generation is served by `decorator` / `annotation`
(Part B) and conditional compilation, not by a runtime type-construction
protocol.

### `bool` is not an integer (no bool-as-int arithmetic)

In CPython `bool` is a **subtype of `int`**, so booleans participate in
arithmetic: `True + 1` is `2`, `True * 3` is `3`, `sum([True, False, True])` is
`2`. Zap deliberately does **not** adopt that relation — `bool` is a distinct
value type (D-0023) and is **not** numeric, so an arithmetic operator on a `bool`
operand is a **compile error** (`ZAP4012`), not a value (#2180,
`decisions/lang/2180-bool-not-integer.md`; part of the parity sweep #2171, spec
#1211):

```zap
def main():
    print(True + 1)         # error[ZAP4012]: cannot add bool and int
    # Python: 2
```

To count a boolean as `0`/`1`, convert it explicitly — `int64(flag)` (`False → 0`,
`True → 1`) — so the integer enters the expression by intent rather than by an
implicit subtype coercion. `bool` remains fully usable in conditions, logical
`and`/`or`/`not`, and `==`/`!=`; it simply does not silently become an `int`. This
keeps intent visible at the use site and avoids the one implicit numeric coercion
CPython's `bool ⊂ int` would introduce into an otherwise coercion-free arithmetic
lattice.

---

## Deferred, not omitted

These Python features are **not in Part A**. They are intended or under design —
simply not shipped yet — and must not be read as "won't have":

| Feature | Status | Tracking |
|---|---|---|
| Template strings `t"..."` (PEP 750) | Planned, deferred | #612 |
| `@` matrix-multiplication operator | Planned with full numeric-array support | #613 |
| Classes + inheritance (full OO) | Deferred | #66 / #30 |

---

## Part B — Features that differ syntactically

Same capability as Python, different spelling. Each row is *construct → Python →
Zap → note*.

### Declarations and types

| Construct | Python | Zap | Note |
|---|---|---|---|
| Typed binding | `x: int = 0` | `int64 x = 0` | Type-first is the one declaration form (D-0003); `int` is accepted as a synonym for `int64`. |
| Inferred binding | `x = 0` | `auto x = 0` | `auto` infers the type; the binding is still statically typed. |
| Constant | `X = 0` (by convention) | `const int64 X = 0` | `const` is enforced, not a naming convention. |
| Function-value type | `Callable[[int], int]` | `fn(int64) -> int64` | First-class function types and closures (D-0067). |
| Transparent type alias | `type Row = tuple[int, str]` | `type Row = (int64, str)` | Same PEP 695 `type X = …` spelling and the generic form `type Pair[T] = (T, T)` (D-0105); the alias is transparent (same identity, not nominal). Union aliases await anonymous unions (#607). |
| Fixed tuple type | `tuple[str, int]` | `tuple[str, int64]` or `(str, int64)` | Two or more arguments are the fixed tuple, as in Python (#2477); `zap fmt` prints `(str, int64)`. **Differs:** one argument, `tuple[int]`, is the *variadic* tuple in Zap (#1461), not a 1-tuple; Python's `tuple[int, ...]` is accepted as the same type. |
| Generic class instance | `Box[int]` | `Box[int64]` | Invariant in its arguments, as a type checker treats a generic class: `Box[int64]` is not a `Box[str]` or a `Box[int32]`, and `b.get()` is typed `int64` (#2476). A bare `Box` annotation (or a bare `Box(v=1)` constructor) is a wildcard, like Python's implicit `Box[Any]`. A bare constructor written where a `Box[int64]` is declared still has its field arguments checked against `int64` (#2472), as a type checker infers `Box(...)` from its expected type. |
| Generic protocol value | `s: Sink[int] = IntSink()` | `Sink[int64] s = IntSink()` | A generic interface used as a value type is checked and dispatched per instantiation, so `s.put(1)` passes an `int64` (#2484). A generic struct instance conforms with its arguments substituted (`Source[str] a = Box[str]("x")`), a generic supertype's arguments flow down (`interface Bag[E]: Source[E]`), and `def feed[E](Sink[E] s, E v)` infers `E` from a `Sink[int64]` (#2495). Instantiations are invariant, like `Protocol[T]` under a type checker. |

### Imports and modules

| Construct | Python | Zap | Note |
|---|---|---|---|
| Use a module member | `from math import sqrt` then `sqrt(x)` | `import math` then `math.sqrt(x)` | Always qualified; see Part A. |
| Alias | `import numpy as np` | `import a.b as np` | Last path segment is the default name. |
| Stdlib alias keeps the original name | `import math as m` hides `math` | `import math as m` binds `m` **and** leaves `math` usable | A stdlib module resolves by its literal name with no import at all (I#70/I#121), so an alias *adds* a binding rather than hiding the original (#2078, decisions/lang/2078). The alias target still wins when it collides: `import math as os` makes `os` mean `math`. The alias reaches every module-qualified spelling — constructors (`c.Queue()`), annotation types (`c.Future[int64]`) and `except st.StatisticsError` (#2466). |
| CPython interop | *(n/a)* | `import python "numpy" as np` | Explicit interop import (D-0012). |

### Concurrency

Python spreads concurrency across `threading`, `asyncio`, and `multiprocessing`;
Zap has one CSP model (SPEC §12).

| Construct | Python | Zap | Note |
|---|---|---|---|
| Start a task | `asyncio.create_task(f())` / `Thread(target=f).start()` | `spawn f()` | Owned by the enclosing `scope:`. |
| Fire-and-forget | *(detached task)* | `spawn detached f()` | Opts out of scope ownership (D-0044). |
| Structured group | `async with TaskGroup() as g:` | `scope:` block | Joins/cancels every lexical `spawn` at the dedent; `on_error` / `timeout` / `cancel_on` / `grace` kwargs (D-0044/D-0094). |
| Channel send | `q.put(v)` | `ch <- v` | First-class channels (D-0031). |
| Channel receive | `v = q.get()` | `v = <-ch` (or `v, ok = <-ch`) | Comma-ok form reports closure. |
| Multiplex | `asyncio.wait(...)` / `select` | `select:` with `case` / `default` | CSP `select` over channel ops; `default` is the non-blocking arm. |

### Synchronization and queues

`sync.Mutex`, `RLock`, `Event`, `Semaphore` and `Condition` use the same
runtime for coroutines and dedicated `threading.Thread` workers. A scope
deadline can unwind a blocked synchronization call. A condition wait restores
its lock depth before propagating cancellation. `WaitGroup`, `Once`,
`RWMutex` and atomics are Zap extensions.

The bundled `queue` constructors use explicit element types, for example
`queue.Queue[int64](maxsize=4)`. `PriorityQueue` requires the element to support
`<`. `SimpleQueue` shares the unbounded FIFO implementation and supports
completion tracking and shutdown. Immediate shutdown discards queued work
and retains the completion count for tasks already taken by consumers.
[Sync and queue decisions](../decisions/stdlib/2060-sync-parity.md).

### Data modeling

Python models data with classes; Zap uses nominal `struct` / `enum` /
`interface` (full OO with inheritance is deferred — Part A note above).

| Construct | Python | Zap | Note |
|---|---|---|---|
| Record | `class P: ...` / `@dataclass` | `struct P:` / `value struct P:` | Reference vs. value semantics (D-0023/D-0051); value structs allow C-style bitfields (D-0068). |
| Abstract type | `class Shape(ABC):` / `Protocol` | `interface Shape:` | Structural, satisfied implicitly, checked at compile time (D-0016). |
| Sum type | `class`/`enum.Enum` + subclasses | data-carrying `enum` + `match` | Tier-1 constants and tier-3 named-payload variants; exhaustive `match` (D-0018/D-0046). |
| Optional | `Optional[T]` / `None` | `Optional[T]` (prelude enum) | `None` is the empty variant (D-0064/D-0065). A bare value lifts to `Some(value)` only when it fits `T` (`Optional[int64] x = 5`; a `str` or a float is a compile error, #2468), the rule a Python type checker applies. **Divergence:** Python flattens `Optional[Optional[T]]` to `Optional[T]`; Zap keeps the layers, so a bare value lifts through each one (`Optional[Optional[int64]] x = 5` is `Some(Some(5))`), `None` is the outermost `None`, and an `Optional[T]` value is not re-wrapped (write `Optional.Some(v)`) (#2568). **Checked at compile time:** what a Python type checker reports for an `Optional` is a Zap compile error: `p.name` on an `Optional[P]` without unwrapping or narrowing (ZAP4102), and `None` for an `int` / `float` / `bool` parameter or variable (ZAP4101) (#2606). Python itself only fails at run time (`AttributeError` on `None`). |

### Functions and decorators

| Construct | Python | Zap | Note |
|---|---|---|---|
| Variadic positional | `def f(*args):` | `def f(int64... xs):` | Homogeneous, type-first (D-0038). |
| Keyword-collector | `def f(**kwargs):` | `def f(int64 **opts):` | Homogeneous `dict[str, V]`, type-first (#601). |
| Keyword-only marker | `def f(*, k):` | `def f(*, int64 k):` | Same `*` separator (I#496). |
| Positional-only marker | `def f(a, /):` | `def f(int64 a, /):` | Same `/` separator; params before `/` can't be passed by name (#602). |
| Starred call args | `f(*args, **kw)` | `f(*args, **kw)` | Same spelling; `*tuple` expands fixed params, `*list`/`**dict` forward into a variadic / collector (#597). |
| User decorator | `def deco(fn): ...` + `@deco` | `decorator Deco(...): ...` + `@Deco` | Declared decorators and `annotation` types, reflectable (D-0036). |
| Behavioral decorator | `def deco(fn):` wrapping at runtime | `decorator traced:` with `before(ctx)` / `after(ctx, result)` hooks | **Compile-time** code generation, not a runtime rebind; the wrapper keeps the decorated function's exact signature (automatic `@wraps`), visible via `zap expand` (D-0108, #652). `ctx.name` is the only context field. |
| General wrapper | `def deco(fn):` + `def inner(*args, **kwargs): return fn(*args, **kwargs)` | `decorator retry(int64 times):` + `def wrap(call):` + `def inner(*args): ... return inner` | **`*args` is a compile-time forwarding template, not a runtime varargs tuple** (D-0108, #653). It may appear only as `call(*args)`, which forwards the decorated function's exact typed parameters; it cannot be read, indexed, iterated, or re-packed, and `**kwargs` capture is not a thing. The generated wrapper has the decorated function's concrete signature (not `(*args, **kwargs)`), so there is no per-call argument boxing. Consequently an `args`-keyed `functools.lru_cache`-style `memoize` is **not** expressible via `wrap` (it needs `args` as a runtime key and persistent cross-call state). A `wrap` with a declared return type whose body may fall through gets an implicit `raise RuntimeError(...)` guard rather than Python's implicit `return None`. |
| Deprecation | `warnings.warn(..., DeprecationWarning)` at runtime, or `@typing.deprecated` (3.13) | `@deprecated` / `@deprecated("use X")` on a `def`/method | **Compile-time use-site warning** (`ZAP5124`), emitted at every call site, not a runtime warning — the caller sees it while building, and it never fires at run time (D-0109, #472). |
| Share-safety marker | no equivalent (GIL serializes; `typing` has no `Sync`) | `@shareable` on a `struct` | A no-argument **trusted, unverified** assertion that the type is safe under concurrent shared access (akin to Rust's `Sync`, but unchecked), reflectable via `reflect_has(T, "shareable")`; drives the sharing lint `ZAP5125` (D-0113, #664). |
| Memoize | `@functools.cache` / `@functools.lru_cache` | `@cache` | **`@cache`** memoizes a free function by its argument tuple (#666, D-0115), expanding — visibly, via `zap expand` — to real Zap over a module-level dict: a `@derive(Hash, Eq)` key-struct, a `@shareable` `Mutex`+`dict` store, and a wrapper. Like `lru_cache`, the lock guards only the table (the body runs outside it, so recursion is safe and under contention a key may be computed more than once). **Differences from CPython:** the key must be **value-hashable** — in v1 an **integer, `bool`, or `str`**. A **reference type** (a `struct`/`enum` or a collection) is a **compile error** (`ZAP5056`), *not* silently keyed by identity the way CPython hashes an arbitrary object by `id()`: identity keying would miss on equal-but-distinct arguments and give no speedup while looking correct, so Zap rejects it up front rather than let it mislead. `float`/`bytes` are also not keys yet. The function must **return a value** (else `ZAP5056`, not a runtime `TypeError`). v1 is **unbounded** — no `maxsize`/LRU yet, so it is `functools.cache`, not a bounded `lru_cache`, and `@cache` takes **no arguments**; it is a **free-function** decorator (not methods in v1); no `cache_clear()`/`cache_info()` introspection yet. |
| Dependency injection | framework `@inject` | — | **Declined for core** (D-0109). Dependency injection is done with reflection-driven `Depends(...)` adapters (D-0089/D-0092), not a core decorator; there is no planned core `@inject`. The name stays reserved and is rejected with `ZAP5055`, a redirect to `Depends(...)`. |

### Operators and expressions

| Construct | Python | Zap | Note |
|---|---|---|---|
| Regex match | `re.search(p, s)` | `s =~ m/p/` (and `s !~ m/p/`) | First-class `m/.../` literals and bind operators (D-0010). An invalid pattern raises a catchable **`RegexError`** carrying the PCRE2 diagnostic. **Divergence:** Zap parents `RegexError` under **`ValueError`** (`RegexError` ⊂ `ValueError` ⊂ `Exception`), where CPython's `re.error` sits flat under `Exception`; the `ValueError` parent keeps #1566's shipped "regex failure is a value error" contract non-breaking (#1582). |
| Regex substitute | `s = re.sub(p, r, s)` | `s ~= s/p/r/` | In-place substitution assignment (D-0010). A bad pattern or replacement-group reference raises the same `RegexError` (⊂ `ValueError`). |
| Tuple return | `return a, b` | `return a, b` | Same spelling; first-class in Zap's type system (D-0049). |
| Numeric character and enum keys | One-character strings and plain enum members differ from numbers as set elements and dict keys | A `char` matches its numeric codepoint and a fieldless enum matches its numeric discriminant | For example, `{"a"[0]} == {97}`, `{"a"[0]: 1} == {97: 1}`, and `{Switch.ON} == {1.0}` when `ON` has discriminant 1 are true in Zap. The rule also applies to fixed tuple key fields and to set subset and disjointness tests (#2590, #2604). |
| Walrus `:=` | `while chunk := f():` or `(x := e)` | `while (chunk := f()):` — parentheses required | `(name := expr)` evaluates once, binds `name` in the enclosing scope (PEP 572, including comprehension filters), and yields the value. Zap accepts **only** the parenthesized form, and `:=` is never a bare declaration — `a := 10` is rejected (use `auto a = 10`) (#600, D-0106). |
| `char` vs `str` / `int` | `s[i] == "/"` (`s[i]` is a one-character `str`); `"/" == 47` is `False`, `"/" < 47` raises `TypeError` | `s[i] == "/"` — `s[i]` is a `char`, compared **by value** as the one-codepoint `str` it renders to | Same results as Python for every char/str form: `==`/`!=`, ordering, chains, `in`/`not in` (substring, and by value in any container of the other text type), `Optional` operands, and `match c: case "/"` (#2541, decisions/lang/2541-char-str-value-comparison.md). **Divergence:** a `char` against a number compares its **codepoint**, C style (`ch == 47` is `True` for `"/"`, `ch < 100` is allowed); write `ord(ch)` / `chr(n)` to be explicit. A `match` arm whose literal can never equal the scrutinee (`case "ab"` on a `char`, `case "1"` on an `int`) is a compile error (ZAP4099), where Python silently never takes it. |
| Identity `is` / `is not` | `a is b`, `x is None` (defined on every object) | `a is b`, `x is None` — **reference types only** | Same spelling and reference-identity meaning, and `x is None` / `is not None` is the idiomatic null/empty check. The divergence: CPython defines `is` on *every* object (so `3 is None`, `"a" is "a"` are valid, if footgun-prone), whereas Zap — which has value/reference semantics (D-0023), not universal object identity — makes `is` on a value type or scalar (`int`, `float`, `bool`, `char`, `str`, `bytes`, a `value struct`, an `enum`, a tuple) a **compile error** (ZAP4073; ZAP4074 for `is None` on a never-None value), directing the user to `==`. `is` / `is not` chain like other comparisons (#611, D-0110). |
| Shadowing a built-in | `def len(s): ...`, `class range: ...` or a local `len = f` hides the built-in in that scope; calling a non-callable local raises `TypeError` | Same: a program's own top-level function, variable, struct, enum or alias, and any local or parameter, shadows a built-in of the same name in the program's code; the stdlib keeps the real built-in (#2458, decisions/lang/2458-program-names-shadow-builtins.md) | **Divergences:** calling a local of a non-callable type (`int64 len = 3; len(x)`) is a compile error (ZAP4100). A `for` target is block-scoped, so after the loop the built-in is visible again. A local bound anywhere in a function hides the module-level definition throughout that function (the modlink scoping rule). |

### Statements

| Construct | Python | Zap | Note |
|---|---|---|---|
| Bottom-tested loop | *(none — `while True` + `break`)* | `do: ... while cond` | Body runs once before the test (D-0039). |
| Conditional compilation | *(none — runtime checks)* | `when target.os == .linux:` | Compile-time target selection; dead arms are parsed but not checked/lowered (D-0079). |
| dict / set iteration **order** | `dict` preserves **insertion order**; `set` is unordered | `dict` **and** `set` iterate in an **unspecified** order | A map guarantees no ordering, so Zap does **not** preserve insertion order — matching Go (`map`, randomized), Rust `HashMap`, and Java `HashMap`; Python's ordered `dict` is the outlier. For str/bytes keys the order is **seed-dependent across processes** (the hash is seeded per run, #1064), stable within a run. So `print`/`repr`/`str` of a str-keyed `dict`/`set` is **not** order-stable across runs — sort the keys, or use the insertion-ordered `oset` (the `OrderedDict`/`LinkedHashMap` analog, #983), for deterministic output. Decided against insertion-ordered dict in #1066 / D-0235. |
| dict / set iteration under mutation | `for k in d: del d[k]` → `RuntimeError` | `for k in d: del d[k]` → runs over a key snapshot, no error | `for ... in <dict>`/`<set>` iterates a snapshot of the keys taken at loop entry (hash order, D-0056), so inserting or deleting during the loop never raises — it simply does not change what the current pass sees. Deliberate, memory-safe divergence from CPython's "changed size during iteration" `RuntimeError` (epic #374; D-0130). |

---

## Largely the same

These read and behave as in Python and need no translation:

- **f-strings** — `f"{x:.2f}"`, including the Python format mini-language and
  PEP 701 nesting (SPEC §9.3; #285/#498).
- **Comprehensions** — list, dict, and set comprehensions, with any number of
  `for` clauses and interleaved `if` filters (#599; SPEC §8).
- **Displays** — list `[...]`, dict `{k: v}`, and set `{...}` literals (empty
  `{}` is a dict; SPEC §4, §8), including `*`/`**` unpacking: `[1, *xs]`,
  `{*a, *b}`, `(x, *rest)`, `{**a, "k": v}` (#598).
- **`match` / `case`** — literals, captures, wildcard `_`, or-patterns, guards,
  sequence/tuple/struct patterns, qualified value patterns such as
  `case Color.RED:`, and `as` sub-pattern captures (`case <pattern> as name:`,
  which binds the whole matched value; SPEC §6; D-0040/D-0111).
- **Exceptions** — `try` / `except E as e` / `finally`, `raise` (incl. bare
  `raise` re-raise and `raise ... from`), `except*` group handling, `assert`
  (SPEC §10; D-0007/D-0029/D-0116/D-0129). A bare `raise` re-raises the handler's
  active exception with its type/identity preserved. **Divergence:** an
  out-of-context bare `raise` (no active exception — in a `try` body, a
  non-handling `else`/`finally`, at top level, or in a function merely *called*
  from a handler) is a **compile-time error (ZAP6002)**, not Python's runtime
  `RuntimeError: No active exception to re-raise`; Zap tracks the active
  exception lexically and so does not implement Python's dynamic,
  cross-call-frame re-raise (#657, D-0116).
- **Exception values** (#2070) — exceptions are first-class: `except E as e`
  binds the exception object, which can be stored, passed, put in a list or
  channel and raised again (`raise e` keeps its type, fields and cause), and
  `ValueError("m")` builds one without raising. **Divergences:** an exception
  value also stands for its message wherever text is expected (`str s = e`,
  `"x" in e`, `e.startswith(...)`, `e == "msg"`) — compatibility with the
  earlier message-only binding; `.cause` is the cause's message. As in Python,
  `repr(e)` names the dynamic class (`ValueError('m')` for a `ValueError` held
  as `Exception`, #2463), and two exception values compare and hash by identity,
  so an exception is a dict key or set member (#2462). `e in <collection>` tests
  the value; only `e in "text"` reads the message.
- **`concurrent.futures`** (#2072–#2076) — available as `import
  concurrent.futures` (or the flat `concurrent.X`). **Divergences:** `submit`
  takes a closure (`ex.submit(lambda: f(x, y))`, no `*args`/`**kwargs`);
  `initializer` is a closure too (no `initargs`); `map` takes one iterable (use
  `zip` for several) and `chunksize` is accepted but has no effect; `wait`
  returns `(done, not_done)` **lists** in input order (Python: sets) and
  `return_when` is the enum constant `concurrent.FIRST_COMPLETED` etc.;
  `ThreadPoolExecutor` runs tasks on coroutines of the parallel scheduler (no
  OS thread per worker, `thread_name_prefix` is informational);
  `ProcessPoolExecutor` is not provided (no interpreter lock to escape); an
  executor that is never shut down does not delay program exit (its workers are
  detached) — use `with` or `shutdown()`; futures of one call share one result
  type `T`; `Executor` names the thread-pool type rather than an abstract base;
  the failure types follow Python (`BrokenExecutor` ⊂ `RuntimeError`, the
  built-in `TimeoutError` ⊂ `OSError`); a raising done-callback is reported on
  stderr (Python logs it).
- **The unit type** (#2071) — `None` is usable as a type (`-> None`,
  `None x = f()`, `list[None]`, `Future[None]`), and a generic `fn() -> T`
  parameter binds `T = None` from a function that returns nothing. Type
  arguments are inferred from lambda bodies (`call(lambda: square(n))`).
- **`except*`** (SPEC §10.1; #605/D-0129) matches Python 3.11 group handling —
  all-`except`-or-all-`except*`, every matching clause runs, each binds a
  sub-`ExceptionGroup`. **Divergence:** the auto-re-raised remainder follows
  Zap's bare-for-single rule (D-0045) — a lone surviving sub-exception re-raises
  **bare** (so a plain enclosing `except E` catches it), where Python always
  re-wraps it in an `ExceptionGroup`; two or more remaining still re-raise as a
  group.
- **Slicing** — `xs[lo:hi:step]` (SPEC §8; D-0030).
- **Generators** — `def` + `yield` returning an iterator (SPEC §7; I#67/D-0048).
- **Generator expressions** — `(x for x in xs if cond)` is a lazy iterator, not
  a list; as a sole call argument it needs no inner parentheses
  (`sum(x*x for x in range(5))`). Loop variables do not leak, matching Python
  (SPEC §8.1; #596/D-0107).

---

## Standard-library behavior differences

Beyond the language itself, a few standard-library functions deviate from their
closest CPython equivalent. This section is new and deliberately partial — a
fuller stdlib-parity triage is planned, which may move or prune smaller entries.

### Descriptive statistics

The arithmetic functions return `float64` and accept homogeneous iterables
of machine signed integers, `float64`, or `bool`. The selection functions
preserve the element type. Strings iterate as `char` values. The module
accepts Zap's historical `xs=` and `ys=` keywords as aliases. Zap validates
every harmonic-mean input for negatives, including values after a zero.
Variance preserves non-finite inputs as in CPython, while standard deviation
propagates NaN and uses positive infinity for infinite spread.

`Fraction` and `Decimal` data keep their type through `mean`, `median`,
`median_low`, `median_high`, `variance`, `pvariance`, `mode`, `multimode` and
`harmonic_mean`; `fmean` and `geometric_mean` convert to `float64`. As in
CPython, `stdev`/`pstdev` over `Fraction` return `float64`. `median_grouped`,
weighted `fmean`/`harmonic_mean` and ranked `correlation` match CPython.
`linear_regression` returns a `LinearRegression` value with `.slope` /
`.intercept` that still unpacks as `(slope, intercept)` — a named value struct
destructures by declared field order.

`NormalDist` matches CPython's members and operator forms. Zap spells its class
method `NormalDist.from_samples(data)` rather than
`statistics.NormalDist.from_samples(data)`. `NormalDist.samples(seed=...)` and
`kde_random(seed=...)` are deterministic within Zap but do not reproduce
CPython's random stream (D-0056). `NormalDist`'s `cdf` / `pdf` / `inv_cdf` /
`overlap` / `quantiles` and `kde` call the platform `libm`, so their last-bit
results can differ across platforms (the goldens use `math.isclose`).
See the [statistics decision](../decisions/stdlib/1824-statistics-parity.md).


### `bisect` (#1867)

Passing `hi=-1` selects the sequence length in Zap and in CPython's
[`_bisect` accelerator](https://github.com/python/cpython/blob/main/Modules/_bisectmodule.c).
CPython's [pure-Python fallback](https://github.com/python/cpython/blob/main/Lib/bisect.py)
uses `-1` as a literal upper bound, which makes the window empty for any valid
`lo`. Pass `hi=None` or omit `hi` to select the length in either implementation.

### `logging` (epic #1897)

- Emitters take a `str` message. Substitutions support explicit arguments and
  homogeneous scalar dictionaries. `exc_info` reports the active lexical
  catch's exception type and message, with no traceback.
- Substitution operands are not evaluated when the level is disabled: unlike
  CPython, where a `logging.debug(msg, expensive())` call always evaluates
  `expensive()` and only defers the `msg % args` formatting, Zap skips the
  operand expressions entirely (so their side effects do not run) when the
  record is filtered out. `msg`, `exc_info=`, and `extra=` are still evaluated
  eagerly.
- Stream destinations take integer descriptors. File handlers write UTF-8
  bytes. Use an explicit component name with `getLogger`, and accessor
  methods for handler names, terminators, and logger state.
- Zap supports percent-style formatting, a per-formatter UTC switch, and
  name-prefix filters. Typed Zap callbacks can filter, replace, format, and
  emit records. See the
  [logging decision](../decisions/stdlib/1897-logging-parity.md) for the
  supported record fields and handler types.

### `gzip` (epic #2091)

- Zap binary compression functions and checksums also accept UTF-8 `str`.
  Gzip validates the header CRC and reserved bits through system zlib.
- `gzip.open(path, "rt")` selects the statically typed UTF-8 text handle
  through a literal mode. Dynamic modes select binary operations. The text
  handle supports strict, ignore, and replace decoding, universal or LF
  input newlines, and writes the supplied line endings.
- To wrap a user file, implement `GzipStream` and pass it as `fileobj` or as
  the first argument to `gzip.open`. An omitted mode selects `"rb"`. Use
  `close_()` or `with`. Backward seeks require a seekable source.
- `mtime` is an `Optional[int64]`. `member_name` exposes the latest
  decoded header filename with a length limit. `readinto` takes a
  `bytearray` and `writelines` takes a `list[bytes]`.
  See the [gzip parity decision](../decisions/stdlib/2091-gzip-parity.md).

### `math` (epic #1769; D-0234, decisions/stdlib/1773-math-domain-range.md, 1775-math-variadic-surface.md)

Zap's `math` tracks CPython's `math` closely after the #1769 parity pass, with a
few deliberate departures:

- **`floor` / `ceil` / `trunc` return `float64`, not `int`** (D-0234). The scalar
  and the element-wise array-mapped forms (#505) keep a single return type; use
  `int(math.floor(x))` for the integer.
- **Range (overflow) errors raise `ArithmeticError`, not a dedicated
  `OverflowError`** (decisions/stdlib/1773). A domain violation raises
  `ValueError` exactly as in CPython (`sqrt(-1.0)`, `log(0.0)`, `acos(2.0)`, …); a
  range overflow (`exp(1000.0)`, `pow(10.0, 400.0)`, `gamma(172.0)`, …) raises
  `ArithmeticError` — Zap has no distinct `OverflowError` (which in CPython is an
  `ArithmeticError` subclass), and the integer-math group already uses
  `ArithmeticError`. A quiet `NaN` argument propagates (`sqrt(nan)` is `nan`), as
  in CPython.
- **The element-wise array forms stay IEEE** — `math.sqrt(arr)` over an `array`
  does not raise per element; only the scalar forms raise.
- **The integer-math group operates on the signed 64-bit domain.** A `bigint`
  argument is rejected (no arbitrary-precision path); a result that overflows
  `int64` raises `ArithmeticError` (`factorial(21)`, a `lcm`/`comb`/`perm`
  overflow, `gcd(INT64_MIN, 0)`).
- **`hypot` / `gcd` / `lcm` are positional-only** (as in CPython): keyword
  arguments are rejected. All other functions accept their CPython-conventional
  parameter names as keywords (a Zap convenience).
- `math.round` (half away from zero) and the element-wise array mapping of some
  functions (#505) are Zap-only extras.

### `linalg` (epic #2132, compared against `numpy.linalg`)

- **`linalg.LinAlgError` is parented under `ValueError`** (`LinAlgError` ⊂
  `ValueError` ⊂ `Exception`), matching NumPy's own hierarchy, so `except
  ValueError` keeps catching numerical failures (#2139). Operand *alignment*
  mismatches stay a plain `ValueError`, as in NumPy.
- **`f32` input is widened to `f64`** across the LAPACK-backed surface (NumPy
  keeps `float32`), a permanent decision (decisions/stdlib/2142-linalg-dtype.md);
  integer `matrix_power` instead stays exact in its integer dtype, and a negative
  power of an integer matrix raises `LinAlgError` (NumPy returns a float array).
- **`svd` defaults to `full_matrices=True`** (NumPy's default), reversing an
  earlier reduced default. `svd(compute_uv=False)` and `svd(hermitian=True)` are
  redirected to `linalg.svdvals` / `linalg.eigh` respectively (recorded,
  decisions/stdlib/2144-linalg-decomp-options.md).
- **`einsum` is bounded**: one or two 1-D/2-D operands, index letters `a`–`z`,
  no ellipsis / broadcasting / rank above 2 (decisions/stdlib/2150-linalg-products.md).
  The top-level NumPy products (`vdot`, `inner`, `kron`, `einsum`, …) live under
  `linalg`, not as global builtins.
- **Stacked (N-D) support matches NumPy, except `lstsq`.** `@`/`dot`/`matmul`
  broadcast their leading ("batch") dims per NumPy's rules (unequal leading dims,
  a 2-D operand against a stack, and 1-D promotion); `solve` broadcasts its `a`/`b`
  batch dims; and `cholesky`, `qr`, `svd`, `eigvals`, `eig`, `eigh`, `eigvalsh`,
  `pinv`, `det`, `inv` and `matrix_power` apply per matrix over a `(…, M, M)` /
  `(…, M, N)` input, one result (or result tuple) per matrix with NumPy's output
  shapes (#2140, #2358, decisions/stdlib/2140-linalg-stacked.md,
  decisions/stdlib/2358-linalg-stacked-rest.md). `solve` follows NumPy 2.0's rule
  that `b` is a stack of vectors iff `b.ndim == a.ndim - 1`. **`lstsq` is the one
  exception**: like NumPy it takes a 2-D matrix only (its `rank`/`residuals` vary
  per matrix and cannot form a rectangular stack), and a rank > 2 operand is a
  clear compile-time error.

### Numeric-array region and advanced-index stores (#2671, #2682, #2685, #2686, compared against NumPy)

`a[i:j:k] = v`, `m[:, 0] = v` and `m[0] = v` (and their `OP=` forms) write
through the same view a read builds, with NumPy's rules: the region keeps its
shape, a scalar fills it, an array broadcasts to it, a mismatch raises
`ValueError` with NumPy's message, and values cast to the target dtype.

A store through an index array or a mask, alone or with other axes (`a[ix] =
v`, `a[mk] = v`, `m[ix, 0:1] = v`, `m[0, ix] = v`, `m[ix, jx] = v`, and their
`OP=` forms; #2686, #2689, #2690), writes the elements a read of the same
subscript selects, with NumPy's rules: a value array broadcasts to the
selection's shape (`shape mismatch: value array of shape (3,) could not be
broadcast to indexing result of shape (2,2)`), every index is checked before
anything is written (`index 5 is out of bounds for axis 0 with size 3`), the
last write wins for a duplicate index, an overlapping value reads the old
elements, and `a[ix] += v` combines a duplicate index once. A mask must match
the axes it consumes (NumPy's IndexError, #2691). Where Zap differs:

- **The value must be a numeric scalar or an array.** NumPy also takes a list
  (`a[0:2] = [1, 2]`); Zap reports a located `ZAP4001` and asks for
  `array[T](xs)`, since a list is not an array type.
- **A full-rank mask store with the wrong value length** (`a[mk] = v` where
  `mk.ndim == a.ndim`) raises the general `shape mismatch: value array of
  shape (3,) could not be broadcast to indexing result of shape (2,)`
  `ValueError`. NumPy's boolean fast path words it `NumPy boolean array
  indexing assignment cannot assign 3 input values to the 2 output values
  where the mask is true`.
- **Index arrays that do not broadcast together** (`m[[0, 1], [0, 1, 2]]`)
  raise `ValueError: advanced index arrays could not be broadcast together`.
  NumPy raises `IndexError: shape mismatch: indexing arrays could not be
  broadcast together with shapes (2,) (3,)`.
- **A complex value** is not accepted as the scalar of a region store.

### `range` slicing and rendering (#2662, #2692)

`r[a:b:k]` is a new `range`, not a list, as in CPython: `range(10)[2:8:2]` is
`range(2, 8, 2)`, and `range(0, 20, 2)[::-1]` is `range(18, -2, -2)`. A range
renders as CPython's `range(start, stop[, step])` in `print`, `str`, `repr`,
f-strings and container displays, with the `stop` as written. A zero step
raises `ValueError`. A `range` is int64-bounded, so:

- **A result bound or step outside int64 raises `OverflowError`** (`range
  slice bounds do not fit in int64`). CPython has big-int bounds:
  `range(-2**63, 2**63 - 1, 2**63 - 1)[::-1]` is `range(9223372036854775806,
  -18446744073709551615, -9223372036854775807)` there.
- **Slicing a range longer than int64 raises `OverflowError`**, as `len()` of
  it does.

### `bigint` ↔ fixed-width integer conversion (#2283, #552)

CPython has a single arbitrary-precision `int` and no fixed-width unsigned types,
so these conversions have no Python equivalent; Zap's `bigint` is the
arbitrary-precision type and the conversions to/from the fixed-width signed
(`int8`/`16`/`32`/`64`) and unsigned (`uint8`/`16`/`32`/`64`, `usize`) integers
behave as follows:

- **Unsigned → `bigint` preserves the value.** `bigint(u)` zero-extends the
  unsigned source, so `bigint(uint64(18446744073709551615))` is
  `18446744073709551615` (not `-1`).
- **`bigint` → fixed-width is range-checked, not modular-wrapping.** Converting a
  `bigint` that does not fit the target *raises*, rather than truncating:
  `int64(bigint)` raises for a value outside `int64` range, and `uint64(bigint)`
  raises a catchable **`OverflowError`** for a **negative** bigint
  (`cannot convert negative bigint to uint64`) or one **`>= 2^64`**
  (`bigint does not fit in uint64`). `OverflowError` ⊂ `ArithmeticError`, matching
  CPython's `int` → fixed-width-via-`ctypes`/`to_bytes` overflow behaviour.
- **Narrowing within range still wraps.** Once a `bigint` is confirmed to be in
  `[0, 2^64)`, narrowing to a smaller unsigned width truncates modulo `2^width`
  (`uint8(bigint("300")) == 44`), exactly as `uint8(uint64(300))` does (#552).
- **Fixed-width ↔ fixed-width is unchanged:** a same-width signed↔unsigned cast
  such as `uint64(int64(-1))` is a pure bit reinterpret (`18446744073709551615`),
  because there is no "true value" to range-check — only a `bigint` carries one.

### `strview` / `bytesview` and `memoryview` (#2668, #2670)

A `bytesview` is the read-only byte window that a Python `memoryview` over
`bytes` gives you, and a `strview` is the same window over a `str` (Python has
no text view). Both read like the type they window: `v[i]` is a `char` for a
`strview` (like `"abc"[0]`, but a `char`, see the `char` row above) and an
`int` byte for a `bytesview` (like `memoryview(b"abc")[0] == 97`); iteration,
`len`, `in` and `str(v)` / `bytes(v)` likewise. **Divergence:** a stepped slice
`v[::2]` is an owned `str` / `bytes` copy, where `memoryview(b)[::2]` is a
strided `memoryview`; Zap views have no stride
(decisions/lang/2668-view-index-slice-iter.md). **Divergence:** `in` on a
`bytesview` follows `bytes`, not `memoryview`: an integer probe outside 0..=255
(`256 in v`) raises `ValueError`, where `256 in memoryview(b)` is `False`; and
any bytes-like probe is a subsequence search, where
`bytearray(b"a") in memoryview(b)` is `False`
(decisions/lang/2667-array-in-tuple-constants.md, #2679, #2700).

### `x in a` on a numeric array (#2667, compared against NumPy)

`x in a` is NumPy's `(a == x).any()` over every element of every axis, for a
real scalar probe (an integer, a float or a `bool`): `2 in a`, `2.0 in a`,
`True in a`; NaN is never found. **Divergence:** an array probe (`b in a`) is a
compile error (ZAP4021); NumPy broadcasts it. Write `any(a == b)` instead. A
`complex` or non-numeric probe is also ZAP4021
(decisions/lang/2667-array-in-tuple-constants.md).

### Fixed-tuple index and slice constants (#2672, #2699, D-0049)

A fixed tuple is heterogeneous, so `t[k]` and `t[lo:hi:step]` need a position
known at compile time. It may be any integer constant that folds: literals
(`t[-1]` counts from the end), `True` / `False`, `+ - * // % **` over constants
and `len(t)` of a fixed tuple. **Divergence:** a runtime value
(`t[i]`, `t[i:]`) is a compile error (ZAP4051); in CPython it is an ordinary
index. Use a variadic `tuple[T, ...]` or a `list` for a runtime position.
`True + True` is not a constant in Zap because Zap has no `bool` arithmetic
(decisions/lang/2667-array-in-tuple-constants.md).

### `str.translate` key form (#1034, D-0214; #1637)

Zap's `str.translate(table)` takes a `dict[str, str]` keyed by **1-character
strings** — `"café".translate({"é": "e"})` → `"cafe"`, an empty value deletes,
an absent key passes through. CPython's `str.translate` takes a dict keyed by
**codepoint ordinals** (typically built with `str.maketrans`), so the Zap form
needs no `maketrans` step. The matching is per **codepoint** in both (#1637), and
multibyte character keys work; only the key *type* differs (string vs ordinal).
The rest of the codepoint-oriented `str` methods — `find`/`index`,
`rfind`/`rindex`, `count`, `expandtabs`, char-set `strip`/`lstrip`/`rstrip` — are
behaviorally faithful to CPython over the shared subset (epic #1638).

### `str.encode`, `bytes(str, encoding)` and `str(bytes, encoding)` (#2519, #2523)

`s.encode(encoding="utf-8", errors="strict")` returns `bytes`, and
`bytes(source, encoding, errors="strict")` / `bytearray(...)` encode a `str`,
with CPython's keywords. Before #2519 `str.encode()` returned a `list[int]`
of the UTF-8 byte values and took no arguments; code that indexed it still
works, because indexing `bytes` gives an integer. See the
[encoding decision](../decisions/lang/2519-str-encode-bytes.md). Differences:

- **Three codecs.** `utf-8`, `ascii` and `latin-1`, with CPython's alias
  names and normalization (`UTF8`, `utf_8`, `us-ascii`, `iso8859-1`, `l1`,
  ...). Any other name, including `utf-16` and `utf-32`, raises
  `LookupError("unknown encoding: ...")`.
- **Handlers.** `strict`, `replace`, `ignore`, `xmlcharrefreplace` and
  `backslashreplace` behave as in CPython. `surrogateescape` and
  `surrogatepass` behave like `strict`, since a Zap `str` holds no
  surrogates. Other names raise `LookupError` when a character needs the
  handler, as in CPython. Custom handlers (`codecs.register_error`) are not
  supported.
- **`UnicodeEncodeError` is a direct `ValueError`** (CPython inserts
  `UnicodeError`), and carries only its message, which matches CPython's
  (`'ascii' codec can't encode character '\xe9' in position 1: ordinal not
  in range(128)`). It has no `encoding` / `object` / `start` / `end` /
  `reason` attributes.
- **`bytes(s)` without an encoding** is still UTF-8 (a Zap extension; CPython
  raises `TypeError`). Spell `s.encode()` for portable code.
- **Decoding** is `str(b, encoding, errors="strict")`; `bytes.decode` is not
  provided. It uses the same codec names, raises `LookupError` for an unknown
  encoding or handler and `UnicodeDecodeError` (a `ValueError`) with CPython's
  message for a strict failure, and supports `replace`, `ignore` and
  `backslashreplace`. `surrogateescape` / `surrogatepass` act as `strict`
  (CPython would produce lone surrogates); `xmlcharrefreplace` raises
  CPython's `TypeError`. See the
  [decode decision](../decisions/lang/2523-str-decode-cpython-errors.md).

### `base64` module (#1923)

`base64.decode` and `base64.urlsafe_decode` accept a final group of two or
three digits without padding. Explicit padding must be complete and terminal.
A lone final digit, a short padding suffix or further data after padding raises
`ValueError`. Zap uses these short names for in-memory codecs. Python uses
`encode(input, output)` and `decode(input, output)` for its legacy file-object
API, which Zap does not provide.

The Python-named functions target Python 3.13, so partial final groups of
`urlsafe_b64decode` require padding. Zap's `urlsafe_decode` accepts completely
unpadded input. The newer Python 3.15 Base64 `padded=` and `wrapcol=` options
are outside this API. `altchars` is bytes in Zap, including on decode.

Zap names the Z85 data parameter `b` to match its Ascii85 and Base85
functions. Python names the Z85 parameter `s`. Zap rejects one-character final
groups in all three Base85 decoders, as Python 3.15 does. Zap retains the
Python 3.13 option set for Base32 and the Base85 family. The additional Python 3.15 options for padding, canonical
encodings, wrapping and ignored characters are deferred.

### `crypto.b64url_encode` / `crypto.b64url_decode` (#771, D-0133)

Zap's URL-safe base64 helpers follow the **JOSE/JWT convention** (unpadded),
which differs from Python's `base64.urlsafe_b64encode` / `urlsafe_b64decode`:

- **Encode emits no `=` padding.** Python's `base64.urlsafe_b64encode` always
  pads; the unpadded form in Python comes from `secrets.token_urlsafe` or a
  manual `.rstrip(b"=")`.
- **Decode accepts input with *or* without padding.** In Python 3.13,
  `base64.urlsafe_b64decode` requires complete padding for a partial group. `crypto.b64url_decode` also accepts a completely unpadded group.

This matches `crypto.token_urlsafe` (and Python's `secrets.token_urlsafe`), which
is likewise unpadded. Use `base64.urlsafe_b64encode` for padded URL-safe
bytes and `base64.urlsafe_b64decode` for the Python 3.13 decoding policy.

`hex.encode` and its alias `crypto.hex` return lowercase `str`, as Python's
`bytes.hex()` does. They accept UTF-8 text as well as binary buffers and
support Python-style `sep` and `bytes_per_sep` grouping. Unlike CPython — where
`sep`/`bytes_per_sep` are positional-only — Zap also binds them by keyword, so
`bytes_per_sep` is only meaningful alongside `sep`: supplying `bytes_per_sep`
without a `sep` is a compile error rather than silently ungrouped output. A
non-ASCII or non-length-1 separator raises a catchable `ValueError`, so
`crypto.hex` (unlike the no-separator `#771` form) can raise once a separator is
passed.
`hex.decode` and `crypto.unhex` require contiguous pairs of hex digits, as
`binascii.unhexlify` does. Malformed input currently raises `Exception` in
Zap (#1926). `.hex()` works on `bytes`, `bytearray`, and `bytesview` (the
read-only byte window corresponding to a Python `memoryview`).
`bytes.fromhex(s)` and `bytearray.fromhex(s)` follow Python 3.13's positional
`str` API. They skip ASCII whitespace at byte boundaries and raise
`ValueError` on malformed hex.

`crypto.token_hex` and `crypto.token_urlsafe` match
`secrets.token_hex` and `secrets.token_urlsafe`, including a negative count:
`crypto.random_bytes`, `crypto.token_hex` and `crypto.token_urlsafe` all raise a
catchable `ValueError` for a negative byte count (#1945), as Python's
`secrets.token_bytes` / `token_hex` / `token_urlsafe` do; `0` returns an empty
value. (A per-call size is still required — the Python default of 32 bytes when
the count is omitted is tracked separately in #1948.)

### `signal` (#2083)

Python turns an otherwise unhandled Ctrl-C into `KeyboardInterrupt`. Zap
keeps the inherited OS disposition, which usually terminates the process
without unwinding. Use `scope(cancel_on=[Signal.SIGINT])` for application-owned
cooperative cleanup.

Python's `SIG_DFL` selects the operating system's default action. In Zap,
`SIG_DFL` clears the explicit disposition. With diagnostics enabled and no
active subscription, `SIGQUIT` dumps the runtime state, `SIGUSR1` runs garbage
collection and prints statistics, and `SIGUSR2` toggles CPU profiling.
`getsignal` returns `SIG_DFL` whenever there is no explicit disposition,
including while those built-in handlers are active.
[Signal parity decision](../decisions/stdlib/2083-signal-parity.md).

### `random` (#1814)

Zap uses xoshiro256** for the module and `Random()`. Its snapshots are
opaque in-process values and `seed` accepts the legacy Zap `n=` alias
alongside `a=`. `randint` and `randrange` return signed `int64` and
`getrandbits` returns `bigint`. Sampling requires a single static element type.
`gauss` uses the same Box–Muller sampler as `normalvariate` and draws a fresh
variate on every call. `SystemRandom` uses the OS CSPRNG and raises `RuntimeError` for state operations.
[Random parity decision](../decisions/stdlib/1814-random-parity.md).

### `decimal.Decimal` (#981, #1849)

Decimal values are immutable. Finite values use an exact bigint coefficient.
Signed, unsigned and arbitrary-precision integers mix exactly with Decimal.
The constructor takes zero or one argument and accepts Decimal and integer
values, plus text with surrounding whitespace and ignored underscores.

- **Explicit rounding.** `+ - *` are exact, including coefficients longer than
  the default division precision. Zap uses per-operation parameters; Python
  applies the active arithmetic context. Zap exposes no context managers,
  mutable trap configuration, or status flags (#1864). Division takes `prec` and
  `rounding` per call. `quantize(exp=…, rounding=…)` and integral methods take a
  rounding tag. The eight `decimal.ROUND_*` constants contain their existing string tags. `round` uses
  half-even. `to_integral_exact` uses the same rounding as
  `to_integral_value` because Zap has no context flags or traps.
- **Special values.** Decimal recognizes NaN, signaling NaN, infinities, and
  signed zero. The sign of a zero and its exponent are available through
  formatting and `as_tuple()`. Invalid operations raise `ValueError` and
  division-by-zero signals raise `ZeroDivisionError`. Nonfinite `as_tuple()`
  raises `ValueError` because its exponent slot is statically `int64`.
  JSON serialization rejects nonfinite Decimal numbers. Like CPython, Zap
  hashes quiet NaNs by object identity. Zap uses its stable `id()` registry,
  so the numeric hash is implementation-specific.
- **Resource limits.** Decimal text accepts stored exponents from −1,000,000,000
  through 1,000,000,000. Rounded operations can return subnormals and signed
  zeros with exponents as low as −1,000,000,000 minus `prec - 1`. Underflow
  follows the call's rounding mode, and overflow raises `OverflowError`.
  Alignment that materializes a power of ten is limited to
  10,000 decimal places and division precision to 1 through 10,000. Out-of-range
  inputs raise `ValueError`. Fractional powers round to 28 digits within the
  bounds in the decision. Comparisons work across distant exponents without
  expanding them.
- **Numeric grouping.** A comma in `format()` or an f-string groups Decimal
  digits only. Integer and binary-float formatting reject grouping, and the
  format grammar rejects an underscore grouping flag. Decimal width, precision,
  and exponent-driven fixed-point padding are limited to 10,000 places. An
  explicit fractional precision allows small values to round to a short result.
- **Conversions.** `Decimal.from_float(f)` and `decimal.from_float(f)` convert
  binary float through its shortest round-trip string. Integer arguments to
  either spelling stay exact. Passing a float to the main constructor is a
  compile error. `int(d)` and one-argument `round(d)` return `bigint`.
  `d.to_int()` returns `int64` and raises `OverflowError` on overflow.
- **Static input types.** Decimal text accepts ASCII digits. Python's tuple and
  bool constructor inputs are deferred. Mixed Decimal and binary-float
  comparisons, including equality and inequality, are compile errors in either
  operand order. `as_tuple`
  returns a plain `(int64, tuple[int64], int64)` carrying sign, digits and
  exponent. Zap uses ordinary constructor call syntax.

See the [Decimal decision](../decisions/stdlib/1849-decimal-parity.md).

### `fractions.Fraction` (#982)

Zap normalizes every Fraction to a reduced ratio with a positive denominator.
The [Fraction compatibility decision](../decisions/stdlib/1838-fractions-parity.md)
records exact arithmetic, ordering, rounding, and the typed exception behavior.

- Zap compares and performs binary rational arithmetic with Fraction operands.
  Convert other operands explicitly. In particular, `f == 1` is a compile
  error, and `f == None` follows the reference null check.
- A direct float argument to `Fraction` is a compile error. Use
  `fractions.from_float(f=…)` to convert the exact binary value or a string to
  construct the intended decimal ratio. `fractions.from_decimal(dec=…)`
  converts a finite Decimal exactly. Both conversions have type-qualified
  spellings as well.
- Fraction text uses ASCII digits. CPython also accepts Unicode decimal
  digits. Zap accepts Unicode boundary whitespace, whitespace around the
  ratio slash and single underscores between digits. The written exponent and
  effective decimal scale are bounded to `[-10000, 10000]`. The sign on a text
  ratio belongs to the numerator.
- `numerator()`, `denominator()`, `real()` and `imag()` are methods.
  Integer conversions, floors, ceilings, and rounded integral values return
  `bigint`. Construct through `fractions.Fraction(…)`. There is no rational
  literal syntax. An empty typed `sum(list[Fraction])` returns Fraction zero.
- Powers take integral exponents compatible with `bigint`. For other
  exponents, convert explicitly to float. Explicit rounding places are bounded
  to `[-10000, 10000]`.
- The empty format spec gives rational text. Fixed-point `f` / `F` and
  percentage `%` support exact rounding, comma grouping, sign and padding
  with at most 10,000 fractional places. CPython also provides scientific and
  general presentation, underscore grouping, alternate form, and alignment
  options for the default rational presentation.
- A zero denominator or divisor raises `ZeroDivisionError`, catchable as
  `ArithmeticError`. Migrate any existing `ValueError` handler that relied on
  catching a zero denominator or divisor. Malformed literals raise `ValueError`.

### Encoding native JSON values (#1810)

`json.dumps` and `json.dump` accept common statically typed Zap values,
including tuples and records with `@derive(Json)`. Dictionaries require
string keys. Unsupported types fail at compile time. The reflection and
callable options from Python's dynamic codec have no public counterpart.
See the [native encoding decision](../decisions/stdlib/1810-json-native-values.md).

### JSON values (#1812)

Decoded values have a fixed `JsonValue` type. Accessors return the
requested Zap type or raise `TypeError`. Object keys and string
characters iterate as `JsonValue.Str`. `str(value)` produces compact
JSON with sorted keys. Membership in an object is `False` for a needle
that is not a string, as `1 in {"a": 1}` is in Python. An index may be
`str` or any integer type whose values fit `int64`; convert a `uint64`,
`usize` or `bigint` index with `int64(...)`. See the [DOM operations decision](../decisions/stdlib/1812-json-dom-operations.md).

### JSON streams and input encoding (#1813)

`json.load(fp, *, parse_float="float")` reads from the current position to
EOF. `json.dump(obj, fp, ...)` writes to a text stream and leaves its
lifetime to the caller. Zap exposes prefix decoding as
`json.raw_decode(s, idx=0, *, parse_float="float")`, returning the DOM and
exclusive character offset without consuming trailing whitespace. A Zap
string has no character index, so finding `idx` scans the bytes before
it (eight at a time); the rest of each call touches only the decoded
document.

`json.load` also reads `io.StringIO` and `io.BytesIO`, and `json.dump`
writes to `io.StringIO`, at the buffer's current position, as in Python.
`json.dump` to an `io.BytesIO` is a compile-time error (ZAP4024) where
Python raises `TypeError`; write `json.dumps(obj).encode()` to it instead.
A dump encodes the whole document before writing, so a value that cannot
be encoded leaves the stream unchanged; Python may have written a prefix.
See the [in-memory stream decision](../decisions/stdlib/2509-json-in-memory-streams.md).

String input rejects an initial BOM. Bytes and bytearray input accept an
optional UTF-8 BOM. UTF-16 and UTF-32 data require explicit conversion
before passing it to JSON. See the
[stream and input decision](../decisions/stdlib/1813-json-streams.md).

### JSON formatting (#1808)

Zap defaults to compact UTF-8. Set `ensure_ascii=True` for ASCII output and
use `separators=(", ", ": ")` to match Python's default spacing. Absent
`sort_keys=True`, a `JsonValue` object follows the DOM dictionary, whose
order is unspecified. A native value keeps its own order, as in Python: a
`@derive(Json)` record writes fields in declaration order and a dictionary
literal passed directly writes keys in source order. See the
[formatting decision](../decisions/stdlib/1808-json-formatting.md).

### JSON serialization limits (#1802)

- **Non-finite numbers raise.** `json.dumps` raises `ValueError` for NaN and
  either infinity, which is Python's `allow_nan=False` behavior. Python's
  default writes the non-JSON tokens `NaN` and `Infinity`; Zap's decoder
  rejects them (#630), so its encoder does not write them. There is no
  `allow_nan` keyword.
- **Nesting is limited to 128 containers** on both sides. Encoding a deeper
  value raises `ValueError`; Python recurses until `RecursionError`.
- **Cycles raise `ValueError`** for the DOM (`circular reference`, as with
  Python's `check_circular=True`) and for a `@derive(Json)` record graph that
  refers to itself, which ends at the nesting limit.
- **`str(value)` never raises** for a `JsonValue`: it writes `NaN`,
  `Infinity` and `-Infinity`, and a container met again inside itself as
  `[...]` or `{...}`, like Python's repr of a recursive list.

### JSON decoding errors (#1804)

`json.loads` and `json.scan` raise `json.JSONDecodeError`, a subclass of
`ValueError`. Its `msg`, `doc`, `pos`, `lineno`, and `colno` report the
reason, document, zero-based character offset, one-based line, and
one-based column. Messages and positions match CPython 3.13, including
`Illegal trailing comma before end of array` and `Unexpected UTF-8 BOM
(decode using utf-8-sig)` for a `str` that starts with a BOM. Differences:

- Byte input that is not UTF-8 raises `UnicodeDecodeError` with CPython's
  message, as in Python. Encoded surrogates (`ED A0 80`) are invalid UTF-8
  in Zap; CPython decodes them with `surrogatepass`.
- Unpaired surrogate escapes (`"\ud800"`) raise
  `Invalid Unicode surrogate`, because a Zap `str` holds only Unicode scalar
  values. CPython decodes them to a lone surrogate.
- Nesting beyond 128 containers raises `JSON nesting exceeds 128`.

### `json` numbers (#1806, #1797)

The default float parser converts the full mantissa and exponent, including
number tokens longer than 79 bytes. The same conversion applies to the
scanner, typed decode, and YAML's shared tokenizer.

Zap's `json` DOM carries exact numbers, matching CPython's *observable* results
while adapting the hook shape to Zap's typed, fixed-variant DOM
(decisions/lang/1806-json-exact-numbers.md):

- **Integers are arbitrary-precision, always** — `JsonValue.Int` carries a
  `bigint`, so an integer literal of any magnitude round-trips exactly (like
  CPython's `int`). There is **one** integer variant, not an `Int`/`BigInt`
  magnitude split, so a consumer can never silently miss a large value. A `match`
  on `JsonValue.Int(i)` binds `i` as a `bigint` (narrow with `int64(i)` where an
  `int64` is wanted).
- **`parse_float` is a string tag, not a callable.** CPython passes a callable
  (`json.loads(s, parse_float=Decimal)`); Zap's DOM is a fixed enum, so the hook
  selects the carrier *variant* by tag: `json.loads(s, parse_float="decimal")`
  reads each fraction into an exact `JsonValue.Decimal(Decimal)`, and the default
  `"float"` keeps a `float64` (`JsonValue.Float`). An unknown tag raises a
  catchable `ValueError`.
- **No `parse_int`.** Integers are already exact under every call, so the hook
  has no job; it is intentionally absent.
- **No `parse_constant`; `NaN` / `Infinity` are rejected.** CPython accepts these
  non-RFC-8259 tokens by default (and lets `parse_constant` intercept them); Zap
  is strict and raises a catchable error on any of them.
- **A `Decimal` can be serialized by `dumps`.** CPython's `json.dumps` raises
  `TypeError` on a `Decimal`; a Zap `JsonValue.Decimal` serializes as its
  canonical decimal text (a valid JSON number, trailing zeros preserved).
- **Typed `@derive(Json)` decode into a fixed-width field** narrows the `bigint`:
  an `int64` field raises a catchable `ValueError` on a value beyond `int64` range
  (CPython would keep the arbitrary-precision `int`). A `uint64` field whose value
  exceeds `int64` range does not yet round-trip on decode (a `bigint`↔unsigned
  limitation tracked separately as #2283); the DOM `loads`→`dumps` round-trip of such a
  value is exact.

### `yaml` and PyYAML (#2119)

Zap resolves YAML 1.2 core scalars. `yes`, `on`, dates and base-60 values
stay strings, `010` is decimal ten, and `0o10` is octal eight. Mapping
keys are strings. Tags, anchors, aliases, merge keys, and collection keys
raise positioned `yaml.YAMLError` under the 128-container policy.

Both spellings of each safe loader and dumper share the same behavior.
`load_all` gives an eager list, `dump_all` takes a list of DOM values, and
stream output uses UTF-8 for bytes. Formatting is deterministic by default.
Zap uses double-quoted strings and keys and its own block indentation and
wrapping. See the [YAML parity decision](../decisions/stdlib/2119-yaml-parity.md)
for the supported options, stream types and error fields.

### Collections (#1753)

- Use `value struct` or a fixed tuple for the role of `namedtuple`.
- Counter and defaultdict key order is unspecified, as is the order among
  equal counts in `Counter.most_common`. OrderedDict preserves key order.
  ChainMap traverses layers from last to first and uses each layer's dictionary
  order. Mapping and deque iteration use snapshots.
- Counter's constructor accepts an iterable of keys. A mapping argument
  (a dict, Counter, OrderedDict, defaultdict or ChainMap) is a compile error
  rather than a tally of its keys; use `copy()`, or `update(mapping)` on an
  empty Counter. `update` and `subtract` combine a mapping's values as counts,
  and with no argument they do nothing. Iterating a Zap string yields `char`,
  so `Counter("aba")` has `char` keys. `add(key, n)` and `subtract(key, n)`
  also support single-key adjustments; `subtract(x)` with an `x` of the key
  type is that single-key form. The optional default in `Counter.get` is zero.
  `most_common(None)` and `most_common()` both return every entry.
- The defaultdict factory has type `fn() -> V`. A missing-key subscript calls
  it. `get` and membership stay read-only. Its representation uses
  `<factory>` for the callable.
- The one-argument `get(key)` on defaultdict, OrderedDict and ChainMap
  returns `Optional[V]`. As with `dict.get`, the arguments of `get` are
  positional-only, as are `defaultdict(factory, mapping)` and
  `OrderedDict(pairs)`. Deque's `maxlen` attribute is `Optional[int64]`.
  `reversed` produces a list.
- Equality compares two mappings of the same kind: OrderedDicts compare in
  order, defaultdicts and ChainMaps compare their entries. A mapping does not
  compare equal to a plain `dict`; compare `dict(mapping)` instead. Values
  need `==` only when the mappings are compared.
- `q += iterable` and `q *= n` change a deque in place, so aliases see the
  result; `q + other` and `q * n` build new deques.
- A struct's `<`, `<=`, `>` and `>=` use `__lt__`, `__le__`, `__gt__` and
  `__ge__` when defined, reflecting onto the right operand's mirror method
  (`a > b` calls `b.__lt__(a)`) as Python does, before `__cmp__`.
- The tally type lives in `collections.Counter`. The lock-free integer
  counter lives in `concurrent.Counter`.

### `set` methods (#2480)

- `set` has Python's mutation and set-algebra methods (`remove`, `discard`,
  `pop`, `clear`, `copy`, `union`, `intersection`, `difference`,
  `symmetric_difference`, their `_update` forms, `update`, `issubset`,
  `issuperset`, `isdisjoint`) with any iterable as an operand. Their arguments
  are positional-only, as in CPython.
- `remove(x)` raises `KeyError` with `repr(x)` as the message for an int, float
  or str member; a struct member's message is `<key>`, as for a missing `dict`
  key. `pop()` on an empty set raises `KeyError('pop from an empty set')`.
- Which member `pop()` returns is unspecified, as is set iteration order (#1066).
- The operators `a | b`, `a & b`, `a - b`, `a ^ b` and their augmented
  assignments `|=` `&=` `-=` `^=` work as in Python (#2487,
  decisions/lang/2487-set-operators.md): both operands must be sets of the
  same element type (a list operand is a compile error, ZAP4014, where Python
  raises `TypeError`), and the in-place forms mutate the left set. The
  comparisons `<=`, `<`, `>=`, `>` and `==` work.
- A set display may mix `None` and values where `set[Optional[T]]` is
  expected (`{None, 1}`, #2486), as with a list display; a bare value probe
  (`1 in s`) finds the `Some(1)` member.
- `sorted(iterable)` and `sum(iterable)` take any iterable, as in Python
  (#2485), and so do `min` / `max` / `any` / `all` / `enumerate` / `zip` /
  `map` / `filter` / `str.join` (#2492,
  decisions/lang/2492-builtins-take-any-iterable.md). `any` / `all` use each
  element's truthiness and `filter(None, xs)` keeps the truthy elements.
  `map` / `filter` / `enumerate` / `zip` return a **list** (of tuples for
  `enumerate` / `zip`), not a lazy iterator: `len(zip(a, b))` works, and a
  consumer that relies on laziness (an infinite generator) does not.
- `key=` on `sorted` / `list.sort` / `min` / `max` takes a `lambda`, a `def`,
  `None`, a `str` method (`str.lower`) or one of the one-argument builtins
  `len`, `abs`, `str`, `int`, `float`, `ord` (#2491,
  decisions/lang/2491-key-functions.md); other builtins are not function
  values, so wrap them in a `lambda`. Sorting elements with no ordering (a
  struct without `__cmp__`, a list, an `Optional`) is a compile error
  (ZAP4024, #2490) where Python raises `TypeError` at run time.
- **Collections are invariant once built** (#2493,
  decisions/lang/2493-collection-element-invariance.md), as a Python type
  checker treats `list`: an existing `list[int64]` is not a
  `list[Optional[int64]]`, a `list[float64]`, or a `list[Shape]` (ZAP4001).
  Displays, comprehensions and `[*a]` build a new collection and convert each
  element, so `[x for x in a]` is the spelling. Wider integer elements
  (`list[int32]` as `list[int64]`) and exception subclasses stay accepted.
- `dict` supports the PEP 584 merge operators (#2494,
  decisions/lang/2494-dict-merge-operators.md): `a | b` needs two dicts with
  the same key and value types (ZAP4014 otherwise, where Python accepts any
  mapping), and `a |= b` takes a dict or an iterable of `(key, value)` pairs.
- `dict` has `update`, `pop`, `popitem`, `setdefault` and `clear` (#2505,
  decisions/lang/2505-dict-mutation-methods.md). `popitem()` removes **some**
  entry, not the most recently inserted one: a Zap dict keeps no insertion
  order (#1066). `update(key=value)` needs a `str`-keyed dict, and
  `setdefault(key)` with no default needs an `Optional` value type (it
  inserts `None`); both are compile errors otherwise, where Python accepts
  them at run time. `dict.fromkeys` does not exist.
- An unhashable `dict` key or `set` / `oset` element — a `list`, `dict`,
  `set` or other mutable collection, or a struct without `__hash__` and
  `__eq__` — is a compile error (ZAP4024, #2516) where Python raises
  `TypeError: unhashable type` at run time. A plain struct is not hashed by
  identity as a Python object is; add `@derive(Hash, Eq)`.
- `heap[T]` needs an orderable element, as `sorted()` does (#2517): a heap of
  lists is a compile error, where `heapq` orders lists. A heap of functions
  is a compile error too (#2600), where `heapq` raises `TypeError` when it
  first compares two of them.
- A function value is not hashable yet: it is not a `set` / `oset` element
  or a `dict` key, bare or inside a tuple / `Optional` / struct key (#2600,
  #2612, #2635), where Python hashes functions by identity. Comparing
  function values with `==` / `in` / `list.count` is not supported yet
  (#2619).
- An unsigned integer (`uint8` ... `uint64`, `usize`) is not yet a collection
  element (#2518, ZAP4024): use `int64`, an unsigned field of a struct or
  tuple element, or `array[uint8]` for dense byte data.
- `oset[T]` (an insertion-ordered set, like `dict.fromkeys`) takes any
  hashable element, including structs, tuples, `Optional`s and floats (#2506),
  but not an interface element (`oset[Hashable]`, #2613): use
  `set[Hashable]`.
- A `dict.get` / `setdefault` / `pop` default must convert to the value type
  (decisions/lang/2600-collection-element-kinds.md): a callable default is
  checked by signature and `None` needs an `Optional` value type, where
  Python returns any default unchecked.
- A dict display may mix `None` and bare keys where `dict[Optional[K], V]` is
  expected (`{None: 1, 2: 3}`, #2496), and a bare key probes it (`2 in d`,
  `d[2]`, `d.get(2)`, `del d[2]`).

### `net` UDP sockets (#991, decisions/stdlib/991-udp-sockets.md)

- **Datagram payloads are `str`, not `bytes`.** CPython's `sendto` takes `bytes`
  and `recvfrom` returns `bytes`. Zap's `net.sendto` takes a `str` and
  `net.recvfrom` returns the payload as `str`, exactly as the existing
  `net.send` / `net.recv` already do — UDP stays consistent with the module it
  joins. (A `str`'s bytes are its UTF-8 encoding, so arbitrary binary content
  still round-trips byte-for-byte.)
- **The address family is chosen by the constructor, not an `AF_*` constant.**
  CPython writes `socket.socket(socket.AF_INET, socket.SOCK_DGRAM)` /
  `AF_INET6`. Zap exposes no `AF_*` constants: `net.udp_socket()` is the IPv4
  socket and `net.udp_socket6()` the IPv6 one. A bind/send/connect whose target
  address family does not match the socket's raises, rather than silently
  cross-wiring.
- **`recvfrom` returns a flat `(data, host, port)` triple.** CPython returns
  `(bytes, address)` where `address` is itself a `(host, port)` (and a 4-tuple
  for IPv6). Zap flattens it to `(str, str, int64)`; `host` is the numeric IP
  string.
- **The socket is the first argument.** Zap `net` functions are module functions,
  not methods on a socket object, so e.g. `net.sendto(sock, data, host, port)` /
  `net.recvfrom(sock, n)` take the socket explicitly (as every other `net`
  function does).

### `net` DNS resolution (#992, decisions/stdlib/992-dns-resolution.md)

- **Resolution returns plain `list[str]`.** CPython's `socket.getaddrinfo`
  returns a list of `(family, type, proto, canonname, sockaddr)` 5-tuples and
  `gethostbyaddr` returns a `(hostname, aliaslist, addrlist)` triple. Zap's
  `net.lookup_host` / `lookup_ipv4` / `lookup_ipv6` return a list of numeric IP
  strings, and `net.lookup_addr` a list of hostname strings — the shape Go's
  `net.LookupHost` / `LookupAddr` use. The strings feed `net.connect(ip, port)`
  directly.
- **Address family is selected by the function, not an `AF_*` constant.** CPython
  passes `socket.AF_INET` / `AF_INET6` to `getaddrinfo`; Zap exposes no such
  constants, so `lookup_host` (both), `lookup_ipv4`, and `lookup_ipv6` are
  distinct functions.
- **A missing reverse record is an empty list, not an exception.** CPython's
  `gethostbyaddr` raises `socket.herror` when an address has no PTR record;
  `net.lookup_addr` returns `[]`. A non-numeric `ip` argument raises `ValueError`.
- **Service-name resolution is a separate helper, not a `getaddrinfo` port form.**
  CPython accepts `getaddrinfo(host, "http")`; Zap's `net.getaddrinfo` takes an
  integer port, and service names resolve through the dedicated
  `net.getservbyname` / `net.getservbyport` helpers (#1995, below) — #992's
  original deferral of service-name resolution is superseded there.

### `net` resolver & host helpers (#1995, decisions/stdlib/1995-net-resolver-host-helpers.md)

- **`net.getaddrinfo(host, port)` returns `list[(family, host, port)]` 3-tuples,
  not CPython's `(family, type, proto, canonname, sockaddr)` 5-tuples.** `type` /
  `proto` are the `AF_*` / `SOCK_*` / `IPPROTO_*` constants Zap does not expose,
  and `canonname` is served by `net.getfqdn`. `family` is the string `"ipv4"` /
  `"ipv6"` (the no-`AF_*` style), `port` is an `int64`, and the list is **ordered**
  (dict/set order is unspecified in Zap, so the resolution order is kept in a
  `list`, not a set). The tuples feed `net.connect(host, port)` directly.
- **`getservbyname` / `getservbyport` are protocol-agnostic.** CPython's
  `getservbyname(name, proto=None)` takes an optional protocol; Zap's
  `net.getservbyname(name)` / `net.getservbyport(port)` check both TCP and UDP
  entries. An unknown service raises `OSError`; the `proto` argument is deferred.
- **IPv6 scope ids are preserved.** CPython keeps the `%zone` suffix of a
  link-local address; earlier Zap `lookup_host` / `lookup_ipv6` / `recvfrom` /
  `getpeername` dropped it. They now format through `getnameinfo`, so a scoped
  address comes back as `fe80::1%en0` and can be fed straight back into
  `net.connect` / `net.sendto`.

### `net` timeouts (#1984, decisions/stdlib/1984-net-timeouts.md)

- **`net.set_timeout(sock, 0)` means "no timeout" (park forever), NOT Python's
  `settimeout(0)` = non-blocking.** CPython's `settimeout(0.0)` / `setblocking
  (False)` puts the socket in non-blocking mode (calls raise `BlockingIOError`
  immediately). Zap calls park only the calling coroutine — the worker thread is
  never blocked — so a busy non-blocking mode is unnecessary; `0` clears the
  timeout and a positive value bounds `accept` / `send` / `recv`. A negative
  timeout is a `ValueError`.
- **No non-blocking "try receive".** Following from the above, there is no
  `recv`-that-returns-immediately form; use a small `set_timeout` and catch
  `TimeoutError` if a bounded wait is wanted. (Tracked for reconsideration as a
  linked sub-issue of #2000 if a real need appears.)

### `net` IP presentation ↔ wire conversion (#1261, decisions/stdlib/1261-ip-presentation-wire.md)

- **Address family is a portable string, not an `AF_*` integer.** CPython's
  `socket.inet_pton(family, s)` / `inet_ntop(family, packed)` take the
  platform-specific integer constants `socket.AF_INET` / `AF_INET6` (`AF_INET6`
  is `10` on Linux, `30` on macOS, `23` on Windows). Zap exposes no `AF_*`
  constants, so `net.inet_pton(family, text)` / `net.inet_ntop(family, packed)`
  take the string `"ipv4"` or `"ipv6"` (exactly those two spellings;
  case-sensitive), matching the explicit-family style of `net.lookup_ipv4` /
  `lookup_ipv6` and `net.udp_socket6`.
- **One typed error: `ValueError`.** CPython raises `OSError` for malformed
  address text and `ValueError` for a bad family. Zap raises a catchable
  `ValueError` for every rejection — unknown family, malformed text, a family /
  text mismatch (IPv6 text with `"ipv4"` and vice-versa), and an `inet_ntop`
  `packed` whose width is not 4 (`"ipv4"`) or 16 (`"ipv6"`).
- **Canonical RFC 5952 IPv6 output, with a narrow IPv4-mapped rule.** `inet_ntop`
  always emits the canonical form — lowercase, no leading zeros, the longest
  zero run (≥ 2 groups, leftmost on a tie) compressed to `::`, a single zero
  group never shortened. Only the IPv4-mapped prefix (`::ffff:a.b.c.d`) renders
  with an embedded dotted-decimal tail; the deprecated IPv4-compatible form
  (`::a.b.c.d`) renders as pure hex groups. (CPython delegates to the platform
  `inet_ntop`, whose compression and v4-mapped behaviour varies; Zap's formatter
  is hand-written for byte-identical output across platforms.)
- **`inet_pton` returns `bytes`, `inet_ntop` takes `bytes`.** As in CPython, the
  packed form is a `bytes` value (4 octets for IPv4, 16 for IPv6) in network byte
  order; no `netaddr`/`ipaddress`-style object is involved.

### `net` Unix domain sockets (#993, decisions/stdlib/993-unix-domain-sockets.md)

- **Two-step `socket()` + `bind`/`connect` is folded into combined
  constructors.** CPython writes `socket(AF_UNIX, SOCK_STREAM); s.bind(path);
  s.listen()`. Zap's `net.listen_unix(path)` does socket+bind+listen in one call
  (and `net.connect_unix(path)` socket+connect), mirroring the TCP side; the
  socket is the first argument everywhere else, as for all `net` functions.
- **Pathname sockets only.** Linux abstract-namespace addresses (a leading-NUL
  `sun_path`, which CPython spells as a leading `\0` in the path) are rejected as
  an invalid path.
- **`recvfrom_unix` returns `(data, path)`.** CPython's AF_UNIX `recvfrom`
  returns `(bytes, address)` where `address` is the path string; Zap flattens to
  a `(str, str)` tuple, and the payload is `str` (as elsewhere in `net`), not
  `bytes`.
- **No stale-path auto-unlink.** `net.listen_unix` fails if the path already
  exists, like CPython `bind`; remove a stale socket file first.
- **POSIX-only.** CPython exposes `AF_UNIX` only where the platform has it; Zap
  likewise supports it on POSIX and raises a catchable "not supported" error on
  Windows. Peer-credential access is `net.peer_cred(sock) -> (uid, gid, pid)`
  (#1143): CPython spells this `sock.getsockopt(SOL_SOCKET, SO_PEERCRED, ...)` and
  unpacks the `struct ucred` by hand; Zap returns the flat `(int64, int64, int64)`
  tuple directly, with no `SO_*` constant. It is Linux-only for now (macOS/BSD and
  Windows raise "not supported"); a non-Unix socket raises `ValueError`.

### `net` socket options (#994, decisions/stdlib/994-socket-options.md)

- **Named options, not `setsockopt(level, optname, value)`.** CPython takes raw
  integer `level`/`optname` constants (`socket.SOL_SOCKET`, `socket.TCP_NODELAY`,
  …). Zap exposes no such constants: each option is its own named function
  (`net.set_nodelay`, `net.set_keepalive`, `net.set_reuseaddr`,
  `net.set_reuseport`, `net.set_recv_buffer`, `net.set_send_buffer`, and the
  `get_*` twins), with `bool` or `int64` values.
- **`SO_REUSEPORT` raises where the platform lacks it**, rather than failing to
  resolve a constant.
- **More options are named functions too.** Keepalive interval tuning
  (`set_keepalive_idle` / `_interval` / `_count`, #1141), multicast
  (`join_multicast` / `set_multicast_ttl` / `_loopback`, #1142), and the #1993
  additions below all follow the same named-function style.

### `net` listen / connect options (#1988, decisions/stdlib/1988-net-listen-connect-options.md)

- **Options are keyword arguments on the combined constructors, not a two-step
  `socket()` / `setsockopt` / `bind`.** CPython's `socket.create_server(address,
  backlog=, reuse_port=, dualstack_ipv6=)` and `create_connection(address,
  source_address=)` map to `net.listen(host, port, backlog=128, reuse_port=False,
  dualstack=False)` and `net.connect(host, port, timeout_ms=0, source_host="",
  source_port=0)`.
- **Source address is two scalar keywords, not a `(host, port)` tuple.** CPython's
  `source_address=("10.0.0.2", 0)` becomes `source_host="10.0.0.2",
  source_port=0`; `source_host=""` lets the OS choose the source. (The seam
  keyword-default mechanism carries only scalar defaults, and Zap has no union
  type for an optional tuple.)
- **`dualstack` requires an IPv6 socket**, matching `create_server(dualstack_ipv6
  =True)`, which demands `family=AF_INET6`; a dual-stack request that resolves
  only to IPv4 raises.

### `net` more socket options (#1993, decisions/stdlib/1993-net-socket-options.md)

- **`net.set_linger(sock, seconds)` is one signed int, not `(onoff, timeout)`.**
  CPython packs a `struct linger` via `setsockopt(SOL_SOCKET, SO_LINGER, ...)`;
  Zap uses `seconds < 0` for off (the getter returns `-1`), `>= 0` for the
  timeout, and `0` for an abortive RST close — no struct or tuple.
- **TTL is `net.set_ttl` / `get_ttl`, family-dispatched.** One pair covers IPv4
  `IP_TTL` and IPv6 `IPV6_UNICAST_HOPS`, chosen from the socket's actual family
  (so it works on a TCP socket too); the multicast TTL stays `set_multicast_ttl`.
- **The multicast interface keyword is `iface`, not `interface`.** `interface` is
  a reserved keyword in Zap. `net.join_multicast(sock, group, iface="")` and
  `net.set_multicast_if(sock, iface)` take a numeric address for IPv4 and an
  interface **name** for IPv6 (the kernel addresses v6 membership by index),
  matching CPython's differing `IP_ADD_MEMBERSHIP` / `IPV6_JOIN_GROUP` argument
  shapes. Resolving an IPv6 interface **name** to its index is POSIX-only (it uses
  `if_nametoindex`, which needs `iphlpapi` on Windows); the Windows build raises
  "not supported on this platform" for that one path, while IPv4
  interface-by-address and the default interface work everywhere.

### `net` descriptors (#1996, decisions/stdlib/1996-net-descriptors.md)

- **POSIX only.** `socketpair`, `fileno`, adopt-from-fd and the `SCM_RIGHTS`
  descriptor passing all rely on AF_UNIX / `SCM_RIGHTS`; on Windows they raise
  `OSError` ("not supported on this platform"), like the other platform-gated
  `net` options.
- **`net.socketpair()` takes no `family` / `type` / `proto`.** It always returns a
  connected `AF_UNIX` `SOCK_STREAM` `(net.Socket, net.Socket)` pair (the
  no-constants style of the rest of `net`).
- **`net.socket_from_fd(fd)` / `net.listener_from_fd(fd)` take ownership of the
  fd (no `dup`).** This matches CPython's `socket.socket(fileno=fd)`, not
  `socket.fromfd` (which dups). Two named entry points stand in for CPython's
  single `socket(fileno=, type=)` because `net` has no socket-type constants.
  `net.fileno(sock)` returns the raw fd (`-1` once closed) and never detaches it.
- **`net.send_fds(sock, data, fds)` takes one `data` buffer**, not an iterable of
  buffers, and requires at least one data byte and one fd.
  **`net.recv_fds(sock, bufsize, maxfds)` returns `(data, fds)`** — a `str` and an
  ordered `list[int]` — dropping CPython's `msg_flags` and sender address.

### `net` buffer I/O (#2395, decisions/stdlib/2395-net-buffer-io.md)

- **`net.recv_into(conn, buf, nbytes=0)` / `net.recvfrom_into(sock, buf)` fill a
  `bytearray`** (not an arbitrary writable buffer protocol) and return the byte
  count; they do not change the buffer's length, matching CPython `recv_into`.
- **`net.sendfile(conn, path)` takes a file path, not an open file object.** Zap
  has no socket-shaped file object; the whole file is streamed and the bytes-sent
  count returned. The socket send timeout applies.

### `net` connection errors (#2394, decisions/lang/2394-connection-error-hierarchy.md)

- **The CPython connection-error subtree is available and errno is carried.**
  `ConnectionError ⊂ OSError`, with `BrokenPipeError` / `ConnectionAbortedError` /
  `ConnectionRefusedError` / `ConnectionResetError` under it, and `gaierror ⊂
  OSError` for `getaddrinfo` / `getnameinfo` failures. `net` picks the subclass by
  errno and sets `e.errno` (an `Optional[int]`, read with `.is_some()` /
  `.unwrap()`), like Zap's `os` / `fs` errors. `herror` is not provided (reverse
  lookup with no record returns `[]`, as under #992). `except OSError` and
  `except Exception` still catch every connection error.

### Opaque native handles (#2483, decisions/stdlib/2483-opaque-native-handles.md)

- **An http response, request or streaming reply is an opaque handle**
  (`http.Response` / `http.Request` / `http.ResponseWriter`), read through the
  `http.status(resp)` / `http.method(req)` / … free functions rather than
  CPython's `HTTPResponse` / `BaseHTTPRequestHandler` attributes and methods. Each
  function takes exactly its kind; a `bytes` value or another kind is a compile
  error. A connection argument is a `net.Socket` or `tls.Conn`.
- **The handles inside `zlib.Compress` / `Decompress`, `GzipFile`,
  `process.Popen`, `threading.Thread` and `http.Client` are opaque** and cannot
  be read, replaced with data or built by hand. Module-private names
  (`zlib._…`, `gzip._…`, `process._…`, `http._…`, `threading._…`, `sync._…`, …)
  are not callable from user code; CPython's public `os._exit` is.

### `tls` — Python parity (epic #2031, decisions/stdlib/2013..2017,2009,2010,2012,2014,2015,2019,2020,2022,2024,2026,2406)

- **Contexts, listeners and connections are distinct opaque types** `tls.Context`
  / `tls.Listener` / `tls.Conn` (#2013), not `bytes`. Every `tls` argument is
  type-checked by kind; a handle cannot be indexed / sliced / `len()`-ed /
  printed. A `tls.Conn` still flows through the `net` timeout/deadline/address
  calls and the `http` client. Cross-transport misuse (`tls.send` on a
  `net.Socket`, or vice versa) is a **compile** error (the runtime guards from
  #1978 remain as defense-in-depth).
- **Typed errors** `tls.SSLError ⊂ OSError`, with `tls.SSLCertVerificationError`
  and `tls.SSLEOFError` under it (#2014). Unlike CPython, Zap's single-parent
  hierarchy places `SSLCertVerificationError` under `SSLError` **only** (not also
  `ValueError`), and `SSLError.library` is not exposed — `e.reason`,
  `e.verify_code`, `e.verify_message` are. A missing cert / key / CA file raises
  `FileNotFoundError`. `SSLZeroReturnError` / `SSLSyscallError` are not provided
  (clean shutdown / raw syscall failures map to an empty read / `OSError`).
- **`tls.recv` returns `str`** (consistent with `net.recv`), not `bytes` (#2017);
  `recv(c, -1)` raises `ValueError`, `recv(c, 0)` returns `""`, and a peer closing
  TCP without a TLS `close_notify` returns `""` (CPython's default
  `suppress_ragged_eofs=True`). Binary-safe line / exact-length reads use
  `tls.reader(conn)` — the same `net.Reader` as `net.reader`, consumed by
  `net.readline` / `net.read_exact` (which return `bytes`).
- **The server handshake runs lazily** (#2010): `tls.accept` returns immediately
  after the TCP accept and the handshake runs on the connection's first I/O in
  the handler (CPython `do_handshake_on_connect=False`), so one stalled peer never
  blocks `accept`. `tls.accept(listener, handshake_timeout=)` and
  `tls.connect(host, port, ctx=, timeout=)` bound the handshake / connect (ms; the
  server default is 30 s), raising `TimeoutError` on expiry. A failed or rejected
  handshake surfaces to the handler's first I/O (it is no longer silently skipped
  inside `accept`).
- **`create_default_context` / the 2-argument `connect` adopt CPython 3.13's
  strict verify flags** (`X509_STRICT` + `PARTIAL_CHAIN`) (#2015); SNI is omitted
  for IP literals (verified against IP SANs instead). A bare `tls.SSLContext()`
  keeps OpenSSL defaults.
- **Lifecycle:** `tls.Conn` / `tls.Listener` are context managers (`with`); a
  `tls.Context` is not (as in Python). Operations on a closed handle raise
  `OSError(EBADF)`. Using one `tls.Conn` concurrently from two coroutines is
  **unsupported** (undefined), as OpenSSL forbids concurrent calls on one `SSL`.
- **Context configuration is free functions, not fields, and the policy
  constants are flat module `int64` values** (#2020/#2022/#2024). Python assigns
  `ctx.minimum_version`, `ctx.verify_mode`, `ctx.check_hostname`; Zap spells these
  `tls.set_minimum_version(ctx, tls.TLS1_3)`, `tls.set_verify_mode(ctx,
  tls.CERT_REQUIRED)`, `tls.set_check_hostname(ctx, False)` (an opaque handle has
  no assignable fields). There is **no `ssl.TLSVersion` / `ssl.Purpose` enum
  class** and no nested `tls.TLSVersion.TLSv1_3`: the versions are `tls.TLS1` /
  `TLS1_1` / `TLS1_2` / `TLS1_3`, the purposes `tls.PURPOSE_SERVER_AUTH` /
  `PURPOSE_CLIENT_AUTH`, alongside `tls.CERT_*`, `tls.VERIFY_CRL_CHECK_LEAF` /
  `_CHAIN` / `VERIFY_X509_STRICT` and `tls.OP_*` — all `int64`, Zap's own stable
  values mapped to the OpenSSL constants by the runtime. `set_alpn_protocols`
  takes an **ordered `list[str]`**, never a dict (dict order is unspecified,
  #1066). `check_hostname` controls only the peer-hostname check; the chain verify
  mode is independent, but `CERT_NONE` cannot coexist with `check_hostname` on
  (Python's guard, a `ValueError`).
- **Certificate loading extras** (#2022): `load_cert_chain(ctx, certfile,
  keyfile=, password=)` never prompts — an encrypted key with a wrong/missing
  `password` raises `tls.SSLError` (CPython falls back to a terminal prompt when
  `password` is omitted). `cadata=` (on `load_verify_locations` /
  `create_default_context`) loads in-memory CA **certificates** only; load CRLs
  from a `cafile`. CRL checking is `set_verify_flags(ctx,
  tls.VERIFY_CRL_CHECK_LEAF)`. `get_ca_certs(ctx)` returns a `list[str]` of **PEM
  text** (not CPython's decoded dicts or DER bytes); `cert_store_stats(ctx)`
  returns a `dict[str, int]` of `x509` / `x509_ca` / `crl` counts.
- **Server contexts and SNI** (#2024): a server context is
  `create_default_context(tls.PURPOSE_CLIENT_AUTH)` (CPython
  `create_default_context(Purpose.CLIENT_AUTH)` / `PROTOCOL_TLS_SERVER`); its role
  is enforced — a server context passed to `tls.connect`, or a client context to
  `tls.listen`, raises. `tls.listen(host, port, ctx)` is a 3-argument overload
  (the 4-argument cert/key form stays). SNI selection is a per-name certificate
  **table** (`tls.set_sni_cert(ctx, servername, certfile, keyfile=)`), not a user
  `sni_callback`; it swaps the presented certificate only (no per-name independent
  verify policy in v1). Server ALPN with no client overlap fails the handshake.
- **Peer / connection inspection** (#2019): `tls.getpeercert(conn)` returns an
  **ordered tuple** `(subject, issuer, subject_alt_name, not_before, not_after,
  serial_number, version)`, not CPython's nested dict — `subject` / `issuer` are
  single RFC 4514 DN strings (not nested RDN tuples), `subject_alt_name` an ordered
  `list[str]` of `"DNS:name"` / `"IP:addr"`, `serial_number` an uppercase hex
  string, `version` an int. It **raises `ValueError`** when the peer presented no
  certificate (CPython returns `{}`); `tls.getpeercert_der(conn)` returns empty
  `bytes` there (CPython returns `None`). Also `tls.version(conn) -> str`,
  `tls.cipher(conn) -> (name, protocol, bits)`, `tls.session_reused(conn) -> bool`,
  `tls.server_hostname(conn) -> str`, `tls.get_verified_chain(conn) -> list[str]`
  (PEM), and the module helpers `tls.get_server_certificate(host, port, timeout=)`
  (an unverified probe, as in CPython), `tls.DER_cert_to_PEM_cert`,
  `tls.PEM_cert_to_DER_cert`, `tls.cert_time_to_seconds`. This is
  peer-certificate inspection on a live connection, not a general X.509 parser
  (#773). Inspection on a `tls.SSLObject` (below) is not yet exposed.
- **Connection upgrade** (#2026): `tls.wrap_socket(sock, server_hostname="", ctx=,
  server_side=False, timeout=0)` upgrades a connected `net.Socket` to a `tls.Conn`
  in place (STARTTLS / proxy CONNECT / connect-one-name-verify-another), and
  `tls.unwrap(conn)` returns the plaintext `net.Socket`. The old handle becomes
  **unusable** after either (any `net.*` on a wrapped socket, or `tls.*` on an
  unwrapped conn, raises); timeouts carry over. `wrap_socket` takes a **raw**
  `net.Socket`, so there is no carried plaintext — do not wrap a socket whose
  `net.reader` already buffered bytes (they would be stranded). A client upgrade
  needs a `server_hostname` or a `ctx`; a server upgrade needs a server `ctx`.
- **TLS over a non-socket transport** (#2026): `tls.wrap_bio(incoming, outgoing,
  server_side=False, server_hostname="", ctx=)` builds a `tls.SSLObject` over two
  `tls.membio()` buffers (`membio_write` / `membio_read` / `membio_pending` /
  `membio_write_eof`), driven by `obj_do_handshake` / `obj_read` / `obj_write` /
  `obj_unwrap`. As in CPython's `SSLObject`, these raise `tls.SSLWantReadError` /
  `tls.SSLWantWriteError` (both ⊂ `tls.SSLError`) when the caller must feed more
  incoming ciphertext / drain the outgoing side, then retry. `tls.SSLObject` and
  `tls.MemBio` are distinct opaque handle types.
- **Client session resumption** (#2406): `tls.set_session_reuse(ctx, on)` enables a
  per-context client session cache (CPython resumes automatically via
  `SSLContext`); a later `tls.connect(ctx)` to the same server resumes with an
  abbreviated handshake, observable with `tls.session_reused(conn)`. The cache is
  per-context (not a per-host table) and applies to `tls.connect(ctx)` only — not
  to `tls.wrap_socket` / `tls.wrap_bio` in v1. TLS 1.3 post-handshake tickets are
  captured (via OpenSSL's new-session callback) and resume too.

### `os` environment and filesystem (#1776)

- `os.getenv(key)` and `os.getenv(key, None)` return `Optional[str]`. A string
  default returns `str`. A present empty value is distinguishable from a
  missing value. `os.putenv(key, value)`, `os.setenv(name, value)` and
  `os.unsetenv(key)` change the environment inherited by child processes.
  `os.environ()` returns a snapshot dictionary. Subsequent snapshots reflect
  both setters. CPython's `os.putenv` updates the process environment
  independently of its `os.environ` mapping. Use the environment functions
  for persistent writes.
- `os.listdir()` and `os.scandir()` default to the working directory. Zap's
  `Stat` and `DirEntry` are shared with `fs`. `scandir` returns an eager, sorted
  list. The directory APIs accept path strings and omit Python's descriptor
  and `dir_fd` variants. `os.replace` replaces an existing compatible destination
  on POSIX and Windows.
- `os.makedirs(name, mode=511, exist_ok=False)` follows Python's collision
  default. `fs.makedirs(path, mode=511, exist_ok=True)` allows an existing
  directory by default. Both reject an existing file. POSIX applies mode to
  the leaf after the umask and Windows uses inherited permissions.
- `os.walk(top, topdown=True, followlinks=False)` and `fs.walk(root, ...)`
  return eager lists with sorted names. Cycles back to an ancestor are
  skipped even when following links. Mutating a `dirs` list changes the
  snapshot and has no effect on traversal. Both APIs omit `onerror` and skip
  unreadable descendants. `os.walk` returns an empty list for an inaccessible
  root and `fs.walk` raises.
- Embedded NUL in an OS-bound path, environment string, process argument, or
  glob pattern raises `ValueError`. `os.hasenv`, `os.path_exists`, `fs.exists`,
  `fs.is_dir` and `fs.is_file` return `False` for malformed names.
- Constants and system queries (#1784). `os.sep`, `os.name`, `os.extsep`,
  `os.pathsep`, `os.linesep`, `os.curdir`, `os.pardir`, `os.devnull` and
  `os.defpath` are compile-time POSIX-portable `str` values (identical on every
  target). `os.altsep` is intentionally absent (Python's is `None` on POSIX); a
  missing `os` attribute reports a module-aware error, not "unknown name 'os'".
  `os.cpu_count()` and `os.process_cpu_count()` return `int64`, using `0` as the
  "indeterminable" sentinel where CPython returns `None` (Zap has no `None`
  scalar). `os.urandom(n)` returns `bytes`; `os.uname()` returns a `UnameResult`
  (`sysname`/`nodename`/`release`/`version`/`machine`); `os.get_terminal_size(fd=1)`
  returns a `TerminalSize` (`columns`/`lines`).
- Permissions, ownership, links and timestamps (#1780). `os.chmod`, `os.access`,
  `os.chown`, `os.umask`, `os.symlink`, `os.readlink`, `os.link`, `os.utime` and
  `os.truncate` are positional and omit Python's `dir_fd` / `follow_symlinks`
  keyword variants. `os.access` never raises — any failure, a missing path
  included, is `False` — and its mode flags `os.F_OK`/`R_OK`/`W_OK`/`X_OK` are
  `int64`. `os.utime(path)` sets both times to now; `os.utime(path, atime, mtime)`
  sets whole-second times (the lossy float and `ns=` / `times=` tuple forms are
  omitted — a 2-argument call is a compile error, not a silent drop).
- `Stat` snapshot and `DirEntry` (#1781). `os.stat(path, follow_symlinks=True)`,
  `os.lstat(path)` and `os.fstat(fd)` take a single snapshot syscall; the
  returned `Stat` is shared with `fs`. Timestamps are exposed as integer seconds
  (`mtime`, `atime`) plus separate integer-nanosecond fields (`mtime_ns`,
  `ctime_ns`, `atime_ns`) rather than CPython's lossy float `st_atime`; `Stat`
  also carries `ino`, `dev`, `nlink`, `uid`, `gid`. `Stat.is_symlink` reflects
  the stat that was performed — `lstat` reports the link, `stat` follows it.
  `DirEntry` gains `path`, `is_symlink`, `stat()` and `inode()`.
- File-descriptor operations (#1782). `os.open`, `os.read`, `os.write`,
  `os.close`, `os.lseek`, `os.pipe`, `os.dup`, `os.dup2`, `os.fsync`,
  `os.ftruncate`, `os.isatty`, `os.pread` and `os.pwrite`. `read`/`pread` return
  `bytes` and `write`/`pwrite` take `bytes` (binary-exact, unlike the text
  `io` surface). The flag constants `os.O_*` and whence `os.SEEK_*` are
  Zap-stable codes translated to the host's native values. `os.pread`/`os.pwrite`
  are POSIX-only (they raise `OSError` on Windows). `dir_fd` variants are omitted.
  `os.open`'s `mode` binds by name and defaults to `0o777`; the rest are
  positional-only, as in CPython. (`os.close` works even though `close` is a
  keyword.)
- Process identity, signalling and wait (#1783). `os.getppid`, `os.getuid`,
  `os.geteuid`, `os.getgid`, `os.getegid`, `os.getpgid`, `os.getgroups`
  (`list[int64]`), `os.getlogin`, `os.setsid`, `os.setuid`, `os.setgid`,
  `os.kill`, `os.waitpid`, `os._exit` and `os.abort`. These are POSIX-only: the
  credential, session and signal calls raise `OSError` on Windows. Signal numbers
  are the raw POSIX numbers passed as `int64` (`0` is a liveness probe); Zap keeps
  the named `SIG*` constants in the `signal` module, as CPython does, so `os` does
  not redefine them. `os.waitpid(pid, options)` returns `(pid, status)` with the
  raw wait status and `os.WNOHANG`; with no children it raises `ECHILD`
  (`OSError`), and it must not target a `process.Popen` child — the `Popen`
  machinery reaps its own children. `os._exit` and `os.abort` terminate without
  flushing buffered output, as in CPython.
- System, spawn and exec (#1789). `os.system(cmd)` returns the raw platform wait
  status; `process.call(cmd, shell=True)` is the equivalent that returns the
  decoded exit status. `os.posix_spawn(path, argv, env)` launches
  without forking (the sanctioned `os.fork` replacement) and returns the child
  pid; `os.execv(path, argv)`, `os.execvp(file, argv)` and
  `os.execve(path, argv, env)` replace the process image and raise `OSError` on
  failure. For `os.posix_spawn` and `os.execve`, an **empty `env` dict inherits**
  the parent environment rather than giving the child an empty environment — a
  deliberate divergence from CPython (`process` instead follows CPython: a
  given `env`, even `{}`, replaces the environment, #2055). `os.fork`
  (unsafe under the M:N scheduler and moving GC), `os.popen`, the `os.spawn*`
  family and the `os.execl*` / `os.execvpe` convenience forms are omitted; each
  reports a diagnostic naming its Zap replacement (`os.posix_spawn`,
  `process.Popen`, `process.run_shell`).

### `os` / `fs` / `io` errors (#1311, #1320, #1778)

- The errno-driven seam maps missing paths, existing entries, denied access,
  and directory type mismatches to `FileNotFoundError`, `FileExistsError`,
  `PermissionError`, `IsADirectoryError` and `NotADirectoryError`. All are
  catchable as `OSError` and `Exception`. Other errno failures use `OSError`.
- In a catch naming a built-in OS error type, `e.errno` is `Optional[int64]`
  and `e.strerror`, `e.filename` and `e.filename2` are `Optional[str]`. Native errno
  failures populate the available fields. The caught binding itself retains
  the diagnostic message for string operations. `os.strerror(code)` uses the
  host error table.
- `MemoryError` denotes allocation failures and `ValueError` denotes input
  validation failures. An unsupported platform operation raises `OSError`.
  Nonzero results from `process.check_run` raise `process.CalledProcessError`,
  a `RuntimeError` (#2053). `IOError`
  maps to `OSError` through Python interop.

### Command-line parsing (`argparse`, #1907)

`ArgumentParser` reads the process argument tail when argv is omitted.
The default program name is the basename of `argv[0]`.
`Namespace` exposes typed getters and a separate `has(name)` check for argv
presence. Zap uses string action and type tags, including the
`argparse.BooleanOptionalAction` constant. `type="bool"` accepts
case-insensitive `true` and `false`; the Python converter uses string truthiness.
Numeric arities are spelled with strings and list defaults use a single
string seed. Multi-value append results are flat lists.
An explicit `default=""` is a supplied string. It is invalid for boolean
flags and for an absent integer argument, and gives a list-valued
destination a single empty string. Omit `default` for the implied value.
An omitted option's default is type-checked. Positional `?` and `*`
defaults also undergo choice validation.

Help and version actions return flags, and parse failures raise
`argparse.ArgumentError`. Application code controls printing and process exit.
The two-space help layout has no terminal-width wrapping. Zap renders mixed
positional and option members together in an exclusive-group synopsis.
When a parser inherits another parser's arguments, each parser owns its
automatic help. Use
`print_help(file=sys.stderr)` or `print_usage(file=sys.stderr)` to direct
output to stderr; any `TextWriter` (a `File`, a `StringIO`) works too. The old flat `argparse` functions are a compatibility
surface. [ArgumentParser parity decisions](../decisions/stdlib/1907-argparse-parity.md)

### Process arguments (`sys.argv`, #1893)

`zap run [file] [options] -- args...` forwards every argument after the first
`--`, including empty arguments and any later `--`. Its `argv[0]` is the
source path as supplied, or `src/main.zap` in project mode. A directly launched
binary gets its original process arguments. Windows arguments use the Unicode
command line. On POSIX, invalid UTF-8 is replaced with U+FFFD. Python instead
preserves those bytes with surrogateescape.

### System attributes (#1894)

`sys.argv`, `sys.platform`, `sys.stdin`, `sys.stdout`, and `sys.stderr` are
read-only attributes. The legacy zero-argument calls remain available. Each
`sys.argv` access returns its own list. To share edits, pass the edited list
explicitly to the code that consumes it. Standard streams remain tied to the
process descriptors. Use `print(file=fd)` to select a destination or pass a
standard output handle to `sys.write` and `sys.flush`. Zap omits Python's
stream reassignment and `sys.__stdin__`, `sys.__stdout__`, and `sys.__stderr__`.

### System constants and executable (#1895)

`sys.maxsize` is the maximum `int64`, `sys.maxunicode` is U+10FFFF, and
`sys.byteorder` is the target's native byte order. `sys.version` is the Zap
compiler's SemVer at build time. `sys.version_info` is a plain
`(major, minor, micro, releaselevel, serial)` tuple. The release level for a
stable compiler version is `"final"`; a Cargo `rc` maps to `"candidate"`.

`sys.executable` is the absolute path of the process image. Under `zap run`
it identifies the compiled binary, including a temporary binary when Zap
chooses the output path. In the REPL it identifies the Zap toolchain process.
An OS path lookup failure raises `OSError`. Zap omits Python's `hexversion`,
`implementation`, `orig_argv`, `float_info`, `int_info`, and encoding
queries.

### Process termination (#1890)

`sys.exit()` and `sys.exit(None)` terminate the process with status zero.
Fixed-width signed integers, unsigned integers through `uint32`, and booleans
supply the native exit status. A text argument writes the message followed by a
newline to stderr and uses status one. Exit flushes standard output and buffered
`io.Writer` data. An exit-time flush failure sets status 120.

Zap terminates the process immediately after flushing, including when called
from a coroutine. Python raises `SystemExit`. Zap omits that exception and
does not unwind `finally`, context managers, or scope bodies. `os._exit`
terminates without flushing.

### Standard input (#1891)

`sys.stdin()`, `io.reader(0)`, `io.read(0, n)`, and `input()` share one
buffered input cursor. Reads serialize on that cursor. Raw descriptor operations
such as `os.read` and reads through duplicated descriptors bypass it. As in
Python, `input()` strips line endings and raises `EOFError` when it reads no data.
An EOF event on terminal stdin ends the current read. A later call can read
more input from the same terminal.

### Standard output flushing (#1892)

`print(..., flush=True)` flushes the selected standard stream after writing.
`sys.flush(stream=...)` flushes `sys.stdout()` or `sys.stderr()` directly.
`sys.write` writes and flushes the same output buffer, so earlier buffered
`print` output is delivered first. Both explicit flushing paths raise
`OSError` on a failed flush. Other descriptors passed to `print(file=fd)`
use unbuffered descriptor output. Zap uses file descriptors for `print(file=...)`.

### Stream objects, interfaces and in-memory streams (#1805, #1809, #1811)

- **Streams are typed, not `bytes`** (#1805, decisions/stdlib/1805-typed-io-handles.md).
  `sys.stdin()` is a `LineReader`, `sys.stdout()` / `sys.stderr()` are
  `StdStream` objects (a TextWriter with `write`, `write_bytes`, `flush`,
  `fileno`), and `io.reader(fd)` returns an opaque `io.Reader`. They are
  functions (`sys.stdout()`), not module attributes, and `StdStream` is not
  closable. Zap never closes the standard streams.
- **Interfaces instead of the `IOBase` hierarchy** (#1811,
  decisions/stdlib/1811-stream-interfaces.md). `TextWriter`, `TextReader`,
  `BinaryWriter` and `BinaryReader` are small structural interfaces;
  `RawIOBase` / `BufferedIOBase` / `TextIOBase` and the `FileIO` /
  `BufferedReader` / `BufferedWriter` / `BufferedRandom` / `BufferedRWPair` /
  `TextIOWrapper` classes are not provided. Binary streams use `read_bytes` /
  `write_bytes` (a struct cannot overload `write` on `str` and `bytes`).
  `print(file=...)` accepts an int fd or any `TextWriter`. Interface methods
  have no defaults, so `r.read(-1)` reads everything through a `TextReader`.
  `LineReader.read(n)` / `readline(n)` count bytes.
- **`io.StringIO` / `io.BytesIO`** (#1809, decisions/stdlib/1809-stringio-bytesio.md)
  follow CPython 3.13, including positions in characters (StringIO) or bytes
  (BytesIO), every StringIO newline mode, zero fill past the end, and
  non-extending `truncate`. `closed` is a method; `close()` (also spelled `close_()`, #2525) closes.
  **Not provided:** `BytesIO.getbuffer()` (no `memoryview`), `readinto()`, and a
  `bytearray` initial value (pass `bytes(b)`).

### Output order and broken pipes (#1801, #1803; decisions/stdlib/1801-broken-pipe-and-output-order.md)

- **SIGPIPE is ignored, as in CPython.** The program prologue sets SIGPIPE to
  "ignore" when it still has the default disposition, so writing to a pipe or
  socket whose reader has gone raises `BrokenPipeError` (an `OSError`, via
  `ConnectionError`) from `print`, `sys.write`, `io.write`, `os.write`,
  `io.writer`, `File.write` and `print(file=...)`. A plain `print` reports the
  failure at the `print` whose output reached the dead pipe. Children start
  with the default disposition: `process.run`, `process.Popen`,
  `os.posix_spawn`, the `os.exec*` family and `os.system` all reset it, so
  `zap-prog | head -1` style pipelines inside children behave as usual
  (CPython resets it only in `subprocess`). `signal.notify(Signal.SIGPIPE)` and
  `@on_signal(Signal.SIGPIPE)` still receive the signal.
- **Exit-time flush.** At a normal return from `main`, at `sys.exit` and after
  an uncaught exception, stdout, stderr and every `io.writer`'s queued bytes are
  flushed; if any flush fails the exit status is 120 (CPython's status for a
  failed stdout flush at shutdown; Zap applies it to writer flushes too, and
  prints no "Exception ignored" message). `os._exit` skips the flush.
- **Program order on shared destinations.** A raw write to fd 1 or 2
  (`io.write`, an `io.writer` over fd 1/2, `print(file=2)`, `sys.write(sys.stderr(), ...)`)
  first flushes what `print` has buffered for stdout, so stdout and stderr
  interleave in program order even when both go to one pipe or file. CPython
  leaves `os.write(1, ...)` unordered and does not flush stdout before stderr
  writes. An `io.writer(1)` keeps its own buffer: its bytes appear when it is
  flushed or closed (or at exit), not merged into `print`'s buffer.

### `process` (`subprocess`) (epic #2058; decisions/stdlib/2058-process-runtime-correctness.md, decisions/stdlib/2058-process-api-surface.md)

The module is `process` (`import subprocess` is not an alias). It follows
CPython's `subprocess` with these differences:

- **Result.** `process.run` / `check_run` / `run_shell` return a
  `CompletedProcess[T]` with CPython's `args`, `returncode`, `stdout`,
  `stderr` and `check_returncode()`. `T` is `bytes`, or `str` in text mode.
  `args` is a `list[str]` (`[cmd]` for a shell command, where CPython keeps the
  string). A stream that was not captured is empty (CPython: `None`). Unlike
  CPython's result, it also unpacks in field order:
  `auto args, code, out, err = process.run(...)`.
  `process.CompletedProcess(args, returncode, stdout, stderr)` needs all four
  arguments.
- **Text mode is chosen at compile time.** `text=True`,
  `universal_newlines=True`, `encoding=` or `errors=` select `str` output (and
  `str` input), so `text=`, `universal_newlines=` and `shell=` must be the
  literals `True` / `False`. Encodings: UTF-8 (the default), ASCII and Latin-1
  for the run family; UTF-8 and ASCII for `Popen` streams and text `input`.
  An invalid strict decode raises `ValueError` (CPython: its subclass
  `UnicodeDecodeError`).
- **Errors.** `process.SubprocessError` is a `RuntimeError` (CPython:
  `Exception`), and `process.TimeoutExpired` is also a `TimeoutError` (and so
  an `OSError`), so code catching those keeps working. `output` / `stdout` /
  `stderr` on the exceptions are always `bytes` (empty when nothing was
  captured; CPython: `None`, or `str` in text mode) and `cmd` is a `list[str]`.
  A `CalledProcessError` message ends with the last 2 KiB of captured stderr
  (else stdout). A spawn failure is a `FileNotFoundError` / `OSError` whose
  message names the program or the missing `cwd` (CPython raises from the
  child with `filename` set the same way).
- **POSIX signal deaths** are `-N`, as in CPython. `Popen.poll()` /
  `Popen.returncode()` are methods returning `Optional[int64]` (CPython:
  `poll()` and the `returncode` attribute); `pid()` is a method;
  `send_signal` takes a `Signal`. Windows records native exit codes and
  uses `TerminateProcess` (exit code 1) for `SIGTERM` and `SIGKILL`.
  Console signals require `process_group=0` and a shared console.
  Use `SIGBREAK` to signal that group. `SIGINT` (`CTRL_C_EVENT`) is
  accepted, as in CPython, but Windows does not deliver it: a CTRL+C
  addressed to a process group is ignored, and a new group starts with
  CTRL+C disabled.
- **Options.** The options are keyword-only, as in CPython. `check_run` and
  `run_shell` remain as spellings of `run(..., check=True)` and
  `run(cmd, shell=True)`; `merge_stderr=True` is `stderr=STDOUT`. `timeout` is
  `None` or seconds (int or float); zero or negative raises at once.
  `input=None` inherits stdin and `input=b""` gives EOF. `env` replaces the
  environment and its `PATH` finds the program (POSIX); without `PATH`,
  `/bin:/usr/bin`.
- **Streams.** `stdin` / `stdout` / `stderr` take `process.PIPE`,
  `process.STDOUT` (stderr), `process.DEVNULL`, a file descriptor, or `None`.
  File objects are passed with `.fileno()`. POSIX also supports
  `stdin=p1.stdout.fileno()` and makes descriptors given to a child blocking
  because the open file description is shared. On Windows, the overlapped
  parent pipe has no synchronous CRT descriptor, so `Popen` pipe
  `.fileno()` raises `OSError`. Descriptors from ordinary file objects can
  still redirect a child.
- **Spawn options.** Provided: `executable`, `pass_fds`, `start_new_session`,
  `process_group` (not both of the last two). A `run` timeout kills the child's
  whole process group when it leads one (`start_new_session=True` or
  `process_group=0`) on POSIX. Windows accepts `process_group=0` to create a
  console group and a run timeout terminates the direct child. Not provided (unknown
  keyword): `user`, `group`, `extra_groups`, `umask` (`posix_spawn` cannot set
  them; run the command through a wrapper instead), `preexec_fn` (unsafe with
  coroutines), `close_fds=False` (children always get only fds 0-2 plus
  `pass_fds`), `restore_signals=False` (children always start with default
  signal handling), `startupinfo`, `creationflags`, `bufsize`, `pipesize`.
- **Descriptors and signals.** On glibc older than 2.34 a descriptor the
  program opened without close-on-exec can still reach a child.
- **Capture.** Output is read through pipes to end-of-file, including on
  Windows. A background grandchild that keeps stdout open makes `run` wait
  for the stream to close or the timeout to expire.
- **Waiting and cancellation.** `run` and `Popen.wait()` park the coroutine
  (Linux: pidfd on the netpoller. Windows: a process-handle wait on IOCP), so
  other coroutines keep running.
  A cancelled scope makes `run` kill and reap the child before raising
  `Cancelled`; a cancelled `Popen.wait()` raises and leaves the child running.
  On macOS the fallback polls with short sleeps. Cancellation applies when the
  caller is running in a coroutine with an owning scope.
- **`Popen`.** `p.stdin` / `p.stdout` / `p.stderr` are pipe objects; using one
  that was not piped raises `ValueError` (CPython: the attribute is `None`).
  A text-mode `Popen` is the type `process.TextPopen`. Binary streams have
  `read1` but no `peek` / `readinto`; `close()` and the older `close_()`
  (#2525) close a stream or every pipe of the handle. After
  `communicate()` the pipes are closed; it returns empty output for a stream
  that was not piped (CPython: `None`).
- **Helpers.** `call`, `check_call`, `check_output`, `getoutput` and
  `getstatusoutput` are provided; `list2cmdline` is not (Windows quoting is
  internal to the run family).

`shlex` provides `quote`, `split` and `join` in POSIX mode. `posix=False` and
the `shlex.shlex` lexer class are not provided.

### Recursion and stack limits (#1896)

Zap guards native and coroutine stacks by byte usage. An overflow ends the
process with a fatal diagnostic. `ZAP_STACK_SIZE` sets the usable stack size
for each coroutine in KiB. The default is 128 KiB and the accepted range is
32 through 8192 KiB, rounded up to the platform page size. Native threads use
their OS stack limit. Zap omits Python's `RecursionError`,
`sys.getrecursionlimit()`, and `sys.setrecursionlimit()`.

### Terminal I/O — `io.isatty`, `sys.getpass` (#1685, #1684; decisions/stdlib/1685-isatty-terminal-detection.md, decisions/stdlib/1684-getpass-hidden-input.md)

- **`io.isatty(fd)` never raises (CPython `os.isatty` parity).** An invalid or
  out-of-range descriptor reads as `false`, folding `EBADF` to `false` rather
  than raising; a pipe or redirected regular file is `false`, a PTY/console is
  `true`.
- **`sys.getpass` fails typed on a non-terminal instead of echoing.** CPython's
  `getpass.getpass` warns and falls back to a visible, echoing read when no tty
  is available. Zap's `sys.getpass` instead raises a catchable `OSError` before
  writing the prompt or reading any byte, so a secret is never read or shown on
  a non-terminal stdin. Otherwise it mirrors `getpass.getpass`: a `"Password: "`
  default prompt written to stderr, echo suppressed and restored around the
  read, and an `EOFError` at end-of-input (where Zap's `input()` also raises).
  An explicit prompt requires `str`. Omit the parameter to use the default.

### `fs` / `os.path` / `pathlib` — paths, matching and globbing (epic #2011, decisions/stdlib/2025, 2027, 2028, 2029, 2030, 2032)

- **`fs.fnmatch` is case-sensitive on every platform** (#2025). It matches by
  code point, `[!…]` is the only negation (`^` is a literal member), and it runs
  in bounded time. On Zap's single-separator POSIX model `os.path` normcase is
  the identity, so `fs.fnmatch` and `fs.fnmatchcase` are identical — there is no
  platform case-folding. `fs.translate(pattern)` returns an anchored PCRE-style
  regex string (`(?s:…)\Z`), but Zap's `=~` takes a regex **literal**, not a
  string, so the result is informational / interop and its exact spelling is not
  guaranteed byte-identical to CPython's.
- **`fs.glob` follows symlinks like `glob.glob`, but is cycle-safe** (#2027). It
  never re-enters a directory already on the current descent path, so a symlink
  cycle yields a finite result; CPython's `**` walk is bounded only by the OS
  `ELOOP` limit and can run far longer. The signature is
  `fs.glob(pattern, root_dir=".", include_hidden=False)` — `recursive` is
  implicit (`**` always spans directories) and results are root-relative and
  sorted. `fs.iglob` (lazy) is deferred (needs the iterator protocol, #1031).
- **There is no `os.path` submodule** (#2029). The `os.path` functions are flat
  `os.path_*`; a bare `os.path` access reports that and names the flat functions
  (and `pathlib`). `os.path_join` is variadic; `os.path_realpath(path,
  strict=False)` does not raise on a missing path by default; `os.path_get*time`
  return `float` (sub-second), unlike the whole-second `fs.mtime`. On the POSIX
  model `os.path_splitdrive` is always `("", path)` and `os.path_normcase` is the
  identity. `ismount`, `isjunction`, `isdevdrive`, `sameopenfile` and `samestat`
  are **not provided**.
- **`pathlib` has one path type, `PurePath`, POSIX-only** (#2030 / #2032). D-0211's
  single `/` separator means there is **no `PureWindowsPath`**, and the pure and
  concrete paths are unified (no separate `Path` subclass). The constructor is
  `pathlib.Path(s)` (a normalizing factory; the type itself is
  `pathlib.PurePath`). The scalar decompositions (`name`, `stem`, `suffix`,
  `root`, `drive`, `anchor`) are **attributes**; `parts`, `suffixes`, `parent`
  and the recombinations are **methods** (called with `()`). The `/` operator
  takes a `str` on either side; join two paths with `a.joinpath(b.as_posix())`.
  `match` is right-aligned per segment and does not interpret `**` (use
  `full_match`); `as_uri` does no percent-encoding. `Path.walk` and the 3.14
  `copy` / `move` / `open` helpers are deferred.

### `url` (`urllib.parse`) (epic #1969, decisions/stdlib/1964-url-python-parity-additions.md)

`url` is a **WHATWG-flavoured layer on an RFC-3986 core**, not a line-for-line
`urllib.parse`. The surface covers `quote`/`quote_plus`/`quote_path`,
`unquote`/`unquote_plus`/`unquote_to_bytes`, `encode_query`/`canonical_query`,
`split`/`build`, `parse`/`unparse`, `defrag`, `join`, and
`parse_query`/`parse_query_first`/`parse_qsl`. The intentional divergences:

- **No IDNA / punycode / UTS-46 host encoding.** Hosts are not IDNA-encoded and
  `hostname()` only ASCII-lowercases (the full-WHATWG Unicode host pipeline is
  out of scope). The **confusable-netloc NFKC check is implemented**, though
  (#1962): like CPython 3.13 `urlsplit` `_checknetloc`, a non-ASCII authority
  that gains a `/?#@:` delimiter under NFKC normalization raises `ValueError`
  (e.g. `a＃@evil.com`), while legit non-ASCII IDN hosts pass.
- **`encode_query` defaults to `%20`, not `+`** (D-0056). Python's `urlencode`
  defaults to `quote_plus` (space → `+`); Zap keeps `%20` so the SigV4-compatible
  `quote` is the default encoder. Pass `plus=True` for the
  `application/x-www-form-urlencoded` form. Form mode is a boolean `plus=`, not
  Python's `quote_via=` callable.
- **`parse_query` / `parse_query_first` / `parse_qsl` default
  `keep_blank_values=True`** (D-0209), where Python defaults to `False`. Pass
  `keep_blank_values=False` for the Python default. `parse_qsl` keeps CPython's
  name (the dict readers use the Zap `parse_query` spelling).
- **WHATWG-style accessors are methods.** `UrlParts` / `ParseResult` expose
  `hostname()`, `username()`, `password()` as methods (and `netloc` as a field),
  rather than Python's `SplitResult` properties; `username()` / `password()` are
  `Optional[str]` (`None` absent, `""` present-but-empty), matching CPython's
  value distinction. The `host` field keeps its original case; `hostname()`
  lowercases.
- **`params` lives on a separate `ParseResult`.** `url.split` returns `UrlParts`
  (no params, like CPython `SplitResult`); `url.parse` returns `ParseResult`
  (with the legacy `;params`, like CPython `ParseResult`), extracted only for the
  CPython `uses_params` scheme allowlist.
- **No `encoding=` parameter.** Zap `str` is UTF-8; the codec is fixed. `errors=`
  (`"strict"` / `"replace"` / `"ignore"`) is supported on the decoders.

### `crypto` / `hmac` / `secrets` (epic #1940)

- **The `hmac` module is distinct from `crypto.hmac_*`** (#1947,
  decisions/stdlib/1947-hmac-module.md). `hmac.new(key, msg=None, digestmod)`
  keeps Python's argument order and returns an opaque handle (not `bytes`), so
  the key cannot be sliced or printed back out. `hmac.compare_digest` is strict,
  as in Python (a mixed `str`/`bytes` call is a `TypeError`; a non-ASCII `str`
  operand is a `TypeError`), whereas the lower-level `crypto.constant_time_eq`
  stays lenient (D-0131).
- **`secrets.randbits` / `secrets.randbelow` return `bigint`** (#1948,
  decisions/stdlib/1948-secrets-module.md), not a fixed-width `int`, so a bound
  or bit count above `2**64` is exact — matching Python's unbounded `int`.
- **`secrets.choice` raises `IndexError` on an empty sequence** (Python's
  behavior), while the lower-level list-only `crypto.choice` raises `ValueError`
  (D-0133).
- **`secrets.SystemRandom` is not provided** (#1948): use the `secrets`
  module-level functions, which already draw from the OS CSPRNG.
- **`crypto.pbkdf2_hmac(dklen=0)` raises `ValueError`** (#1949,
  decisions/stdlib/1949-kdf-parity.md), as in CPython; an omitted / `None`
  `dklen` derives the hash's native length. `crypto.scrypt` takes `maxmem`.
- **An AEAD authentication failure raises `crypto.InvalidTag`** (#1950,
  decisions/stdlib/1950-aead-parity.md), a subclass of `ValueError` (so `except
  ValueError` still catches it) mirroring `cryptography.exceptions.InvalidTag`,
  and distinct from the plain `ValueError` a bad key/nonce *length* raises. The
  AEAD functions keep their `cryptography`-style names
  (`crypto.aes256gcm_encrypt`, etc.) rather than class methods.

### `fs` (`shutil`) copy / move / remove (epic #2011; #2016, #2018, #2021, #2023)

`fs.copy` / `fs.copyfile` / `fs.copy2` / `fs.copymode` / `fs.copystat` /
`fs.move` / `fs.copytree` / `fs.rmtree` match `shutil` for destinations, return
values, metadata, same-file / special-file refusal and symlink-safe removal
(decisions/stdlib/2016, 2018, 2021, 2023). Remaining differences:

- **`copytree(..., copy_function=)` and `ignore=` / `ignore_patterns` are not
  provided.** They take a first-class function value, which the module seam
  cannot yet thread; filed as a follow-up. `symlinks`,
  `ignore_dangling_symlinks` and `dirs_exist_ok` are supported.
- **`rmtree(..., onexc=)` is not provided** for the same reason; `ignore_errors`
  is supported.
- **`copytree` raises a single aggregated `OSError`** listing every entry it
  could not copy, rather than a `shutil.Error` carrying a structured list of
  `(src, dst, why)` triples. The list form is deferred.
- **The `SpecialFileError` (fifo / socket / device) refusal is a runtime guard**
  that cannot be exercised from a golden (there is no `mkfifo` in the surface);
  `fs.SameFileError` / `fs.SpecialFileError` are spelled module-qualified, like
  CPython's `shutil.SameFileError` / `shutil.SpecialFileError`, and are `⊂
  OSError`.

### `io` file objects — `open()` returns a `File` (#1791, #1796, #1798, #1794)

- **`open()` returns a `File` object**, not a raw fd (superseding #1388). It has
  `with`, `for line in f`, `read`/`readline`/`readlines`/`write`/`writelines`
  (text, `str`), `seek`/`tell`/`flush`/`close_`/`closed`/`fileno`/`isatty`/
  `name`/`mode`. The low-level `io.open` still returns an `int64` fd. `close()`
  is Python's spelling; the older `close_()` remains an alias (#2525).
- **Text vs binary is a method split, not two types.** A `File` has a text
  surface (`read`/`write`, `str`) and a binary surface (`read_bytes`/
  `write_bytes`, `bytes`); `open`'s mode is a runtime string, so one static type
  serves both and the wrong-surface call raises `io.UnsupportedOperation`. CPython
  instead returns different object types and uses `read`/`write` for both.
- **`io.UnsupportedOperation` is a `ValueError`** only (CPython makes it both
  `OSError` and `ValueError`; Zap's single-parent model picks `ValueError`).
  **`UnicodeDecodeError` is a direct `ValueError`** (CPython inserts
  `UnicodeError` between). Both stay catchable as `ValueError`.
- **Supported text encodings are `utf-8` / `ascii` / `latin-1`** for v1; other
  codecs are a follow-up. **`errors`** is `strict` / `replace` / `ignore`.
- **Text `tell`/`seek` use raw byte offsets**, not CPython's opaque cookies.
- **On write, `newline=None` writes `\n` verbatim** (it does not apply
  `os.linesep`), for deterministic cross-platform output.
- **`open()` signature and modes** (#1793, decisions/lang/1793-open-modes-signature.md).
  `open(file, mode="r", buffering=-1, encoding="utf-8", errors="strict",
  newline=None, closefd=True)` binds positionally or by keyword in CPython's
  order (`path=` is also accepted for `file`). Modes follow CPython exactly:
  one of `r`/`w`/`a`/`x`, optional `+`, optional `b` or `t`, no repeats;
  anything else raises `ValueError`. An `int` `file` wraps that open descriptor
  (`closefd=False` leaves it open); its `name` is the number as a `str`, not
  an `int`. **`opener` is not provided.** `buffering` is validated as in
  CPython (`0` only in binary mode) but every value behaves the same, because
  `File` writes go straight to the descriptor (write-through) and reads use an
  8 KiB buffer (`io.DEFAULT_BUFFER_SIZE`); there is no `reconfigure`.
  `io.open(path, mode="r")` takes the same modes and returns a raw descriptor.
- **Positioning** (#1792, decisions/stdlib/1792-file-positioning.md). `File`
  (and `fs.temp_file`) has `seek`, `tell`, `truncate(size=None)`, `seekable`,
  `readable` and `writable`; `io.SEEK_SET` / `SEEK_CUR` / `SEEK_END` are 0 / 1 / 2.
  Because `File` is one type for text and binary, a negative absolute `seek` is
  always a `ValueError` (CPython: `ValueError` in text mode, `OSError` in binary
  mode), and nonzero `SEEK_CUR` / `SEEK_END` seeks are allowed on text files
  (CPython rejects them). Text `truncate()` with no argument cuts at the logical
  position (CPython's `TextIOWrapper` cuts at the end of its read-ahead).
  `io.seek(fd, offset, whence=io.SEEK_SET)`, `io.tell(fd)` and
  `io.truncate(fd, size)` are raw-descriptor spellings of `os.lseek` /
  `os.ftruncate`; `io.truncate` returns `size`.
- **Closing** (#1800, #1807). A `File` or `fs.open_reader` reader dropped
  without `close_` releases its descriptor when the collector reclaims it, as
  CPython does at refcount zero, but only at the next collection. An
  `fs.open_reader` reader also releases its descriptor as soon as iteration
  reaches end of file (later reads keep returning `""`), so `for line in
  fs.open_reader(p):` in a loop never piles up descriptors. A reader from
  `io.lines(io.reader(fd))` borrows `fd`: `close_` marks it closed and leaves
  `fd` open. `with` on a closed `File`, `Writer`, temp file or reader raises
  `ValueError`, as CPython's `IOBase.__enter__` does.
- **`io.writer`** (#1800, decisions/stdlib/1800-writer-safety.md). The descriptor
  is checked when the writer is made: a closed one raises `OSError`, a
  read-only one `io.UnsupportedOperation` (CPython reports both only at the
  first write). Windows has no portable access-mode query, so there a read-only
  descriptor still fails at the first flush. `close_` always closes the
  descriptor, drops unsent bytes and raises the flush error. `io.close_fd` /
  `os.close` first write any bytes an `io.writer` has queued for that
  descriptor (CPython's `os.close` does not). Queued bytes of a writer that is
  never closed are written at exit; a writer that is collected while the
  program runs keeps its queued bytes and its descriptor until exit.

### `fs` text I/O, tempfile and `shutil` extras (epic #2011; #2033, #2034, #2035)

- **Text reads validate UTF-8 and translate universal newlines** (#2033, #2433).
  `fs.read_file` / `pathlib.Path.read_text` route text through the shared io
  decode path (#1791): `\r\n` and lone `\r` fold to `\n` by default (pass
  `newline=""` to disable), and the keyword-only `encoding` (`utf-8` default,
  `ascii`, `latin-1`), `errors` (`strict` default, `replace`, `ignore`) and
  `newline` options are honoured. Invalid input under the strict default raises
  `UnicodeDecodeError` (a `ValueError`); read binary data with `fs.read_bytes`.
  Only `utf-8`/`ascii`/`latin-1` are supported for v1 (other codecs are a
  follow-up); `fs.lines` keeps its byte-validated whole-file split.
- **Writes return the byte count** (#2033). `fs.write_file`, `fs.write_bytes` and
  `fs.append` return `int64` (the bytes written), like `Path.write_text` /
  `write_bytes`. A `close` failure surfaces as `OSError`.
- **`fs.which` returns the joined path, not forced absolute** (#2034), matching
  CPython `shutil.which`: a `PATH` hit is `dir + "/" + cmd`, and a `cmd` with a
  separator returns `cmd` itself. The result is `?str` (`None` when not found).
- **tempfile keyword order** (#2035). `fs.mkdtemp`, `fs.temp_dir` and `fs.mkstemp`
  take `(prefix, suffix, dir)` — consistent with each other — whereas Python's
  positional order is `(suffix, prefix, dir)`. All are recommended **keyword**
  arguments, so the difference only affects positional callers.
- **`fs.mkstemp` / `fs.mkdtemp` return an absolute path** even when `dir` is
  relative (#2035) — a safe superset of CPython, which returns the join as-is.
- **`fs.gettempdir` usability probe** (#2035) approximates CPython's
  create-write-unlink test with `stat` + `access(W_OK|X_OK)`: enough to skip a
  missing `$TMPDIR` and honour `$TEMP` on POSIX, without actually writing a probe
  file. The candidate order otherwise matches CPython.
- **Readable temp files** (#2434, on the io file-object model #1791).
  `fs.temp_file(...)` is now backed by a read+write file handle, so it can be
  read back and sought (`read`/`readline`/`seek`/`tell`), and `binary=True`
  switches to `read_bytes`/`write_bytes` (binary read+write, matching
  `NamedTemporaryFile`). **Divergence:** `fs.temp_file` defaults to **text**
  (`binary=False`, for back-compat with D-0242's str `write`), whereas CPython's
  `NamedTemporaryFile` defaults to binary; pass `binary=True` to match.
  `fs.temporary_file([binary])` is an unnamed auto-deleted temp file
  (`tempfile.TemporaryFile`, binary by default), and `spooled_temp_file(max_size)`
  is an in-memory binary temp file that spills to disk past the threshold
  (`tempfile.SpooledTemporaryFile`). `fs.temp_dir` (the `TemporaryDirectory`
  context manager) is unchanged.
- **The `shutil` archive functions live in a bundled `shutil` module** (epic
  #2442; #2432), not under `fs` as the #2034/#2432 sketch (`fs.make_archive`)
  suggested — see the archive section below. (#2034 originally deferred them;
  they are now provided.)

### `tarfile` / `zipfile` / `shutil` — archive formats (epic #2442; #2439, #2440, #2432, #2441)

Pure-Zap bundled modules (`import tarfile` / `zipfile` / `shutil`, no `zap add`),
built on the existing `gzip` / `zlib` and `fs` / `os` surface. Divergences from
CPython:

- **Home of the archive API.** The shutil archive functions are in a bundled
  **`shutil`** module (`shutil.make_archive` / `unpack_archive` /
  `get_archive_formats` / `get_unpack_formats`) — CPython's own spelling — while
  the earlier shutil-derived *file* helpers stay under `fs` (`fs.copy` /
  `fs.move` / `fs.rmtree` / `fs.which` / `fs.disk_usage`). CPython puts both
  groups in `shutil`; Zap splits them because `fs` is a native module that cannot
  call a bundled one, and the container logic is pure Zap (decisions/stdlib/2432).
- **`close()`.** `TarFile` / `ZipFile` finish with `tf.close()` (the older
  `close_()` remains an alias, #2525). The idiomatic form is the `with` block,
  which needs no explicit call.
- **In-memory archives.** Archives are built in memory and flushed on `close_`
  (so a very large archive is bounded by memory in v1); reads load the whole
  archive. Streaming is a future refinement.
- **`tarfile`:** POSIX `ustar` with **GNU** `L`/`K` long-name/long-link records
  (not PAX) for names/links over 100 bytes; entry types regular/dir/symlink;
  hard links and other special types are read-skipped; `:gz` modes via `gzip`,
  `:bz2` via the `bz2` module (libbz2) and `:xz` via `lzma` (liblzma) (#2441).
  Mode and mtime round-trip.
- **`zipfile`:** STORE + DEFLATE; CRC-32 validated on read; Unix mode round-trips
  via `external_attr`. **mtime is not preserved** — entries carry a fixed
  1980-01-01 MS-DOS timestamp (DOS time is 2-second, zoneless). **zip64 is
  deferred** — entries/offsets > 4 GiB or > 65535 members raise a catchable
  `BadZipFile`. `writestr(arcname, str)` takes text (UTF-8); raw bytes use
  `writebytes(arcname, bytes)` (Zap has no str/bytes overload).
- **`shutil`:** formats `zip`, `tar`, `gztar`, and (since #2441) `bztar`
  (tar+bzip2) and `xztar` (tar+lzma) — all in `get_archive_formats` /
  `get_unpack_formats`. `get_*_formats()` return `list[(name, description)]`
  (CPython's `get_unpack_formats` also lists each format's extensions; Zap v1
  returns the name/description pair). `register_archive_format` /
  `register_unpack_format` (custom registries) are not provided in this first cut.
- **`bz2` / `lzma` (#2441).** One-shot `bz2.compress(data, compresslevel=9)` /
  `bz2.decompress(data)` and `lzma.compress(data, preset=6)` / `lzma.decompress(
  data)`, over libbz2 / liblzma. Divergences: a corrupt / truncated stream raises
  `ValueError` (not CPython's `OSError` / `lzma.LZMAError`); v1 is one-shot only
  (no `BZ2Compressor` / `LZMAFile` streaming objects, no `bz2.open`); a bz2 buffer
  over 4 GiB is unsupported (libbz2's 32-bit one-shot API).
- **Security (all extract paths).** `extract` / `extractall` / `unpack_archive`
  reject any member whose resolved path escapes the destination (`..`
  traversal, absolute names, drive-letter names) and any tar symlink whose
  target escapes; members are validated up front so a hostile entry writes
  nothing (fail-closed).

---

## Parity backlog

The ongoing CPython-vs-Zap parity pass is tracked in `zaplang-io/zap` as
**#593–#613**. The items most relevant to this document: qualified value
patterns and set displays are already shipped; `not in` (#593), chained
assignment (#594), element `del` (#595), generator expressions (#596), starred
call args (#597), `*`/`**` unpacking in displays (#598), multiple `for`/`if`
in comprehensions (#599), walrus `:=` (#600), `**kwargs` (#601), positional-only
`/` (#602), `as` sub-patterns (#603), `raise ... from` (#604), bare `raise`
re-raise (#657), `except*` group handling (#605), type aliases
(#606), and set graduation/constructors (#608/#609) are shipped; anonymous union
types (#607) brings the surface closer to Python. The deferred/planned items (#610–#613, #66/#30) are listed above.

## XML documents (#2106)

ElementTree's content parser is available as `xml.fromstring` and
`xml.parse`. Use `xml.parse_file` for a path. Zap preserves raw tag prefixes
and ordered declarations, and absent text is `""`. Depth is capped at 256
elements. Compact output uses `<tag/>`. Pull parsing supports the same byte
encodings and declaration aliases as whole-document parsing. In
`retain_tree=False` mode, the root releases completed direct children and
their end events still carry complete records.

`xml.ParseError` is a `ValueError` that carries a code and position.
Zap's wording and exact locations can differ from Expat. A literal
`encoding="unicode"` selects text for `tostring` and `tostringlist`.

`ElementTree` search and traversal delegate to its optional root and raise
`ValueError` on an empty tree. Parse and write use `stream=` for borrowed
binary objects. `XMLParser.feed` takes bytes and `feed_text` takes decoded
text, and one parser never mixes them. `encoding=` overrides the declared
codec, and an unknown name raises `LookupError` at construction. A typed
target receives an element snapshot at start and returns an element at close.
Namespace callbacks come from a separate `namespace_target=` object.
`TreeBuilder` calls comment and PI factories only for retained nodes. Pull
namespace end events carry the binding.

`canonicalize` returns a string even when writing to its optional
`TextWriter`. It preserves literal markup characters in comment and PI data
and trims only XML whitespace with `strip_text`. The supported profile covers
comment inclusion and prefix rewriting. See the [XML guide](XML.md) for
examples, the supported encoding names, and links to the follow-ups.
