# Zap — Decision Log (ADR)

A running record of locked language/implementation decisions and *why*. New
decisions get a new numbered entry; superseded ones are marked, never deleted.
This file exists so settled questions are not re-litigated — the single biggest
time sink in language projects.

> **Frozen / cutover.** This file is the historical decision log,
> **`D-0001…D-0243`**. Going forward, **new decisions are per-file ADRs under
> [`decisions/`](decisions/)** — one file per decision, keyed to the governing
> issue/PR number (see [`decisions/README.md`](decisions/README.md) and
> [`decisions/tooling/1089-decisions-as-per-file-adrs.md`](decisions/tooling/1089-decisions-as-per-file-adrs.md)).
> That removes the tail-append conflicts and the hand-allocated-`D-####`
> collisions that made this single file a bottleneck as contributor count grew.
> In-flight PRs that already added a `D-####` here are **grandfathered**; the
> exact moment new entries stop landing in this file is the maintainer's call,
> made once the open-PR wave drains. Existing entries are **never** moved or
> deleted — this stays the authority for `D-0001…D-0243` and the supersession
> relationships recorded before the cutover.

For the current OS environment and filesystem contracts, see the
[environment decision](decisions/stdlib/1777-os-environment.md) and
[directory API decision](decisions/stdlib/1779-os-directory-surface.md).

Status legend: **Locked** · **Proposed** (baked into docs, pending confirmation)
· **Open** · **Superseded**

_Last updated: 2026-11-18_

---

## Amendments & supersessions index

A decision is **never deleted**; when a later decision changes it, the older entry is
marked in place and the pair is listed here so the whole override map is visible at a
glance. A reader on any single decision should also check this table for a newer
governing decision. `★` = status banner added in the 2026-11-16 consistency pass
(#359383); the rest were already marked inline in their entries.

| Governing (newer) | What it changes | Affected (older) |
|---|---|---|
| [#1838](decisions/stdlib/1838-fractions-parity.md) | Fraction compatibility, canonical representation, exact rounding and typed errors | [#982](decisions/stdlib/982-fractions-exact-rational.md) |
| [#1824](decisions/stdlib/1824-statistics-parity.md) | Statistics iterable inputs, typed selections and errors, and exact arithmetic | D-0243 |
| [#1849](decisions/stdlib/1849-decimal-parity.md) | Decimal compatibility, exact integer promotion, immutable keys, bounded alignment and special values | [#981](decisions/stdlib/981-decimal-exact-base10.md) |
| [#1814](decisions/stdlib/1814-random-parity.md) | Python-style random calls and instances, typed PCG64 overloads, and value-safe selection | D-0056, D-0133, D-0189 |
| [#1881](decisions/stdlib/1881-time-parity.md) | Time clocks, sleep validation, durations, and calendar parity | D-0056 |
| [#1897](decisions/stdlib/1897-logging-parity.md) | Typed logging, logger hierarchy, handlers, records, and configuration | D-0056 |
| [#1923](decisions/stdlib/1923-base64-parity.md) | Base-N codecs, decoder validation, and typed input errors | D-0056, D-0133 |
| [#1931](decisions/lang/1931-binary-hex-methods.md) | hex methods and whitespace-aware binary constructors | D-0056 |
| [#1932](decisions/stdlib/1932-hex-separators-and-buffers.md) | grouped hex encoding and bytes-like inputs for the hex codecs and crypto aliases | D-0056, D-0133 |
| [#1933](decisions/stdlib/1933-hash-parity.md) | Opaque hash objects, digest inputs and keywords, SHA-3/SHAKE, and named and file digests | D-0056, D-0133, D-0199 |
| D-0188 ★ | `eigvals` returns `array[complex]` (was `list[complex]`, a stopgap); general-matrix `eig` implemented (was deferred) | D-0185 |
| D-0182 | drops the `ZAP_NO_BLAS` build opt-out | D-0179 |
| D-0181 | implements the matmul own-vs-BLAS auto-dispatch policy | D-0173 |
| D-0163 | extends "never hold a thread-local's address across a park" to **every** runtime thread-local (fresh accessors) | D-0160 |
| D-0161 | supersedes the per-switch `set_bottom` mechanism (stack-bottom never moves; scan-time `sp` corrector) | D-0117 |
| D-0160 | removes the `x86_64`-only gate on the `-O2` runtime default | D-0157 |
| D-0157 | compiles the runtime TU at `-O2` by default (D-0152 left it `-O0`) | D-0152 |
| D-0142 | scope-timeout **severs** a non-draining child; `_exit` is signal-only (supersedes the `grace` hard-exit / hang) | D-0094 |
| D-0141 | specifies DRF-SC: the happens-before edge set + SC-only atomics (was "formal spec later") | D-0034 |
| D-0140 | amends point 4 — a mutable non-`@shareable` module global is a hard error (`ZAP3019`) | D-0112 |
| #608/#609 (epic #614 D16/D17) ★ | `set` graduated Experimental→Stable (DECISIONS §4.4 summary synced to `docs/STABILITY.md`) | D-0076 |
| D-0138 ★ | Phase-2 float-key ruling is **reject-`NaN`**, not the canonicalize-`NaN` D-0137 tentatively recommended | D-0137 |
| D-0128 ★ | the residual preempt window is closed at the source (monitor gates `SIGURG` on STW) — supersedes D-0120's "benign window" reasoning | D-0120 |
| D-0115 | implements `@cache` (supersedes its deferral) | D-0109 |
| D-0090 | rejects top-level executable statements (supersedes the original top-level execution wording) | D-0021 |
| D-0065 | renames the prelude optional enum `Option[T]` → `Optional[T]` | D-0064 |
| D-0064 (I#170 update) ★ | built-in-collection re-skin as user generics **DECLINED**; they stay special-cased (reverses point X / override #3's "re-skinned … not permanent") | D-0064 point X |

---

## D-0001 — Language name & file extension
**Status:** Locked
The language is **Zap**; source files use the **`.zap`** extension (`.z` may be
accepted as a short alias). One authoritative living spec (`SPEC.md`).

## D-0002 — Surface syntax: Python-like
**Status:** Locked
Indentation-based blocks, `def`, `if/elif/else`, `while`, `for x in range(...)`.
Readability of Python is a primary goal (target users: Python devs who need
performance).

## D-0003 — Declarations are type-first
**Status:** Locked
A declaration is *exactly* one of:
- `TYPE name = expr`  (e.g. `int64 count = 0`)
- `auto name = expr`  (inferred, still statically typed)

Reassignment is `name = expr` (no redeclaration). Name-first (`count: int64 = 0`)
was explicitly rejected. Type keywords are reserved and cannot be identifiers.

## D-0004 — Static typing with inference by default
**Status:** Locked
Statically typed underneath; `auto` + local inference make it *feel* dynamic.
Public function signatures should be explicit; inference is local.

## D-0005 — Default integer type & overflow
**Status:** Locked
Default inferred integer is **int64**. Integer overflow **wraps** (two's
complement). (A checked-arithmetic opt-in may be added later.)

## D-0006 — Mutability: mutable by default
**Status:** Locked
Bindings are reassignable by default; `const` marks immutable.

## D-0007 — Error handling: unchecked exceptions
**Status:** Locked
Python/C#-style **unchecked** exceptions. `raise` throws; built-in faults
(divide-by-zero, index-out-of-range, `None` access) also throw. `try`/`except`
handles them **optionally** — never forced (no checked exceptions, no `throws`).
Uncaught exceptions unwind to the top and terminate with a stack trace.
Keyword is **`except`** (Python-style), with `finally`; see D-0029.

## D-0008 — Concurrency: coroutines + channels
**Status:** Locked
CSP-style lightweight coroutines + channels + an M:N scheduler (Go model).
Zap ships its own scheduler and green-thread runtime; this constrains Go-library
interop (see D-0012). Launch keyword is `spawn` (D-0013). Channels D-0031, sync
D-0032, cancellation D-0033, memory model D-0034.

## D-0009 — Implementation stack: Rust + LLVM, Boehm GC first
**Status:** Locked (direction)
Compiler in **Rust**; codegen via **LLVM**. **Boehm (conservative) GC** for v1;
move to a precise Immix-style GC once the language stabilizes.

## D-0010 — Regex: Perl-style literals, PCRE2 engine
**Status:** Locked
First-class literals `m/.../` and `s/.../.../`, plus `=~`/`!~` and the `~=`
in-place substitution shorthand. `m`/`s` prefix always required (bare `/` is
always division). `s///` returns a copy. Captures via a returned match object
(no magic globals; coroutine-safe). Engine: PCRE2. See
`design/0001-perl-regex.md`.

## D-0011 — Built-in N-D numeric arrays with SIMD
**Status:** Locked (design) / incremental implementation
Built-in dense numeric array type (`array[T]` / tensor) with a **shape**,
distinct from `list[T]`. Full N-D is the target, built incrementally (1-D → N-D).
The supported Experimental subset is specified in SPEC §15 (I#476): flat
literal construction, four dtypes, `+`/`-`/`*`, scalar broadcasting, `len`/`sum`,
and contiguous views. Unsupported forms are diagnosed; unequal lengths raise
`ValueError`. `list[float]` is supported (I#569, D-0100); float dict **values**,
`heap`, and `channel` elements are supported (I#800 Phase 1, D-0137); float dict
**keys** and `set` members remain unsupported pending a `NaN`/`-0.0` hash ruling
(I#800 Phase 2), as do float fields of tuple/struct values; `array[f64]` remains
supported.
Element-wise operator overloading, broadcasting, NumPy-style slicing (slices are
**views**, D-0030). SIMD via LLVM vector ops layered on `vec[T,N]`. See
`design/0002-arrays.md`.
**Dtype promotion (#49):** mixed-dtype element-wise ops promote on the lattice
`bool < uint8 < i64 < f64` (`i64 + f64 -> f64`); arithmetic never yields `bool`
(`bool + bool -> uint8`, Python `bool`-as-`int`). Scalars are **weak** (NumPy
NEP 50): an int scalar keeps the array dtype (`uint8 + 1` stays `uint8`), only a
float scalar forces `f64`. Dtypes shipped: `f64`, `i64`, `uint8` (image data,
1-byte), `bool` (masks, 1-byte); integer-array arithmetic wraps per D-0005
(`uint8` mod 256). `f32`/`i32` dtypes remain deferred.

## D-0012 — Interop: Python-first, C later
**Status:** Locked
v-plan does **Python runtime interop only** (embed CPython). **C FFI deferred**;
once added it becomes the general bridge to all languages (incl. Go via
`c-shared`). Direct Go-library `import` is not a goal. See
`design/0003-python-interop.md`.

## D-0013 — Coroutine-launch keyword: `spawn`
**Status:** Locked
Coroutines are launched with **`spawn`**: `spawn worker(ch)`. Operand must be a
call. **Fire-and-forget** to start (statement, no handle); coordination via
channels + sync primitives (D-0032) and structured concurrency (D-0033). Chosen
over `go`, `spark`, `launch`, `start`, `fork`, `co`.

## D-0014 — Nullability: `None`
**Status:** Locked
Python-style `None`, applicable to **reference types** (`str`, `list`, `dict`,
`array`, `struct` instances, interfaces). Value scalars (`int64`, `f64`, `bool`,
…) are **not** nullable. Member access / method call on `None` throws (D-0007).

## D-0015 — User-defined types: structs + methods, no inheritance
**Status:** Locked — method syntax locked (D-0050); value structs added (D-0051)
Composite types are **structs** (data) with **methods**. **Composition only —
no inheritance, no classes.** Go-style. Method-definition syntax is locked
**inline** (D-0050). A performance-oriented opt-in **`value struct`** value type
is added by **D-0051** (plain `struct` stays a reference type, D-0023). **Full OO
(classes + inheritance) remains deferred** — tracked, not under active
consideration.

## D-0016 — Interfaces: structural, compile-time checked

Aggregate fields that retain an interface value own a traced heap copy of its
`{data, itable}` pair (#2419). Copying the pair preserves the concrete object's
identity across factory returns and field reassignment.

**Status:** Locked
Interfaces are **structural** and satisfied **implicitly** by any struct whose
method set matches — but conformance is **checked at compile time**. Using a
struct where an interface is required, when a method is missing or misspelled,
is a **compile error**. **Rationale:** typo-class bugs are the worst to catch at
runtime; compile-time checking eliminates them. (Supersedes the earlier
"missing methods throw NotImplemented at runtime" idea.) An optional explicit
`impl Interface for Struct` declaration may be offered for clearer error
locations.

### Amendment (#731) — enums conform to interfaces, both tiers
**Status:** Locked (maintainer ruling).
Structural conformance applies to **any type with the method set**, not structs
only. Originally conformance was checked against the struct method table alone,
so an `enum` that declared every method an interface required still failed
(`error[ZAP4001]`, surfaced by #707). The rule is now uniform and Go/Rust-like:
**any `struct` or `enum` whose method set matches the interface conforms**, and
either is usable as an interface value. This covers **both enum tiers** (D-0018
tier-1, D-0046 tier-3) and composes with interface refinement (D-0139/#806): an
enum must provide the interface's own methods *and* every refined supertype's.

Representation (the interface value stays the `{data, itable}` fat pointer of
D-0016 / design/0006 §2.4; only the `data` word's provenance differs):

- **Tier-3 (data-carrying)** enums lower to a tagged struct (D-0046), so a tier-3
  enum conforms and boxes *exactly like a struct*: its existing tagged-struct
  pointer is the `data` word and its methods (`{Enum}__{m}`, D-0047/#429) are the
  itable slots. No new mechanism.
- **Tier-1 (unboxed-integer)** enums have no pointer identity, so conforming one
  requires **boxing the scalar tag** into a small heap cell
  `{Enum}$box = { $tag:i64 }`; that cell's pointer is the `data` word. Dispatch
  goes through per-method **thunks** `{Enum}$box__{m}` placed in the itable: each
  reloads the tag and tail-calls the real `{Enum}__{m}(self)` (whose `self` is the
  backing integer, by value). Lowering tier-1 enum methods at all is new here —
  previously any tier-1 enum method call was unlowered (`ZAP6001`); a direct
  `value.method()` call now works too, not only dispatch behind an interface.

**`is`-identity.** `is`/`is not` on an interface value is a *compile error* at the
surface (ZAP4073, D-0110 — an interface value is a fat-pointer value type with no
distinct identity; use `==`). Under the hood, **each widening of a tier-1 enum
boxes afresh**, so two widenings of the same member never share a box and carry no
preserved identity — matching the surface rule that there is no observable `is`
identity to rely on. A tier-3 enum behind an interface keeps its instance pointer,
like any reference value. Use `==` for value equality.

**GC / memory model (D-0009, D-0140/D-0141).** The tier-1 box is a normal GC
object (`zap_alloc_typed` with the box's struct descriptor): a **pointer-free
leaf**, so the precise collector traces it trivially, and it is rooted
transitively through the fat pointer exactly as a value-struct box is (I#75/D-0051).
Its single tag field is written once at construction and never mutated, so it adds
**no shared mutable state** — consistent with the tier-1 no-UB model (D-0140) and
needing no new happens-before edge (D-0141). Cross-refs: D-0016, D-0046, D-0047,
D-0051, D-0124 (#707 rendering), D-0110 (#611 `is`), D-0140/D-0141; tickets
#429/#449 (enum methods), #707 (interface-value rendering), #731.

**Interface-typed collection elements (#829, I#84, resolved).** A concrete
conformer stored into an *interface-typed collection element* (`list[Iface]`, a
`dict` value) is widened into the `{data, itable}` fat pointer (as for a binding)
and the fat pointer is then **heap-boxed**: a uniform one-word collection cell
cannot hold a two-word stack-inline fat pointer without dangling, so the cell
holds a stable pointer to a heap copy of the pair. The copy is GC-safe — its
`data` word is a heap pointer the tracer follows and its `itable` word is a
static global the precise tracer skips as a non-heap pointer. (A struct *field*
of interface type needs no box: it is laid out inline-in-aggregate.) This holds
uniformly for struct conformers and both enum tiers.

*Sema admission (#831, resolved).* Type-checking admits the same
`struct`/`enum → interface` coercion **element-wise at collection VALUE
positions** — a `list`/`array` element and a `dict` **value** — exactly where
`assignable` already permits collection covariance (the scalar
`list[int32] → list[int64]` rule), using the identical structural `conforms`
check (including transitive refined supertypes, D-0139). It is not an interface
special case: the covariance recursion routes through the same
coercion-checking path, so an element widens by any rule already allowed, and it
nests (`list[list[Iface]]`). **Keys stay exact.** A `dict` key and a `set`
member are hash positions and an interface value is unhashable, so a conformer
there is still rejected; only value positions gain the coercion. Channels are
invariant (no element covariance), so they are unaffected. A heterogeneous
collection *literal* whose distinct element types the checker joins to
`Unknown` (`[Tri(), Quad()]`) is re-verified element-by-element against the
declared interface, so it is admitted by real conformance while a literal
holding a non-conformer (`[Bad(), Other()]`) is a clean `ZAP4001` at the binding
instead of a later lowering failure.

**Refined-supertype dispatch on an interface value (#830, D-0139, resolved).** An
interface's dispatch table (itable slot order) is its own methods first
(declaration order), then every method inherited from its transitive refined
supertypes, in supertype declaration order, each method name once. A method call
on an interface value resolves its dynamic slot by searching this same list, so
an inherited supertype method (`Named.name` called on a `Ranked` value) dispatches
to the slot the itable laid out for it. The order is a property of the interface,
not the concrete type, so it is stable across all conformers (struct, tier-3, and
tier-1 enum alike).

## D-0017 — Generics: yes, monomorphized, staged
**Status:** Locked (design) / staged implementation
User-defined generics (`def map[T, U](...)`, generic structs) via
**monomorphization** (specialize per type — fits perf goals + LLVM). Built-in
generic containers (`list`/`dict`/`array`) ship first; user generics follow. The
grammar reserves generic syntax from the start so adding user generics later is
additive, not a breaking change.

## D-0018 — Enums: tier 1 now; sum types later
**Status:** Locked (tier 1) — tier 3 now locked by D-0046
**Tier 1 now:** named-constant enums — a distinct type backed by int, optional
explicit values, `.name`, iterable (`enum Color: RED, GREEN, BLUE`). Repeated
values are aliases: the first declaration is canonical for `.name` and iteration
visits each distinct value once in first-declaration order. An enum with `pass`
has no members and iterates zero times.
**Tier 3 (data-carrying variants / Rust-style sum types) + `match` destructuring**
are now locked in **D-0046** (the `match` statement itself was locked earlier in
D-0040).

## D-0019 — Numeric types: signed tower + unsigned ints; bigint, complex, tuples
**Status:** Locked; bigint and complex implemented for native codegen; unsigned
integers reintroduced and implemented by #552 (the clause below amends the
original "all integers signed" wording).
The signed tower is `int32`, `int64` (default `int64`), plus **`bigint`**
(arbitrary-precision signed integer) and **`complex`** (pair of IEEE-754
doubles, with imaginary-suffix literals and complex arithmetic). Provide
**tuples**. **No type aliases** (they hurt cross-project readability).

### Amendment (#552) — unsigned integer types
The original decision deferred unsigned integers to "interop + array dtypes
only". #552 reintroduces them as **first-class scalar types**, because the C FFI
epic (#539, `@repr(c)` #542, #544) and array dtypes (`uint8` image data) need
real unsigned semantics, not casts-and-prayers. This amends — does not revoke —
the signed-tower default: ordinary Zap code stays signed; unsigned types are the
deliberate systems/interop surface (Python has no unsigned ints, so they are not
reached by accident).

Surface (minimal, purpose-driven):

- **Widths:** `uint8`, `uint16`, `uint32`, `uint64`, each with a short `uN`
  spelling (`u8`/`u16`/`u32`/`u64`) mirroring `int32`/`i32`. All are reserved
  type keywords.
- **`usize`** is the single canonical **pointer-width** unsigned type (64-bit on
  the supported x86_64/aarch64 targets). It is the name used for a size/count at
  the C boundary. **`size_t` is NOT a Zap type or alias** — it is only the C
  *mapping target* that `@repr(c)` (future #542) will map Zap `usize` onto.
  Introducing a `size_t` alias of `usize` would violate the "no type aliases"
  clause above, so it is deliberately excluded. *(Flagged for maintainer.)*

Four semantic decisions (defaults chosen for C-interop consistency; **flagged
for the maintainer to confirm/lock**):

1. **Overflow = wraparound.** Unsigned arithmetic is two's-complement modular
   (wraps, never traps), matching C and Zap's existing signed arithmetic (which
   already wraps — plain LLVM `add`/`mul`, no `nsw`). Zero overhead; the natural
   choice for the FFI driver. A checked/trapping opt-in is a possible follow-up,
   not the default.
2. **Mixed signed/unsigned is rejected (explicit conversion required).** There
   is **no implicit** signed↔unsigned coercion; combining a concrete signed and
   a concrete unsigned operand in one arithmetic / comparison / bitwise
   operation is a compile error (`ZAP4015`). Convert one side first (`uint64(x)`
   / `int64(x)`). An untyped integer literal still adapts to an unsigned context
   (`uint8 x = 5`, `x + 1`). Implicit *widening* is allowed only up the
   fixed-width unsigned tower (`uint8`→`uint16`→`uint32`→`uint64`,
   zero-extend); `usize` takes part in **no** implicit conversion (its width is
   platform-dependent), so every `usize` conversion is explicit.
3. **`size_t` at the FFI boundary only; `usize` canonical** (see above).
4. **Printing & out-of-range conversions.** Unsigned values print as unsigned
   decimal — no phantom sign, and a `uint64` above `INT64_MAX` prints its true
   magnitude (`18446744073709551615`); `repr == str`. Conversions use C cast
   semantics: `uintN(x)` zero-extends / truncates / reinterprets modulo 2^N
   (`uint8(-1) == 255`, `uint8(300) == 44`), float→unsigned is `fptoui`, and a
   same-width reinterpret (`int64(u)` / `uint64(i)`) keeps the bit pattern (so
   `int64(uint64(-1)) == -1`). There is **no literal suffix** — conversions are
   the only way to produce an unsigned value, keeping the surface Python-readable.
5. **Unsigned subscript indices never count from the end.** A signed index
   sign-extends, so a negative value is a from-the-end index (`xs[-1]`, D-0025).
   An unsigned index zero-extends, so it is non-negative by construction and is
   **never** read as from-the-end — even a `uint64`/`usize` above `INT64_MAX`,
   whose bits are identical to a signed negative index. Such an overflow exceeds
   any possible length, so it raises a catchable `IndexError`, not a silent
   wrap. (`uint8`/`uint16`/`uint32` fit in `[0, 2^32)` and are inherently safe;
   only the 64-bit widths are guarded, via the runtime `zap_uindex` clamp.) This
   keeps `uintN(-1)` and other high unsigned values honest at the subscript.

Arithmetic promotes to `uint64` and wraps modulo 2^64, exactly mirroring the
signed tower's promotion to `int64`: a narrower unsigned result comes from an
explicit `uintN(...)` cast (so `uint8(200) + uint8(100)` is `300` at `uint64`
width, and `uint8(uint8(200) + uint8(100))` is `44`). `/` is true division
(float result) for unsigned as for signed; `//` and `%` are a plain `udiv`/`urem`
(floor == truncation for non-negative operands). Collection/channel *elements* of
an unsigned type stay unsupported for now (dense bytes have `array[uint8]`); the
scalar surface is what the FFI epic needs. Implemented across lexer, sema
(`ZAP4015`), ZIR lowering (unsigned op selection; the `zap_uindex` subscript
guard), codegen (`udiv`/`urem`, unsigned `icmp`, `lshr`, `zext`/`uitofp`/
`fptoui`) and the runtime (`zap_u64_to_str`, `zap_udiv`/`zap_umod`/`zap_upow`/
`zap_ushr`, `zap_uindex`).

## D-0020 — Numeric conversions: implicit widening, explicit narrowing
**Status:** Locked
Widening conversions are **implicit** (`int32→int64`, `int→float`). Narrowing
conversions that can lose data (`int64→int32`, `float→int`) require an
**explicit** conversion (e.g. `int32(x)`). **Rationale:** silent narrowing is a
classic bug source. The unsigned tower (#552, D-0019 amendment) follows the same
rule — implicit widening up `uint8`→`uint64`, explicit for narrowing — and
additionally treats any **signed↔unsigned crossing** as explicit-only (a mixed
operation is `ZAP4015`); `usize` converts only explicitly in both directions.

## D-0021 — Execution model: `def main()` entry point
**Status:** Locked; original top-level execution wording superseded by D-0090
A compiled program runs from `def main()`. Executable statements at module
scope are rejected in both entry and imported modules (D-0090); a bare,
non-f-string module docstring is permitted (D-0041). The parser still accepts
statements in module position, but that is not an execution promise. Because
Zap is AOT-compiled as a whole program, **no forward-declaration is required**
— definitions may follow uses.

## D-0022 — Truthiness: Python-falsy and strict bool
**Status:** Locked
Both are allowed: Python-style truthiness (empty/zero/`None` are falsy) in
boolean contexts, *and* strict `bool`.

## D-0023 — Value vs reference semantics
**Status:** Locked
**Scalars** (`int*`, `f*`, `bool`, `char`) pass/assign **by value** (copied).
**`list`, `dict`, `array`, and `struct` instances are reference types** (shared;
passed by reference). `str` is immutable so the distinction is unobservable.
(Note: this is the *opposite* of Go, where structs are value types — a
deliberate choice for Python-like feel.)
An opt-in **`value struct`** (D-0051) provides C-like value semantics for hot
aggregates; a plain `struct` stays reference-typed as above.

## D-0024 — Division and equality
**Status:** Locked
`/` is **true division** (float result), `//` is **floor division**
(Python-style). `==` is built-in for scalars and strings; **collections and
user types implement their own equality** (no automatic deep equality).

## D-0025 — String model: immutable UTF-8
**Status:** Locked
`str` is **immutable, stored as UTF-8**. `s[i]` and slicing are **codepoint**
based (Python semantics) with an **ASCII fast path** (O(1) when ASCII, O(n)
fallback for non-ASCII); iteration yields `char` (a Unicode scalar). A separate
**`bytes`** type holds raw bytes. Because strings are immutable, **string slices
are cheap views** over the shared buffer.

## D-0026 — Ergonomics: f-strings, comprehensions, generators, lambdas
**Status:** Locked
- **f-strings** for interpolation (`f"{x} items"`).
- **Comprehensions** (list/dict; set if a set type is added).
- **Generators** via `yield`.
- **Lambdas**, Python-style (`lambda x: x + 1`).
- **Python-style slicing** (`a[1:3]`, `a[::2]`).

## D-0027 — Resource cleanup: `with` + `try/finally`
**Status:** Locked
Cleanup is done with **context managers (`with`)** and **`try/finally`**
(Python-style). **No Go-style `defer`.** `finally` runs during exception
unwinding (D-0007).

## D-0028 — Modules & visibility
**Status:** Locked
**Python-like modules:** one file = one module; a directory = a package.
**Python-like `import` + aliasing** (`import x as y`). **Visibility:** everything
is public **except** names beginning with `_`, which are private — and, unlike
Python's honor system, this is **enforced** at compile time (external access to
`_name` is an error).

## D-0029 — Error-handling shape
**Status:** Locked
Python-like `try` / `except` / `raise` / `finally`, with a Python-like exception
hierarchy (user-defined exceptions subclass a base). Resolves the D-0007
keyword question → **`except`** (not `catch`).

The built-in hierarchy and typed dispatch are specified in SPEC §10. Exception
objects carry their runtime type identity and message; `except E` matches `E`
and its subclasses in source order. `Cancelled` is a `BaseException` outside
`Exception`, so ordinary `except Exception` handlers do not swallow
cancellation.

## D-0030 — Slicing semantics: list copies, array views
**Status:** Locked
Python-style slice syntax everywhere. **`list[T]` slices are copies** (Python
semantics). **`array[T]`/numeric slices are views** (NumPy semantics — share the
buffer; mutating a view mutates the parent; the parent buffer is kept alive by
the GC). Amends the open issue in `design/0002-arrays.md`.

## D-0031 — Channels: unbuffered default, optional buffer, `select`
**Status:** Locked
`channel[T]()` is **unbuffered** (rendezvous: send blocks until received).
`channel[T](capacity)` is **buffered** (send blocks only when full). Plus
`close(ch)`, comma-ok receive (`v, ok = <-ch`), and a **`select`** statement to
multiplex. Default to unbuffered; use buffered only to decouple producer/consumer.

## D-0032 — Sync primitives
**Status:** Locked
Channels + `select` are the idiom ("share memory by communicating"). Standard
toolbox: **Mutex, RWMutex, WaitGroup, atomics, Once.** `WaitGroup` matters
because `spawn` is fire-and-forget (D-0013) — it is the primary "wait for these
coroutines to finish" primitive; results flow back over channels.

The implemented sync object API, cancellation and failure contracts,
readers-writer locking, and Python-shaped queues are recorded in the
[sync and queue parity](decisions/stdlib/2060-sync-parity.md) decision for #2060.

## D-0033 — Cancellation: structured concurrency
**Status:** Locked (model) — surface resolved by D-0044
Child coroutines are **scoped** to a parent; leaving the scope awaits/cancels
children, so no coroutine is leaked and cancellation propagates automatically
(Swift/Kotlin/trio style, chosen over Go's `context`). The surface syntax (the
`scope:` block, detached spawn, and failure policy) is now locked in **D-0044**.

## D-0034 — Memory model: DRF-SC
**Status:** Locked (principle)
Data-race-free programs behave **sequentially consistently**; synchronization is
established by channel ops and sync primitives. **Data races are bugs**, ideally
caught by a race-detector tool (Go/Java/C++11/Rust family). **Specified in
D-0141** (the happens-before edge set, `scope:`-join, SC-only atomics, and the
bounded-race guarantee); this principle stands.

## D-0035 — Package/dependency manager: Cargo/Go-modules style
**Status:** Locked (direction) — concrete design in D-0052
One official, bundled tool with a **manifest + lockfile + semver** and
reproducible builds (Cargo/Go-modules style), under **Python-like import
syntax**. Explicitly **not** pip/PyPI's model (dependency-hell, bolted-on
isolation). Concrete design (manifest, resolver, distribution, `zenv`) locked in
**D-0052**.

## D-0036 — Decorators / annotations
**Status:** Locked (design) — v1 scope; user macros staged
Unified `@`-syntax metaprogramming in two kinds, applicable to **functions,
methods, structs, fields, variables, and parameters**:
- **`annotation`** — declarative metadata (declared like a struct), read by
  compile-time codegen or runtime reflection (e.g. `@Column(name="id")`).
- **`decorator`** — behavioral/generative, with a `before`/`after` convenience
  form and a general `wrap`; may take arguments (e.g. `@retry(times=3)`).

**Compile-time-first** — decorators run at compile time and generate real,
type-checked code with **zero runtime cost** (`@derive`, `@validate`,
`@default`, `@cache`); annotations are **also** queryable via optional
**runtime reflection** for dynamic frameworks. Field/variable targets are the
key capability Python lacks (enables pydantic-style declarative structs with no
runtime cost). Multiple decorators stack bottom-up. Generated code is always
inspectable via **`zap expand`** (the antidote to "annotation magic").

**Rationale:** with no inheritance (D-0015), decorators/derive are Zap's primary
cross-cutting-reuse mechanism; compile-time codegen is the only version
consistent with the performance goal and the "catch at compile time" ethos
(D-0016). **v1 ships** the syntax, annotations + reflection, the built-in
decorator set, behavioral decorators, and `zap expand`; **user-defined
compile-time macros** are the hardest piece, targeted for v1 or an immediate
fast-follow. See `design/0004-decorators.md`.

## D-0037 — Canonical formatter
**Status:** Locked
A single canonical formatter (`zap fmt`) enforcing **Python-style** formatting
(one true style, gofmt-spirit); no options. It reuses the parser and comment
trivia (#225) and refuses to format source that does not parse. Guarantees:
**idempotence** (`fmt(fmt(x)) == fmt(x)`), AST-preservation, and comment
preservation.

Style specifics pinned (I#157/A2, #226; full spec in `docs/FORMAT.md`):
- **Indentation:** 4 spaces (per D-0041).
- **Max line width:** 88 columns.
- **Strings:** prefer double quotes; fall back to single only to avoid escaping;
  triple-quote values containing a newline; prefixes lowercased, ordered r/b/f.
- **Blank lines:** collapse to ≤2 between top-level items, ≤1 inside blocks and
  between type members; none at a block's start.
- **Trailing commas:** added when a call/collection/signature is wrapped across
  lines; absent when it fits on one line. Wrapping is **width-triggered**; a
  Black-style magic trailing comma is **not** adopted in this slice (a comment
  inside a collection does force a wrap so it keeps its place).
- **Imports:** one module per `import` line (the comma-list/grouped forms, D-0052,
  normalize to this); import **ordering is not rewritten** in this slice
  (deferred, to protect comment attachment).
- **Comments:** preserved in place; standalone on their own line, trailing glued
  with two spaces before `#`; one space after `#` (except `#!`/`#:`); column
  alignment not preserved.

`zap fmt --check` is the non-writing CI mode (D-0037 fmt-gate, #227).

## D-0038 — Function arguments: defaults, keyword calls, variadics
**Status:** Locked
- **Default arguments:** syntax `TYPE name = expr` in the parameter list (reads
  like a declaration). Required params precede defaulted ones.
- **Keyword arguments:** any parameter may be passed by name; at a call site
  positional args precede keyword args. Parameter names are therefore part of
  the public API (renaming is a breaking change).
- **Default evaluation is per call** — a fresh value each time, so mutable
  defaults (`[]`, `{}`) are safe. This deliberately avoids Python's
  evaluate-once-at-definition-time bug. (Impl: an omitted argument is filled
  with the default expression at the call site; callers pick up a changed
  default on recompile.)
- **Variadics:** homogeneous, Java-style `TYPE... name`, received as a
  `list[TYPE]`.
- **`**kwargs`** (arbitrary named arguments) is **deferred** — it fights static
  typing, and keyword args + defaults cover the common cases. See
  OPEN-QUESTIONS.

## D-0039 — `do`/`while` loop
**Status:** Locked
A bottom-tested loop whose body runs once before the condition is tested
(Python has none):

```python
do:
    line = read()
    process(line)
while line != ""
```

The trailing `while condition` (no colon, no block) closes the `do:` block.

## D-0040 — `match`/`case` structural pattern matching
**Status:** Locked
Python-3.10-style **structural pattern matching** as a statement (not a plain
switch). Supported patterns: literals; capture (a bare name binds); wildcard
`_`; or-patterns (`a | b`); guards (`case p if cond:`); sequence/tuple
(`[a, *rest]`, `(x, y)`); struct (`Point(x=0, y=y)`); mapping (`{"k": v}` — may
be staged). Bare names capture-and-bind (Python semantics) — to match a known
constant use `_`/a qualified name, not a bare name.

**One upgrade over Python:** for `enum`/sum-type scrutinees the compiler performs
**exhaustiveness checking** — a `match` that omits a variant and has no `_` is a
compile error (fits the compile-time-safety ethos, D-0016; ideal for matching
AST nodes). Non-enum scrutinees follow Python (no match = no-op; `_`
recommended). Statement form now; an expression form (`auto x = match ...`) may
come later. Extends naturally to data-carrying enum variants when those land
(tier 3; see OPEN-QUESTIONS).

## D-0041 — Lexical conventions (Python-style)
**Status:** Locked
Adopt Python's lexical conventions throughout:
- **Integer literals:** decimal `42`; hex `0x2A`; octal `0o52`; binary
  `0b101010`; `_` digit grouping (`1_000_000`).
- **Float literals:** `3.14`, `.5`, `1.`, exponent `1e10` / `1.5e-3`; `_`
  grouping allowed.
- **Complex literals:** imaginary suffix `j` (`3 + 4j`, `2j`) — D-0019.
- **String literals:** both `'...'` and `"..."` are strings; triple-quoted
  `'''...'''` / `"""..."""` are multiline; prefixes `r"..."` (raw), `b"..."`
  (bytes), `f"..."` (f-string, D-0026), and the combinations `rb`/`rf`; Python
  escape sequences (`\n`, `\t`, `\\`, `\uXXXX`, …).
- **Char:** **no dedicated char literal** (Python has none). `char` values come
  from string indexing/iteration (`s[0]`) or a `char(...)` conversion. A literal
  can be added later if a real need appears.
- **Line structure:** a newline terminates a statement; `\` is explicit line
  continuation; lines continue implicitly inside `()` / `[]` / `{}`; `;` may
  separate statements on one line.
- **Comments:** `#` to end of line (no block comments). A docstring is a
  triple-quoted string as the first statement of a module/def.
- **Indentation:** spaces; consistent within a block; mixing tabs and spaces for
  indentation is an error (Python 3 rule). Canonical formatter uses 4 spaces
  (D-0037).

**Boolean/null casing:** full **Python casing** — `True`, `False`, `None`
(resolves the earlier lowercase `true`/`false` from D-0002). These are keywords.

## D-0042 — Codegen backend: LLVM via inkwell
**Status:** Locked
Codegen lowers the type-checked AST to native code via **LLVM**, using the
`inkwell` safe wrapper (reaffirms D-0009; chosen over Cranelift and C-emit
because Zap's committed features — unwinding exceptions D-0007, coroutines
D-0008, SIMD arrays D-0011 — all reward LLVM, which the lighter backends do not).
Codegen lives in `crates/codegen` behind a small `Backend` trait so it stays
swappable; for the vertical slice the AST lowers directly to LLVM IR (a separate
typed SSA IR, `design/IR.md`, is deferred until features demand it), and objects
are linked with `cc`.
**Toolchain:** the dev host is Intel macOS, where Homebrew no longer ships LLVM
binaries, so LLVM builds run in a dev container (`.devcontainer/Dockerfile`:
Ubuntu + LLVM 18 + Rust; driven by `make docker-*`). Codegen is gated behind the
driver's `llvm` feature and excluded from the workspace `default-members`, so
host builds of the other crates work without LLVM. A single `Backend` trait keeps
a future Cranelift or native build a drop-in option.

## D-0043 — `set` built-in collection type
**Status:** Locked
`set[T]` joins `list[T]` and `dict[K,V]` as a built-in collection (the original
core types were list/dict/array; `set` is added here). `set` becomes a reserved
type keyword alongside the other container keywords.
**Literal syntax (brace disambiguation):** `{...}` is read as a **set** when it
holds comma-separated elements with no `key: value` pairs (`{1, 2, 3}`), and as a
**dict** when it holds `key: value` pairs (`{k: v}`). Empty `{}` stays a **dict**
(the conventional default; an empty set has no literal form yet — use a typed
declaration). The same rule extends to comprehensions: `{x for x in it}` is a set
comprehension, `{k: v for ...}` a dict comprehension.
**First increment (ticket #21):** literal, membership (`x in s`), `.add(x)`,
`len(s)`, and `for x in s` iteration (unordered). Implemented as a dict without
values — an open-addressing hash table sharing the dict's key hashing/equality
(per `design/RUNTIME-ABI.md`), GC-managed. Deferred, consistent with list/dict:
float elements, set algebra (union/intersection/difference), `.remove`/`.discard`,
and struct-element hashing.

## D-0044 — Structured-concurrency surface syntax
**Status:** Locked — resolves the surface left open by D-0033
The surface for structured concurrency (`design/0005-concurrency.md`,
OPEN-QUESTIONS).

**`scope:` is a block keyword**, not a library nursery object. A `scope:` block
lexically **owns** every coroutine `spawn`ed inside it: the dedent is the join
point (awaits all children), a child's uncaught failure cancels its siblings and
re-raises at the dedent, and an early parent `return`/`break`/exception cancels
and awaits children first. This keeps `spawn` (D-0013) the single launch verb
with no second `n.spawn(...)` spelling and no handle object. `scope` becomes a
reserved word used only as a block introducer.

**Detached coroutines are a v1 feature**, not deferred: `spawn detached <call>`
opts a coroutine out of **all** scope ownership — it is never awaited, and the
program does **not** block on it at exit; when `main` returns, a still-running
detached coroutine is terminated (Go goroutine semantics). This is the escape
hatch for true daemons (loggers, metrics flushers, background pollers). `detached`
is a **contextual modifier** valid only immediately after `spawn` (no new hard
keyword). A *bare* `spawn` with no enclosing `scope:` remains owned by the
implicit **root scope** and **is** joined at program exit — so the default is
leak-free and detachment is always explicit.

**Scope options are typed, not stringly:** `scope(on_error=OnError.Cancel | OnError.Wait)`
selects the failure policy (`Cancel` is the default — a failing child cancels its
siblings; `Wait` lets siblings finish). `on_error` takes an **enum**, not a
string, so a typo is a compile-time error (consistent with the interface and
decorator "catch typos at compile time" ethos, D-0016/D-0036).
`scope(timeout=<ms>, grace=5000)` cancels and drains owned children at a deadline
(see **D-0094** for the finalized model). Timeout values are a nonnegative integer
number of **milliseconds** — no unit suffix (`_` digit separators are fine, e.g.
`timeout=30_000`). Expiry uses the shared cancellation path, including nested
scope ancestry and parked channel wakeup; cleanup runs, then the scope raises
`ScopeTimeout` **to its caller**. Method/lambda spawn capture remains intended and
open in #475.

**Cancellation** is a `Cancelled` exception injected at cancellation points
(channel ops, `select`, sleep/timer/I/O waits, nested `scope:` boundaries,
`checkpoint()`), unwinding through ordinary `finally`/`with` cleanups (D-0027);
`Cancelled` derives from a `BaseException` root **outside** the `Exception`
hierarchy so a broad `except Exception:` does not swallow it.

**Rationale:** block-scoped ownership gives leak-free structured concurrency by
default (chosen over Go's `context`, D-0033) while explicit `spawn detached`
preserves real fire-and-forget coroutines for daemons; typed options and the
single launch verb keep the surface small and typo-safe.

## D-0045 — Concurrent sibling failures: aggregate exception
**Status:** Locked
When several coroutines owned by the same `scope:` fail concurrently, the scope
raises an **aggregate `ExceptionGroup`** carrying all of them (Python 3.11
`ExceptionGroup` / trio MultiError style), rather than re-raising the first and
dropping the rest. A single failure still propagates as that one exception. This
interacts with the exception hierarchy (**D-0029**): `ExceptionGroup` is defined
there, and `Cancelled` (D-0044), sitting outside `Exception`, is grouped
separately from ordinary failures. **Rationale:** losing concurrent failures
hides bugs; the Python-aligned aggregate matches our target users' mental model.

## D-0046 — Data-carrying enum variants (tier-3 sum types)
**Status:** Locked — resolves the tier-3 half left open by D-0018
Rust-style sum types, resolving issue #51 and finalizing `design/0006`.

**Declaration** extends the `enum` block with variants that carry **type-first,
named payload fields**; payload-free variants are allowed, and an enum may be
generic:
```python
enum Shape:
    Circle(f64 r)
    Rect(f64 w, f64 h)
    Unit
```

**Representation is per-enum, value-first (performance).** An enum with any
data-carrying variant is a **tagged value** `[ tag | payload-union ]` sized to
the largest variant, copied **by value** (D-0023) like a scalar — *not*
heap-boxed by default. The compiler inserts a **GC pointer only where needed**:
a field whose type is (mutually) **recursive** (to break the cycle — e.g. an AST
`Add(Expr l, Expr r)`) or whose payload is oversized. An all-bare-constant enum
stays the **tier-1 unboxed integer**. The two representations do **not mix**
within one enum: any payload-carrying variant makes the whole enum a tagged
value. (An unboxed small-enum/niche optimization beyond this is a later
follow-up.)

**Construction is qualified**, accepting named *or* positional args, like struct
construction: `Shape.Circle(r=3.0)` or `Shape.Circle(3.0)`.

**Pattern matching** reuses the D-0040 struct-pattern form on a qualified
variant, binding fields **positionally or by name** at the developer's choice:
`case Shape.Circle(r):` or `case Shape.Circle(r=r):`. Exhaustiveness checking
(D-0040) extends to variant coverage.

**Generics:** generic enums (`enum Option[T]: Some(T v); None`) are **reserved in
the grammar now** and implemented by monomorphization **when user generics land**
(D-0017 staging); non-generic data-carrying enums ship first. Shipping stdlib
`Option[T]`/`Result[T, E]` rides on that.

**Methods on enums** (a `def` with `self` in the enum block, like structs
D-0015) are **allowed** (dispatch via `match` internally), and may be staged
after the core.

**Rationale:** value-first representation serves the performance goal while
pointer-on-recursion keeps the motivating AST/tree types expressible; reusing the
`match` and struct-construction surfaces means no new syntax families, and
qualified variants keep exhaustiveness and name-collision handling clean.

## D-0047 — Operator overloading for user types
**Status:** Locked — resolves issue #52 (the "built-in types only" gap, D-0011)
User types overload operators via **dunder-named methods** resolved through a
fixed set of compiler-known, **structural, compile-time-checked** stdlib
operator interfaces (D-0016): `a + b` desugars to `a.__add__(b)` and compiles
**iff** `a`'s type satisfies `Add`. The dunder names are Python's — familiar to
the target audience, collision-free, and unambiguously "operator"; the operator
interfaces later double as **generic bounds** (D-0017, e.g. `def sum[T: Add]`).

**Overloadable — all operators:** arithmetic (`__add__ __sub__ __mul__
__truediv__ __floordiv__ __mod__ __pow__`), bitwise/shift (`__and__ __or__
__xor__ __lshift__ __rshift__`), unary (`__neg__ __pos__ __invert__`), equality
(`__eq__`), ordering (a single `__cmp__(self, other) -> int`), indexing
(`__getitem__ __setitem__ __delitem__`), membership/size (`__contains__`,
`__len__`), truthiness (`__bool__`), **call** (`__call__`), and repr (`__str__
__repr__`). Iteration (`__iter__`) is out of scope here — it is issue #53.

A struct can also define `__lt__`, `__le__`, `__gt__` and `__ge__` for
a partial order. An applicable rich comparison takes precedence over
`__cmp__`. Truthiness falls back to `__len__` after `__bool__`.
For `x[k] OP= y`, evaluation calls both index dunders and evaluates `x`
and `k` once. `del x[k]` calls `__delitem__` on user structs.

**Derivation:** `!=` derives from `__eq__`; the four relational operators
(`< <= > >=`) derive from `__cmp__`. Augmented assignment (`+=`, …) desugars
from the binary operator by default.

**`@derive` integration (D-0036):** `@derive(Eq, Ord, Hash, Repr)` generates the
corresponding dunders field-by-field, so the common value-object case needs no
hand-written operator. The compiler **warns** if a type defines/derives `Eq`
(equality) but no `Hash` and is then used as a `dict`/`set` key.

**Hash / struct keys:** `__hash__` (hand-written or `@derive(Hash)`) is what lets
a struct be a `dict`/`set` key — unblocking the struct-element hashing deferred
in D-0043. Invariant: `a == b` ⟹ `hash(a) == hash(b)`; `@derive(Hash)`
guarantees it (same fields feed `__eq__` and `__hash__`), a hand-written
`__hash__` must preserve it.

**In-place augmented assignment (`__iadd__`/`__isub__`/… family):** **implemented
in I#61.** `a OP= b` calls the in-place dunder `a.__iOP__(b)` when the LHS type
defines it (mutating in place and returning the operand, avoiding the fresh
allocation of the binary form); otherwise it falls back to deriving
`a = a.__OP__(b)`. The twelve dunders are `__iadd__`, `__isub__`, `__imul__`,
`__itruediv__`, `__ifloordiv__`, `__imod__`, `__ipow__`, `__iand__`, `__ior__`,
`__ixor__`, `__ilshift__`, `__irshift__`. Soundness per D-0023: a reference
struct shares identity so the in-place mutation is the intended visible effect,
and a value struct copies on assign so operating on the local is fine; built-in
scalar `+=` keeps its direct lowering.

**Rationale:** reusing structural interfaces keeps overloading compile-time
typo-safe (D-0016) and makes operators usable as generic bounds; dunder names
fit the Python audience and sidestep name collisions with ordinary methods.

## D-0048 — Iteration protocol for user types
**Status:** Locked — resolves issue #53
One protocol underlies `for`, comprehensions, generators, and built-in/channel
iteration, expressed as dunder methods on compiler-known **structural**
interfaces (D-0016, consistent with operator overloading D-0047):
- `Iterable` — `__iter__(self) -> Iterator` (produce a fresh iterator).
- `Iterator` — `__iter__(self) -> Iterator` (returns `self`) + `__next__`.

**Native `__next__` is comma-ok:** `__next__(self) -> (T, bool)` returning
`(value, has_more)` — exception-free, symmetric with the channel comma-ok receive
(D-0031), and needing no generics (the compiler infers element type `T` from the
signature).

**Python-compat path (support both):** a `__next__(self) -> T` that raises
`StopIteration` is **also** accepted as a first-class form, so ported Python
iterator classes run unchanged. The compiler selects the desugaring from
`__next__`'s return signature: `(T, bool)` → comma-ok; `T` → the loop catches
`StopIteration`. Comma-ok is the idiomatic/preferred form for new code;
`StopIteration` raises once at exhaustion (not per element), so with zero-cost
table-based EH (D-0007) its overhead is a single throw per loop.

**Desugaring:** `for x in obj` → `it = obj.__iter__(); while (v, ok) =
it.__next__(); ok: ...`. Comprehensions and the `in`-without-`__contains__`
fallback use the same protocol.

**Generators (`yield`, D-0026)** auto-implement `Iterator` via a
compiler-generated state machine and end by falling off / `return` (NOT `raise
StopIteration` — Python itself banned that, PEP 479); they compile to the
comma-ok protocol.

**Built-ins conform to the same protocol:** `list`/`dict`/`set`/`array`, `str`
(yields `char`), and channels (`for x in ch` wraps comma-ok receive until
closed); enums keep their compiler-generated iteration (D-0018). Iterators are
**single-pass reference objects** (D-0023); `__iter__` yields a fresh one.

**Rationale:** one protocol unifies all iteration; comma-ok is exception-free and
reuses the channel pattern; accepting `StopIteration` honors the Python-porting
pitch at negligible cost; structural interfaces keep it compile-time-checked and
let `Iterator` serve as a generic bound once user generics land.

## D-0049 — Tuple syntax & multiple return
**Status:** Locked — resolves issue #54 (the syntax half of D-0019)
Fixes the literal, access, destructuring, and multiple-return surface for tuples
(their existence was locked in D-0019); fully specified in `design/0006` §4.
- **Literals (Python-style):** `(a, b)` is a tuple, `(x,)` a 1-tuple (trailing
  comma required), `()` the empty/unit tuple, `(e)` is just grouping; a bare
  comma-list is a tuple in return/assignment context. Type: `(int64, str)`.
- **Element access `t[k]`** with a **compile-time-constant** `k`; the result is
  that position's static type. A non-constant index is a **compile error** (a
  tuple is heterogeneous, so the type must be static) — the key difference from
  `list[i]`.
- **Destructuring:** positional binding in decl and assignment, **nested**, with
  a single **`*rest`** capturing the remainder as a tuple: `auto (a, b) = t`,
  `auto (first, *rest) = xs`, `(x, y) = (y, x)` (swap).
- **Multiple return IS tuple return** — no separate mechanism (unlike Go):
  `def f(...) -> (A, B): return a, b` with `auto (x, y) = f()`. The comma-ok
  channel receive `v, ok = <-ch` (D-0031) and the iterator `__next__ -> (T, bool)`
  (D-0048) are **this same** destructuring — no special-casing.
- **Semantics:** immutable (no `t[0] = ...`), compared element-wise by `==`; a
  **by-value aggregate** (anonymous-struct layout, returned in registers when
  small / via `sret` when large, per RUNTIME-ABI), not a reference type, no heap
  header unless boxed into a reference slot.

**Rationale:** a Python-familiar surface; one tuple mechanism unifies multiple
return and comma-ok; compile-time-constant indexing preserves static typing of a
heterogeneous aggregate.

## D-0050 — Method-definition syntax: inline
**Status:** Locked — resolves the method-syntax question left open by D-0015
Methods are **inline `def`s** in the type's block, with an explicit,
source-untyped `self` first parameter (Python-style); the call form is
`receiver.method(args)`. There is **no implicit `self`** and **no
method-outside-the-body form**, except the optional `impl Interface for Struct`
block (D-0016, §2.3) for interface-conformance clarity. Enums use the same inline
form (D-0046). **No extension methods** — you cannot add a method to a type you
do not own; structural interfaces (D-0016) provide polymorphism instead. Chosen
over a Go-style receiver block or Rust-style `impl` block; the indentation-based
syntax keeps even large type blocks readable. **Rationale:** one place for a
type's behavior, unambiguous call sites, and functions-first simplicity (no OO
inheritance, D-0015).

## D-0051 — Value structs (opt-in value types)
**Status:** Locked — refines D-0023; resolves the "no value structs" perf gap
A **`value struct`** is a C-like **value type**: copied on assign/pass (value
semantics, no shared identity), laid out **inline** (stack / registers /
field-inline, no heap header), for hot, small aggregates. A plain **`struct`
stays a reference type** (D-0023, Python-object-like shared mutation) and remains
the **default**. Both kinds use the same inline methods (D-0050), structural
interfaces (D-0016), operator overloading (D-0047), and `@derive` (D-0036);
**neither has inheritance**. `value` is a **contextual modifier** before
`struct`.

**Interactions (documented limits):** a value struct stored in a collection or
placed behind an interface value is **boxed** (copied to the heap), so the win is
on locals, fields, arguments, and returns — not when erased behind an interface;
a value struct holding references is still GC-scanned; mutating a value struct
does not escape the copy the caller passed.

This closes the main performance gap flagged against D-0023 (everything
non-scalar being heap + indirection) **without reintroducing OO**. **Full OO
(classes + inheritance) stays deferred** (tracked separately, not under active
consideration). **Rationale:** gives "Python devs suffering from performance" a
zero-indirection aggregate for hot paths while keeping the reference-default
Python feel and the no-inheritance simplicity.

## D-0052 — Package manager & project environment (concrete design)
**Status:** Locked — resolves issue #56 (concretizes D-0035)
- **Manifest & lockfile:** **`zap.toml`** (author-edited: dependencies, versions,
  metadata) + **`zap.lock`** (tool-generated, committed) — TOML, Cargo-style.
- **Resolver: Minimal Version Selection (MVS, Go-style)** — the build uses the
  maximum of the required minimum versions; deterministic and reproducible by
  construction, no SAT solver, no dependency-hell. Versions are **semver**; a
  major version is the compatibility boundary.
- **Distribution: decentralized** — dependencies resolve to **VCS sources** (git
  URL + semver tag); **no mandatory central registry**. Integrity and reliability
  come from a **checksum database** (+ an optional official caching proxy),
  Go-style — the deliberate opposite of pip/PyPI (D-0035).
- **Imports:** source uses clean **logical names**; `zap.toml` maps each to a
  source + version (`jsonlib = { git = "…", version = "1.4" }` → `import jsonlib`).
  Aliasing `import jsonlib as j` (already in the grammar, D-0028); **multi-import**
  `import a, b, c` and grouped `import (a, b, c)` with per-item aliases (grammar
  reserved now; the multi-form's implementation may be staged).
- **`zenv` — project environment:** a project-local, **env-var-activated**
  environment (venv-simple: `source zenv/activate` sets vars, deactivation unsets
  them) that makes the **whole** project reproducible and self-contained. When
  activated it acts on **both** ecosystems:
  - **Zap deps** resolve/build against a **project-local module cache inside
    `zenv/`** (materialized from `zap.lock` via MVS), not a global cache.
  - **`zenv/venv/`** is a standard **Python venv** the embedded CPython (#27) is
    pointed at (`VIRTUAL_ENV` + a `ZAP_PYENV` var), so `import python 'numpy'`
    resolves there and `pip`/`uv` work normally inside it.

  Layout: `zap.toml`, `zap.lock`, `zenv/{activate, pkg (Zap cache), venv (Python)}`.
- **Scope:** `zap.toml` manages Zap packages; the Python side is the nested venv.
  Build/run command names are issue #58.

**Rationale:** MVS + lockfile + decentralized checksum-verified sources give
reproducible, dependency-hell-free builds with no central chokepoint; `zenv`
unifies Zap and Python reproducibility under the env-var simplicity of venv.

Concrete file formats, the MVS algorithm, the `zap1:` content-checksum scheme,
and the `zenv` activate-script are specified in `design/0009-packaging.md`
(issue #69). Two as-built notes: the resolver's module identity is
`(name, major)` so majors coexist; and `path` sources (local, Go-style) join
`git` sources so local multi-module dev and hermetic builds work offline.

## D-0053 — Toolchain & CLI
**Status:** Locked — resolves issue #58
One user-facing tool, **`zap`** (the compiler binary `zapc` becomes internal,
driven by `zap`). Core verbs:
- `zap run <file>` / `zap run` — run a single file (no manifest needed) or the
  project (via `zap.toml`).
- `zap build` — build the project to a native binary (output in `target/`, or
  under an active `zenv`).
- `zap test` — run tests, with a **watch mode** (`zap test --watch`) that stays
  running and **re-runs automatically** when a test file or target source
  changes. Tests use a **`@test` annotation suite** (built on decorators,
  D-0036); its concrete surface is designed with the test framework (issue #59).
- `zap fmt` — canonical formatter (D-0037).
- `zap new <name>` / `zap init` — scaffold a project (writes `zap.toml`).
- `zap add <dep>` / `zap remove <dep>` — manage dependencies (`zap.toml` + `zap.lock`).
- `zap zenv <create|…>` — manage the project environment (D-0052; activation stays
  `source zenv/activate`).
- `zap expand` — show `@derive`/decorator-generated code (D-0036).
- `zap ir <file>` — dump ZIR (diagnostic).
- **`zap mcp`** — start a built-in **MCP server for coding agents**: exposes tools
  to query the language reference/grammar, type-check/compile snippets and return
  diagnostics, run tests, and format — so AI coding agents can understand Zap
  syntax and get structured feedback. Its concrete tool-set is designed in its own
  ticket.
- `zap version` / `zap help`.

Both single-file and project modes are supported. `zap repl` / `zap doc` are
deferred. **Rationale:** one predictable CLI matching modern-language
expectations; watch-mode and a first-class MCP server directly serve fast,
agent-driven development — the way Zap itself is being built.

## D-0054 — Test framework & doc conventions
**Status:** Locked — resolves issue #59
- **`@test` annotation suite** (decorators, D-0036; run by `zap test`, D-0053):
  core set `@test`, `@before`/`@after` (per-test), `@before_all`/`@after_all`
  (per suite), `@parametrize(cases=[…])` (table-driven), `@skip`/`@skip_if`,
  `@expect_raises(ErrType)`. **Deferred:** `@bench`, `@timeout`.
- **Assertions:** a plain **`assert`** statement with **power-assert
  diagnostics** (on failure, print the expression and its operand values); no
  matcher DSL. `with expect_raises(ErrType):` (D-0027) for exceptions. `assert` is
  a language statement, **always evaluated** in v1 (a disable flag may come
  later).
- **Location & discovery:** BOTH inline `@test` functions (compiled only under
  `zap test`, **never in release binaries**) AND `*_test.zap` files / a `tests/`
  directory; `zap test` discovers every `@test` across the project.
- **Imports in tests:** tests resolve imports through the **same module
  resolution as the build** (`zap.toml`/MVS, D-0052) — no separate test path or
  `sys.path` hacks — so Zap avoids Python's chronic "tests crib on imports"
  problem.
- **Runner:** human output (per-test pass/fail, power-assert diffs, summary) plus
  **`zap test --json`** (structured, consumed by `zap mcp`); `--watch` re-runs
  **targeting only changed/affected paths** (incremental).
- **Doc conventions:** docstrings are the triple-quoted first statement (D-0041),
  **Python-familiar** (summary line + `Args:`/`Returns:`/`Raises:`, Google-style).
  `zap doc` generation is deferred (D-0053). **Doctests** (runnable docstring
  examples run by `zap test`) are a noted future direction, deferred.

**Rationale:** decorator-driven, Python-familiar tests; power-assert gives great
DX without a matcher library; unified module resolution removes test-import pain;
structured output + incremental watch feed the agent workflow.

## D-0055 — `zap mcp`: the agent interface (beyond tests)
**Status:** Locked — expands the `zap mcp` role (D-0053); built under issue #72
`zap mcp` is a first-class interface for AI coding agents, not merely a test
runner. It provides:
1. **Language understanding** — serves the language reference, grammar
   (`docs/GRAMMAR.ebnf`), semantics, and canonical examples so an LLM can produce
   correct Zap **even with little open-source Zap in its training data** (directly
   attacks the "new language, no corpus" problem).
2. **Fast checks without a build** — validate produced code via **parse +
   type-check only** (no LLVM build/link), returning structured diagnostics
   quickly, so an agent can iterate in a tight loop.
3. **Code graph / packed memory** — by default build and maintain a **compact
   semantic index** of the current codebase (symbols, types, signatures,
   references) that agents query to understand the project with **far fewer
   tokens** than reading raw files.
4. **Targeted testing** — run tests incrementally (only changed/affected paths),
   returning structured (`--json`) results.

Transport: stdio (and/or socket). **Rationale:** Zap is built by coding agents, so
the language shipping its own agent interface — reference, fast checks, a
token-efficient code map, and targeted tests — turns "no training corpus" from a
liability into a served capability and makes agent-driven development fast and
accurate.

## D-0056 — Standard library: scope & layout (v1)
**Status:** Locked — resolves issue #57
**Three tiers:**
- **Built-ins** (no import): `print`/`len`/`range`/`assert`; the scalar/container
  types including the new **`heap`** (D-0057); enums; structs + `@derive` (which
  replace Python dataclasses).
- **Bundled std** (ships with the toolchain, imported by **flat short name**, no
  `zap.toml` entry): `io`/`fs`, `os`, `sys`, `strings`, `math`, `random`,
  `collections` (deque/bisect/ordered), `sync` (D-0032), `time`/`datetime`,
  `json`, `csv`, `regex`, `logging`, `argparse`, `testing` (D-0054), `net`,
  `http` (server depends on the netpoller — built first), `crypto`
  (hashing/hmac/secrets; TLS rides with `net`/`http`), `process` (external
  programs), `zlib`/`gzip` (so a gzip-enabled http server is trivial), `signal`
  (D-0058), and `gc`/`runtime` (D-0058).
- **Official non-core packages** (we author, but distributed/versioned via the
  package manager D-0052, not bundled): `sqlite3`, `xml`, `email`, and future
  libraries.

**Crypto binary results (#647).** Actual byte buffers from `crypto.digest`,
`crypto.hmac_sha256_raw`, and `crypto.random_bytes` retain `Ty::Bytes` during IR
lowering, matching their semantic types and enabling binary operations on
inferred locals. Hex/text results retain string dispatch; streaming `_new`
results remain opaque context handles. The shared `ZapStr*` runtime ABI is
unchanged. A single crypto runtime-symbol result table classifies buffers,
text, handles, boolean verification and void updates; every call uses shared
emission after argument lowering/count coercion. Unregistered symbols fail
lowering rather than defaulting to `Ptr`. `crypto_byte_results` covers known answers, binary operations,
streaming finalization, and random-buffer boundaries.

**Imports** are whole-module with flat names (`import datetime` → `datetime.now()`);
Zap deliberately has **no `from X import Y`**. The **concurrency model**
(coroutines/channels/`scope`/`sync`) **replaces** Python's
`threading`/`multiprocessing`/`asyncio`/`queue` — no such modules (no GIL, so
coroutines give real parallelism). **Python interop (#27) is a rare relief valve**
for libraries like NumPy/PyTorch, not an everyday-stdlib crutch.

**Deferred:** `stats` (statistics), TLS (late-v1), `tar`/`zip` archives, profiling
(D-0058), and the official `sqlite3`/`xml`/`email` packages. **Rejected:**
`pickle` (RCE-unsafe, Python-specific — use `@derive(Json)`, or a future safe
`@derive(Binary)` codec); `ctypes` (= C FFI, deferred D-0012).

**Philosophy:** a curated **"Go-plus"** standard library — substantial enough that
reaching for Python interop is rare, without being a Python-sized kitchen sink.

## D-0057 — `heap` built-in collection
**Status:** Locked
A first-class **`heap[T]`** priority queue joins `list`/`dict`/`set`/`array` as a
built-in collection — a fundamental structure most languages bury in a library
(Python's `heapq` is functions-on-a-list). **Min-heap by default**; an optional
**comparator** selects max-heap or custom ordering (e.g. `heap[T](cmp=…)`).
Operations: `push`, `pop`, `peek`, `len`, iteration. `heap` becomes a reserved
type keyword; it is a GC-managed reference type. **Rationale:** an ergonomic
built-in heap is rare and genuinely useful — a small differentiator.

The [heap parity decision](decisions/stdlib/1873-heap-parity.md) specifies
the current element types, collection operations, and selection functions.

## D-0058 — Signals, runtime diagnostics & fault reporting
**Status:** Locked
The [signal parity decision](decisions/stdlib/2083-signal-parity.md) updates
the surface and defines the current disposition, transport, and platform
contracts.

First-class Unix signal handling, built on the concurrency runtime.
- **Mechanism:** scheduler threads mask signals; a dedicated signal thread's
  async-signal-safe handler writes a **self-pipe registered with the netpoller**,
  and a dispatcher coroutine delivers in normal context. The capability ships in
  every binary; there is **no global channel** — it wires up **lazily per
  subscription** (zero-cost when unused, apart from the default handlers below).
- **Surface:** `signal.notify(SIG…) -> channel[Signal]` (primitive);
  `@on_signal(SIG…)` built-in decorator (sugar); `scope(cancel_on=[SIG…],
  grace=<dur>)` — a signal **cancels the scope tree** for structured graceful
  shutdown, with an optional hard-exit deadline.
- **Delivery semantics:** a **small buffered** channel (default cap 1) that
  **coalesces** (drops on overflow — signals are edges, not a queue);
  **fan-out** to all subscribers; `notify` **takes over disposition** (suppresses
  the OS default; **no auto-exit** — the program decides when to exit after
  cleanup); **asynchronous** delivery; **catchable signals only** (a `Signal`
  enum; `SIGKILL`/`SIGSTOP` excluded).
- **Fault signals** (`SIGSEGV`/`SIGFPE`/`SIGBUS`/`SIGILL`): **not** via `notify` —
  a runtime crash handler prints diagnostics (faulting address/location,
  backtrace, offending coroutine) before terminating, for debugging.
- **Default diagnostic handlers** (ON by default, **opt-out at build time**,
  **user-overridable** — a user `notify`/`@on_signal` for that signal wins):
  `SIGQUIT` → dump coroutine stacks + scheduler/runtime summary; `SIGUSR1` →
  force GC + print memory stats (heap/live/free bytes, GC count, #coroutines) via
  Boehm `GC_gcollect`/`GC_get_*`; `SIGUSR2` → toggle the CPU profiler
  (**implemented**, ticket #78, `design/0014-profiling.md`).
- **Programmatic access:** a `gc`/`runtime` stdlib module — `gc.collect()`,
  `gc.stats() -> MemStats`, `runtime.coroutine_dump()` — the signals are just the
  zero-code operator path to these.
- **Diagnostic utility:** ship a small tool (a `zap` subcommand, e.g. `zap
  inspect <pid>`) that triggers the stack-dump / GC-stats / (later) profiling of a
  **running process by PID**, so operators need not hand-run `kill -QUIT`.

**Rationale:** graceful shutdown and production observability as first-class,
idiomatic features — critical for serverless/containers and usually an
afterthought elsewhere.

## D-0059 — `json`/`csv` design: three modes, `@derive(Json)`, substrate-first
**Status:** Locked — resolves the open design forks of issue #100 (scope set by
D-0056). Full spec: `design/0010-json.md`.

Native (no-CPython) data-format support, built **substrate-first**: a shared,
Zap-level, derive-driven **serde substrate** (phase 1, #131), then `json` on top
(phase 2, #100), then `csv` on top (phase 3, #132). The recursive-descent scanner
stays **per-format**; only the format-neutral **codec protocol** (the visitor/sink
+ derive-codegen for field-walk, key↔field mapping, defaults/optional, enum
tagging, error-path) and an **incremental byte-reader** are shared.

- **Three access modes, one scanner core per format:** (1) dynamic `json.Value`
  DOM with `loads`/`dumps`; (2) a compile-time **typed codec** via a new
  **compiler built-in `@derive(Json)`**; (3) a public pull `json.scan`/`Scanner`
  (an `Iterator[Token]`, D-0048). All three ship in json v1.
- **`@derive(Json)` is a compiler built-in** (like `Eq`/`Ord`, D-0036), generating
  `T.from_json(s)` / `self.to_json()` + internal `__from_json_value__` /
  `__to_json_value__` dunders — **no user generics, no user macros**. This
  **un-defers** the `@derive(Json)` noted deferred in `design/0006`. A generic
  `json.decode[T]`/`encode` sugar is a fast-follow once user generics (D-0017)
  land. `@derive(Csv)` is the phase-3 mirror.
- **`json.Value`:** a non-generic data-carrying enum (D-0046) with `Int(i64)` /
  `Float(f64)` **split** (not JS-style f64-only); out-of-`i64` integers decode to
  `Float` (lossy beyond 2^53); `BigInt`/`RawNumber` deferred.
- **Parser:** recursive-descent for v1 (SIMD stage-1 a later fast-follow behind the
  same token API). Typed decode is `Value`→struct DOM-map for v1 (token-direct
  path deferred).
- **Validation:** strict typed, lenient only on unknown keys
  (`@json(deny_unknown=true)` opts into strict); errors raise exceptions carrying
  byte offset + JSON path (typed `json.DecodeError` when typed exceptions land).
- **Seam type-hosting:** `json.Value`/`json.Token` register as **compiler-known
  enums** contributed by the module, extending the #121 seam — not via the
  deferred `PRELUDE_SRC` injection.
- **No grammar change:** the whole surface uses existing EBNF
  (`decorators`/`enum_def`/`field`; D-0036/D-0046).

**Rationale:** two fully-specced consumers (json, csv) up front justify designing
the shared substrate once rather than extract-on-second-use; a compiler built-in
derive delivers the high-value typed path (gates AWS #89, web #107) without waiting
on staged generics/macros; the `Int`/`Float` split honors Zap's static-typing
pitch; recursive-descent keeps v1 small and correct with a clean SIMD upgrade path.

## D-0060 — `zlib`/`gzip` compression: link system zlib on the #121 seam
**Updated API:** [zlib parity](decisions/stdlib/2100-zlib-parity.md) adds raw
streams, window selection, streaming objects and dictionaries.
[gzip parity](decisions/stdlib/2091-gzip-parity.md) adds file streams and typed
gzip errors, splits one-shot buffers into zlib-sized chunks, and changes
`gzip.compress` to `compresslevel=6` and keyword-only `mtime=0`.

**Status:** Locked — resolves issue #106 (listed under D-0056's bundled std)
**Surface** (flat modules on the #121 seam; `import zlib`/`import gzip` accepted,
not required, like `crypto`/`signal`):
- `zlib.compress(data: str|bytes, level?: int) -> bytes` — zlib wrapper (RFC 1950,
  Adler-32 trailer). `zlib.decompress(data) -> bytes`.
- `gzip.compress(data: str|bytes, level?: int) -> bytes` — gzip wrapper (RFC 1952,
  **ISO CRC32**, poly 0x04C11DB7). `gzip.decompress(data) -> bytes`.
- `zlib.crc32(data) -> int` / `zlib.adler32(data) -> int` — the running checksums
  (unsigned 32-bit widened to `int`), the natural known-vector surface and useful
  on their own. `level` defaults to `Z_DEFAULT_COMPRESSION` (-1).

**Implementation:**
- **Link the system zlib (`-lz`)** rather than vendoring a DEFLATE — the dev
  container / CI already install `zlib1g-dev` and it ships on macOS, so this adds
  a one-line link flag and a `#include <zlib.h>`, not a new package. zlib is the
  reference DEFLATE and gets both wrappers and both checksums provably correct
  (the gzip CRC32 is ISO CRC32, **not** the SSE4.2 CRC32C/Castagnoli).
- Thin `zap_zlib_*` / `zap_gzip_*` wrappers in one new `zaprt.c` banner section:
  single input buffer, output grown in ≤64 KiB steps so zlib's 32-bit `avail_out`
  never overflows; framing selected by `windowBits` (15 = zlib, 31 = gzip).
  Malformed/truncated input **raises a Zap exception** (`zap_panic`) instead of
  aborting. `str`/`bytes` are the same binary-safe `ZapStr`; results are `bytes`.
- **No grammar change** (plain module calls); **no new type** (reuses `bytes`).

**Deferred (noted in the PR):** streaming/incremental compression (a `compressobj`
/ `decompressobj`-style feed+flush handle), a raw-DEFLATE (headerless) mode,
dictionary presets, and inputs larger than ~4 GiB (zlib's 32-bit `avail_in`).
`tar`/`zip` archives stay deferred per D-0056.

**Rationale:** linking the ubiquitous, battle-tested zlib is the lowest-risk path
to correct DEFLATE + both framings + both checksums, keeps the runtime small, and
makes a gzip-enabled `http` server (D-0056) trivial; a hand-rolled DEFLATE would
be a large correctness/perf liability for no benefit when the library is already
present in every target environment.

## D-0061 — `net`/`http`: plaintext TCP + HTTP/1.1 on the netpoller
**Status:** Locked — resolves issue #104 (scope set by D-0056). Completes the
core stdlib (epic #79) and unblocks AWS #89, the web framework #107, and the
ecosystem clients #109. On the #121 module seam (per-crate `modules/{net,http}.rs`
+ one registry line each + a `zaprt.c` banner section).

- **Netpoller-first I/O.** Every socket operation is non-blocking and, on a
  would-block, PARKS the coroutine via `zap_netpoll_wait` (#80) — freeing its
  worker M — instead of blocking an OS thread or busy-polling. A descriptor is
  registered once per socket (edge-triggered R+W) at create time. `getaddrinfo`
  (DNS) and the no-netpoller fallback `poll()` are bracketed by
  `zap_enter/leave_blocking`. No GC pointer is held across a park: input payloads
  are copied to `malloc` scratch and results built as GC objects only at the end
  (the precise collector traces a parked G by its shadow chain, not runtime C
  locals) — the same rule the `process`/`zlib` sections follow.
- **Opaque handles.** Sockets (`ZapSock`) and parsed HTTP messages
  (`ZapHttpResp`/`ZapHttpReq`) are opaque GC objects typed as `bytes` in sema
  (the `crypto`/`sync` handle pattern) — no new `Ty`, no prelude struct. Sockets
  are ATOMIC (fd + non-GC poller desc); message handles are PRECISE (trace their
  `ZapStr` fields).
- **Surface.** `net`: `listen`/`accept`/`connect`/`recv`/`send`/`port`/
  `close_conn`/`close_listener` (socket close is not `close` — that token is the
  reserved channel-close). `http` client: `get`/`post`/`request` →
  `status`/`body`/`header`; `url(host,port,path)` builds a URL (there is no
  int→str conversion yet). `http` server: `read_request` →
  `method`/`path`/`req_header`/`req_body`, and `respond(conn,status,body)`. The
  server's accept loop and per-connection coroutines are written in Zap
  (`spawn handle(conn)`; `bytes` is a valid parameter type), so concurrent
  connections ride the scheduler.
- **No grammar change:** the whole surface is generic module calls (existing EBNF).

**Deferred (follow-ups):** TLS/`https` (needs a separate un-defer decision; gates
#109 — rejected at runtime for now); UDP; HTTP keep-alive (client sends
`Connection: close` and reads to EOF); chunked transfer-encoding; custom client
request headers / content types; and server graceful-shutdown/SIGTERM semantics
(belong to the web framework #107). **Rationale:** a correct, concurrency-safe
plaintext core on the existing netpoller is the smallest piece that unblocks the
ecosystem epics; TLS is the one genuinely large follow-up and is best decided on
its own.

## D-0062 — `tls`: link system OpenSSL for an `https` client on the netpoller
**Status:** Locked — resolves issue #147 (un-defers the TLS/`https` follow-up
left open by D-0061). Unblocks `http` `https://`, the ecosystem clients #109
(Postgres/Redis/… reuse raw TLS), and TLS serving in the web framework #107. On
the #121 module seam (per-crate `modules/tls.rs` + one registry line each + a
`zaprt.c` banner section); no grammar change (all generic module calls).

- **Backend: link system OpenSSL/LibreSSL via `-lssl -lcrypto`** (chosen over
  rustls-ffi and platform-native). It mirrors the existing C-runtime precedent —
  the regex (`-lpcre2-8`) and zlib/gzip (`-lz`, D-0060) sections already link a
  system C lib with pure-C glue in `zaprt.c` — so it is the smallest integration
  and composes directly with the netpoller via a non-blocking socket BIO. The CI
  image (Ubuntu 24.04, the `make docker-test` container) ships **OpenSSL 3.0.13**;
  `libssl-dev` is added to `.devcontainer/Dockerfile` next to `zlib1g-dev`.
  rustls-ffi (memory-safe, but a bundled static Rust lib in every Zap binary +
  heavier build wiring) stays the fallback if OpenSSL ever proves too fragile.
- **OpenSSL 1.1 vs 3.x drift: avoided.** The client uses only the unified
  post-1.1.0 API — `TLS_client_method`, `SSL_CTX_set_min_proto_version`
  (floor TLS 1.2), automatic library init, `SSL_set1_host` + `SSL_VERIFY_PEER`
  for built-in chain **and** hostname verification, `SSL_set_tlsext_host_name`
  for SNI — which is identical across OpenSSL 1.1.1 and 3.x (and LibreSSL ≥ 2.7),
  so no version `#ifdef` is needed. (The test-only self-signed server cert is
  generated with the 3.0 `EVP_RSA_gen`/`X509_*` API — the CI target — not shipped.)
- **Netpoller-first, like D-0061.** The fd is non-blocking; `SSL_connect`/
  `SSL_read`/`SSL_write` returning `WANT_READ`/`WANT_WRITE` PARK the coroutine via
  `zap_sock_park` (`zap_netpoll_wait`), freeing the M — never a blocked OS thread
  or busy-poll. Same GC discipline: fd/pd/`SSL*` are extracted to C locals (the
  `SSL*`/`SSL_CTX*` are OpenSSL-heap, not GC), payloads copied to `malloc` scratch,
  GC results built only after the last park.
- **Security (on by default, non-negotiable).** `tls.connect` verifies the
  certificate chain against the system trust store (`SSL_CTX_set_default_verify_paths`)
  AND the hostname (`SSL_set1_host`); expired/invalid/mismatched/self-signed certs
  are rejected (the handshake raises a catchable Zap exception). Skipping
  verification is a separate, loudly-named entry point, `tls.connect_insecure`,
  never the default.
- **Surface.** `tls`: `connect(host,port)` (verify on) / `connect_insecure(host,port)`
  (verify off) → a TLS conn handle (opaque GC object typed as `bytes`, ATOMIC, the
  `net`/`crypto` handle pattern); `send(conn,data)->int64`; `recv(conn,n)->str`;
  `close_conn(conn)` (`close` is the reserved channel-close token, so sockets spell
  it `close_conn`, as in `net`). An internal `_test_server()` starts a background
  self-signed TLS echo server and returns its port — a test scaffold for the
  deferred server, not stable API. `http` gains `https://` (default port 443) by
  routing the client transport through `tls` with verification on; `http://` is
  unchanged.

**Deferred (follow-ups, noted in the PR):** TLS **server**/accept as public API
(web-fw #107); ALPN / HTTP/2; client certificates (mTLS); custom CA-bundle
configuration; session resumption / 0-RTT; OCSP stapling. **Rationale:** a
verified `https` **client** is the one piece that gates the whole ecosystem epic
#109; the server and the advanced-TLS knobs are independent follow-ups.
## D-0063 — `yaml`: subset YAML serde on the shared JsonValue DOM / derive core
**Status:** Locked — resolves issue #149. Promotes `yaml` out of the ecosystem
epic (#109) into core, the third serde format on the shared substrate
(design/0010-json.md §4b) after json (D-0059) and csv. On the #121 module seam
(`modules/yaml.rs` per crate + one registry line each + a `zaprt.c` banner
section). D-0062 is the sibling TLS decision (#147).

- **Reuse `JsonValue`, do not invent `YamlValue`.** YAML 1.2 is a JSON superset,
  so the common data model (null/bool/int/float/string, sequences, mappings)
  maps onto the existing compiler-known `JsonValue` prelude enum. `yaml.load(str)
  -> JsonValue` and `yaml.dump(JsonValue) -> str`. A YAML-only `YamlValue` is
  revisited only if a YAML-specific type ever forces it.
- **Backend: hand-written YAML→JSON transpiler in C, NOT libyaml.** `yaml.load`
  is `__yaml_loads(s) = __json_loads(yaml._to_json(s))`: a small subset scanner
  (`zap_yaml_to_json` in `zaprt.c`) rewrites the supported YAML surface to a JSON
  string, which the existing json tokenizer + prelude tree builder parse into
  `JsonValue`. This keeps all DOM-layout knowledge out of the runtime (the json
  precedent) and keeps core dependency-free. Linking system libyaml (`-lyaml`,
  the zlib `-lz` precedent) was the documented fallback; it proved unnecessary —
  a correct pragmatic subset was cheap on top of the json DOM. `yaml.dump` is a
  Zap prelude block-style writer (`__yaml_dumps`) over `JsonValue`.
- **`@derive(Yaml)`** mirrors `@derive(Json)`: `to_yaml(self) -> str` (a block
  mapping; scalars reuse the json inline formatters, nested structs recurse and
  are re-indented by `zap_yaml_indent`) + a `from_yaml(str) -> Self` associated
  function that parses to the DOM and reuses the SAME `{Struct}__from_json_value`
  decode core as `@derive(Json)`/`@derive(Csv)` (the shared `DeriveFieldKind`
  walk). A struct deriving both Json and Yaml emits that shared core once (deduped
  by name). Flat + nested structs; collections/enums remain the follow-up.
- **Supported v1 subset:** block mappings + block sequences (incl. `- key: val`
  sequences of mappings), JSON-compatible flow `{...}`/`[...]`, plain / single- /
  double-quoted scalars, `#` comments, a single leading `---`/`...` document
  marker, and YAML 1.2 core scalar resolution (null/~, true/false, int, float,
  else string). Indentation is spaces only — a tab in indentation is rejected
  (`zap_panic`).
- **No grammar change:** the whole surface is generic module calls plus the
  existing `@derive(...)` syntax (existing EBNF).

**Deferred (follow-ups, noted in the PR):** anchors & aliases (`&`/`*`),
custom/explicit tags (`!!`), merge keys (`<<`), multi-document streams (beyond a
single `---`), block scalars (`|` literal and `>` folded — deferred together
because the line-oriented comment-strip/trim preprocessor is lossy for their
significant whitespace), complex/non-string mapping keys, and directives. These
are the long tail of the spec; v1 targets the 95% config/data-file use.

## D-0064 — User-defined generics (first vertical) + `Option[T]`
**Status:** Locked (ratified by the user; resolves the four open calls of
`design/0012-generics.md` — two of them *overriding* the design's
recommendation, see the product-calls section). Implements epic I#154 slices
0–3. Builds on D-0017 (generics: yes, monomorphized, staged).

> ⚠️ AMENDED by the **I#170 post-core update later in this same entry** (see
> "Update — post-core slice (I#170)" below): **point X** and **open-call override #3**
> — "built-in collections … are re-skinned as user-generic *surface* types in a
> scheduled post-core-generics slice … Not 'special-cased permanently'" — were
> **REVERSED**. The re-skin was investigated and **DECLINED**: built-in collections
> stay special-cased (a genuine re-skin would regress performance and *increase*
> special-casing). Read point X / override #3 below as superseded. The rest of this
> decision (the M/S/I/O slices, the niche `Optional` layout, slices 4–6) still stands.
> (The capability/bounds model **D-0139** later unified bound-checking across built-in
> and user containers but likewise keeps built-ins special-cased, consistent with this
> outcome.)

Lands the first end-to-end vertical:

- **M — monomorphization**, as a ZIR-stage AST→AST pass between sema and codegen
  (`crates/ir/src/mono.rs`): each used `(generic, concrete-type-args)` becomes a
  specialized concrete `struct`/`enum` with a mangled name, deduped by that name;
  the result is a generics-free module the existing lowering and codegen handle
  unchanged. **M1 — generic bodies are checked at *definition*** (Rust model),
  type parameters opaque (unconstrained ⇒ universal operations only).
- **GC metadata — no new mechanism (verified).** A monomorphized instance is a
  plain concrete `StructLayout`, so codegen's existing per-struct `ZapTypeDesc`
  emission (`emit_struct_desc`: pointer-field byte-offsets from the real LLVM
  layout, `t.is_ptr()`) produces a correct precise-GC pointer map per instance
  with zero new code. Generic enums ride the tier-3 tagged-struct path. Confirmed
  against the real codegen and exercised by `generics_gc_stress` under both
  collectors. GC correctness for generics is a theorem. (The niche `Option[ref]`
  layout below preserves this: a niche optional is a single nullable pointer
  slot, traced by the same pointer-map mechanism, with `None`/null a non-root.)
- **S — subscript syntax**, plus the two additive grammar extensions (optional
  interface bound on a type parameter; call-site `type_args`). A postfix `[...]`
  parses as a uniform node (a multi-element list becomes a tuple index) and is
  classified as type-arguments vs `__getitem__` by name resolution.
- **I — inference** = argument-driven unification + an expected-type sink at
  `let`/`return` (and variant/struct fields); explicit type args otherwise. The
  bare `None` literal resolves to `Option.None` of the sink's instance.
- **O — `Option[T]`** = a prelude generic enum `Some(T)`/`None`, with
  `is_some`/`is_none`/`unwrap` (raises a string message on `None` until typed
  exceptions, I#12) / `unwrap_or`, consumed by methods + `match` (no `?` operator
  — Zap is exception-based). This lifts the D-0046 enum-method deferral for
  tier-3 enums. **Representation (ratified end state): the niche layout —
  `Option[T]` for a reference/pointer `T` is a single nullable pointer (`None` =
  null, `Some(p)` = `p`), one word, no tag; a value-type `T` with no available
  niche falls back to the tagged tier-3 form.** So Option is niche-where-possible,
  tagged-otherwise. **Implementation staging:** the first vertical (PR #156)
  shipped the **tagged** representation everywhere; the **niche** layout for
  reference `T` landed in the immediate follow-up PR as a lowering-side change
  (two new ZIR ops `NullConst`/`IsNull`; construction, `match`, and binding
  special-cased — `Some(p)` = `p`, `None` = null, one word, no tag), observable
  behaviour unchanged. Niche-eligible = an `Option`-shaped tier-3 enum (two
  variants, one payload-free, one single field) whose payload is a non-nullable
  pointer (a reference type that is neither a value struct nor another tier-3
  enum — the latter would let a null niche collide with the outer `None`). The GC
  property is preserved with no collector change: a niche optional is one pointer
  slot, null is skipped by `zap_mark_push`/`zap_is_heap_ptr`, and a live value is
  traced by its own object-header descriptor via the existing per-struct pointer
  map.
- **X — built-in collections stay special-cased** (`list`/`dict`/`set`/`array`/
  `heap` are not rewritten as user generics) **for now, and are re-skinned as
  user-generic *surface* types in a scheduled post-core-generics slice** (methods
  lowering to the same tuned runtime entry points — a source-compatibility change,
  not a runtime rewrite). Not "special-cased permanently."
  > ⚠️ SUPERSEDED — the re-skin was DECLINED by the I#170 post-core update below;
  > built-in collections stay special-cased (permanently, by design). See the
  > "Update — post-core slice (I#170)" section below and the top-of-entry banner.
- **First end-to-end vertical = slices 0–3** (generic *types* + `Option[T]`).

**Open product calls — resolved (two overriding the design's recommendation):**
(1) interface bounds deferred to slice 5 — *as recommended* (the flagship needs
none; grammar + schema carry the optional bound now); (2) check-at-definition —
*as recommended*; (3) **OVERRIDE** — built-in collections are re-skinned as user
generics in a scheduled post-core-generics slice (the design recommended leaving
them special-cased permanently); (4) **OVERRIDE** — `Option[T]` uses the niche
layout (nullable-pointer niche for reference `T`, tagged fallback otherwise) as
the end state (the design recommended staying tagged indefinitely).

**Deferred (follow-ups, filed as later slices):** the **`Option` niche layout**
(the immediate next PR for this epic); generic *functions*/methods with their own
type parameters (`def map[T, U]`, `Option.map[U]`); interface-bound enforcement
(reuse the I#84 conformance checker, static dispatch); `json` dropping
`@default`-as-optionality via `Option[T]` (#100/#133); AWS SDK optional modeling
(fork O-a, #89); `Result[T, E]`; the built-in-collection re-skin as user-generic
surface; code-size layout-sharing; typed `UnwrapError` (rides I#12).

**Update — slice 4 (I#161): generic functions & methods.** User-defined generic
*free functions* and *methods with their own type parameters* are implemented,
extending the same `crates/ir/src/mono.rs` erasure pass (slices 1–3 handled
generic *types*). A generic free function is emitted on demand per call site as
a mangled concrete function (`identity$int64`), deduped by mangled name; a
generic method is specialized per call and **attached to its owner's concrete
declaration** (`Box$int64.repack$str`, `Option$int64.and_opt$str`), dispatching
through the ordinary struct-method path — so the GC-metadata-free theorem still
holds (every instance is a concrete struct/function; no collector or `zaprt.c`
change). Call-site inference follows Fork I: argument-driven unification (now
also over list-literal element types and function types) plus the expected-type
sink on the return type at `let`/`return`/argument positions; explicit call-site
type arguments (`identity[int64](...)`, `recv.m[U](...)`) are the fallback and
are classified in sema/mono by name resolution. Bodies are still checked
unconstrained at definition (M1); interface bounds remain slice 5. `Option[T]`
gains one callback-free generic method in the prelude, `and_opt[U]` (Rust's
`Option::and`). **Deferred — higher-order generic functions** (`map[T,U]`,
`Option.map[U]`/`and_then` taking a `fn(T)->U`): these need first-class function
*values*, which Zap does not yet have — `parse_type` does not parse the
`fn(...)->...` type (grammar reserves it as `func_type`), `resolve_ty` rejects
`Type::Func`, and there is no function-address / indirect-call lowering. That is
a separate feature (parser + codegen + calling convention; GC is already safe
because a code pointer fails `zap_is_heap_ptr`) filed as a follow-up, not part
of the monomorphization epic. Generics machinery is otherwise complete for
callback-free generic functions and methods.

**Update — slice 5 (I#164): interface bounds on type parameters.** A type
parameter may carry a single interface bound (`def announce[T: Display](...)`,
`struct Box[T: Display]`); the bound syntax already parsed (slice 0) and is now
enforced. Enforcement is split along the pipeline (sema checks; `ir` re-derives
types and does not consume sema output, so it cannot call sema's conformance
checker): **sema** does the check-at-definition (Fork M1) — inside a bounded body
a method call on a value of `T: Iface` resolves through `Iface`, typed by the
method's return and rejecting any method the bound does not declare, before any
instantiation; an unbounded `T` stays opaque as in slices 1–4. **ir/mono**
enforces *satisfaction* at each concrete instantiation using the same I#84
structural-conformance rule (re-derived at the AST level), emitting a clear
compile error that names the type, bound, and parameter when the argument does
not conform. Because the body is monomorphized, a bound-method call substitutes
the concrete type and lowers to a **direct call** of that type's method — **static
dispatch, no fat pointer / vtable** (interface *values* keep the dynamic
fat-pointer path from I#84; this is Rust's `impl Trait` vs `dyn Trait` split). The
GC-metadata-free theorem is unchanged: every instance is a concrete struct/enum
with its existing per-struct descriptor, so no collector or `zaprt.c` change.
Operator-dunder interfaces (D-0047) are valid bounds for free (`def sum[T: Add]`)
since they are ordinary interfaces. Tested under both collectors
(`tests/golden/generics_bounds*.zap` + `mono`/`sema` unit tests). **Deferred
(follow-ups):** multiple bounds per parameter (`T: A + B` — grammar carries a
single bound), where-clauses, bounds referencing other type params, and
satisfying an operator bound with a *primitive* argument (only user structs/enums
carry the methods a bound checks today).

**Update — slice 6 (I#165), the final generics slice:** the prelude optional
enum is **renamed `Option[T]` → `Optional[T]`** (Python `typing.Optional`;
see D-0065) and `json` is migrated off `@default`-as-optionality onto
`Optional[T]`. This closes the core generics epic's planned slices; the two
remaining items — the built-in-collection re-skin as user-generic surface, and
higher-order generic functions (which need first-class function values, I#163) —
are tracked separately, not part of I#154. Everywhere this document says
`Option[T]`/`Option.Some`/`Option.None` above, read `Optional[T]` etc.; the old
name has no code left behind it (clean rename, no alias).

**Update — post-core slice (I#170): built-in-collection re-skin DECLINED; they
stay special-cased (resolves Fork X / override #3).** Fork X and open-call
override #3 above scheduled the built-in collections (`list`/`dict`/`set`/`heap`)
to be *re-skinned* as user-generic *types* flowing through monomorphization,
reducing their special-casing. On investigation this was **declined**: a genuine
re-skin cannot be done without a **performance regression** and would **increase**,
not reduce, special-casing. Three facts decide it:
- The collections are **type-erased**: one hand-tuned C-runtime implementation per
  (collection × machine-word kind `Elem = i64|ptr|struct`), shared across all
  element types (`design/RUNTIME-ABI.md` §Collection layout). Monomorphization is
  the opposite — **type-reifying**: a distinct concrete struct per full type-arg
  tuple. Forcing collections through it would wrap the runtime handle in a struct,
  adding a heap object + pointer indirection to every collection = a regression;
  the alternative (register them as generics so mono mangles `list[int64]` →
  `list$int64`, then un-mangle back to `Ty::List(Elem::I64)` in `resolve_ty`) is
  *more* special-casing, not less.
- Their operations are **compiler intrinsics** lowered to `zap_list_*`/`zap_dict_*`
  runtime calls; there is no Zap surface for raw GC-word-buffer push/get/hash, so a
  prelude `struct list[T]` (modelled on `Optional[T]`) cannot carry real method
  bodies. Adding such surface would itself be a user-facing change — forbidden by
  I#170's overriding zero-surface-change constraint.
- **Interop is already achieved** without a re-skin: to the `mono` pass a
  collection is an ordinary `Type::Named` node, so `subst_with`/`unify`/
  `apply_subst` already substitute, unify, and infer `list[T]`/`dict[K,V]`/`set[T]`
  uniformly with user generics (`rename_type` keeps the head and rewrites only the
  args — the one deliberate built-in line). Verified end-to-end:
  `firstOf[T](list[T]) -> Optional[T]`, `list[Pair[int64,str]]`,
  `Box[list[int64]]`, `Optional[list[int64]]` all compile and run.

**Shipped instead (the only safe, zero-regression change):** the one residual
non-uniformity — a `dict`/`set` *literal* passed directly to a generic function
did not drive type-parameter inference, though a `list` literal did — is fixed by
mirroring the list-literal inference for `Expr::Set`/`Expr::Dict` in
`crates/ir/src/mono.rs`. This is purely additive (the case previously errored with
"cannot infer type argument"); typed-variable and explicit-`[K,V]` forms already
worked. No surface, behavior, or performance change to any existing program; all
existing collection + generics goldens pass unchanged under both collectors. New
golden `tests/golden/generics_collections_interop.zap` exercises the interop.
Collections remain special-cased by design — Python-surface fidelity and the tuned
runtime both win over internal uniformity (I#170's own guidance). See
`design/0012-generics.md` §"Built-in collections".

## D-0065 — Optional type spelling (`Optional[T]`) + `json` optionality via `Optional[T]`
**Status:** Locked (ratified by the user 2026-10-20). Implements epic I#154
slice 6 (the final slice); builds on D-0064 (generics + the optional enum) and
D-0059 (`json`/`@derive(Json)`). Tickets: I#165 (parent I#154); touches
`design/0012-generics.md` and `design/0010-json.md`.

- **Name — `Optional[T]`, not `Option[T]`.** The prelude optional enum is spelled
  `Optional[T]`, matching Python's `typing.Optional`, which Zap's Python-literate
  audience already knows. This is a **clean rename** of the shipped `Option[T]`
  (D-0064): no deprecated alias, no `Option` left in the compiler, prelude,
  stdlib, goldens, or grammar (pre-public, so no compatibility surface to keep).
  **Unchanged:** the `Some`/`None` variant names, the tagged + niche
  representations (D-0064 #4), `match` ergonomics, the bare-`None` inference sink,
  and every method (`is_some`/`is_none`/`unwrap`/`unwrap_or`/`and_opt`). Only the
  type identifier changes.
- **Deferred (fast-follow, separate):** `T | None` union sugar for a fully
  Pythonic optional spelling — out of scope here; `Optional[T]` is the canonical
  form it would desugar to.

- **`json` optionality — `Optional[T]` fields, not `@default`.** `@derive(Json)`
  now recognizes an `Optional[T]` field as *the* way to say "nullable / may be
  absent": on **decode**, an absent key *or* an explicit JSON `null` yields
  `Optional.None`, and a present non-null value yields `Optional.Some(decode(v))`;
  on **encode**, `Optional.None` **omits the key entirely** (chosen over emitting
  `null`) and `Optional.Some(v)` emits the inner value. Omit-on-`None` is the
  serde/pydantic default idiom (`skip_serializing_if`/`exclude_none`) and makes
  the absent↔`None` and present↔`Some(v)` round-trips clean and symmetric. The
  inner `T` may be any type the derive already supports (scalars, `str`, nested
  `@derive(Json)` struct). This supersedes design/0010-json.md's original
  "a `@default` field is optional" language (that approach predated the optional
  type).
- **`@default` stays, as an honest fallback.** The `=` literal field default
  (D-0038) keeps its plain meaning — *absent → this fallback value* — matching
  Python dataclass / pydantic defaults. Only the **abuse** of `@default` to encode
  absent-vs-present optionality is removed; `Optional[T]` now carries that.
- **`csv`/`yaml` (D-0063):** their `@derive` surfaces never implemented
  `@default`-as-optionality either (the derive was lenient for v1), so no
  migration is forced; an `Optional[T]` field in a `csv`/`yaml` derive is a
  natural follow-up on the same shared derive core, not part of this slice.

## D-0066 — `Atomic[T]` lock-free atomics (I#176)

The `sync` module gains `Atomic[T]`, the atomic cell deferred by I#103. Zap is
truly parallel (no GIL), so it needs real atomics; the model follows Go
(`sync/atomic`, `atomic.Int64`) / Rust (`AtomicUsize`) / C++ (`std::atomic<T>`),
not Python (which has none).

- **A built-in generic struct, not a special ZIR type.** `Atomic[T]` ships in
  the parser prelude as `struct Atomic[T]: T value` — one machine-word cell — and
  rides the merged user-generics (I#154) monomorphizer unchanged. `Atomic[int64]`
  specializes to a concrete `Atomic$int64 { int64 value }`, `Atomic[Node]` to
  `Atomic$Node { Node value }`, etc. This was chosen over a dedicated
  `Ty::Atomic(..)` (the `Ty::Chan` route) specifically because it makes the
  **GC claim fall out for free**: the pointer variant is an ordinary struct whose
  single field is a reference, so codegen's existing per-struct `ZapTypeDesc`
  emission marks that word as a traced pointer and the precise Immix collector
  scans the atomic slot as a normal GC root — **zero new GC/runtime-C code** (the
  issue's explicit "reuse the ZapTypeDesc machinery" requirement). A scalar cell
  gets a pointer-free descriptor, exactly like `Mutex`/`WaitGroup`/`Once`.

- **Methods are compiler intrinsics, lowered inline — not real functions.**
  `load()`, `store(v)`, `add(n)`/`sub(n)` (integer cells only), `swap(v)`, and
  `compare_and_swap(old, new) -> bool`. A method call on an `Atomic$…` receiver is
  intercepted in lowering (by mangled-name prefix, the same trick the niche
  `Optional` layout uses) and emitted as one of four new ZIR nodes — `AtomicLoad`,
  `AtomicStore`, `AtomicRmw{Add,Sub,Xchg}`, `AtomicCas` — which codegen turns into
  LLVM `load atomic` / `store atomic` / `atomicrmw` / `cmpxchg` on the cell. The
  prelude's placeholder method bodies are never emitted (skipped in lowering); they
  exist only so the generic surface type-checks and monomorphizes like any other
  generic struct. `add`/`sub` yield the **new** value (Go's `Add` semantics);
  `swap` yields the old; a failed CAS yields `False`.

- **Access width.** Each op uses an integer access type derived from the cell:
  `int64`→`i64`, `int32`→`i32`, `bool`→`i8` (LLVM atomics need a byte-sized,
  power-of-two integer, so the `i1` cell is accessed as a byte), a reference
  payload→pointer-wide word via `ptrtoint`/`inttoptr`. `add`/`sub` are rejected at
  lowering for a `bool` or reference cell. Zap has no scalar `uint32`/`uint64`
  today, so the surface is `int64`/`int32`/`bool` + a reference variant; because
  the integer atomic ops are sign-agnostic, unsigned scalars (when added) will flow
  through the same `i32`/`i64` paths with no new work.

- **Memory ordering: sequentially consistent by default, not cornered.** Every
  operation is `seq_cst`. The ordering is carried as an explicit `AtomicOrd` field
  on each ZIR node (only `SeqCst` today), and `cmpxchg` carries separate
  success/failure orderings, so relaxed / acquire-release can be added later (a
  `load_relaxed()`-style method or an ordering argument) without changing the node
  shapes or breaking any existing caller.

- **Unblocks** lock-free / CAS collections (deferred until this landed), lock-free
  fast paths in the runtime, and general concurrent counters/flags.

## D-0067 — First-class function values (`fn(...)->...` + closures, I#163)

Functions become values: a `fn(T, U) -> R` type can be a parameter, field, local,
return value, or generic type argument, and `lambda`s and bare function names are
first-class values. This unblocks higher-order generics (`map`/`filter`/`and_then`
over a callback), the web-framework handler model (I#107), and functional
ergonomics generally. The grammar already reserved `func_type` and `lambda`
(D-0026); this wires them end-to-end.

- **Surface.** The type is `fn(T, U) -> R` (grammar `func_type`); `->` and the
  return type are omitted for a `void` result. `fn` is a **soft keyword**,
  recognized only in type position (immediately followed by `(`), so it stays a
  usable identifier everywhere else — no lexer keyword, no churn to existing code.
  Closure literals are Python's untyped `lambda a, b: expr` (D-0026); a lambda's
  parameter types are **inferred from the expected function type** at its use site
  (a `fn(...)` parameter, an annotated binding, or a `fn(...)`-returning `return`),
  so no new annotated-lambda syntax is introduced. A lambda with no such context is
  a compile error (its parameter types are unknowable).

- **Representation: a single-pointer closure record.** A function value is ONE
  pointer to a GC-heap record `{code_ptr, captures…}` — the code pointer at offset
  0, the captured free variables after it. This was chosen over a two-word
  `{code, env}` fat value (the interface route, D-0016) precisely because a single
  pointer **stores without dangling**: in a struct field, a list element, a return
  slot, or another closure's environment, exactly like any reference. The calling
  convention is uniform: the code pointer has signature `R (ptr env, args…)` and
  the record passes itself as `env`.
  - A **bare top-level function** used as a value gets a compiler-generated wrapper
    `f$fnval(env, args…)` that ignores `env` and calls `f(args…)`; its captureless
    record is `{wrapper_ptr}`.
  - A **lambda** is lifted to a top-level function `$closure$N(env, params…)` that
    reloads its captured free variables from `env` (fields 1..); the record is
    `{lifted_ptr, cap0, cap1, …}`. Free variables are found by a walk of the body
    (minus the lambda's own parameters and any inner binders); only names actually
    bound in the enclosing scope are captured (globals / top-level functions /
    builtins resolve directly in the lifted body).
  - Calling a value (`f(x)`, `fns[i](x)`, `op.f` then call) loads the code pointer
    from the record and does an indirect call (an `invoke` on an exception edge),
    passing the record as `env`.

- **GC claim falls out — zero new runtime C.** The environment is an ordinary typed
  heap object allocated through the existing `zap_alloc_typed` with a precise
  `ZapTypeDesc` emitted exactly like a struct's: the code-pointer word is marked
  non-pointer (never traced) and each captured word by its ZIR pointer-kind, so the
  precise Immix collector scans captured pointers and ignores captured scalars. A
  captureless record's static-looking code pointer and any captured top-level/static
  references are non-heap and skipped by block-registry validation — the same
  property interfaces (D-0016) and value structs (D-0051) already rely on. This
  means **no changes to `zaprt.c` / the collector** (it reuses the per-struct
  descriptor machinery, FORK 4a).

- **ZIR.** `Ty::Func(idx)` (physically a pointer; `idx` interns the signature in
  `Module::fn_sigs`) carries the call signature lowering needs; `Inst::ClosureMake`
  builds a record and `Inst::CallClosure` is the indirect call. The environment is a
  forced-non-inline reference struct (shared identity, outlives its creating frame).

- **sema stays permissive.** Function types and lambdas type as `Unknown`
  (assignable both ways), and a call through a function-typed local is accepted; the
  lowerer owns the real signatures (via `Ty::Func`). Full bidirectional checking of
  function values is a clean follow-up.

- **Scoped follow-ups (noted, not built).** Wiring `Optional.map`/`and_then` and a
  list `map[T,U]` combinator onto this; generic inference of a type argument that
  appears only under a function-value parameter (today the callback's result type
  `U` is given explicitly, `apply[int64, int64](...)`); a value-struct captured
  **by value** into an environment (scalars and references work); a function value
  retrieved from a collection re-attaching its signature without a `fn(...)`
  annotation (collections store a uniform reference word).

## D-0068 — C-style bitfields on value structs (I#173)
**Status:** Locked — refines D-0051; resolves issue #173

A `value struct` field may carry an explicit **bit width**, so several small
fields pack into one machine word (C bitfields), e.g. a 3-bit mode next to a
5-bit level in a single byte. This is deliberately the *easy* half of the old
D-style proposal: **references are excluded**, so there is never a packed pointer
and the precise Immix collector (D-0009/#48) stays entirely out of it — a
bitfield value struct is just a non-traced scalar blob with masked accessors.

- **Surface.** A width annotation `: N` after the field name, type-first and
  C-recognizable (grammar `field ::= … type IDENT [ ":" INT ] [ "=" expr ]`). The
  colon is unambiguous: a field line never opens a block.

  ```
  value struct Pixel:
      int64 r : 5
      int64 g : 6
      int64 b : 5     # 16 bits total -> one u16 backing word
  ```

- **Where.** `value struct` only — a bitfield on a plain (reference) `struct`
  (D-0023) or on an `annotation` is a compile error. **All-or-nothing in v1:** if
  any field declares a width, **every** field must, and the whole struct becomes
  a single packed scalar. (Mixing bitfields with full-width fields — which would
  reintroduce pointer fields and GC scanning — is a documented follow-up.)

- **Field types.** A fixed-width signed integer (`int32`/`int64`, incl. `i32`/
  `i64`), `bool`, or a **tier-1** (unboxed-integer) `enum`. Never a
  pointer/reference (plain struct, `str`, a collection, a nested value struct, an
  interface, a function value), float, `char`, `bigint`, or a tagged (tier-3)
  enum.

- **Widths & limits.** `1 <= N <= type_bits` (`int32`→32, `int64`→64, `bool`→1; a
  tier-1 enum's width must hold every discriminant — a negative discriminant is
  rejected, since the field is unsigned). The widths of one struct sum to **≤ 64**
  (one machine word).

- **Layout & endianness.** Fields pack **least-significant-first in declaration
  order** into the smallest unsigned backing integer (`u8`/`u16`/`u32`/`u64`) that
  holds the total width — which is therefore `sizeof(struct)`. Bit order within
  the word is fixed (LSB-first); the word itself is an ordinary integer, so its
  byte order is the platform's. Values round-trip within a program; a
  cross-platform binary layout is **not** guaranteed in v1.

- **Overflow / sign.** A signed integer bitfield stores the low `N` bits and reads
  back **sign-extended** (round-tripping `[-2^(N-1), 2^(N-1)-1]`); `bool` and enum
  read back zero-extended. A write keeps the low `N` bits (C truncation); a
  literal default that does not fit is a compile error.

- **Lowering (ZIR/codegen).** `StructLayout.packed` carries the backing `Ty` and a
  per-field `{offset, width, signed}` slice. Codegen emits the LLVM type as a
  one-element `{ iN }` aggregate (so it stays pointer-addressed like any struct —
  `StructNew`, value-copy, array element, generic type arg all work unchanged);
  `FieldGet`/`FieldSet` become shift+mask on the backing integer instead of a GEP.
  Because the aggregate holds no pointers, its GC type descriptor has zero pointer
  offsets — **no `zaprt.c` / collector changes**, reusing the per-struct
  descriptor machinery exactly as D-0067 and D-0051 do.

**Rationale:** gives the "Python devs who need performance" audience C-style
compact layouts for flags/headers/packed records on the zero-indirection value
struct, while the no-pointer restriction keeps the precise GC and the language's
simplicity untouched. Mixed bitfield/full-width layout and a guaranteed
cross-platform binary encoding are the scoped follow-ups.

## D-0069 — Context-manager protocol & `with` (I#185)
**Status:** Locked — implements the general `with`; refines D-0027. Design:
`design/0015-context-managers.md`.

The `with` statement drives a Python-faithful context-manager protocol. A
manager is any struct defining `__enter__`/`__exit__`:

- `__enter__(self) -> T` runs on entry; `with M as x:` binds `x` to its result.
- `__exit__(self)` runs on **every** exit path: normal fall-through, early
  `return`/`break`/`continue`, and panic/unwind.

```
with lock:              # acquire on entry, release on every exit
    critical_section()

with open(path) as f:   # f closed on every path
    use(f)
```

- **Desugaring.** `with M as x:` ≡ `x = M.__enter__()` then a finally-equivalent
  running `M.__exit__()`. Lowered by `lower_with_items` (ir) with a per-`with`
  landing pad for the unwind path (re-raises, chaining to any enclosing manager)
  and a **cleanup stack** walked by `return`/`break`/`continue` for the
  structured early exits. The *same* cleanup stack now also runs a
  `try ... finally`'s `finally` on early exit — closing the gap I#22 deferred, so
  `finally` is Python-faithful (always runs) and `with lock:` cannot leak the
  lock on an early `return`.
- **Multiple managers.** `with a, b:` nests left-to-right (`b.__exit__` before
  `a.__exit__`); supported in v1.
- **Std guard.** Prelude `Lock`/`RLock`/`Semaphore`/`Condition` implement the
  protocol (`__enter__` acquires & returns self, `__exit__` releases), so
  `with lock:` is the idiomatic mutex guard; `as NAME` is optional there.
- **v1 divergence from CPython (deferred).** `__exit__(self)` takes no
  `(exc_type, exc_value, tb)` triple and **cannot suppress** an in-flight
  exception. The 4-arg suppressing form is a fast-follow gated on typed-exception
  introspection (I#12). The surface (`with M as x:`, `__enter__`/`__exit__`)
  stays Python-faithful; only `__exit__`'s arity is reduced for v1.

**Rationale:** resource cleanup that is correct on *all* exit paths is the whole
point of `with`; the lock guard is the motivating case and demands that early
`return` release the lock, which forced the shared cleanup-stack fix for
`try/finally` too. The reduced `__exit__` arity keeps the lowering a plain
re-raise until typed exceptions land.

## D-0070 — Versioning & stability policy: the 1.0 contract (I#205)
**Status:** Locked (policy). Full text: `docs/STABILITY.md`. Epic I#158, Area D2
(`design/0016-platform-1.0.md`). Resolves the "compatibility / versioning
promise" open question. Blocks the spec-freeze audit (#206) and release
process (#207).

Zap is distributed as **one artifact** (the `zap` toolchain) carrying **one
version** — the `Cargo.toml` `[workspace.package] version` — interpreted as
**SemVer 2.0.0**. That single version covers several surfaces (language, stdlib
API, CLI, package format, runtime/ABI); **a release's bump is the maximum change
class over all surfaces**.

- **MAJOR** = a backward-incompatible change to any *Stable* surface; **MINOR** =
  a backward-compatible addition (new syntax/API/flag, additive package-format
  change, **graduating an Experimental surface to Stable**, **deprecating** a
  Stable surface, new target platform, MSRV bump); **PATCH** = bug fixes with no
  surface change and no behavior change to a *conforming* program.
- **Whole-program AOT (D-0021) ⇒ no public runtime ABI.** There is no dynamic
  linking of separately-compiled Zap code, so Zap promises **no** stable binary
  ABI between units or compiler versions, no value-layout stability (D-0051/
  D-0067/D-0046), and no `zaprt` ABI. The runtime/ABI tier is **Internal**; the
  eventual C FFI (D-0012) ships **Experimental** and is governed from then on.
- **0.x regime (now):** no compatibility promise; `0.MINOR` may break anything,
  `0.x.PATCH` is fixes-only. The `SPEC.md` `Version:` header (0.2) is an
  editorial doc revision; the `Cargo.toml` version is authoritative and is
  reconciled with the spec at 1.0.
- **1.0 promise (Go-1 style):** a program using only **Stable** surfaces that
  compiles and runs under 1.0 keeps compiling and behaving across all of 1.x.
  **Does not cover** Experimental/Internal surfaces, bug-for-bug behavior
  (fixable at PATCH/MINOR), performance/GC/scheduler timing, unspecified
  iteration order, value layout, diagnostic text, `zap ir`/`zap expand` output,
  or security/soundness fixes (narrow carve-out allowed at MINOR/PATCH with
  sign-off).
- **Three tiers** (Stable / Experimental / Internal). Experimental is opt-in and
  signposted (target: `[experimental]` allow-list in `zap.toml` + compiler warn);
  Experimental→Stable graduates at a MINOR with a DECISIONS entry. The
  authoritative 1.0 Stable set is produced by the **#206 audit** — `docs/STABILITY.md`
  §4.4 provides only a provisional seed (e.g. `threading`, Python interop,
  arrays/SIMD, C FFI, WASM provisionally Experimental).
- **Deprecation:** a Stable surface is deprecated (warning) at a MINOR, stays
  functional for the rest of the MAJOR, and is removed only at the next MAJOR.
  **Breaking changes** require a design doc + DECISIONS entry + migration guide,
  with a `zap fix`-style migrator as a goal.
- **Editions: rejected for 1.0.** Whole-program AOT removes the cross-edition
  linking problem editions solve; Zap uses the Go model (evolve within a MAJOR,
  batch breaks into the next) plus a lightweight `language = "<major>.<minor>"`
  pin in `zap.toml` instead.
- **Windows for support window:** the §3 promise holds for all of 1.x; the prior
  MAJOR gets security/critical fixes for ≥12 months after the next MAJOR.
  Platform matrix: adding a platform is MINOR, dropping one is MAJOR. MSRV/LLVM
  build-dep bumps are MINOR (not a Zap-program surface).

**Rationale:** "make it public / call it 1.0" is a *commitment*, not a feature —
it needs a precise, enforceable definition of what stable means, what can still
change, and how surfaces graduate, before any installer is shipped or anything
is labeled 1.0. The single-version/max-bump scheme keeps the promise simple for
a single-artifact toolchain; the whole-program AOT model lets us refuse an ABI
promise honestly; the Go-1 compatibility model + language pin gives long-lived
stability without the complexity of editions.

## D-0071 — Stable error-code scheme: `ZAPnnnn` (I#157/F1, #239)
**Status:** Locked (scheme). Full text: `docs/STABILITY.md` §3.4. Issue #239,
epic I#157 (`design/0021-tooling.md`, Area F). Extends the 1.0 contract (D-0070).

Every diagnostic the toolchain emits carries a stable **error code** `ZAPnnnn`
(`ZAP` + four digits). The code — **not** the message prose — is the
machine-parseable identifier tools and coding agents key off; this is the
pillar-1 (agent-authorship) multiplier that lowers iterations-to-green (the
metric I#178 charts).

- **Format:** `ZAP` + four digits. Severity (error/warning) is **orthogonal** —
  carried by the diagnostic, not encoded in the code. The leading digit is the
  category/phase: `1` lex, `2` parse, `3` name/resolution, `4` type, `5` semantic/
  declaration validation, `6` back end (lowering/IR/codegen); `0` reserved for
  meta (ICE, not-yet-implemented), `7`–`9` reserved for future phases.
- **Single source of truth:** a registry in the `zapc_diag` leaf crate generates
  both the typed constants used at emission sites (so an unregistered code cannot
  be emitted) and the data behind `zap explain <ZAPnnnn>`. A code identifies a
  *condition*, so one condition reuses one code across sites.
- **Surfaced** on the CLI (`error[ZAPnnnn]: …`), on the `zap mcp` / `--json`
  structured diagnostic surface (additive `code` field), and via `zap explain`.
- **Stability (see STABILITY.md §3.4):** a Stable code's documented *meaning* is
  stable within a MAJOR; adding a code is MINOR; renumbering/removing/repurposing
  is breaking (MAJOR, after deprecation); **message text is never stable**;
  broadening is MINOR, narrowing is breaking for the old code; severity relax is
  MINOR, tighten is a language-level change.
- **Tier:** codes ship **Experimental** and may be **renumbered freely pre-1.0**;
  the **#206** spec-freeze audit ratifies the Stable set at 1.0.

**Rationale:** stable, phase-categorised codes give agents and tooling (LSP, MCP,
fmt) a durable handle on each diagnostic that survives the message-wording churn
the stability policy explicitly disclaims — turning "parse the prose" into "look
up the code", which is both more reliable for machines and cheaper to document.

## D-0072 — Queryable frontend analysis API (I#157/B1, #228)
**Status:** Locked (API shape). Full text: `design/0022-analysis-api.md`. Issue
#228, epic I#157 (`design/0021-tooling.md`, Area B). The LSP's foundation,
consumed by #229/#230.

The frontend gains a **position-keyed analysis surface** so tooling (LSP first)
can ask "what symbol / type / definition is at this offset?" — the state the
resolver already computes but the compile path discards.

- **New leaf crate `zapc_analysis`** over `syntax`/`sema`/`sema_types`/`diag`
  (no LLVM), not a `sema` module: keeps the type checker's surface to the two
  gated hooks below and gives #229 one in-process dependency. It exposes
  `Analysis::analyze(src)` with `diagnostics`, `type_at`, `symbol_at`,
  `definition_of`, `references`, `document_symbols`, and a `LineIndex`
  (byte-offset ⇆ 1-based line/col; the LSP UTF-16 layer is #229's, layered on
  top). Keyed by byte offset ([`Pos`]).
- **Resolver-state retention is additive and opt-in.** `zapc_sema::Checker`
  gains an `Option<AnalysisFacts>` sink, set only by the new
  `analyze_queryable` entry point; `check`/`analyze` leave it `None`, so the
  **compile/codegen path records nothing and is byte-identical** (proven by
  unchanged goldens + a parity test). The facts are three span-keyed tables
  (expr types, local use→def resolutions, binding def sites); globals are
  AST-derived in `zapc_analysis`. The only always-on change is `declare` taking
  a `Copy` def span it drops when not analysing.
- **Incremental:** recompute-per-document now (the #129 crate split makes it
  cheap); the immutable-per-snapshot, offset-keyed handle is the boundary a
  future salsa-style engine memoizes behind, so #229/#230 are insulated.
  Cross-file go-to-def widens the def target to `(file, span)` in a later
  multi-module ticket (D-0052/#190) without changing query names.
- **Def-span fidelity:** name-precise for name uses / `for` targets / match
  captures; construct-granular for `let`/params/comprehension vars (no name-only
  sub-span on those declarations yet) — tightens for free when A1 (#225) lands.
- **Tier:** a new public tooling surface, shipped **Experimental** under the
  stability policy (D-0070), like the LSP/`zap doc` surfaces.

**Rationale:** the diagnostics half of an LSP was already free (`check_source`);
the interactive half needs the resolver's decisions kept, not recomputed. Making
retention an opt-in side-table — rather than restructuring the checker — buys
symbol/type/def-at-position without touching compile behaviour or perf, and the
leaf-crate boundary matches #129's intent (frontend reused by tooling without
LLVM).

## D-0073 — Interactive REPL via in-process LLVM JIT (I#159)

**Status:** Accepted. Full text: `design/0025-repl.md`. Issue #159, epic I#157
(`design/0021-tooling.md`). The engine behind runnable doc examples (#234) and
the web playground (#238).

`zap repl` executes typed Zap incrementally by reusing the real
`AST → ZIR → LLVM` backend through an **in-process MCJIT**, so REPL code has
**identical semantics to compiled code** (same monomorphization, value-struct
layout, exceptions, Immix GC). A second (tree-walking) interpreter was rejected
as a divergent second semantics — fatal for a "prototype == ship" language. ORCv2
was the stated target, but inkwell 0.5 exposes no safe ORCv2, so MCJIT is used
(functionally equivalent for the REPL: multi-module engine + process-symbol
resolution, both validated).

- **One process, one session, one thread.** The C runtime is compiled once and
  loaded `RTLD_GLOBAL` (its GC constructor runs; MCJIT resolves `zap_*` by
  `dlsym`); the runtime's one "main mutator" means a session runs on one thread.
- **Session state = runtime slots.** The ZIR has no module-level globals, so a
  `let` value persists in a fixed table of 64-bit runtime slots (stable
  addresses; a pointer slot is GC-rooted once via the existing `zap_gc_add_root`,
  evacuation-safe, and conservatively scanned under Boehm). Each entry re-declares
  prior bindings from their slots in a generated `__repl_entry` prelude and writes
  new/updated values back on success; a failed entry commits nothing. Shadowing
  assigns a fresh slot. The only new frontend surface is the
  `__repl_load_*`/`__repl_store_*` lowering intrinsics (sema builtins → runtime
  slot calls) and the `__repl_entry*` top-level landing pad.
- **Errors.** A compile error is reported with its `ZAPnnnn` code and the entry
  discarded; an uncaught runtime exception is caught by `zap_repl_call` (a
  non-exiting boundary; `zap_uncaught` unwinds back to the loop) and reported.
  The session survives both.
- **MCJIT + dynamic TLS.** MCJIT cannot emit a correct access to the `__thread`
  `zap_shadow_head` in the dlopen'd runtime, so codegen gains a JIT mode that
  fetches the shadow-head slot via a `zap_shadow_head_addr()` runtime helper; the
  AOT object path is unchanged.
- **First cut.** Persists `int*/bool/char/str/bytes/list/dict/set` and
  explicit-typed bindings (incl. `fn(...)` closures); defers float bindings,
  cross-entry top-level `def`/type persistence, and readline history. Host-only
  (needs LLVM), gated on the `codegen` feature like `zap run`. New dep: `libc`
  (dlopen/dlsym) in codegen.

## D-0074 — Doctests: runnable docstring examples (`zap test --doc`, I#234)

**Status:** Accepted. Issue #234, epic I#157 (`design/0021-tooling.md`); builds on
the doc model (#232, D-0041), the Markdown renderers (#233), and the REPL
`Session` engine (#159, [[D-0073]]).

A *doctest* is a runnable example embedded in a docstring. `zap test --doc [path]`
extracts the examples from every docstring under `path`, runs each through the
REPL `Session` (so a documented example has **identical semantics to compiled
code** — no second executor), and checks it against its stated behaviour; exit is
non-zero on any failure.

- **Example format.** A fenced ```` ```zap ```` block in a docstring is one
  example, run as a single `Session::eval` in a fresh (reset) session — so
  examples are self-contained and isolated. Other fences (```` ```text ````,
  bare) are ignored. Expectations are `#` comment directives, keeping the block
  plain, Python-readable, agent-writable Zap:
  - `# => <text>` — one expected **stdout** line (repeat, in order; a trailing
    bare expression auto-prints, so `x` + `# => 42` asserts the value);
  - `# raises: <substr>` — must raise an uncaught runtime exception whose message
    contains `<substr>`;
  - `# error: ZAPnnnn` (or `# error[ZAPnnnn]`) — must fail to compile with that
    stable code ([[D-0071]]);
  - no directive — must compile and run clean (stdout unchecked).
  `# =>` and `# raises:` combine; `# error:` is exclusive. A block that produces
  diagnostics with no `# error:` directive is a **failure** (a broken example).
- **Self-contained first cut.** The session does not load the enclosing module's
  declarations (cross-entry/module `def`/type persistence is deferred, I#252), so
  an example cannot yet call the item it documents by name — it uses literals,
  builtins, stdlib imports, and inline logic. Auto-loading the module into the
  doctest session is the obvious follow-up.
- **Slots into `zap test`.** Doctests ride the test verb (cf. `pytest
  --doctest-modules`): `zap test --doc` discovers **all** `.zap` under the path
  (docstrings live in ordinary source), reuses the `@test` framework's report
  model (human + `--json`), and is codegen-gated like `zap run`/`zap repl`. The
  `@test` path, its report API, and all goldens are unchanged.
- **Stdout capture.** The landed `EvalOutcome` surfaces `diagnostics` +
  `runtime_error` only, and auto-print is emitted as `print(...)`, so the runner
  captures each snippet's output at the **file-descriptor** level (redirect fd 1,
  `fflush`, restore) rather than changing the shared engine or the REPL loop. New
  dep: `libc` on the driver (codegen-gated). No grammar change — example syntax is
  docstring *content*, not Zap grammar.

## D-0075 — Web playground over the shared `Session` engine (`zap playground`, I#238)

**Status:** Accepted. Issue #238, epic I#157 (`design/0021-tooling.md`, Area E);
builds on the REPL `Session` engine (#159, [[D-0073]]) and shares its single
executor with doctests ([[D-0074]]). See `design/0026-playground.md`.

A *playground* is a local web UI — a code editor and a **Run** button — that
compiles and runs a Zap snippet and shows its stdout, auto-printed value, and
`ZAPnnnn` diagnostics. `zap playground [--host H] [--port N] [--open]` serves it;
it is codegen-gated like `zap run`/`zap repl`.

- **Server-side native execution, not WASM.** The WASM target is post-1.0
  (B-track, deferred), so a snippet cannot run in the browser. It runs
  server-side through the same REPL `Session` (`Session::eval` → `EvalOutcome`),
  so a snippet behaves exactly as it will when compiled — **one semantics**, no
  second executor. Rendering of stdout/value/diagnostics is therefore identical
  to `zap repl`/doctests.
- **The server runs untrusted native code, so the sandbox is the design.** Each
  `POST /run` executes in **its own short-lived worker process**
  (`zap playground-worker`), never a shared in-process `Session`: the engine is
  in-process MCJIT with a process-global GC/scheduler and hard faults abort the
  process, so a shared session would leak state across requests and a single
  segfault would take the server down. One process per request gives isolation
  (no shared heap/GC/scheduler) and crash containment (a segfault/abort kills
  only the worker; the parent reports `crashed` and stays up) by construction.
- **What the first cut enforces.** In the worker: `RLIMIT_CPU`, `RLIMIT_AS`,
  `RLIMIT_FSIZE`, `RLIMIT_CORE=0`, and an `alarm` armed *after* startup so the
  per-snippet time budget does not include compiling the runtime / JIT init. In
  the parent: a wall-clock backstop (snippet budget + startup grace), an output
  byte cap (truncate runaway prints), a cap on concurrent workers (HTTP 429 on
  excess), and process-group kill on timeout. Terminating signals map to stable
  statuses (`timeout`/`output_limit`/`crashed`). Binds `127.0.0.1` by default; a
  non-loopback bind warns.
- **What it defers (deployment hardening).** True filesystem/network/syscall
  **denial** needs an OS sandbox (seccomp / namespaces / a container), which is
  platform-specific and depends on the deployment target; it is a **gating
  follow-up before any exposure beyond loopback**. The residual risk (a dev-host
  worker can still read the filesystem / reach the network) is accepted only
  because the deliverable is a not-yet-deployed, loopback-only local server.
- **Minimal surface, no new crates.** A hand-written `std::net` HTTP/1.1 server
  (four routes) over the in-house `json` codec — no web framework — mirroring the
  LSP/MCP decision to take no transport dependency; the sandbox uses `libc`
  (already a codegen-gated driver dep) for `setrlimit`/`alarm`/`setpgid`/`kill`;
  the editor is one embedded HTML page with vanilla JS (no bundler/framework).
  Share links are stateless — the snippet is encoded in the URL fragment
  (`#code=`), so nothing is stored server-side. No grammar change (a tool, not
  language). Deferred follow-ups: OS-sandbox hardening, incremental output
  streaming (SSE over the worker pipe), a cached precompiled-runtime image for
  faster per-request startup, and a server-side share/paste store.

## D-0076 — 1.0 spec-freeze: the ratified Stable set (I#206)
**Status:** Locked (ratification). Full audit: `design/0029-spec-freeze.md`.
Epic I#158, Area D1. Ratifies the Stable set that D-0070 (`docs/STABILITY.md`
§4.4) and D-0071 (§3.4) explicitly deferred to this audit; recorded in
`docs/STABILITY.md` §4.4 (surfaces) and §7.3 (platforms), with `SPEC.md`
Appendix B carrying the matching per-section tier.

The #206 audit surveyed the implemented tree (not just the docs) and fixes the
authoritative 1.0 Stable / Experimental / Internal classification. Posture is
**conservative**: promising stability is a one-way door (frozen for all of 1.x),
so a young/under-specified/platform-fragile surface ships **Experimental** and
graduates later at a MINOR (§4.2) — cheap and additive — rather than being
frozen prematurely.

- **Language Stable:** declarations/scalars/strings/collections/tuples, structs
  (+`value struct`)/interfaces/enums (tier-1 **and** tier-3 sum types), operators
  + overloading + `@derive(Eq,Ord,Hash,Repr)`, control flow + iteration protocol,
  functions/lambdas/generators + default/keyword/variadic args, **first-class fn
  values + closures** (D-0067), comprehensions/slicing, exceptions, `with`/context
  managers (D-0069), modules/imports/visibility, regex, decorators core +
  `@derive(Json)`, **generics incl. bounds** (D-0064), coroutines/channels/
  `select`/`scope:`/`spawn detached`, sync primitives + **`Atomic[T]`** (D-0066),
  `Optional[T]` (D-0065), and **`set`** — literals `{1, 2, 3}`, comprehensions,
  `.add`/`in`/`len`/iteration, and the `set[T]()` / `set(iterable)` constructors —
  **graduated Experimental→Stable** per #608/#609 (epic #614 D16/D17; recorded in
  `docs/STABILITY.md` §4.4, which this line is synced to). **Experimental:** numeric
  arrays/SIMD, C-style
  bitfields (D-0068), Python interop, `@derive(Yaml)`/`@derive(Csv)`;
  `__iadd__`-family in-place ops remain **not-yet**. **Internal:** value/memory
  layout, representation, GC/scheduler (§1.5).
- **Stdlib (per module) Stable:** built-ins (+`heap`), `io`/`fs`/`os`/`sys`/
  `process`, `math`/`random`, `time`/`datetime`, `collections` extras (`deque`/
  `bisect`/`oset`), `sync`, `json`, `logging`/`argparse`, and the `signal`/`gc`/
  `runtime` **API** (their dump/stats *format* stays Internal). **Experimental:**
  `crypto`, `net`/`http`/`tls`, `zlib`/`gzip`, `yaml`, `threading` (migration-
  only). `strings`/`collections`/`csv`/`testing` are **not** importable modules
  (str methods / built-in containers + the extras / `@derive(Csv)` / the `@test`
  framework) — SPEC §18 corrected.
- **CLI Stable:** `run`/`build`/`test`/`fmt`/`new`/`init`/`add`/`remove`/`zenv`/
  `explain`/`doc`/`version`/`help` (verbs + flags + exit codes). `mcp`/`lsp`/
  `repl`/`playground` verbs Stable, protocols Experimental; `ir`/`expand`/
  `inspect` output Internal; all `--json` schemas Experimental until stabilized;
  `playground-worker` Internal. (SPEC §17 gained the shipped `doc` and `lsp`.)
- **Package format Stable:** `zap.toml`/`zap.lock`/MVS resolver/`git`+`path`
  sources/checksum DB (D-0052). **Experimental:** the registry read path (D-0027,
  read-only, no publish path).
- **Diagnostics:** the `ZAPnnnn` scheme + `zap explain` + the documented
  **meaning** of every non-meta code (117 of the 119 registered) are **Stable**;
  the meta band (`ZAP0001` ICE, `ZAP0002` not-yet-implemented) is excluded;
  message **text** is never stable (§3.4).
- **`zap fmt`:** the tool + its parse-preserving/idempotence contract + exit
  codes are **Stable**; the **exact byte-for-byte rendering is not promised** (the
  Go/`gofmt` stance — it may be refined within 1.x; a reformat is never a semantic
  change).
- **Platform matrix (§7.3):** Linux x86-64 and Windows x86-64 **tier-1 (Stable,
  CI-gated)**; macOS x86-64 **tier-2 (Supported — not yet CI-gated, NOT under the
  §3 promise)** pending a macOS CI runner + PR#259, graduating at a MINOR; macOS
  arm64 **experimental** (#260 JIT unwinder); aarch64-Linux **experimental**
  (#223 multicore GC race); WASM post-1.0. "Stable" for a platform means the §3
  promise is continuously CI-verified there.
- **Freeze mechanism:** recorded as the `docs/STABILITY.md` §4.4 Stable-set table
  + §7.3 matrix and `SPEC.md` Appendix B per-section tiers + "frozen for 1.0"
  markers; post-freeze additions stay additive (MINOR, §1.2/§4.2). The editorial
  `SPEC.md` `Version:` is bumped to `0.3` (freeze revision) but **not** stamped
  `1.0` — that reconciliation happens at the 1.0.0 **release** (#207), per §2;
  the toolchain version in `Cargo.toml` stays authoritative.

**Rationale:** "call it 1.0" is a commitment, not a feature (D-0070). The audit
makes the commitment concrete and honest: it freezes the mature core, keeps the
young/fragile surfaces Experimental so they can still evolve, refuses to promise
what CI does not continuously verify (macOS), and follows gofmt in not freezing
exact formatter output — all one-way doors chosen deliberately and reversibly
only in the additive direction.

## D-0078 — `concurrent` lock-free collections (I#184)
**Status:** Accepted (ratified 2026-10-27). Design: `design/0031-concurrent-collections.md`.
Builds on D-0066 (`Atomic[T]`) and D-0008/D-0009/I#120 (precise moving Immix GC);
governed by D-0076 (1.0 freeze) as an additive **Experimental** surface.

Zap ships a small `concurrent` stdlib module of CAS-based collections built on
`Atomic[T]`. **Phase 1** (this ticket) is exactly a lock-free **`Counter`** (over
`Atomic[int64]`) and an unbounded **MPSC `Queue[T]`** (Vyukov: a multi-producer
atomic tail-swap + publish, a single-consumer `pop`). The concurrent map is
**deferred** (a later sharded-`Mutex`+`dict` ticket, not a CAS map); MPMC is a
later additive phase.

- **Reclamation: lean on the GC.** Nodes are ordinary heap structs; reclamation
  is the tracing moving collector — **no** hazard pointers, epochs, write/read
  barriers, or pinning, and **no new `zaprt.c`/`zapgc`/runtime-C code**. This is
  sound because evacuation is stop-the-world, mutators observe moves load-at-use,
  and tracing reclaims only the unreachable (design §4).
- **Binding invariant (§4.4):** every stored pointer lives in a **genuine
  reference slot** (an `Atomic[T]` cell or a struct field) — never packed, tagged
  or integer-cast — so precise tracing sees and (under the moving collector)
  forwards it. ABA is moot because a referenced node is never reclaimed, so
  version-counter pointer-packing is neither needed nor allowed.
- **Memory ordering:** `seq_cst` throughout (the only `Atomic[T]` order today).
  Non-pointer instantiations (`Queue[int64]`, handles) are correct on every
  platform; a **reference-payload** `Queue[T]` additionally relies on the moving
  collector relocating pointer graphs and therefore inherits the open
  aarch64-Linux evacuation race **I#223**, so it is trustworthy on that platform
  only once I#223 is fixed (§4.6).
- **Surface:** concurrency lives in the **type name**, with **no new syntax** and
  no change to any existing type. `concurrent.Counter()` is a module constructor
  (non-generic, the `threading.Thread()` pattern); the generic `Queue[T]` is a
  bare prelude type built with `new_queue[T]()` — the language already uses bare
  generics (`Atomic[T]`, `Optional[T]`) and reserves module-qualification for
  non-generic types, because a module-qualified *generic type path* is not in the
  grammar and adding it was out of scope. No `len()`/iteration (a lock-free queue
  has no consistent snapshot); `pop()` is comma-ok (`v, ok = q.pop()`), returning
  `(Optional[T], bool)`.

**Rationale:** lock-free earns its complexity only for a counter and a
contended producer/consumer queue; a map is better served by sharded mutexes.
Leaning on the existing GC (rather than building a reclamation subsystem) is both
correct here and an order of magnitude less code (design §4/§5), and keeps the
whole feature additive and runtime-free.

## D-0080 — REPL v1 polish: cross-entry declarations, floats, readline, user-type render (I#252)

**Status:** Accepted. Follow-up to [[D-0073]] (I#159); full text in
`design/0025-repl.md`. Finishes the four items the REPL MVP deferred, all within
the accepted MCJIT + runtime-slot model (no architectural extension).

- **Cross-entry top-level `def`/`type`/`enum`/interface persistence** — the
  session accumulates top-level declarations by name (newest wins, position
  preserved) exactly as it already accumulates imports, and re-emits them at
  module scope in every later entry so each entry type-checks and links against
  them. To keep those re-emitted definitions from colliding as duplicate symbols
  across the MCJIT's accumulated modules, codegen's JIT mode gives every function
  **internal linkage** except the symbols the engine looks up (`main`,
  `__repl_entry_N`); each entry module then carries its own private copy. The AOT
  path is unchanged. *Limitation:* a persisted top-level `def` cannot reference a
  session `let`-binding (bindings are thunk-locals, not module globals), and a
  struct/enum **instance** still does not persist (only the type definition does).
- **Float session bindings** — `float64`/`float32` bindings persist in the same
  64-bit slot cell, reinterpreted as a `double` by new `zap_repl_slot_{get,set}_f64`
  runtime entry points (a float is never a GC pointer, so the slot is unrooted;
  `float32` round-trips exactly via widen-on-store / narrow-on-load). New
  `__repl_load_f64`/`__repl_store_f64` lowering intrinsics mirror the i64/ptr pair.
- **Readline + persistent history** — an interactive terminal gets line editing
  and `~/.zap_history` via `rustyline` (`default-features = false` +
  `with-file-history`, codegen-gated to the REPL). A piped/non-interactive stdin
  (the scripted-stdin test harness) falls back to the plain line reader, so test
  input stays byte-for-byte predictable; the line editor is never engaged there.
- **User-type rendering (minimal).** A bare user value auto-prints through
  `print(...)` only when its type carries a renderer (`__str__`/`__repr__` or
  `@derive(Repr)`); otherwise it falls back to a `<TypeName>` placeholder instead
  of a compile error. The **general `repr`/Display protocol is explicitly NOT
  designed here** — it is shared with `print()` and is language-wide (see the
  follow-up on I#252); the `@ 0x…` address form is deferred with it (no address
  intrinsic exists yet).

New dep: `rustyline` (codegen feature). Still host-only (needs LLVM), POSIX-only
(the JIT does not yet support Windows, so `$HOME` locates the history file).

## D-0081 — Zap-to-Zap module & package imports (I#283)

**Status:** Accepted — full text in `design/0034-modules.md`. **Stage A**
(intra-project local modules) and **Stage B** (cross-package dependency imports
resolved through `zenv`, D-0052) are both implemented. Concretizes [[D-0028]]
(module/visibility model) and
[[D-0052]] (logical dependency names via `zenv`) into the compiler front end so
user code can span files and a library package can be imported. Surfaced by
dogfooding the AWS SDK (D-0011 §8); governed by D-0076 (modules/imports/
visibility is already Stable).

- **A module is a file; a package is a directory with a `zap.toml`** (D-0028).
  Members are accessed **qualified** through the imported name (`a.helper()`),
  as stdlib is today; there is **no** `from x import y` form (I#70).
- **Path resolution.** Within a search root, `x.y.z` → `<root>/src/x/y/z.zap`
  and bare `x` → `<root>/src/x.zap`. The first segment picks the root, in fixed
  precedence: (1) compiler-known **stdlib** module (D-0056, unchanged), (2) a
  **dependency** logical name → that package under `$ZAP_ZENV/pkg/<name>` with
  the remaining segments mapped within it (D-0052), (3) otherwise a **local**
  module within the importing file's own package `src/`. A local file colliding
  with a stdlib/dependency name is shadowed (warning); higher precedence wins
  deterministically because those names are 1.0-stable surface.
- **Visibility** (D-0028, enforced): public = top-level name not starting with
  `_`; a qualified access to another module's `_name` is a compile error; no
  export marker, no re-export in v1.
- **Entry & graph.** Entry stays `src/main.zap` / the explicit file; the compiler
  discovers the import graph transitively and compiles the closure. **Non-entry
  modules are declaration-only** (a top-level executable statement is an error) —
  so importing has no import-time side effects or init order, which makes the
  compilation strategy sound and cycles a pure naming question. v1 **rejects**
  import cycles with a diagnostic (open: allow-now, since declaration-only makes
  it sound).
- **Compilation strategy (internal, not observable).** Merge the import graph
  into **one** AST module before lowering, with module-qualified internal
  symbols, and reuse the existing single-module `lower_module` →
  `build_executable` path. AOT stays a single LLVM module, so the [[D-0080]]
  JIT internal-linkage behavior (REPL MCJIT only) is not involved and
  monomorphized generics keep working. Separate-object linking is rejected for
  v1 (would commit a cross-object symbol ABI). The merged AST keeps built-in
  imports for alias resolution and prelude discovery, including for stdlib calls
  that occur only inside f-string fields (#2445).
- **Staging.** Stage A = intra-project local modules (closes the #283 repro);
  Stage B = cross-package dependency imports via `zenv` (reuses Stage A; most
  coupled to D-0052/D-0027). No IR-schema or runtime-ABI boundary is touched; no
  new external deps.
- **Open:** cycle policy (reject vs allow), package root-module convention
  (`src/<name>.zap` vs `src/lib.zap`), re-export/aggregation, shadowing
  (warning vs error).

## D-0082 — Portable link profile for AL2023 / AWS Lambda (I#287)

**Status:** Accepted — implemented. A `zap build --portable` / `zap run
--portable` flag (env `ZAP_PORTABLE=1`) that produces a **self-contained static
binary** that runs on minimal / older-glibc distros — specifically **Amazon
Linux 2023** (glibc 2.34), the AWS `provided.al2023` Lambda base. Surfaced by the
aws-lambda-runtime Docker image (I#89a): the prebuilt Ubuntu-24.04 toolchain
image ([[D-0081]] companion, #277) emits a binary dynamically linked against
glibc 2.39, which exits 127 on AL2023 because glibc symbol versions are fixed at
link time. Governed by D-0076 (`run`/`build` are Stable; this is a new, additive,
**Experimental** flag — STABILITY §12.5).

- **Why static over the alternatives.** Three options unblock the AWS base image:
  (a) an AL2023-based toolchain image variant, (b) a static/musl link mode, (c) a
  CPython-off build. We take **(b)+(c)**: a full static (`-static`) link removes
  the glibc symbol-version floor **entirely**, so one bootstrap runs on AL2023
  *and* every other Linux — broader than an AL2023-only image, and built from the
  **existing** image with no new base. A glibc-version-floor-via-old-base build
  was rejected as narrower (binary stays dynamic; needs a dedicated old-glibc
  build host).
- **CPython is dropped in `--portable` only** (`-DZAP_NO_CPYTHON`; no `pkg-config
  python3-embed`; no `-rdynamic`). libpython3.12 is absent on AL2023 and static
  libpython is impractical, and CPython embedding (D-0012, #27) is fundamentally
  at odds with a self-contained static binary. This **reuses the existing
  `ZAP_HAVE_CPYTHON` guard + stub path** that Windows v1 ([[D-0012]] context,
  I#198) already ships: `import python` lowers and links but raises a *catchable*
  Zap exception at runtime. **The default build is unchanged** — CPython interop,
  `-rdynamic` profiler symbolication and dynamic linking all stay on without the
  flag.
- **Documented trade-offs (accepted for a deploy bootstrap).** Static glibc means
  NSS-backed `getaddrinfo` cannot `dlopen` nsswitch plugins (standard DNS
  resolution is unaffected — fine for Lambda's resolver); OpenSSL engine `dlopen`
  is unavailable (unused by the TLS client); the binary is larger; `import
  python` is unavailable at runtime.
- **Proof.** `scripts/docker-smoke.sh` builds a program with `--portable` in the
  toolchain image and runs the *same* binary inside stock
  `public.ecr.aws/amazonlinux/amazonlinux:2023` (exit 0) — the decisive check a
  default dynamic build fails. Runs in the `docker.yml` PR job.
- **Follow-up (not this change).** Switch `zaplang-io/aws-lambda-runtime`'s Lambda
  image onto the AWS `provided.al2023` base now that `--portable` exists.
- **Open:** a musl variant for truly libc-independent binaries (needs a musl
  toolchain + musl builds of PCRE2/OpenSSL/zlib/GC in the image); a dynamically
  `dlopen`-ed libpython so portable binaries can still opt into Python at runtime;
  cross-build (`--target`) once codegen emits for non-host triples (#203).

## D-0084 — `encoding/url` percent-encoding module (I#335)

**Status:** Accepted — implemented. A built-in **`url`** stdlib module (the
`crates/sema|ir|codegen/.../modules/` seam, D-0056; pure, dependency-free C in
`zaprt.c`, no external library — "pure" in the same sense as `json`/`yaml`),
providing RFC-3986 percent-encoding/decoding and the AWS SigV4 query
canonicalization variant required by every REST and query AWS protocol.

- **Why a built-in, not a pure-Zap source module.** There is no pure-Zap stdlib
  search root (D-0056: stdlib resolves to compiler-known builtins only; D-0081
  Zap-to-Zap imports resolve local-project files or `zenv` dep packages, never
  stdlib), and the aws-core signer is compiled as a single bundled file, so only
  a built-in is universally `import`-able by it today. Matches all existing
  stdlib modules. "Pure-Zap" in I#335 is read as "self-contained, no third-party
  C dependency", which a from-scratch percent codec satisfies.
- **Surface (idiomatic, Python-flavoured names).** `quote`/`unquote` (+
  `unquote_plus`) for the byte codec, `quote_path` for the keep-`/` path form,
  and `encode_query`/`canonical_query` for building a query string from a
  `dict[str,str]`.
- **Unreserved set** is RFC-3986 §2.3 (`A-Z a-z 0-9 - . _ ~`); every other byte
  → `%XX` **UPPERCASE**. Encoding is **byte-by-byte over the UTF-8 encoding**, so
  multibyte codepoints are correct. Space → `%20` (never `+`) — this is exactly
  the SigV4 URI-encode, so `quote` is the signer's primitive for query
  keys/values and single path segments. `unquote` is lenient (a malformed `%`
  escape and a bare `+` pass through).
- **SigV4 path double-encoding** is expressed through `quote_path` (encodeSlash
  off): the CanonicalURI is `url.quote_path(path)` for **S3** and the
  double-encoded `url.quote_path(url.quote_path(path))` for every other service.
- **`canonical_query`** is the SigV4 CanonicalQueryString: each key/value
  `quote`-encoded, pairs sorted by encoded key then value, joined with `&`.
  `encode_query` is the unsorted sibling (dict iteration order is unspecified —
  open-addressing hash order — so callers who need determinism use
  `canonical_query`).
- **Follow-up (not this change).** A `list[(str,str)]` overload of
  `encode_query` for order-preserving / repeated-key query strings (needs
  tuple-list iteration in the runtime); percent-decoding straight into a `bytes`
  value once a distinct `bytes` type lands (I#284 follow-up).

## D-0083 — Stable list sort: `xs.sort()` / `sorted(xs)` (I#336)

**Status:** Accepted. Stable in-place `list.sort()` and a copying `sorted(xs)`
with optional `key=` / `reverse=`, needed for canonical SigV4 header/query
ordering and deterministic JSON/XML serialization (D-0011). ABI in
`design/RUNTIME-ABI.md` §"Collection layout".

- **Surface (Python-readable).** `xs.sort(key=f, reverse=True)` sorts in place;
  `sorted(xs, key=f, reverse=True)` returns a new list and leaves `xs` untouched.
  `key` / `reverse` are keyword-only, matching Python. No positional comparator:
  a `key=` projection covers the ordering need without a second ABI shape.
- **Stable by construction.** A bottom-up merge sort over an index permutation;
  equal keys keep input order, and `reverse=True` keeps that stability (it flips
  only the key comparison, as Python does), which is what canonical ordering and
  reproducible output require.
- **One core entry point, alias-safe.** `zap_list_sort_by(dst, keys, cmp_kind,
  reverse)` orders `dst` by a parallel `keys` list; the no-key case passes
  `keys == dst` (compare elements by their own word). The key array is fully read
  to order the indices before any element moves, so the alias is safe. `cmp_kind`
  is `0` (signed `i64`: int/bool) or `1` (byte-wise `ZapStr`: str).
- **`key=` runs in compiled code.** The projection (a first-class function value,
  [[D-0067]]) is applied per element to build `keys` in generated ZIR, not in the
  C runtime: the growing list must stay a GC root across each call's safepoint,
  which a C loop calling back into Zap cannot guarantee. `zap_list_sort_by` then
  makes no call into Zap and allocates only non-GC scratch, so it is a GC leaf.
  The key's **return type** selects `cmp_kind`.
- **No new runtime GC work.** `zap_list_copy` (for `sorted`) reuses the list
  descriptor's precise tracing; the sort touches no collector internals.
- **Limits (clean follow-ups).** Element types without an ordering and no `key=`
  are a compile error; a `list[float]` (I#569) is not directly orderable and is
  sorted via a `key=` projection; an inline `lambda` key needs a function-typed
  context it does not get here, so
  `key=` wants a named function or a `fn(T)->R` binding in v1; a user-struct
  `__cmp__`/`Ord`-driven ordering is deferred.

## D-0085 — core `xml` module: DOM parse + deterministic serialize (I#351)

**Status:** Accepted — implemented. A core `xml` stdlib module (design/0033-xml.md)
for the AWS **rest-xml** (S3) and **query** (STS/SNS/IAM/EC2) protocols, part of
the broad-coverage program (epic #366). It provides the XML **primitives**; the
aws-codegen layer maps shape traits onto them.

- **DOM shape.** Two compiler-known prelude reference structs (like `JsonValue`,
  [[D-0059]]): `XmlElement` (`name`, resolved `namespace` URI, `text`,
  `list[XmlAttr] attrs`, `list[XmlElement] children`) and `XmlAttr` (`name`,
  `value`). A **data model**, not a full infoset: each element has one `text`
  field plus child elements. True mixed content (text interleaved between child
  elements, order significant) is flattened — the one documented v1 limitation; it
  never arises in AWS payloads. Lists (not dicts) back `attrs`/`children` so
  **document order is preserved** and output is deterministic with no sort pass —
  required for signing canonicalization and golden tests — and repeated siblings
  (flattened lists) and duplicate attributes survive.
- **Surface.** `xml.parse(str|bytes) -> XmlElement` (the root), `xml.dumps(
  XmlElement) -> str` (deterministic), `xml.element(str) -> XmlElement` (builder
  entry). Navigation methods: `find`/`find_all` (first vs **all** matching
  children — `find_all` is what makes flattened lists navigable),
  `get_attr`/`get_text`/`local_name`. Builder methods (each returns `self`):
  `set_text`/`set_attr`/`add_child`.
- **Namespaces.** A declaration is an ordinary attribute (`xmlns` / `xmlns:ns`),
  so it round-trips through `attrs` with no special serialize handling; a prefixed
  name is just a name with a colon. On parse, `namespace` is the **resolved URI**,
  with the in-scope default + prefix bindings threaded down the tree so children
  inherit (e.g. `<Error>` under `<ErrorResponse xmlns="…">`); `local_name()`
  strips the prefix.
- **AWS features expressed** (not hard-coded): `xmlAttribute` via
  `get_attr`/`set_attr`; `locationName` by choosing the tag name; wrapped lists
  via `find` + `find_all`; flattened lists via `find_all` on the parent; error
  docs via plain navigation of both `<ErrorResponse><Error><Code>` and the bare
  `<Error><Code>` forms.
- **Implementation (module seam, [[D-0056]]).** Mirrors `json` ([[D-0059]]): a
  flat C pull-tokenizer in `zaprt.c` (`zap_xml_lex_*`) that skips the XML
  declaration / PIs / comments / DOCTYPE, emits CDATA as literal text, and decodes
  entities (`&lt; &gt; &amp; &quot; &apos;` + numeric `&#DD;`/`&#xHH;` → UTF-8);
  the tree build (`__xml_parse`) and serialize walk (`__xml_dumps`) are Zap prelude
  functions, so the runtime never depends on the DOM layout. Escaping helpers
  `zap_xml_esc_text` (`& < >`) / `zap_xml_esc_attr` (`& < "`, quoted); the fragment
  join reuses `zap_json_join`. Keeping the C side a dumb, reusable tokenizer
  (no tree, no scope stack) is deliberate — the later streaming pull-parser
  follow-up reuses it, and namespace policy stays readable in Zap.
- **Out of scope** (separate codec tickets; the module carries text only):
  timestamp formatting, base64 blob decoding, percent-encoding. A streaming
  pull-parser for huge S3 listings is a later follow-up — a DOM parse suffices for
  v1. No grammar change (a library, not syntax).

## D-0086 — `@derive(Json)` AWS codec hooks: timestamps, blobs, open enums (I#346)

**Status:** Accepted — implemented. Three opt-in extensions to the compiler
built-in `@derive(Json)` codec ([[D-0059]]) so model-driven AWS shape structs
round-trip, part of the broad-coverage program (epic #366). The later
aws-codegen layer ([[I#347]]) emits Zap shape types that use these; plain
(non-AWS) JSON derive is unchanged — every hook is opt-in per field or type.

- **Timestamps.** A `DateTime` field (the prelude value struct, [[D-0056]])
  (de)serializes in a wire form chosen per field with a **field decorator**
  `@json(timestamp="epoch")` or `@json(timestamp="iso8601")`. `epoch` is a JSON
  **number**, Unix seconds UTC (via `zap_datetime_to_unix` / the epoch getters);
  `iso8601` is a JSON **string** (`zap_datetime_format_iso` / `zap_datetime_parse_iso`,
  `2023-11-14T22:13:20`). **Default (no decorator) is `epoch`** — the AWS awsJson
  protocols' default `timestampFormat`. This is the first wired *field* decorator
  (field decorators were deferred before; others stay deferred).
- **Blobs.** A `bytes` field ([[D-0025]], ticket #337) is **type-driven**: it
  (de)serializes as a base64 (standard alphabet, padded) JSON string via
  encoding/base64 (`zap_base64_encode` / `zap_base64_decode`), round-tripping the
  exact bytes — including non-UTF-8 binary. No annotation; using `bytes` *is* the
  opt-in. `bytes` and `str` share the `ZapStr` layout but are distinct ZIR types
  (`Ty::Bytes` vs `Ty::Ptr`), so the derive routes them apart with no ambiguity.
- **Open enums.** `@derive(Json)` + the **enum decorator** `@json(open)` makes an
  enum a forward-compatible string enum. It must be a tier-3 ([[D-0046]]) enum
  whose known variants are **payload-free** and which carries exactly one fallback
  variant `Unknown(str value)`; at least two known variants are required (a lone
  known variant beside `Unknown(str)` would collapse into the `Optional` niche,
  [[D-0064]], leaving no tag to switch on). Encode: a known variant → its name as
  a JSON string, `Unknown(s)` → the carried string. Decode: a string matching a
  known variant name → that variant, **any other string → `Unknown(raw)`** instead
  of erroring, so AWS adding an enum value never breaks a client. The derive
  generates `to_json` / `from_json` / `from_json_value` on the enum (the first
  enum JSON derive — derive was struct-only before), so an open enum nests as a
  struct field and round-trips there too. A **closed** string enum (no `@json(open)`)
  is a documented follow-up; `@derive(Json)` on an enum without `@json(open)` is a
  clear compile error.
- **Scope / validation.** Strict-typing posture is unchanged ([[D-0059]] fork E):
  the open-enum `Unknown` fallback is the one deliberate leniency, mirroring
  "ignore unknown keys". Not in scope (follow-ups): `@json(name=...)` field rename,
  struct-level `@json(tag=...)`/`@json(deny_unknown=...)`, closed string-enum
  derive, and timestamp formats beyond epoch/iso8601 (e.g. AWS `http-date`).
- **No grammar change.** `@json(...)` and `@derive(Json)` reuse the existing
  `decorators` production on fields and enums (D-0036/[[D-0046]]); `docs/GRAMMAR.ebnf`
  needs no new rule. See `design/0010-json.md` §"AWS codec hooks".

## D-0087 — Function decorators: metadata + registering targets (I#457)
**Status:** Locked (capability A) — supersedes the "deferred" stub for function
decorators left by [[D-0036]]/#26.

#26 shipped `@derive` + struct/field/enum reflection but left **function**
decorators unimplemented: any `@deco` on a `def` errored `ZAP6001` ("function
decorators are not implemented yet (deferred)", `crates/ir/lower.rs`), and a
dotted decorator name like `@app.get("/x")` was rejected at `ZAP5032` ("unknown
decorator or annotation") because a bound method on a runtime instance is not a
declared decorator/annotation/built-in. Both gates blocked the idiomatic
FastAPI-style handler surface that fastzap (zap#312, fastzap#8) wants. This
decision defines function-decorator semantics and lifts both gates for
**capability A** (a uniform `fn(Request)->Response` handler; per-parameter typed
injection is capability B, function-parameter reflection, tracked as zap#458 and
explicitly **not** built here).

Two kinds, split by the decorator-name shape, both resolved at **compile time**
(consistent with D-0036's compile-time-first rule). In **neither** case is the
decorated function rebound or wrapped — it keeps its name, signature and
callability. There is no Python-style runtime decorator application; a decorator
is either *metadata on* the function or *a registration of* the function.

### (1) Bare name → declared annotation/decorator → reflection metadata
`@route(path="/x")` where `route` is a declared `annotation`/`decorator` (a bare,
in-module name) attaches **reflection metadata keyed by the function's name**,
exactly mirroring the struct-level model (D-0036): lowering emits
`zap_reflect_register("<fn>", "<deco>")` at the top of `main`, so
`reflect_has("h","route")` / `reflect_names("h")` answer for functions just as
they do for types. The function body lowers unchanged. This clears ZAP6001 for
declared decorators. **Behavioral `wrap`/`before`/`after` code generation stays
deferred** (it is the user-macro piece, D-0036 "staged"); only metadata is
attached in v1. Deferred built-in function decorators (`@cache`, `@validate`,
`@inject`, …) keep their clean "not implemented yet" error.

### (2) Dotted name → registering callable target → registration call
`@app.get("/x")` on `def h(...)` desugars to the **registration call**
`app.get("/x", h)` — the decorated function is passed as a trailing first-class
function value (D-0067) to the receiver's method. This is *exactly* the
method-call registration surface fastzap v1 already compiles and runs
(`app.get(path, handler)`); `@app.get` is pure sugar over it. The desugar runs
as a whole-program AST pass **before sema** (`crates/driver`), so:
- ZAP5032 is resolved **not** by loosening sema's decorator check but by removing
  the dotted decorator and letting sema **type-check the resulting call** — an
  unknown receiver, a missing method, or a wrong arg shape now produces a precise
  error at the call instead of a blanket "unknown decorator".
- The rule is syntactic and safe: **every** existing decorator (built-ins,
  declared annotations/decorators) is a *bare* name, so a **dotted** decorator
  name is unambiguously a registering target. (Cross-module/bare user decorators
  that wrap remain the deferred user-macro API.)

**Placement / ordering.** The registration call is inserted **immediately after
the receiver's binding** (`auto app = …`) in the function that declares it
(`main` in practice), preserving decorated-def source order among routes. This is
#459-independent: it needs no module-level execution. The receiver is a local, the
handler is a top-level `def` referenced by name — the precise pattern that already
type-checks and codegens today. If a future design adds module-scope execution,
the registration semantics for a module-level `app` will need to be specified
alongside its initialization order; D-0090 currently rejects that form.

**Scope boundary for #458.** The registering method just takes a `fn(Request)->
Response` value; per-parameter typed injection (`@app.get(id: int, q: str=…)`,
`Depends`) needs function-parameter reflection (zap#458) and composes later as a
reflection-driven adapter over this same seam — no change to this desugar.

**No grammar change.** `@ dotted_name ( args )` already parses (`docs/GRAMMAR.ebnf`
`decorators`, D-0036); this is sema/driver/lowering only.

**Test note.** The registering golden (`tests/golden/fn_decorator_register.zap`)
is reduced to a **field-free** `App` to avoid **zap#461** — struct field defaults
are dropped at construction when the field is omitted, so a `list[Route] routes =
[]` field left null SIGSEGVs on `.append`. That is a separate codegen bug, not in
the decorator path: the `@app.get` desugar lowers correctly either way (verified
in ZIR). Restore the `list[Route]` router form in the golden once zap#461 lands.

## D-0088 — Struct field defaults are materialized for omitted fields (I#461)
**Status:** Locked — fixes a codegen gap in [[D-0038]] (literal field defaults).

D-0038 gives a struct field a literal default (`list[int64] xs = []`), evaluated
**per construction** so mutable defaults are safe. But struct-construction
lowering (`FnLower::construct`, `crates/ir/src/lower.rs`) only emitted a
`FieldSet` for fields the **caller supplied**: an omitted defaulted field got no
store, leaving it whatever `StructNew` left there — null for a pointer field.
`Box(xs=[])` worked; `Box()` left `xs` null, so `.append` SIGSEGV'd (and other
pointer-typed defaults — `str`, `dict`, nested `struct` — read null silently).
This was severe enough that the #457 decorator golden had to drop its
`list[Route]` field to a field-free `App` to dodge it (D-0087 test note).

**Fix.** `construct` now tracks which field slots the caller sets, then for every
**omitted** field with a declared default it lowers that default expression and
emits the `FieldSet`, in **declaration order**, in the constructor's scope — so
`Box()` is identical to `Box(xs=[])`. The default reuses the explicit-argument
lowering path exactly (same `coerce` + value-struct copy, D-0051), which keeps
the D-0038 **fresh-per-construction** guarantee: each `Box()` gets its own `[]`.
Defaults are stored on the struct layout (`StructCtx::field_defaults`, parallel
to `fields`) at the same pass that records field types. Scope covers all
defaulted field kinds — scalar, `str`, heap (`list`/`dict`), and nested struct.

**No grammar change** (the `TYPE name = expr` field-default syntax is unchanged,
D-0038/D-0015); this is lowering only. Golden: `tests/golden/struct_field_defaults`
covers the repro plus mixed scalar/str/list/nested-struct defaults under fully-
and partially-omitted construction, asserting parity with the explicit-arg form
and mutable-default independence. Follow-up: restore the `list[Route]` router
form in `fn_decorator_register` (D-0087), now unblocked.

## D-0089 — Function/callable signature reflection (I#458)
**Status:** Locked — extends [[D-0036]] (struct/type reflection) and [[D-0087]]
(function-level reflection) to **signatures**.

D-0036 shipped struct/type annotation reflection (`reflect_has`/`reflect_names`)
and D-0087 keyed it to functions; both expose only decorator/annotation *names*.
There was no way to introspect a callable's *shape* — parameter names, declared
types, defaults, or per-parameter annotations — which is the substrate
FastAPI-style typed per-parameter injection and `Depends(...)` dependency
injection need (the fastzap web framework, I#312 / fastzap#7, "capability B";
pairs with D-0087's `@app.get` lowering for the fully-typed `@app.get(id: int,
q: str = ...)` form).

**Surface.** Five string-keyed query builtins, mirroring the existing reflection
shape. The `owner` is a function name (top-level `def`) or `"Type.method"` (struct
or tier-3 enum method); the implicit `self` receiver is excluded:
- `reflect_params(owner) -> str` — comma-joined parameter names, declaration order
  (parallels `reflect_names`); `""` if none/unknown.
- `reflect_sig(owner) -> str` — a readable one-line signature built at compile time,
  e.g. `(id: int, q: str = ...) -> str`; a defaulted param is marked `= ...` and an
  annotated one is `@anno`-prefixed. `""` for an unknown owner.
- `reflect_param_type(owner, param) -> str` — rendered declared type (`list[str]`,
  `fn(Request) -> Response`); `""` if untyped/not found.
- `reflect_param_has_default(owner, param) -> bool` (parallels `reflect_has`).
- `reflect_param_annotations(owner, param) -> str` — comma-joined per-param
  annotation names; `""` if none.

**Per-parameter annotations.** A *declared* `annotation`/`decorator` on a parameter
(`def h(@Inject Svc dep)`) is now recorded as reflectable metadata instead of the
old blanket "parameter decorators are not implemented yet (deferred)" IR error —
the same model D-0087 established for function-level annotations. Behavioral and
unknown names stay deferred (unknowns already rejected by sema's ZAP5032). This is
a **small grammar change**: the parser now accepts inline `@name(args)` prefixes in
a parameter list (the `Param.decorators` AST field already existed; `GRAMMAR.ebnf`
`param` loosened from `[ … ]` to `{ … }`), and `zap fmt` round-trips them.

**Mechanism.** `DecoratorPlan::collect` (`crates/ir/src/lower.rs`) gathers one
`FnReflect` per top-level function and per struct/enum method in the user module;
each holds the per-parameter metadata and a precomputed signature string. These are
emitted once at the top of `main`, beside the D-0036 struct-registry bootstrap, via
`zap_reflect_param_register` / `zap_reflect_sig_register` into two static runtime
tables (`crates/codegen/src/zaprt.c`), enumerated by the existing Immix
`zap_reflect_mark_roots` custom GC root. Reflection metadata is present for **any**
named function (not only decorated ones), since route handlers are plain `def`s.

**First-class values.** Opaque first-class function values / closures (D-0067,
I#163) are not reflectable *by value* — you reflect the named `def`; a parameter
*typed* `fn(...)->...` is reflected by its rendered type (statically known).

Golden `tests/golden/reflect_params` (CI full-LLVM + arm64) exercises a plain fn, a
defaulted/annotated fn, a struct method, and unknown owner/param lookups; an IR unit
test asserts the registration + query lowering host-side.

## D-0090 — Top-level executable statements are a diagnostic, not an ICE (I#459)
**Status:** Locked — robustness fix over [[D-0081]] (module linking) and [[D-0021]]
(bare statements parse at top level); surfaced building fastzap (zap#312).

**The bug.** `auto app = App(0)` (or any bare statement) at entry-module scope hit
`unreachable!("entry statements handled via merge list")` in the module linker's
rewrite (`crates/driver/src/modlink/rewrite.rs`). The claimed "merge list" never
existed: `Loader::merge` feeds **every** entry item — `Item::Stmt` included — to the
per-module `Rewriter`, so the panic fired on the first top-level statement. Latent
since D-0081 (every program now routes through the linker), but only the #457
decorator work put a top-level statement in front of a `def` in anger. The ticket's
repro (binding before an `@app.get` def) is just the minimal trigger; a lone
`print(1)` panicked too.

**Why a diagnostic, not "make it run".** A compiled Zap program runs from
`def main()`. Top-level executable statements have **never** executed: pre-D-0081
AST→ZIR lowering dropped them via its item catch-all, and there is no module-global
storage, no init-order rule, and no `main`-interaction design for them. Making them
"compile and run" is a new language feature with its own design decision, not a
robustness fix — and silently dropping executable code is a footgun. So the honest
behaviour is to **reject** them.

**Rule.** `Loader::check_toplevel_statements` rejects a top-level `Item::Stmt` in
**every** module: `ZAP3016` in the entry module (new code — "would never run, move
it into `def main()`"), `ZAP3014` in imported modules (declaration-only, D-0081).
The one exception is a **module docstring** (D-0041): a bare, non-f-string string
literal carries no behaviour, so `is_doc_stmt` exempts it at module scope (this also
lifts the prior over-broad ZAP3014 that rejected docstrings in imported modules). An
f-string is *not* exempt — its interpolations are executable. The rewrite's
`Item::Stmt` arm no longer panics: it rewrites the statement normally (only a
docstring can still reach it, and a string literal has nothing to rewrite), keeping
the arm total.

**Fastzap impact:** none. The supported `@app.get` surface (D-0087) already lives
inside `def main()` — the receiver is a `main` local and the decorated handlers are
module-level `def`s — so `fn_decorator_register` is unchanged. ZAP3016 now points a
user who wrote the registration at module scope to that working form.

**No grammar change** (`item ::= … | statement` still parses, D-0021; the
restriction is semantic). Coverage: five `modlink` unit tests — the exact #459 repro
(asserts ZAP3016, not a panic), a lone top-level statement, a statement between two
`def`s, and docstrings allowed in both entry and imported modules.

## D-0091 — Reject structurally incompatible `fn(...)` coercions in lowering (I#465)
**Status:** Locked — soundness fix over [[D-0067]] (first-class function values);
surfaced building fastzap's `@app.get` routing seam (zap#312, fastzap#8).

**The bug.** A named function (or any `fn(...)` value) coerced to a structurally
**incompatible** `fn(...)` type was accepted with **no diagnostic**. First-class
function values are monomorphic (D-0067): a bare top-level function used as a value
lowers to a `<fn>$fnval` thunk emitted to the function's **own** signature, while the
indirect call site (`CallClosure`) uses the **expected** `fn`-type. When the two
disagree on arity, a parameter type, or the return type, they miscompile under codegen
— a dropped argument, a `Req` read as a `str`, or a scalar `i64` field-accessed as a
`Resp` struct. `zap ir` exited `0` for all three mismatch kinds.

**Why lowering, not sema.** Sema is permissive about function types: a `fn(...)`
annotation resolves to `Ty::Unknown` (sema has no function-type model — see
`sema_types::Ty`), which is universally assignable, so sema cannot compare signatures.
The real interned signatures (`Ty::Func(idx)` over `Module::fn_sigs`) exist only in
AST→ZIR lowering — the same stage that already validates lambda arity and rejects
`None` bound to a value struct. So the structural check lives there, at the single
coercion funnel `expr_coerced` (argument, `let`/field assignment, and `return`
positions) plus the bare-name reassignment path.

**Rule.** A **function value whose signature is known** (`Ty::Func`) coerced into a
`fn(...)` slot must have the **exact** interned signature of that slot — equal arity,
each parameter type equal, and the return type equal. Because signatures are
deduplicated, a compatible `Ty::Func` is literally the same index, and any other
`Ty::Func` is a genuine structural mismatch, rejected with a precise type error naming
both signatures and the first discrepancy, keyed to the position: `ZAP4021` (argument),
`ZAP4001` (assignment), `ZAP4003` (return) — the same codes a direct call / assignment /
return with a wrong type already uses.

**Only a known-signature source is checked.** The check fires solely when the source is
itself a `Ty::Func`. A function value that has already lost its signature — a collection
element or other uniform reference word read back as a plain `ptr` (D-0067 stores fn
values as single reference words) — carries no contradicting signature, so re-attaching
the expected call signature at a `fn(...)`-annotated binding is the legitimate round-trip
(`fnval_store`), left to `coerce`. Over-rejecting that bare-`ptr` case was the first
cut's bug, now covered by a regression test.

**No fn-subtyping.** This deliberately rejects *all* non-identical signatures, including
ones that might seem assignable (e.g. a function with defaulted trailing parameters
coerced to a shorter `fn` type). Any such widening needs an explicit decision **and** a
coercing adapter thunk — today the default is silently dropped and the arity still
mismatches — tracked with the reflection-driven `Depends` injection work (zap#466). A
`lambda` is unaffected: it takes its parameter types from the expected signature, so it
matches by construction.

**Thunk/call-site agreement.** With incompatible coercions rejected, a coercion into a
`fn(...)` slot only succeeds when the source function's signature equals the expected
one, so the `<fn>$fnval` thunk is always emitted to a signature identical to the call
site's — no residual mismatch. The thunk emission path is unchanged.

**No grammar change** (a sema/lowering type-compatibility fix). Coverage: eight host
`fnval_coercion` tests (the three repro mismatches assert code + message; compatible
handler, lambda, `container_roundtrip` (bare-`ptr` element re-typed to `fn(...)` — the
over-rejection guard), incompatible `let`, and incompatible `return` cases) and a
`fnval_struct_handler` golden that dispatches struct-typed handlers through a
`fn(Req) -> Resp` parameter end-to-end, so CI's full-LLVM + arm64 jobs confirm the
legitimate D-0067 path still runs.

## D-0092 — Reflection-driven handler adapters: `Depends(...)` injection (I#466)
**Status:** Locked (capability C) — composes [[D-0087]] (`@app.get` registering
decorators), [[D-0089]] (signature reflection), and [[D-0091]] (fn-value coercion
soundness) into the FastAPI-style dependency-injection surface. Unblocks fastzap#7.

D-0089 shipped signature **reflection** as the stated substrate for FastAPI-style
per-parameter injection and `Depends(...)`. Building fastzap#7 on it showed
reflection is necessary but **not sufficient**: it can *describe* a signature but
cannot *drive* injection. The idiomatic form is a handler that declares a
dependency as a parameter:

```zap
@app.get("/items")
def list_items(Request req, DB db = Depends(get_db)) -> Response:
    return Response(db.conn)
```

Per request the framework must resolve `db` (run `get_db`, recursively resolve
*its* deps, cache once per request) and then call `list_items(req, <DB>)`. Three
walls blocked that (I#466): (1) the `@app.get` seam holds an opaque
`fn(Request)->Response` **value**, not a name, and values are not reflectable
(D-0089); (2) `reflect_param_annotations` returns annotation **names** only, so a
`Depends(get_db)` provider is unrecoverable; (3) there is no way to invoke a
handler with reflectively-built args — a `fn(Request,DB)->Response` handler does
not match the `fn(Request)->Response` seam, now correctly **rejected** (D-0091),
having previously been silently miscompiled with the default dropped.

### Decision — compile-time per-handler adapter synthesis
Resolve all three walls **at the decoration site, at compile time**, not with a
runtime dynamic-invoke primitive. The `@app.get` desugar (`crates/driver/
decorator_desugar.rs`) already runs as a whole-program AST pass **before sema**,
where the compiler statically holds the handler's full signature and every
provider's `def`. For a decorated handler that declares one or more
`Depends(provider)` parameters, it synthesizes a **statically-typed adapter**

```zap
def list_items$adapter(Request req) -> Response:
    DB get_db$dep = get_db()              # resolve deps, deps-first, once each
    return list_items(req, get_db$dep)
```

and registers **that** (`app.get("/items", list_items$adapter)`) on the uniform
seam. The adapter's parameters are the handler's non-`Depends` parameters, so its
type **is** the seam's `fn(Request)->Response` — checked by sema/D-0091 like any
registration. Walls 1 and 2 dissolve (no value-reflection, no runtime annotation
recovery: the name and the provider are in the AST); wall 3 is a plain typed call.
No new runtime, no new IR, no grammar change. A handler with no `Depends`
parameter is registered directly — unchanged, zero overhead.

### `Depends` is a compiler-recognized marker (not a library value)
A parameter default whose callee is the bare name `Depends` with a single
positional provider-name argument is recognized by the desugar and **consumed** —
it is never a runtime value and never lowered. A library `Depends` value cannot
work: recovering its provider at the seam is exactly wall 2. Outside a handler
parameter default, `Depends(...)` remains an ordinary unknown call (ZAP3003).

### Per-request caching
The adapter body is the per-request scope (one adapter call per request). Each
distinct provider is resolved into exactly one local (`<provider>$dep`) and
reused; nested `Depends` in a provider's own signature resolve recursively,
deps-first. This yields FastAPI's default `use_cache=True` (resolve-once-per-
request, shared across sub-dependencies) with no cache data structure and full
static typing. App-scoped / cross-request singletons are a separate future knob.

### Scope boundary — what the compiler binds
v1 binds **only** `Depends(provider)` injection plus positional pass-through of
the handler's non-`Depends` parameters (the Request). Path/query/body extraction
stays **framework-side** — the handler reads typed values off `req` (as fastzap v1
does) — because binding them would require a compiler-known Request extraction
protocol, coupling the language to one framework's API. Consequently a `Depends`
provider's own parameters must each be `Depends(...)` (or it takes none): a
request-derived provider parameter is the path/query/body case and is rejected
(ZAP5048). A future per-param source annotation (`@query`/`@path`, framework-
declared extraction) is a distinct capability, not this issue.

### No runtime invoke-by-name
Deliberately rejected. The compile-time adapter is statically typed and
consistent with D-0091; a runtime invoke-by-name would reopen exactly the
unsoundness D-0091 closed and commit the language to a large dynamic surface.

### Errors (ZAP5048 "invalid dependency injection")
Raised by the desugar, reported as sema-style errors before type-checking:
an unknown provider (not a top-level function), a malformed `Depends(...)` (wrong
arity / non-name argument), a provider parameter that is not itself `Depends(...)`
(request-derived, unsupported in v1), and a `Depends` dependency **cycle**.

### Tests
Ten host unit tests in `decorator_desugar.rs` (adapter shape, deps-first order,
resolve-once dedup, no-`Depends` direct registration, and each ZAP5048 path).
Three CI full-LLVM + arm64 goldens: `depends_inject` (injection produces the
right Response), `depends_nested` (nested `Depends`, deps-first), `depends_cache`
(shared provider resolved once per request). Docker is down locally, so runtime
behavior is CI-gated.

### Downstream — fastzap#7 migration
Replace the `src/fastzap/di.zap` prototype (D-FZ-0009: `Cell[T]`/`resolve` memo +
a hand-built per-request context struct) with handler parameters
`T x = Depends(provider)`; providers become plain `def provider(...) -> T` with
their own deps as `Depends` parameters. Drop the manual per-request context — the
adapter resolves once per request. Request-derived values (headers, path, query,
body) stay read off `req` inside providers/handlers (scope boundary above).
## D-0093 — `tls`: public TLS **server** surface (un-defer the #147 server half)
**Status:** Locked — resolves issue #488, un-defers the TLS **server** that
[[D-0062]] (`tls` client) explicitly left as a follow-up. Directly unblocks
fastzap#5 (HTTPS / TLS termination): fastzap's accept loop wraps `net.accept`
with a server-side handshake and relies on listener-close unblocking accept. No
grammar change (all generic module calls); same OpenSSL backend and netpoller
discipline as D-0062 — this is **surfacing + cert/key-from-disk + an accept-loop
shape**, not new crypto. The only server path before this was the internal
`tls._test_server()` scaffold (hardwired ephemeral self-signed cert, one-shot
echo); its OpenSSL machinery (server `SSL_CTX`, `SSL_accept` over the netpoller,
server-side read/write parking) is generalized here, and `_test_server` keeps
working for the `tls_echo`/`tls_verify_reject` goldens (the handshake loop is now
a shared helper).

- **Surface.** `tls`: `listen(host, port, cert_path, key_path)` → an opaque TLS
  **listener** handle (`bytes`, a new ATOMIC `ZapTlsListener` = fd + poller desc
  + a server `SSL_CTX` built from the cert+key **PEM files on disk**);
  `accept(listener)` → a TLS **conn** handle that runs the SERVER-side handshake
  over the netpoller — **the SAME `ZapTls` handle the client produces**, so
  `send`/`recv`/`close_conn` (and `http.read_request`/`_write` layered over them)
  are shared verbatim; `port(listener)` → `int64` bound port (resolves an
  ephemeral `0`, as `net.port`); `close_listener(listener)` closes it.
- **Handle unification + ctx lifetime.** `accept` returns the client's `ZapTls`,
  so one opaque conn type flows through `http` unchanged. The server `SSL_CTX` is
  shared and **reference-counted**: the listener holds one ref (released by
  `close_listener`); each accepted conn takes its own via `SSL_CTX_up_ref`,
  released by the existing `SSL_CTX_free` in `close_conn` — so a conn safely
  outlives its listener and no new close verb is needed.
- **Close-raises-accept (non-negotiable, mirrors `net`).** `close_listener`
  deregisters the listening fd from the netpoller, waking any coroutine parked in
  `accept` with `CLOSED`, which **raises** a catchable exception — exactly as
  `net.close_listener` unblocks `net.accept`. This is the contract fastzap's
  staged graceful-shutdown depends on to drain its accept loop.
- **Robust accept loop.** `accept` is caller-driven and loopable (one wrapped
  conn per accepted socket, never one-shot). A client whose handshake fails is
  torn down and the loop continues — one bad peer never kills the server — so
  `accept` returns only on a completed handshake or raises only on a closed
  listener. Netpoller-first like the client: `SSL_accept`/`SSL_read`/`SSL_write`
  WANT_READ/WANT_WRITE PARK the coroutine; fd/pd/`SSL_CTX*` are pulled to C
  locals before any park and the GC `ZapTls` is built only after the last park.
- **Same unified post-1.1.0 OpenSSL API** as D-0062 (`TLS_server_method`,
  `SSL_CTX_set_min_proto_version` floor TLS 1.2, `SSL_CTX_use_certificate_chain_file`
  + `SSL_CTX_use_PrivateKey_file` + `SSL_CTX_check_private_key`), so no version
  `#ifdef`; CI is OpenSSL 3.0.13. A client↔server round-trip golden
  (`tls_server_echo`) drives `listen`→`accept`→server `recv`/`send` against
  `connect_insecure` with a self-signed cert+key written to a temp dir on disk.

**Still deferred (noted in D-0062, unchanged):** ALPN / HTTP/2; client
certificates (mTLS); custom CA-bundle configuration; session resumption / 0-RTT;
OCSP stapling.
## D-0094 — Scope deadlines: `timeout=<ms>`, `ScopeTimeout`, and the pending set (I#475)
**Status:** Locked — finalizes the deadline half of structured concurrency (D-0044).

`scope:` stays a pure **join barrier**: it owns the coroutines spawned inside it
and joins them at the dedent. Every failure — a child's, or the whole scope's — is
reported through an **exception**, the single un-suppressible outcome channel. No
scope option ever silences a failure.

**Trigger.** `scope(timeout=<ms>)` arms a relative deadline. The value is a
**nonnegative integer number of milliseconds** — no unit suffix, no `Duration`
type (`_` digit separators are fine: `timeout=30_000`). `timeout=0` cancels
immediately; a negative duration raises `ValueError`. On expiry the scope tree is
cancelled (running `finally`/`with`/cleanup), then the scope raises `ScopeTimeout`.
There is deliberately **no `.seconds`/`.milliseconds` surface**: an earlier draft
added a lexer rule making `30.seconds` lex as member access; that global change was
reverted (it perturbs float/imaginary literals for one option's sugar).

**Two exception tiers.**
- *Child-level:* a spawned call that raises propagates as its own exception, or an
  aggregate `ExceptionGroup` when several fail (D-0045).
- *Block-level:* a whole-scope failure that is no single child — today just
  `ScopeTimeout`; the tier is open for more later.

**Exception hierarchy.**
- `Cancelled` is what *children receive*, and the generic external cancel. It stays
  **outside `Exception`** (D-0044) so a child's `except Exception:` cannot swallow
  its own cancellation.
- `ScopeTimeout` is **new** and is raised *to the caller* on deadline expiry. The
  caller is outside the scope and is not itself cancelled, so `ScopeTimeout` is an
  ordinary catchable exception **under `Exception`**. An inner scope's uncaught
  `ScopeTimeout` therefore naturally becomes a child-failure of an enclosing scope.

**`ScopeTimeout` reports the COMPLETE pending set.** Reporting one coroutine, or a
sample, is wrong — it would imply the unreported ones succeeded. At the instant the
deadline fires (before cancellation drains anyone) the runtime snapshots **every**
coroutine still outstanding in the scope tree and renders them — each by name and
by what it is parked on — together with the deadline, into the `ScopeTimeout`
message. This aligns with the D-0058 `coroutine_dump`.

*Realized surface (and its limits).* A caught exception in Zap binds to its
**message string** (there is no attribute access on caught exceptions), so the
pending set is surfaced **through the message**, exactly as `ExceptionGroup`
surfaces its sub-exceptions (D-0045) — not as programmatic `.pending`/`.deadline_ms`
attributes, which would need a new exception-object/attribute language feature.
Each entry reports the **spawn target name** (a static C-string carried on the G)
and its **parked-on reason** (channel / nested scope / io, else the scheduler
g-state). The **`spawn`-site `file:line`** is *not* reported in v1: the IR/codegen
carry no source-location table (spans are raw byte offsets, no debug info), so it
needs separate source-location plumbing — tracked as a follow-up. The same report
enriches the `coroutine_dump`. A signal-driven `Cancelled` is a shared singleton
and cannot carry per-scope identity, so the pending report is `ScopeTimeout`-only.

**Policy knobs are orthogonal — all still raise.**
- `on_error = OnError.Cancel | OnError.Wait` reacts **only to a child failure**
  (cancel siblings now vs. let healthy ones finish, then raise). It is **fully
  independent of `timeout`; neither references the other** — there is no "timeout
  caps Wait" coupling. If both a child failure and a deadline occur, each mechanism
  acts on its own.
- `cancel_on = [Signal.…]` stays **strictly opt-in and signal-only**: a bare
  `scope:` or `scope(timeout=…)` installs no signal handling. It composes through
  the existing signal fan-out (notify channels + `cancel_on` + `@on_signal` all
  receive the signal). Note: the first subscription to a signal anywhere takes over
  its disposition **process-wide**, so **applications own shutdown; libraries should
  not grab signals**. Generalizing `cancel_on` to channel/token triggers is deferred
  (`zaplang-io/zap#492`).
- `grace = <ms>` bounds an uncooperative drain after the deadline. **Superseded in
  part by D-0142 (#825):** on a `timeout` deadline `grace` is a cooperative-drain
  window after which a still-live child is **severed and leaked** (never a process
  `_exit`); a bare `scope(timeout=T)` with no `grace` uses an implicit grace of 0
  (sever immediately). The hard-exit (`_exit`) backstop is retained **only** for
  signal-driven shutdown (`scope(cancel_on=…, grace=…)`), where the process is
  terminating anyway. See D-0142.

**Precedence (reporting only).** A recorded child failure outranks a block-level
`ScopeTimeout`/`Cancelled`: it decides *which* exception surfaces, not the trigger
behavior. When *this* scope's own deadline cancelled its body, the caller sees
`ScopeTimeout` rather than the raw `Cancelled`; a `Cancelled` injected by an
*enclosing* scope, or a genuine error from the body, propagates unchanged.

**Spawn-call forms** are unchanged by this decision; the method / function-value
`spawn` forms are specified and implemented separately in **D-0118** (I#475).

**Rationale.** One trigger unit (ms) with no sugar keeps the surface tiny and the
lexer unperturbed; exceptions as the sole outcome channel keep failures
un-suppressible; the complete pending set turns a timeout into an actionable
diagnostic instead of a bare "timed out".

## D-0095 — Keyword-only parameters via the bare `*` separator (I#496)
**Status:** Locked — extends the parameter model (D-0038) with Python's `*` marker.

A bare `*` in a parameter list makes every parameter after it **keyword-only**:
it may only be supplied by name at a call site, never positionally. This is
exactly Python's `def f(a, *, b)` separator, adopted unchanged so signatures read
the same across the two languages.

```python
def open(str path, *, bool create = False, int64 mode) -> File:
    ...
open("a", mode=0)                    # create defaults to False
open("a", create=True, mode=0)       # keyword-only params, in any order
# open("a", True, 0)                 # error: create/mode are keyword-only
# open("a")                          # error: required keyword-only `mode` omitted
```

**Surface.** The `*` is a **separator, not a parameter** — it carries no name,
type or default and does not appear in the function's parameter list. It may
appear **at most once** and **must be followed by at least one parameter** (a
bare `*` with nothing after it has nothing to make keyword-only, so it is a parse
error, matching Python). Parameters before `*` stay positional-or-keyword as
before; parameters after it may be required or carry a default (D-0038 defaults
compose unchanged, #298 keyword passing composes unchanged).

**Enforcement is front-end.** The parser records a `keyword_only` flag per
parameter; sema enforces it at the call site. Supplying a keyword-only parameter
positionally is `ZAP4029`; omitting a required keyword-only parameter is the
ordinary missing-argument error `ZAP4020`; a misplaced or duplicated `*` is
`ZAP2018`. Because keyword-only is purely a **call-site admissibility** rule and
every supplied keyword-only argument is an ordinary keyword/default argument by
the time it reaches lowering, **nothing in the IR, calling convention or codegen
changes** — the restriction never reaches the backend.

**Scope.** Enforcement targets free-function calls, where arity/keyword binding is
already checked. User-method calls are still typed loosely (return type only), so
keyword-only is not yet enforced on methods; that waits on the method default-arg
work (`zaplang-io/zap#481`). `**kwargs`-style arbitrary named parameters remain
deferred (D-0038).

**Rationale.** Optional parameters could previously only be trailing defaulted
positionals, so an API could not *force* call-site keyword use the way
Python/boto3-style signatures do — the gap surfaced writing the AWS SDK
credential chain. Reusing Python's exact `*` marker closes it with no new
concept and no backend cost.

## D-0096 — Socket read deadline: `net.set_read_timeout` + `TimeoutError` (I#485)
**Status:** Locked — adds a Zap-visible read timeout to the `net`/`http` server surface (D-0056).

`net.recv` and `http.read_request` previously parked on the netpoller with the
deadline hard-coded to `0` (park forever), so a server built on the stdlib
`net`/`http` (e.g. zaplang-io/fastzap) could not bound how long a socket read
blocks — an idle keep-alive connection, or an abandoned/slowloris client, held a
coroutine + fd until the peer closed. The netpoller already took an absolute
`deadline_ns`; this decision plumbs it to a Zap API.

**Surface.** `net.set_read_timeout(conn, ms)` stores a per-read deadline on the
socket handle. `ms == 0` is the default (no timeout, park forever, behaviourally
identical to before); a negative `ms` raises `ValueError`. The timeout is a
**property on the connection**, not a `recv_timeout` call variant, so it composes
uniformly with `http.read_request`'s internal recv loop and with the future TLS
transport seam (I#556) without threading a timeout argument through every read.

**Semantics.** The timeout bounds a **single wait-for-readiness** (SO_RCVTIMEO
style), recomputed into an absolute monotonic deadline on each park. It therefore
caps each idle wait rather than a whole multi-chunk operation — which directly
solves the stated case (a connection idle-parked between keep-alive requests times
out after `ms`). Bounding a whole slow-dribble (mid-request slowloris) request
would need a total-request deadline; that is a tracked follow-up, not this change.

**Outcome.** When the deadline elapses the read raises **`TimeoutError`** (new
built-in exception, derives from `Exception`), *not* a bare empty string — an
empty `recv` already means clean EOF, so a distinct type is what lets a server
tell "idle timeout" from "client closed." `recv`/`read_request` already lower as
throwing calls (`invoke`), and the timeout is raised through the same
`zap_panic_typed`/`__cxa_throw` path as every other runtime error, so it is caught
by `try` rather than aborting.

**Default path unchanged.** With no timeout set (the default), every read passes
`0` to the park primitive exactly as before; `connect`/`accept`/`send` always pass
`0` (no write/accept deadline). The no-timeout path is byte-for-byte identical.
## D-0097 — `http.read_request` / `http.respond` over TLS via a transport seam (I#556)
**Status:** Locked — extends the `http` server surface (D-0056) to TLS connections (D-0062/D-0093), unblocking HTTPS termination.

`http.read_request` and `http.respond` previously cast the connection straight to
the plaintext `ZapSock` and read/wrote with raw `recv`/`send`. A `tls.accept`
connection (`ZapTls`, an OpenSSL session) could not be read: the bytes on the fd
are encrypted TLS records, so the plaintext parser saw garbage. A server built on
the stdlib `http` (e.g. zaplang-io/fastzap) therefore could not parse a single
request off a TLS conn, blocking HTTPS termination outright — even though the
server-side TLS primitives (`tls.listen`/`accept`/`port`/`close_listener`, #488)
already worked.

**Either transport, one parser.** At the Zap type level a connection is the one
opaque handle (`bytes`), so `http.read_request(conn)` / `http.respond(conn, ...)`
already accept a `tls.accept` conn with no front-end change — the same mechanism
`net`/`tls`/`crypto` already use for their handles. The discrimination is at
runtime: both `ZapSock` and `ZapTls` lead with an `int kind` tag (a C
common-initial-sequence, read through a tiny `ZapConnHdr`), and the server
request/response path drives the connection through **one** read seam and **one**
write seam that dispatch on that tag — plaintext via `recv`/`send` + the
netpoller park, TLS via `SSL_read`/`SSL_write` + the WANT_READ/WANT_WRITE park.
There is a single HTTP request parser and a single response writer; the TLS path
does **not** duplicate parsing (rejected: a second parser drifts, and the
language-first rule forbids papering over the gap in the library).

**Read deadline is uniform.** The #485 read timeout (`net.set_read_timeout` +
`TimeoutError`) applies over TLS too: `ZapTls` carries the same
`read_timeout_ms`, `net.set_read_timeout` dispatches on the tag to set it, and the
TLS fill threads the deadline into its park. The timeout is raised through the
same `zap_panic_typed`/`__cxa_throw` path, so it is caught by `try` over a TLS
conn exactly as over a plaintext one.

**Plaintext unchanged.** A plaintext `http.read_request`/`respond` takes the same
`recv`/`send` path as before; the TLS fill with a `0` timeout (the client's HTTPS
transport) is byte-for-byte identical to the prior behavior.
## D-0098 — Raw `tls.recv` read deadline + whole-operation read deadline (I#566, I#567)
**Status:** Locked — closes the two read-deadline gaps left open by D-0096/D-0097 on the `net`/`tls`/`http` read path (D-0056/D-0062).

Two follow-ups to the read deadline, both on the read path, landed together
because they share the park primitive and the #556 transport seam.

**I#566 — raw `tls.recv` honors the per-conn deadline.** `tls.recv` parked via
`zap_tls_want`, which hard-coded an unbounded wait, so `net.set_read_timeout` on a
`tls.accept`/`tls.connect` conn was ignored on the *raw* TLS read surface (only
the `http` server fill path honored it over TLS). The recv park now reads the
handle's `read_timeout_ms` and bounds the wait, inlining the WANT_READ/WANT_WRITE
handling (rather than routing through `zap_tls_want`, whose `-2` return already
means "protocol error") so a timed-out park is told apart from a protocol error
and turned into the same catchable `TimeoutError`. `tls.recv` already lowers as a
throwing call (`invoke`), so it is caught by `try` exactly as plaintext
`net.recv`. **Scope: read only** — no `tls.send` write deadline (that overlaps
#559, deliberately out of scope).

**I#567 — whole-operation read deadline.** The #485 timeout is **per-park**
(SO_RCVTIMEO style, recomputed each park), so a slow-dribble peer that sends a
byte just under the per-park timeout forever (a slowloris) keeps resetting the
clock and the request never completes. A new **`net.set_read_deadline(conn, ms)`**
records a whole-operation budget on the handle (`ms == 0` = none, default;
negative = `ValueError` — mirrors `set_read_timeout`). At the start of a read
(`recv`, or a whole `http.read_request` spanning headers + body) the budget is
turned into **one** absolute monotonic deadline; each park then waits the
**nearer** of the per-park deadline and this whole-op deadline, so the entire
operation is bounded regardless of byte pacing. A separate API (not a flag on
`set_read_timeout`) was chosen so the two deadlines **compose** rather than one
overwriting the other: a server can set a modest per-park idle bound *and* a
larger total-request bound at once.

**Both transports, one surface.** The whole-op deadline is threaded through the
same #556 server seam as the per-park one — `net.set_read_deadline` dispatches on
the `ZapConnHdr` tag to store `read_deadline_ms` on either `ZapSock` or `ZapTls`,
and `http.read_request` computes the single absolute deadline once and passes it
down the fill seam — so it fires uniformly over plaintext **and** TLS. The same
`TimeoutError` is reused for both the idle (per-park) and slowloris (whole-op)
cases; both are read timeouts, so no new exception type was added.

**Defaults unchanged.** With neither deadline set, every read passes `0/0` to the
park primitive exactly as before (unbounded). With only the per-park timeout set,
the whole-op deadline is `0` and the effective deadline is exactly the per-park
one — byte-for-byte today's behavior. `connect`/`accept`/`send` still pass `0/0`
(no write/connect deadline — #559).

## D-0099 — Cancellation-aware socket parks and absolute I/O deadlines (#558, #559)

**Build on #574.** Preserve its per-park read timeout and per-read-operation
budget. Add `net.set_deadline_ns(conn, absolute_monotonic_ns)` as a separate,
persistent budget for BOTH directions and across multiple calls. Zero clears
it; negative input is ValueError. Expired deadlines raise TimeoutError even
when a nonblocking syscall could immediately succeed. Relative millisecond
conversions saturate rather than overflowing. Set/clear before starting I/O;
clearing a deadline does not revoke one already captured by a parked wait.
The new setter requires an open netpoller-backed TCP/TLS connection.

**No DNS timeout claim.** `net.connect_ip_deadline(ip, port, deadline_ns)` accepts
only numeric IPv4/IPv6 addresses. `tls.connect_resolved(hostname, ip, port,
deadline_ns)` uses the numeric address for TCP and the hostname for SNI and
normal chain/hostname verification; one budget covers TCP plus handshake.
Zero means unbounded, negative is invalid. DNS resolution remains a separate
prerequisite; existing named connect remains synchronous and is not advertised
as bounded while getaddrinfo is running. Cancellation is checked before/after
resolution, with returned address lists freed before propagating it.

**Wake without premature unwind.** PollDesc borrows each parked G's owning
scope. Cancellation walks live descriptors under registry→descriptor lock
order, removes matching waiters exactly once, clears their deadline/scope,
and wakes them with a distinct cancellation status. Registration checks
cancellation under the same descriptor lock, closing the lost-wakeup window.
Readiness, timeout, close, and cancellation compete for one waiter slot. A
resumed wait never dereferences the descriptor, which may already be recycled.
The precise collector pins borrowed scope pointers through a root callback.

Native callers receive a status, release scratch/partial socket/OpenSSL state,
then raise Cancelled. Established handles remain caller-owned: put close in
finally; a cancelled operation is not transactional and must not be replayed.
The no-netpoller fallback checks cancellation through bounded poll intervals
without abandoning workers or sockets. HTTP fill/send seams preserve status
and release their own I/O buffers before propagation.

Regressions cover sibling-triggered reads/writes, descriptor reuse, one-worker
backpressure, immediate/expired bounds and clearing, loopback backlog saturation,
TLS read/handshake/write cancellation, a verified resolved TLS connection, and
stalled TLS handshake/write deadlines. Native behavior is gated by the full
both-collector and ARM CI jobs, not frontend-only checks.

## D-0100 — scalar `float` lowered as `f64`; `list[float]` supported (I#569)

The scalar `float` type is lowered as a 64-bit IEEE double, the Python-facing
name for `f64`/`float64` (they are exact aliases in every type position: a
binding, a function parameter/return, an `array` dtype, and a `list` element).
Before this, `float` resolved to no type and a `float`-typed binding failed with
a backend error (ZAP6001), while any `list[float]` was rejected in the checker
(ZAP4027). Scalar `float` reuses the existing numeric tower (D-0019/D-0020,
I#19): arithmetic computes at `f64`, `/` is true division, and an `int` value
widens into a `float` implicitly (`SIToFP`); narrowing still needs an explicit
`int64(...)`.

`list[float]` reuses the uniform 8-byte collection word: a `double` occupies one
word, so the list stores it through `_f64` runtime entry points
(`zap_list_push_f64` / `zap_list_get_f64` / `zap_list_set_f64`) that reinterpret
the word bits (as the REPL float slot does, I#252) around the same storage — no
new list object, no change to `len`/iteration/precise GC (float elements are not
pointers). The list element kind gains an `Elem::F64` variant used only on the
`list[T]` paths; floats as dict/set keys or values, heap or channel elements,
and direct float ordering in `sort` (sort a `list[float]` via `key=`) stay
unsupported, as does the `f32` list element (ticket #49). Verified by the
`scalar_float` and `list_float` goldens under the full-codegen and ARM CI jobs.
(Later extended by I#800 / D-0137: `Elem::F64` is now also admitted as a dict
**value** and as a `heap`/`channel` element; dict **keys** and `set` members
still reject floats pending the Phase 2 hash ruling.)

## D-0101 — built-in field decorators `@default` / `@validate` / `@range` (I#472)

Completes the field-decorator group of the locked decorator set (D-0036,
design/0004) that the decorator slice (I#16) left deferred. These are
compile-time-first: they generate real, type-checked code with no runtime
reflection cost, and `zap expand` shows it.

- **`@default(expr)`** on a field supplies a construction-time default evaluated
  **per instance** (consistent with per-call default evaluation, D-0038). It
  reuses the omitted-field default-fill path added for literal defaults (#461),
  so a mutable default is a fresh object each construction. A field may carry a
  literal default (`T x = e`) *or* `@default(e)`, never both (ZAP5038).
- **`@validate(max_len=n, min_len=n)`** constrains the byte length of a
  `str`/`bytes` field; **`@range(min=v, max=v)`** constrains an integer/float
  field's value. Both lower to a generated `{Struct}____validate__(self)` guard
  — ordinary ZIR, so it is `zap expand`-visible and type-checked like any method
  — that the constructor invokes after it fills every field. A failing
  constraint raises a **catchable `ValueError`** (D-0007), the same mechanism as
  the index/divide faults (#383); inside a `try` the constructor's validator
  call is an `invoke`, so `except ValueError` catches a bad construction.
- Diagnostics are stable and coded, with spans, in sema: `@default` shape/double
  default (ZAP5038); `@range` non-numeric field / non-literal bound / inverted
  bounds (ZAP5039); `@validate` unknown constraint / non-str field / bad length
  literal (ZAP5040). Lowering trusts sema and only re-checks defensively.
- The `range` keyword is accepted as a decorator name (`decorator_name` in the
  parser) so `@range` parses; every other keyword stays reserved. GRAMMAR.ebnf
  gains the `decorator_name` production.

Verified by the `field_decorators` (end-to-end run, incl. caught `ValueError`)
and `field_range_reject` (coded compile error) goldens under the full-codegen CI
jobs, plus sema/ir unit tests on host.

**Deferred to a follow-up (still clean "not implemented yet" errors, #472):**
`@validate(matches=m/.../)` regex validation; and the function/variable group
`@cache` (memoization), `@deprecated` (use-site diagnostic), and `@inject` (DI,
cf. zap#312/fastzap#7). The locked spec surface and stability table are
unchanged; this decision records the realization of part of it.

## D-0102 — `crypto` RSA PKCS#1 v1.5 signing (I#628)

The `crypto` module (D-0056) shipped hashing, HMAC and a CSPRNG but no RSA, so
there was no way to load an RSA private key or produce an RSA signature. This
blocked the AWS SDK's CloudFront signed-URL/cookie helper (zaplang-io/aws#25,
#440), which signs a policy document with `RSA-SHA1(key-pair-private-key, …)`
(not SigV4). Per the language-first policy the helper did not work around the
gap — it takes the signature as an injected `fn(bytes) -> bytes` seam — and the
primitive lands here instead.

- **Surface.** `crypto.rsa_sha1_sign(pem_key, data) -> bytes` and
  `crypto.rsa_sha256_sign(pem_key, data) -> bytes` return the RAW PKCS#1 v1.5
  signature over the message digest (binary, not hex/base64); the caller applies
  any base64 / CloudFront variant. `crypto.rsa_sha256_verify(pem_pubkey, data,
  sig) -> bool` verifies a signature, giving a self-checking test oracle. Key
  and data accept `str` or `bytes` (the shared `ZapStr` layout), via the module's
  existing `expect_data` check; argument-count errors are the usual ZAP4025.
- **PEM.** The private-key PEM may be PKCS#1 (`BEGIN RSA PRIVATE KEY`) or PKCS#8
  (`BEGIN PRIVATE KEY`); `PEM_read_bio_PrivateKey` handles both transparently.
  A malformed key or a signing failure raises a catchable `ValueError` (D-0007);
  a bad verify key or a mismatched signature is a plain `false`, never a panic.
- **Algorithm binding (#642).** Only ordinary RSA keys (`EVP_PKEY_RSA`) are
  accepted; EC, DSA, Edwards, X25519, and RSA-PSS-only keys are rejected. Both
  signing and verification explicitly select `RSA_PKCS1_PADDING`. Wrong-family
  private keys raise `ValueError`; wrong-family public keys return `false`.
  This prevents the generic EVP dispatch from silently selecting another
  signature scheme. Sign calls use throwing-call lowering so a local `try`
  catches parsing, family, and signing errors. No key-size policy or additional
  algorithm is introduced.
- **Result lowering (#644).** Both RSA sign APIs retain `Ty::Bytes` in ZIR,
  matching sema. Inferred locals support binary indexing, slicing, concatenation
  and equality. The runtime ABI remains the shared `ZapStr` pointer layout.
- **Diagnostics.** Verification still returns `false` for malformed keys,
  foreign families, initialization failures, and mismatches. Configuration
  failures emit fixed, non-sensitive messages through `logging` at DEBUG;
  valid signatures and ordinary mismatches emit none. The default WARNING
  threshold suppresses these messages. Shared helpers enforce key family and
  PKCS#1 v1.5 initialization for both signing and verification.
- **Backend.** These are the only OpenSSL-backed entries in `crypto` — the
  hashing/HMAC/CSPRNG section stays a self-contained FIPS/RFC reference
  implementation, but RSA (bignum modexp + ASN.1 key parsing) would be a large,
  security-sensitive reimplementation, and OpenSSL is already linked
  (`-lssl -lcrypto`) for `tls` (D-0062). The runtime (`zaprt.c`, crypto-RSA
  banner below the OpenSSL includes) uses `EVP_DigestSign`/`EVP_DigestVerify`
  over `EVP_sha1()`/`EVP_sha256()`, so no new dependency. GC discipline mirrors
  the hash one-shots: no safepoint runs across the EVP calls, the OpenSSL
  objects are non-GC heap freed before return, and the GC `bytes` result is the
  final allocation.

Verified by the `crypto_rsa` golden (a fixed 2048-bit test key pair in both
PKCS#1 and PKCS#8 PEM, asserting both encodings sign identically, pinning the
deterministic RSA-SHA1 and RSA-SHA256 signature fingerprints, and checking
verify accepts the genuine signature and rejects a tampered message) under the
full-codegen CI jobs, plus the sema/ir unit suites on host. The
`crypto_rsa_key_binding` golden adds 2048/3072-bit known answers, empty/binary
messages, foreign-family signatures, ordinary-RSA PSS signatures, malformed
keys, damaged signatures, and repeated rejection followed by success (#642).
Damage tests mutate actual SHA-256 signer results for each key/message case,
as well as independent OpenSSL signatures, through the bytes test helper.

## D-0103 — `raise ... from ...` explicit cause chaining (I#604)

Part of the CPython grammar-parity pass (epic #614, decision D12). `raise`
gained an optional `from <cause>` clause for explicit exception chaining, the
counterpart to Python's `raise E from cause`.

- **Grammar.** `simple_stmt` grows `"raise" [ expr [ "from" expr ] ]`. `from`
  is a *contextual* word (like `pass`/`del`), not a reserved keyword: it opens
  the cause clause only directly after a raised value, and stays an ordinary
  identifier everywhere else, so no existing program that used `from` as a name
  breaks.
- **Exception object.** `ZapException` gains a `cause` slot (NULL for an
  ordinary raise), traced by the precise descriptor so the chain stays live
  until the exception is reported. `raise X("m") from c` calls
  `zap_exception_set_cause` before unwinding. When `c` is a caught exception its
  real object is reused as the cause (preserving its type id and its own chain);
  a `str` cause is wrapped in a base `Exception`.
- **Inspection.** A caught handler stashes the in-flight exception *object*
  beside the ordinary `except … as e` message-string binding, so `e.cause`
  reads the cause's message (`zap_exception_cause_message`), an empty str when
  there is no explicit cause. The message-string binding itself is unchanged, so
  all existing `print(e)` handlers keep their behavior. This explicit cause is
  distinct from any implicit during-handling context.
- **Traceback.** An uncaught chained exception renders a two-section trace: the
  cause's own `Uncaught exception: …` section first (deepest cause at the top),
  then the separator `The above exception was the direct cause of the following
  exception:`, then the raised exception's section. A plain (causeless) raise is
  exactly one section, byte-for-byte as before.

Verified by the `raise_from_cause` golden (chained uncaught two-section stderr
+ exit 1) under the full-codegen CI jobs, plus `raise_from_cause_type_checks`
(sema), `lower_raise_from_sets_cause` and `lower_caught_exception_cause_is_readable`
(ir) on host.

## D-0104 — Positional-only parameters via the bare `/` separator (I#602)
**Status:** Locked — extends the parameter model (D-0038) with Python's `/` marker; the mirror of the keyword-only `*` separator (D-0095).

Part of the CPython grammar-parity pass (epic #614, decision D10). A bare `/` in
a parameter list makes every parameter **before** it **positional-only**: it may
only be supplied positionally at a call site, never by name. This is exactly
Python's `def f(a, b, /, c)` separator, adopted unchanged so signatures read the
same across the two languages. The motivating use is FFI (I#542): C-mapped
functions need positional-only parameters for ABI/signature mapping.

```python
def f(int64 x, int64 y, /, int64 z) -> int64:
    return x + y + z
f(1, 2, 3)                           # all positional
f(1, 2, z=3)                         # z (after `/`) may be passed by name
# f(x=1, y=2, z=3)                   # error: x/y are positional-only
```

**Surface.** The `/` is a **separator, not a parameter** — it carries no name,
type or default and does not appear in the function's parameter list. It may
appear **at most once**, **must follow at least one parameter** (a bare `/` with
nothing before it has nothing to make positional-only, so it is a parse error,
matching Python), and **must come before any `*`** keyword-only separator.
Parameters before `/` become positional-only; parameters after it (and before
any `*`) stay positional-or-keyword as before. The two separators compose:
`def f(a, /, b, *, c)` is `a` positional-only, `b` positional-or-keyword, `c`
keyword-only.

**Enforcement is front-end.** The parser records a `positional_only` flag per
parameter; sema enforces it at the call site. Supplying a positional-only
parameter by name is `ZAP4034`; a misplaced, duplicated, or `*`-preceding `/` is
`ZAP2019`. Matching Python, when the callee also has a `**` keyword-collector a
positional-only name is collected into it rather than rejected. Because
positional-only is purely a **call-site admissibility** rule and every argument
is positional by the time it reaches lowering, **nothing in the IR, calling
convention or codegen changes** — the restriction never reaches the backend.

**Scope.** Enforcement targets free-function calls, where arity/keyword binding
is already checked. User-method calls are still typed loosely (return type
only), so positional-only — like keyword-only (D-0095) — is not yet enforced on
methods.

Verified by the `posonly_params` golden (working `/` call under the full-codegen
CI jobs), plus `positional_only_params_enforced_at_call_site` (sema), parser
accept/reject tests, the grammar-conformance corpus, and a fmt round-trip test
on host.

## D-0105 — Transparent type aliases `type X = …` (+ generic form) (I#606)
**Status:** Locked — adds a transparent alias to the type grammar; fills the gap `struct`/`enum` (nominal) do not cover.

Part of the CPython grammar-parity pass (epic #614, decision D14). Zap gains a
PEP 695-style type alias: `type Name = <type>`, plus the generic form
`type Name[T] = <type>`. The alias is **transparent** — it is *not* a new
nominal type (struct/enum already cover nominal types). It resolves to its
target everywhere a type is resolved, with the **same identity**, so the alias
and the spelled-out type are fully interchangeable (assignable both ways, equal
in signatures, equal as a collection element `list[Row]` / `dict[str, Row]`).

```python
type Count = int64
type Row   = (int64, str)          # Zap's tuple type is the parenthesized form
type Pair[T] = (T, T)              # generic alias (C++ `using`)
type Boxed[T] = Box[T]             # alias to a user generic struct

def double(Count n) -> Count:      # Count === int64
    return n + n
def mk() -> Pair[int64]:           # Pair[int64] === (int64, int64)
    return (1, 2)
```

(The issue spells the first example `tuple[int64, str]`; that is shorthand —
Zap's tuple **type** is the parenthesized `(int64, str)` form, `tuple_type` in
the grammar. No `tuple[...]` type spelling is introduced here.)

**Surface.** `type` is a **soft keyword**: it is not reserved today, so it is
recognized as the alias introducer only at item start and only when immediately
followed by an identifier (the alias name). `type ident ident` is not a valid
statement, so an ordinary use of `type` as an identifier (`type = 5`,
`type(x)`, `type.foo`) is never shadowed. The target is any `type`
(named/primitive, tuple, function, collection), and a generic alias's target may
reference its type parameters.

**Resolution is transparent.** Sema expands an alias to its target — with the
generic parameters substituted — wherever [`resolve_type`] runs, so an alias
carries no identity of its own: returning a `str` from a `Count`-typed (`=
int64`) function is the *same* `ZAP4003` as returning a `str` where `int64` is
spelled out. Because the alias is not a nominal type, it is never added to the
user-type set; it leaves no entry in the struct/enum registries.

**Generic aliases ride monomorphization.** The ZIR monomorphization pass
(D-0017/D-0064) expands every alias head structurally before generic renaming:
`Pair[int64]` becomes the concrete tuple `(int64, int64)`, and an alias whose
target names a user generic (`Boxed[int64]` → `Box[int64]`) is rewritten to that
instance, which is then requested and mangled exactly as a direct `Box[int64]`
would be. An alias therefore emits **no declaration of its own** — expansion is
purely substitution — and nothing in lowering or codegen sees an alias name.

**Cycles are rejected, not looped.** An alias that expands, directly or through
other aliases, back to itself (`type A = B; type B = A`, or `type A = A`) is
detected by a dependency-graph walk in sema and reported once as `ZAP4090`;
resolving a cyclic alias yields `Unknown` instead of recursing. Monomorphization
independently marks cyclic aliases and leaves them unexpanded so the back end
cannot loop either. A nominal recursive type remains a `struct`/`enum`.

**Out of scope.** Union aliases (`type J = A | B`) depend on anonymous union
types (a separate decision, #607/#25) and are not part of this change.

Verified by the `type_alias` golden (plain + generic tuple + generic-struct
alias, exercised end-to-end under the full-codegen CI jobs), sema positive tests
(transparent resolution, interchangeability, instantiation, alias chains), sema
negative tests (`ZAP4090` for direct, indirect, and self cycles), mono tests
(erasure + expansion + generic-struct monomorphization), parser accept/soft-
keyword tests, and a fmt round-trip test on host.

## D-0106 — Walrus assignment-expression `(name := expr)` (I#600)
**Status:** Locked — adds a bind-and-yield expression; deliberately not a declaration shorthand.

Part of the CPython grammar-parity pass (epic #614, decision D8). Zap gains the
Python (PEP 572) walrus assignment-expression: `(name := expr)` evaluates `expr`
exactly once, binds `name` by inference (like `auto`) in the lexically
**enclosing** scope, and itself evaluates to the value. It is the one capability
`auto` cannot express — a binding introduced in a position where a statement
cannot go — so it unlocks the idioms `auto` could not:

```python
while (line := read()) != "":     # read() once per iteration; `line` live after
    use(line)
if (n := len(xs)) > 10:           # `n` usable in the body and after the `if`
    print(n)
kept = [y for x in xs if (y := f(x)) > 0]   # `y` binds in the enclosing scope
```

**Surface — parenthesized only.** `:=` is lexed as a new `ColonEq` token and the
walrus is parsed **only** inside a parenthesized group, `"(" IDENT ":=" expr ")"`
(grammar `named_expression`). That one form is what reaches every required
position — an `if`/`while` condition and a comprehension `if` filter are all
expression positions — and it sidesteps Python's surprising `:=` precedence
(`(line := read()) != ""` binds `line` to the line, not to the comparison). The
operand is a full expression, bounded by the closing `)`.

**Not a declaration (the non-goal).** A bare statement `a := 10` is rejected at
parse time with **ZAP2020**, whose message steers to `auto a = 10`. Making `:=`
a general declaration shorthand would duplicate `auto` and fight the single
type-first/`auto` declaration form (D-0003); the walrus is strictly the
bind-and-yield expression, nothing more.

**Scope — enclosing, not local.** In an `if`/`while` condition the binding lands
in the current (enclosing) block scope, because the condition is checked and
lowered before the body's own scope is entered, so the name outlives the
construct with no special handling. In a comprehension the target binds in the
scope containing the **outermost** comprehension (PEP 572), not in the
comprehension's per-clause iteration scope: sema declares it below the
comprehension scopes, and lowering allocates the slot in the enclosing frame
(the alloca is hoisted to the entry block, #91, so it dominates both the
comprehension body and later reads). The loop variable `x` stays local to the
comprehension; only the walrus target leaks, matching Python.

**Evaluated once.** Each textual walrus is lowered exactly once (an `if`/`while`
condition block and a comprehension loop body are each emitted once and
re-executed at runtime), so a loop reuses the single slot created for the name —
`read()`/`f(x)` run once per evaluation, never twice.

Verified by the `walrus` golden (all three positions end-to-end under the
full-codegen CI jobs, with an eval-count proof of once-per-iteration), a
`tests/diff` CPython differential case, a `tests/conformance` case (claim
WAL-1), parser accept tests and a parser reject test (ZAP2020 → `auto`), sema
positive tests (visible-after in all three positions, value-type flow) and a
sema negative test, and a fmt round-trip test on host.

## D-0107 — Generator expressions `(x for x in xs)` (I#596)
**Status:** Locked — a bare generator expression is a lazy `Iterator`, never a materialized collection.

Part of the CPython grammar-parity pass (epic #614, decision D4). A bare
generator expression `(elem for CLAUSES)` uses the same clause grammar as a
comprehension (D-0026, multi-clause #599) but is **lazy**: it evaluates to an
`Iterator` (D-0048) that yields each `elem` on demand, so it builds no
intermediate list and can be consumed once.

```python
auto g     = (x*x for x in xs if x > 0)   # a lazy Iterator, not a list
auto total = sum(x*x for x in range(5))   # summed with no intermediate list
for y in (f(x) for x in xs):              # iterated one element at a time
    ...
```

**Surface.** The `atom` grammar gains `"(" expr comp_clauses ")"`, distinct from
a grouping parenthesis and a tuple (neither has a `for`). As the **sole**
argument of a call it needs no parentheses of its own (`sum(x for x in xs)`);
with any other argument it must be parenthesized (`f((x for x in xs), y)`). The
loop variables stay inside the generator — they do not leak into the enclosing
scope, exactly like a comprehension — while a walrus (D-0106) in a filter still
binds the enclosing scope.

**Lowering — reuse the generator machinery (I#67).** A genexpr desugars to an
anonymous generator function whose parameters are its captured free variables
(the enclosing-scope names it references, their types taken from the enclosing
scope at construction) and whose body is the clause list wrapping an innermost
`yield elem`:

```python
def $genexpr$N(cap0, cap1, ...):
    for v0 in iter0:
        if filt0: ... for vk in iterk: ... yield elem
```

This function is fed through the same `discover_generator` /
`lower_generator_next` that free generators use, so the genexpr's value is a
generator **state struct** satisfying the `Iterator` protocol with no new
runtime or GC support. Because the captured types are only known while lowering
the enclosing body (not in the module pre-pass), the state struct is built on
demand: it is a tuple-interned, non-inline (heap, GC-traced) struct rather than
a named one, and a side table routes the D-0048 iteration hooks to it so it is
its own iterator. Constructing it stores the captured values into the parameter
fields with `$state == 0`, exactly like a generator call.

**Deferred — nested generators.** A genexpr nested directly inside another
(`(v for v in (w for w in xs))`) makes one generator drive a second across its
own `yield`, which is the "nested generators" case I#67 deferred; it is not
supported yet (iterate the inner genexpr through an intermediate `for` or a
materialized collection). All other genexpr positions are supported.

**`sum` over an iterator.** `sum(...)` now accepts any iterable — a lazy
generator / generator expression or a `list` — draining it once through the
D-0048 protocol into a running total (the numeric `array` fast path is
unchanged), so `sum(x*x for x in range(5))` never materializes a list.

Verified by a `genexpr_lazy` golden (laziness proven by a side-effecting
generator consumed with an early `break`, plus `sum` over a genexpr, under the
full-codegen CI jobs), a `tests/diff` CPython differential case, a
`tests/conformance` case (claim COMP-4), parser accept tests (bare, multi-clause,
sole-call-argument) and parser tests pinning that a grouping paren and a tuple
are **not** genexprs, sema positive tests (iterator binding, `sum`, `for`-header)
and a sema negative test (loop variable does not leak), and a fmt round-trip
test on host.
## D-0108 — User-defined behavioral decorators: `before`/`after`/`wrap` engine (epic #651)
**Status:** `before`/`after` convenience form **Locked + implemented** (#652); `wrap(call)` general form **Locked + implemented** (#653).

Completes the "deferred user-macro piece" of D-0036: a `decorator` body may now
declare behavioral hooks whose code is **generated around the decorated target
at compile time** (not a runtime rebinding), rather than only attaching
reflection metadata (D-0087) or registering via a dotted call.

**Two forms.** A behavioral `decorator` declares either the convenience pair
`before(ctx)` / `after(ctx, result)`, or the general `wrap(call)` returning a
replacement callable:

```python
decorator traced:
    def before(ctx):
        print("enter", ctx.name)
    def after(ctx, result):
        print("exit", ctx.name, result)

@traced
def add(int64 a, int64 b) -> int64:
    return a + b
```

**Expansion model (compile-time, before sema).** Like the registering-decorator
desugar (D-0087), a whole-program AST pass runs **before type-checking**, so the
generated code is checked and `zap expand`-visible like hand-written code. The
`before`/`after` form renames the decorated function to `<name>$orig` and emits
a wrapper carrying the **exact original signature** that runs `before`, calls
`<name>$orig`, runs `after` on the captured return value, and returns it:

```python
def add$orig(int64 a, int64 b) -> int64: ...
def add(int64 a, int64 b) -> int64:        # identical signature
    print("enter", "add")                  # before; ctx.name -> literal
    int64 $result = add$orig(a, b)          # arguments thread through
    print("exit", "add", $result)          # after; result -> captured value
    return $result
```

Synthetic `$`-suffixed names cannot collide with source identifiers (the lexer
admits no `$`), the same device D-0087/D-0092 use.

**Signature preservation ("`@wraps` is automatic").** Because the wrapper is
emitted with the decorated function's own parameter list and return type,
callers, overload resolution and tooling see an unchanged function — there is no
hand-copying of name/doc and no runtime signature loss. This is the chosen
answer to D-0036's open "how does `*args` `inner` interact with the static
signature": **the `wrap(call)` `inner(*args)` is a typed forwarding template,
not a runtime varargs value** (#653). `inner` is specialized to the decorated
function's concrete signature; `call(*args)` expands to a typed call of
`<name>$orig` passing exactly the decorated function's parameters (a variadic
collector re-splats, a `**kwargs` collector re-maps, a keyword-only parameter is
passed by name). The generated wrapper again carries the decorated function's
exact signature, so the automatic-`@wraps` contract holds for the general form
too.

**The `wrap(call)` form, concretely (#653).** A `wrap` hook is
`def wrap(call):` whose body is a single nested `def inner(...)` followed by
`return inner`. The nested `def` is confined to the decorator-body parser — it
is **not** a general nested-`def` language feature. Its body is inlined into the
generated wrapper (there is no second real function and no closure), with:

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
def fetch(str url) -> str: ...
```

expanding to a wrapper with `fetch`'s exact signature in which the decorator
argument is bound (`int64 times$arg = 3`), `call(*args)` becomes the forwarding
call `fetch$orig(url)`, and a fall-through guard is appended (see below):

```python
def fetch(str url) -> str:
    int64 times$arg = 3
    for i in range(times$arg):
        try:
            return fetch$orig(url)
        except Exception as e:
            if i == times$arg - 1:
                raise e
    raise RuntimeError("decorator `@retry` wrapper for `fetch` returned no value")
```

Decided consequences of the typed-forwarding model:

- **`*args` is a forwarding token, never a value.** `call(*args)` (or `call()`
  for a no-arg forwarder) is the only legal use; reading, indexing, iterating,
  or passing `args` around is ZAP5052, and so is using `call` other than as a
  call. This is what lets the wrapper keep a concrete typed signature rather
  than a runtime varargs list. A consequence is that the classic
  `args`-keyed `memoize` (and the built-in `@cache`) is **not expressible by
  `wrap`**, because it needs `args` as a runtime hashable value *and* persistent
  cross-call state; persistent module-level state is a separate, still-absent
  capability (the same gap that keeps `@cache` a deferred built-in). This is an
  accepted limit, not a workaround target.
- **Fall-through guard.** The generated wrapper obeys the same all-paths-return
  rule as hand-written code. Where the inlined `inner` body cannot be *proven*
  to return on every path (e.g. `retry`'s loop, whose last iteration always
  returns or re-raises but which the type system cannot see), expansion appends
  an implicit `raise RuntimeError(...)` so the wrapper type-checks and has
  defined behavior if control ever reaches the end — rather than lowering to an
  `unreachable` trap. A void wrapper, or one whose body provably terminates,
  gets no guard.
- **Mutual exclusion.** A decorator declares either `before`/`after` **or**
  `wrap`, not both (a `wrap` owns the whole wrapper body); mixing is ZAP5052.
- **Stacking** is uniform: a `wrap` wrapper chains into the next inner function
  exactly like a `before`/`after` wrapper, so the two forms stack together
  bottom-up.

**Context.** `ctx` exposes exactly one field, `ctx.name` — the decorated
function's name, substituted to a string literal. Any other use of `ctx` is a
stable error (ZAP5053).

**Stacking.** Decorators apply **bottom-up** (Python's `a(b(f))`): the chain is
built `f -> f$deco1 -> f$orig`, so hooks fire `a.before`, `b.before`, body,
`b.after`, `a.after`.

**Arguments.** A decorator's own parameters (`decorator retry(int64 times)`) are
bound, at the decoration site, to synthetic locals the hook bodies reference,
matching supplied `@retry(times=3)` arguments positionally then by keyword.

**Declared-only vs behavioral.** A `decorator` with a `pass` body stays a
declared metadata-only decorator (reflectable, D-0087) and is left untouched.
Only a decorator that declares hooks is expanded.

**Diagnostics (stable).** ZAP5049 unknown hook (not `before`/`after`/`wrap`);
ZAP5050 behavioral decorator on an unsupported target (only free functions in
this slice); ZAP5051 hook wrong arity; ZAP5052 unsupported `wrap` body shape
(mixing `wrap` with `before`/`after`, an `inner` that is not a single `*args`
forwarder, `call` used other than as `call(*args)`, or `*args` read as a value);
ZAP5053 invalid application (missing/extra decorator argument, `after`'s
`result` on a void function, or `ctx` used other than `ctx.name`); ZAP5054 a
`wrap` hook that does not end with `return <inner>`.

**Limits (accepted, follow-ups).** As with the registering desugar (D-0087), the
expansion runs only on the compile path, so LSP/MCP `check_source` do not yet
surface the behavioral diagnostics; and only free top-level functions are
supported (methods/fields/structs/enums/params are ZAP5050). `args`-keyed
`memoize` / `@cache` await persistent module-level state (a separate gap). The
canonical re-raise inside a `wrap` is the bound form `raise e`; the bare `raise`
re-raise is a separate unimplemented runtime feature (ZAP6001), independent of
this engine.

Verified by driver unit tests (`before`/`after` and `wrap` expansion shape,
`ctx.name` substitution, bottom-up stacking incl. `wrap`-under-`before`/`after`,
decorator arguments, `wrap` forwarding + fall-through guard + void no-guard,
`*args`/`call`-as-value rejection, missing-`return inner`, `wrap`+`before`
mixing, unknown-hook, unsupported-target, declared-only untouched), parser tests
pinning the `wrap` AST shape, `before`/`after`/stacking/arguments/exception and
`wrap` retry/threading/stacking/void/negative goldens (end-to-end under the
full-codegen CI jobs), and `zap fmt` round-trips of both decorator surfaces. See
`design/0004-decorators.md`.

## D-0109 — built-in decorators completion: `@deprecated` implemented; `@cache` deferred, `@inject` declined for core (I#472)

Closes the remaining built-in-decorator work of epic #469 / I#472, completing
D-0036's locked set. Of the three function/variable-group built-ins the field
group (D-0101) left deferred, one is now implemented and two are
reclassified/deferred out of the advertised v1 set, with clean coded
diagnostics. The issue's "Done when" is satisfied per built-in: each is either
implemented-with-coverage or reclassified in the spec + stability table.

**`@deprecated(msg?)` — implemented (function/method decorator).** It generates
no code; the decorated body lowers unchanged. Instead it emits a **non-fatal
use-site warning (ZAP5124)** at **every call site** of the decorated function or
method, carrying an optional message (`@deprecated("use X")`). This is exactly
the mechanism STABILITY.md §5 already names for retiring a Stable surface with
notice before a MAJOR removal.

- Target is restricted to a function/method (sema `require_target`, ZAP5047);
  deprecating a type/field/parameter has no well-defined v1 use site and is
  deferred. The message must be a single positional string literal (ZAP5042).
- Sema records `@deprecated` callables (free function by name, method by
  `"Type.method"`) in `collect_sigs`, and `check_call` raises ZAP5124 at each
  resolved call site — once per site, so N calls give N warnings.
- **Warnings are now surfaced by the build pipeline.** `front_end_program`
  previously called `zapc_sema::check` (errors only) and silently dropped all
  warnings; it now calls `analyze` and prints warnings through the shared
  renderer at a new `warning[ZAPnnnn]` severity (diag `render_diagnostic_sev`),
  non-fatally (exit unchanged). This also surfaces, for the first time at the
  CLI, the pre-existing `Eq`-without-`Hash` dict/set-key warning (D-0047).
- `zap expand`: nothing to show (no generated code); `zap` build/run still
  compiles and runs the program, warning on stderr.

**`@cache` — reclassified/deferred.** Memoization by argument tuple needs
**module-level persistent (static) state**, which is **not yet a language
feature** (module-level executable statements are rejected, ZAP3014/ZAP3016; no
globals/statics). A `zap expand`-visible, type-checked implementation is
therefore impossible without that feature; a hidden codegen-level static store
would be a language-bypassing workaround (against the language-first policy) and
would not be inspectable type-checked Zap code. The SPEC already notes an
`args`-keyed `@cache`/`memoize` is **not expressible** via the user-level `wrap`
form either (it is precisely the "separate capability" `wrap` lacks). `@cache`
is removed from the advertised v1 built-in set, marked **Deferred** in
STABILITY, and rejected cleanly at sema with the dedicated **ZAP5055** ("built-in
decorator not available in this version"); the name stays reserved so the
dedicated message fires rather than "unknown decorator". A future `@cache` is
gated on first adding module-level persistent state as a language feature (filed
as prerequisite language issue **#658**).

> **Superseded for `@cache` by D-0115 (I#666).** Epic #661 added module-level
> persistent state (`const` #658, mutable globals #662, precise-Immix roots
> #663, the `@shareable` sharing surface #664), so `@cache` is now implementable
> exactly as this decision required — real, `zap expand`-visible, type-checked
> Zap over a module-level dict, no hidden store — and ships in D-0115. The
> `@inject` decision below is unchanged.

**`@inject` — declined for core (permanent).** `@inject` is a DI-framework hook;
core Zap has **no DI container/registry**, and the concrete FastAPI-style
`Depends(...)` per-parameter-injection need was already met **at the framework
level** by the reflection-driven handler adapter (D-0092, I#466), composing
signature reflection (D-0089). An implicit field decorator that fills a value
from a global container is exactly the "annotation magic / Spring problem" that
the decorator design (D-0036) sets out to avoid. So `@inject` is **not deferred
pending work — it is declined as a core decorator**: dependency injection is a
framework concern, served by `Depends(...)`. The name stays reserved only as a
**redirect**: applying `@inject` is rejected at sema with ZAP5055 pointing at the
`Depends(...)` mechanism, rather than being silently an unknown decorator. (If
whole-program compile-time DI is ever wanted, it returns as a new, explicitly
designed feature — Dagger-style, its own epic — not by resurrecting this
built-in.)

**Net spec surface.** The advertised v1 built-in set becomes `@derive(...)`,
`@default`, `@validate`, `@range`, `@deprecated`. `@cache` is **deferred** (its
prerequisite, module-level persistent state, is tracked in I#658/I#661; `@cache`
itself in I#666). `@inject` is **declined for core** (framework-provided via
`Depends(...)`). `BUILTIN_DECORATORS` keeps all three names reserved (so
applications get a dedicated diagnostic, not a typo error); `DEFERRED_BUILTINS`
in lowering now holds only the field group (`default`/`validate`/`range`) for
their non-field-target guard, and `@deprecated` lowers as a recognized no-op.

Verified by sema unit tests (free-function and method call-site warning,
message variant, one-warning-per-site, non-deprecated silence, stacking with a
reflection annotation, wrong-target and bad-message rejection, `@cache`/`@inject`
ZAP5055 reclassification), an ir lowering test (`@deprecated` lowers with no
wrapper), a diag render test (warning severity header), a driver `error_codes`
test (ZAP5055 / ZAP5047), and the `builtin_deprecated` end-to-end golden (the
program builds and runs; warnings on stderr) under the full-codegen CI jobs. See
`design/0004-decorators.md`, SPEC.md and STABILITY.md §5.

## D-0110 — `is` / `is not` reference-identity operators (I#611)

Part of the CPython grammar-parity pass (epic #614, decision D18). Zap gains the
identity operators `is` and `is not`, reserving `is` as a keyword (as in
Python). They are added to `comp_op` at the same precedence as the other
comparison operators and — like them, and unlike `not in` (D-0093/#593) — they
**chain**: `a is b == c` is one Python-style chained comparison, desugaring to
`(a is b) and (b == c)` with each operand evaluated once (I#386). The two-token
`is not` is lexed as `is` followed by `not` and parsed as a single operator
(`BinOp::IsNot`); `not` and `is` keep their ordinary meaning everywhere else.

**Semantics — reference identity, not value equality.** `is` tests whether two
operands are the *same allocation*, which is meaningful only for reference
types. This is deliberately distinct from `==` (value equality / a struct's
`__eq__`): two distinct reference-struct allocations with equal fields are
`==`-equal but **not** `is`-equal.

- **`x is None` / `x is not None`** — the common case, the empty-variant / null
  check. It resolves to the same test as `.is_none()` and `match case
  Optional.None`: an `Optional[T]` niche layout and a plain reference `struct`
  use the null-pointer check (`IsNull`); a tagged `Optional[T]` uses the
  discriminant check. The bare literal `None` has no standalone lowering, so the
  check is emitted from the *other* operand's static type (either operand order
  works); `None is None` folds to a constant. This gives reference structs a
  clean null test that `== None` cannot express today (that requires `__eq__`).
- **`a is b` on reference types** — same-allocation pointer identity: the two
  reference pointers are compared directly (`ICmp`, `ptrtoint` in codegen).
  Eligible operands are a plain reference `struct` (D-0023), the GC collections
  `list`/`dict`/`set`/`heap`, a `channel`, and `Optional[T]`. `Unknown`/`Py`
  stay permissive.

**Value types are a compile error (the type-honest choice).** Scalars (`int`,
`float`, `bool`, `char`, `complex`, `bigint`), `str`, `bytes`, a `value struct`,
an `enum`, a tuple, and `range` have value semantics and no distinct identity,
so `is` on them would be a silently-surprising alias for `==`. Rather than
define `is` as `==` there, Zap **rejects** it:

- **ZAP4073** (`` `is` needs reference operands ``) — `a is b` where either
  operand is a value type. The message points the user at `==`.
- **ZAP4074** (value can never be None) — `x is None` where `x` is a
  non-nullable value type, so the test is always constant.

This diverges from CPython, where `is` is defined on every object (e.g.
`3 is None` is a valid `False`); see `PYTHON_DIFFERENCES.md`. The rationale is
Zap's value/reference split (D-0023): where CPython has object identity for
everything, Zap has it only for reference types, so an identity test on a value
is a type error rather than a footgun. Mixed *reference* operand types (two
different reference types) are permitted and well-typed (`bool`, always
`False`), consistent with how `==` does not constrain operand types.

Verified by parser unit tests (lone `is`, the two-token `is not`, identity
chains, mixing with `==`, comparison-level precedence), sema unit tests
(positive: `is None`/`is not None` on `Optional[T]` and reference structs,
identity on structs/collections, chains, `Unknown`/`Py` permissiveness;
negative: ZAP4073 on every value type and the reference-vs-value mix, ZAP4074 on
`is None` over never-None values), a `zap fmt` round-trip, and the
`is_identity` end-to-end golden (same-vs-distinct allocation, the `is`/`==`
distinction via a struct with `__eq__`, tagged and niche `Optional[T]`, `is
not`, `None is None`, and identity chains) under the full-codegen CI jobs.

## D-0111 — `as` sub-pattern capture in `match` (`case P as name:`) (I#603)

Part of the CPython grammar-parity pass (epic #614, decision D11). A `match`
pattern gained an optional trailing **`as` capture**, the counterpart to
Python's `case <pattern> as name:` (PEP 634 `as_pattern`). It matches the inner
pattern and, on success, binds `name` to the *whole* matched value.

- **Grammar.** `pattern ::= or_pattern [ "as" IDENT ]`. The `as` binds the
  entire or-pattern, so `case 1 | 2 | 3 as n:` is `(1 | 2 | 3) as n`, not
  `1 | 2 | (3 as n)`. The suffix is available at every sub-pattern position, so
  nested captures parse (`case [x as a, y]:`). `as` is the same reserved keyword
  already used by `import`/`with`/`except`, so this adds no new token.
- **Binding is a wrapper, not new destructuring.** A new `Pattern::As { pattern,
  name }` AST node wraps an existing pattern. The inner pattern still matches and
  destructures exactly as before, so its own captures bind alongside the `as`
  name: `case [x, y] as pair:` binds `pair`, `x`, and `y`; `case Point(x=0) as
  origin:` binds `origin`. The capture reuses the ordinary match-binding
  machinery — it is lowered as a bare capture of the scrutinee value, after the
  inner pattern's own bindings.
- **Type and scope.** `name` is typed as the scrutinee for that arm (not
  `Unknown`), so `n` in `case 1 | 2 as n:` is usable in arithmetic and
  `origin.x` resolves on the captured struct. The capture is in scope in the arm
  body **and** in the arm's guard (`case [x, y] as pair if len(pair) == 2:`),
  because both are checked/lowered in the scope the pattern populates.
- **Refutability / exhaustiveness.** The `as` wrapper is transparent to coverage:
  it covers exactly what its inner pattern covers and stays an irrefutable
  catch-all iff the inner pattern is one (`_ as n`, `x as n`). It does not by
  itself make a `match` exhaustive.
- **Diagnostics.** `name` must be a single plain identifier. `as _` (not a
  binding — drop the `as` to discard), a dotted target (`as a.b`), and any
  non-identifier token after `as` are rejected at parse time with the dedicated
  **ZAP2021** ("malformed `as` pattern capture").

No divergence from CPython's `as_pattern` surface, so PYTHON_DIFFERENCES.md is
unchanged. Verified by the `match_as_pattern` end-to-end golden (sequence +
struct + or-pattern captures, a guard reading the capture) under the
full-codegen CI jobs, plus parser unit tests (`as_pattern_capture_parses`,
`nested_as_pattern_parses`, `as_pattern_rejects_bad_capture_name`), sema unit
tests (`as_pattern_binds_capture_and_inner_names`,
`as_capture_is_scrutinee_typed_and_visible_in_guard`), and a driver
`error_codes` test (ZAP2021) on host. See docs/GRAMMAR.ebnf and SPEC.md.

## D-0112 — Module-level persistent state: `const` (Phase 1, I#658) + mutable globals (Phase 2, I#662) (epic #661)

Until now Zap had **no module-level persistent state**: a top-level executable
statement or binding at module scope was rejected (ZAP3014 in an imported
module, ZAP3016 in the entry module) because a compiled program runs from `def
main()` and a bare statement never lowered to code (D-0081/D-0021, #459). Epic
**#661** adds module-level persistent state behind a small, Python/Go-flavoured
model. This decision records the **full locked design** of #661; **Phase 1
(I#658) — module-level `const` only — is implemented now**, and Phases 2–3 are
deferred (tracked under #661).

### The full locked design (#661)

1. **Mechanism & scope.** Module-level state is introduced by ordinary
   *declarations with an initializer* at module top level, Python-style and
   positional: `const T NAME = expr` (immutable; Phase 1) and later
   `T NAME = expr` (mutable; Phase 2). There is **no new storage keyword**, **no
   struct-level statics**, and **no `init()` function**. Loose executable
   statements at module scope stay rejected (the ZAP3014/ZAP3016 intent is
   kept for anything that is not a declaration-with-initializer).
2. **Initialization.** Module state is initialized **eagerly, once, before
   `main`**, in **import-topological order** (reusing the acyclic module graph,
   D-0081) with **source order within a module**. A cross-module initialization
   cycle that would force use-before-init is a compile error — and is already
   impossible, since import cycles are themselves rejected (ZAP3011), so a
   `const` in module A reading a `const` in module B requires A→B with no B→A.
3. **Concurrency model (Phase 2+).** A light Go/Python model: mutable globals are
   permitted, **unsynchronized, and never implicitly locked** (no hidden
   blocking). `const` is the safe default; `Atomic[T]`/`Mutex`/concurrent
   collections are the recommended tools for shared mutable state.
4. **Safety is a diagnostic, never a dialect (Phase 2).** Sharing safety is a
   **static lint** (warnings, reusing the #659 warning pipeline), **not** a
   legality-changing flag — there is no `--concurrency-safe` mode that changes
   what compiles. Strictness is a project *warnings-as-errors* policy.
   **Amended by D-0140:** this holds for every safety diagnostic except the one
   unconditionally-shared surface — a mutable non-`@shareable` **module global**
   is a hard error (`ZAP3019`, with an `@unshared` escape). That is a fixed
   legality rule, not a flag/dialect, so the "no mode forks the language" half of
   this point is preserved; see D-0140 Decision 4.
5. **`@shareable` marker (Phase 2).** A nominal annotation a type author applies
   to assert a type is safe to share across coroutines. The sharing lint
   suppresses when a mutable global's type carries it; the built-in `Atomic`/
   `Mutex`/concurrent types carry it too, under **one uniform rule** (no
   hardcoded allowlist). It is a trusted assertion with the runtime `-race`
   detector as the backstop, is queryable via reflection, and has a per-site
   `# noqa`-style suppression for one-offs.
6. **Runtime `-race` detector (Phase 2).** The dynamic backstop for the light
   model. Settled in **D-0114 (#665)**: a **Zap-native happens-before /
   vector-clock** detector (not LLVM/Clang ThreadSanitizer), a test-time
   diagnostic behind `zap run/test --race`, off by default and never
   legality-changing. Sliced — see D-0114 for what v1 lands and what is
   deferred.
7. **GC.** Module-global slots are **permanent GC roots**. Under the
   conservative Boehm collector (today) the static data/BSS segment is scanned,
   so a `const` holding a heap pointer is a root with no registration. Under the
   precise Immix collector (D-0009) each pointer slot is emitted into the
   static root table so the collector marks and relocates through it; Phase 1
   already registers every pointer-typed slot via `zap_gc_add_root` so **both
   collectors are correct** with one code path. **#663** completes the precise
   side — the static root table and the write barrier below.
8. **`@cache` (#666, supersedes the deferred D-0109 reclassification of #472).**
   Out of scope here; it is unblocked by this state mechanism and tracked
   separately.

### Phase 1 (I#658) — what ships now

A **module-level `const` declaration** is admitted at module top level:

```python
const int64 LIMIT = 100
const list[int64] XS = [1, 2, 3]
const dict[str, int64] TABLE = {"a": 1}
const auto PI = 3.14            # `auto` infers from the initializer
```

- **Scalars and reference/heap types** are both allowed (a reference `const`
  such as a `list`/`dict` is a GC root).
- It is **evaluated once at program start**, before `main`, in
  import-topological + source order. A later `const`'s initializer may read an
  earlier `const` (or call a function); a forward reference to a not-yet-declared
  `const` is an unknown-name error, matching the use-before-init rule.
- It is **immutable**: reassignment (`=`, `+=`, chained, tuple-target) is a
  compile error (ZAP3017). This closes a latent gap — `const` immutability is
  now enforced for **local** `const`s too (D-0003), which was previously
  unchecked.
- It is a **module member**: visible to the module's own code, mangled with the
  module prefix, and reachable across modules as `alias.NAME` unless `_`-private
  (D-0028/D-0081).
- A **module-level mutable** declaration (`T NAME = expr`, or any
  tuple-destructuring declaration, at module scope) is the Phase 2 surface and
  is rejected now with **ZAP3018** (pointing the author at #658 Phase 2), rather
  than the blanket executable-statement ZAP3016.

### Lowering (Phase 1)

The module linker (D-0081) emits merged items in import-topological order, so a
module `const` appears in init order. AST→ZIR lowering gives each module `const`
a **global slot** (`ir_core::Module::globals`) and synthesizes
`@__zap_init_globals`, a void function that evaluates each initializer in order
and stores it into its slot (reusing the ordinary `let` lowering: declared-type
coercion or `auto` inference, value-struct copy); a pointer-typed slot is
registered with `zap_gc_add_root`. A reference to a `const` lowers to a
`GlobalAddr` + `Load`, exactly as a stack local lowers to its `alloca` + load.
`main` calls `@__zap_init_globals` once at its top, under the top-level landing
pad, so an initializer that raises unwinds like any other code. Codegen emits
one zero/null-initialized internal LLVM global per slot; under Boehm
`zap_gc_add_root` is a real exported no-op (the symbol must link), under Immix it
records the slot.

### Diagnostics

- **ZAP3017** (`assignment to a constant binding`) — reassigning a `const`
  (module-level or local), plain/augmented/chained/tuple-target.
- **ZAP3018** (`module-level tuple-destructuring declaration not supported`) — a
  module-level tuple-destructuring declaration (`T a, b = expr`). Single-name
  module-level bindings — `const` (#658) and mutable (#662) — are admitted;
  tuple destructuring at module scope is not (declare each on its own line).
  (In #658 this code originally covered the not-yet-supported mutable form; #662
  narrows it to the one declaration-with-initializer form still rejected.)

### Verification

Parser unit tests already cover the module-level `const` parse (it was always
parseable). Sema unit tests cover module `const` visibility across functions
(including a function declared *before* the `const`), scalar and reference
types, `auto` inference, an initializer reading an earlier `const`, the
type-mismatch rejection (ZAP4001), and reassignment rejection (ZAP3017) for both
module and local `const`s (plain and augmented and chained), plus that mutable
bindings stay freely reassignable and a `const` may shadow a mutable binding.
Module-linker tests cover a module `const` linking in the entry and in an
imported module, cross-module access with prefix mangling and dependency-first
order, and the ZAP3018 mutable-global rejection. IR tests assert the global
slot, the `@__zap_init_globals` store, the GC-root call for reference types,
source-order init, and that a program with no `const` emits no init function.
End-to-end goldens (`module_const`, `module_const_eval_once`,
`module_const_reassign`, and the `module_const_across_modules` project) run
under the full-codegen CI jobs.

### Phase 2 (I#662) — module-level mutable globals (what ships now)

A **module-level mutable binding** is admitted at module top level, alongside the
`const` form:

```python
int64 counter = 0
list[int64] log = []
auto total = 0              # `auto` infers the type; mutable
```

- It is the **same machinery** as the `const` form (#658), minus immutability:
  the module linker admits any *single-name* module binding (const or mutable)
  and keeps rejecting loose executable statements; sema declares it up front in
  the module scope (mutable, so reassignable) and type-checks its initializer in
  source order; lowering gives it a module global slot in `@__zap_init_globals`
  (eager, import-topological + source order), roots a pointer-typed slot, and
  reads it via `GlobalAddr` + `Load`. The **one addition** is the write path: a
  reassignment or augmented/chained/tuple-leaf assignment to a name that resolves
  to a module global lowers to `GlobalAddr` + `Store` through the slot (a new
  `name_lvalue` helper resolves a name to a local alloca else the global slot;
  sema has already rejected storing to a `const`, ZAP3017).
- **No `global` keyword** (D-0021/D-0090): a bare assignment to a name that
  resolves to a module binding reassigns it in place (static lexical scoping). A
  function-local that shadows a module binding is introduced by *declaring* it
  (`auto x = ...`). Mutating container contents (`xs.append(...)`, `d[k] = v`)
  goes through the ordinary read path (the global's pointer) and needs no write
  path at all.
- **GC.** A reference-typed mutable global is a permanent GC root exactly as a
  `const` one is: `@__zap_init_globals` registers the slot's **address** with
  `zap_gc_add_root`. Because the collector re-scans each registered slot address
  on every (stop-the-world) collection — and relocates through it under precise
  Immix — reassigning the slot or growing the container it holds is correct under
  **both** collectors today with no write barrier. The precise-Immix write
  barriers that a future generational/concurrent collector would need are tracked
  under **#663** and are explicitly out of scope here.
- **Scope.** Only single-name bindings; a module-level tuple-destructuring
  declaration stays rejected (ZAP3018). The concurrency-sharing lint and the
  `@shareable` marker — locked-design points 4–5 above — **now ship in D-0113
  (#664)**; the runtime `-race` detector (point 6) remains a later #661 phase.

**Verification (Phase 2).** Sema unit tests cover a mutable global's
reassignability across functions (plain/chained/augmented), reference-type
content mutation and whole reassignment, `auto` inference, the type-mismatch
rejection on declaration *and* on reassignment (ZAP4001), an initializer reading
an earlier module binding, and local-declaration shadowing. Module-linker tests
cover a mutable global linking (entry and imported), cross-module access with
prefix mangling and dependency-first order, mutable bindings placed between
`def`s, and the ZAP3018 tuple-destructuring rejection (with the executable-
statement ZAP3016 still firing for a bare statement). IR tests assert the global
slot, that reassignment and `+=` store *through* the slot (`GlobalAddr` +
`Store`, read-modify-write), the GC-root call for a reference-typed mutable
global, and const/mutable coexistence in one slot table. End-to-end goldens
(`module_mutable_global` — read/reassign/mutate/persist a scalar + list;
`module_mutable_mutation` — dict contents + whole reassignment;
`module_mutable_init_order`; `module_mutable_gc_root` — a growing global survives
heavy garbage, asserting length+sum, never heap bytes; `module_tuple_decl_rejected`;
and the `module_mutable_across_modules` project) run under the full-codegen CI
jobs (both collectors).

### Module-global receiver-type resolution in monomorphization (I#671)

A method call whose *specialization* is chosen by the receiver's concrete type
— the built-in `dict.get` rewrite (`get(k) -> Optional[V]` #281, `get(k, d) -> V`
#570) and generic-method dispatch (I#161) — only fires when the monomorphizer
knows the receiver's type. Mono learns a local's or parameter's type from the
function's type environment, but a **module-level global** (Phase 1/2 above) was
never seeded into that environment, so a global receiver read back as opaque and
the rewrite was silently skipped: the bare `get` then reached lowering and was
rejected with the generic `ZAP6001` umbrella (`dict.get() takes no arguments`).
The identical call on a *local* dict worked, so the gap was invisible until a
module-global dict used `.get` (surfaced by #662's `module_mutable_mutation`
golden, which was routed around the gap at the time).

The fix is general, not a `dict.get` special case: mono records every
explicitly-typed module-global binding (`crates/mono` `Mono::globals`) with its
declared, alias-expanded type, and seeds those bindings into **each function
body's type environment as an outermost scope** — below the function's own
scope, so a local or parameter of the same name still shadows the global
(static lexical scoping, D-0112). A bare `Expr::Name` that resolves to a module
global therefore infers its declared type, and **every** receiver-type-driven
specialization fires on a global exactly as it does on a local (identical
rewritten symbols, hence identical runtime behavior). An `auto` module global
(type inferred by sema, not re-derived by mono) is left out and keeps the prior
opaque-receiver behavior; this is a narrower residual, not a correctness change.
Two *unrelated* module-global gaps surfaced while probing siblings and are
**not** this root cause (a global of a user generic type is not instantiated, and
a non-generic user-struct global mishandles its global-slot cell under method
dispatch); they are filed separately and are untouched here.

**Verification (#671).** Mono unit tests pin the rewrite at the mono boundary for
both `get` forms on a module global, under `const` and mutable, confirm the local
path is undisturbed, confirm a global and the equivalent local pick the *same*
specialized symbol, and confirm a shadowing local's type wins over the global's.
End-to-end goldens `module_const_dict_get` and `module_mutable_dict_get` (the
latter is the issue's verbatim repro, `t[k] = t.get(k, 0) + 1`, plus a
read/write tally and an `Optional` read) exercise both value and key kinds across
functions under the full-codegen CI jobs.

### Precise-Immix static roots + write barrier (I#663)

Point 7 above requires module-global pointer slots to be correct under the
precise Immix collector (D-0009), not only conservative Boehm. #663 settles the
precise-side rule in two parts:

- **Static root table (no new code — a property we now rely on and test).** Every
  pointer-typed module-global slot is registered with `zap_gc_add_root` by
  `@__zap_init_globals` (Phase 1/2 already do this). Under Immix that call appends
  the slot's **address** to the runtime's static root table (`zap_groots`); the
  collector walks the table at each GC and processes every entry **move-aware**
  (`zap_process_slot`): it marks the referent and, if the referent was evacuated,
  rewrites the slot in place. So a structure held only via a module global is
  never collected and is **never left with a stale pointer after evacuation** —
  the slot is updated to the relocated address. Scalar/non-pointer globals get no
  entry (nothing to trace). Boehm needs no table: it scans the data/BSS segment
  conservatively, so `zap_gc_add_root` is an exported no-op there.
- **Write barrier (the hook #663 adds).** Reassigning a **mutable** module-global
  *pointer* (`NAME = expr`, plus augmented / chained / tuple-leaf) overwrites a
  permanent-root slot, installing a new old→new edge out of an immortal root.
  Each such store is followed by a `zap_gc_write_barrier(&slot)` call. An
  immutable reference `const` needs the root-table entry but **no** barrier — it
  is stored once at init and never reassigned (ZAP3017). The one-time initializer
  store in `@__zap_init_globals` is likewise **unbarriered**: it runs before
  `main`, so there is no prior value and nothing to remember (startup
  consistency). A local pointer reassignment gets no barrier either (it is a
  shadow-stack root, re-scanned precisely each GC, not a permanent root).

  The barrier is a **post-write card-mark** shape (it takes the slot address, so
  a collector can read the new referent). Today's Immix is stop-the-world
  mark/evacuate and re-scans every static root on every collection, so there is
  nothing to remember and the barrier is a **linkable runtime no-op** — real
  functions, not macros, because codegen emits a `call zap_gc_write_barrier` at
  each reassignment site (and it is an exported no-op under Boehm). It is the
  single named record point a future **generational or incremental** Immix mode
  fills in: such a mode does not re-scan every immortal root each minor cycle, so
  the old→new edge must be remembered there. Keeping the call site and symbol in
  place now makes that evolution a change to one runtime function, with no new
  codegen or ABI. (See `docs/design/c-ffi.md` §2.3 for the matching FFI rule.)

**Verification (#663).** IR tests assert that a mutable pointer-global
reassignment emits exactly one `zap_gc_write_barrier` on the slot **after** the
store, that an augmented reassignment of a pointer global fires it too, and that
a scalar global, a *local* pointer reassignment, an immutable reference `const`,
and the `@__zap_init_globals` init store all emit **none**. End-to-end goldens
run under **both** collectors with contents/identity assertions only (never heap
bytes): `module_global_reassign_across_gc` reassigns a `list[str]` global across
forced collections under garbage pressure and reads the relocated elements back;
`module_const_global_evac_survives` keeps a nested `const list[list[str]]` intact
across eight collections. An Immix-only reclamation test
(`immix_module_global_reassignment_roots_only_current_value`, under a heap cap)
proves reassignment drops the prior value so it is reclaimed — the root tracks
only the live slot contents, with no stale rooting.

## D-0113 — Concurrency-safety surface: `@shareable` marker + static sharing lint (I#664, epic #661)

This **implements locked-design points 4–5 of D-0112 (#661)**: the advisory
concurrency-safety surface for the light model, shipped as a diagnostic — never
a dialect. Module-level mutable globals (D-0112 Phase 2, #662) are legal and
unsynchronized; this adds a way to *mark* a type safe to share and a way to
*warn* about careless shared mutable state, without ever changing what the
language accepts.

### `@shareable` marker

A nominal, metadata-only annotation (D-0036) a type author applies to a
`struct`:

```python
@shareable
struct Registry:
    Mutex guard
    dict[str, int64] entries
```

- It **asserts** — as a *trusted, unverified* claim — that the type is safe
  under concurrent shared access. The compiler does **not** attempt to prove it;
  there is no analysis of the struct's internals. The author owns the claim, and
  the runtime `-race` detector (#661 point 6, a follow-up) is the backstop.
- It takes **no arguments** and applies to a **`struct`** only: `@shareable` on a
  function/field/enum is ZAP5047, and `@shareable(...)` with arguments is
  ZAP5041.
- It is **reflectable**: `reflect_has(T, "shareable")` is true for a marked
  struct (recorded in the runtime reflection registry like any annotation) and
  for the built-in shareable types below.

### Built-in shareable types — one uniform rule, no allowlist in the lint

The concurrency primitives and concurrent collections carry the marker
**implicitly**: `Atomic` (prelude `Atomic[T]`, D-0066), `Mutex`/`WaitGroup`/
`Once` (`sync.*`, D-0063), and `Counter`/`Queue` (`concurrent.*`, D-0078). The
single shared list lives at `zapc_syntax::BUILTIN_SHAREABLE_TYPES`. The lint
does **not** special-case these types: it seeds its *one* shareability predicate
(`name_is_shareable`) with that list, so a user `@shareable` struct and a
built-in primitive are decided by the same membership test. Shareability is
decided on a type's **nominal base name**, so the generic spelling (`Atomic[int64]`,
`Queue[str]`) is covered by its base. For reflection these built-ins have no
registry entry, so `reflect_has("Atomic", "shareable")` (string-literal
arguments) is **folded to a compile-time `true`** in lowering — which also keeps
the `main` prologue of reflection-free programs byte-identical (golden-stable).

### Sharing lint — ZAP5125 (a warning)

A static analysis in sema emits **ZAP5125** (`shared mutable global is not
@shareable`, the ZAP5xxx semantic band) at each **read or write** of a module
global when, and only when:

- the global is **mutable** (a `const` global can never race → **never warns**),
  **and**
- its type is **not `@shareable`** (a mutable global of a `@shareable` type, or
  of a built-in `Atomic`/`Mutex`/concurrent type, is asserted safe → silent).

The warning fires only for accesses **inside a function/method body**: the
single-threaded, ordered module-init pre-pass is exempt (an initializer reading
an earlier global is not a concurrent access). A name that resolves to a
*shadowing local* is not a shared-state access and does not warn. An augmented
assignment (`g += 1`) is one read-modify-write access → one warning. It reuses
the existing `warning[ZAPnnnn]` pipeline (#659); it is **non-fatal** and does
not change what compiles.

### Suppression — a per-site `# noqa` pragma

A trailing line comment suppresses the lint at one site, matching the Python
convention the issue references:

- `# noqa` — suppress every warning on that line.
- `# noqa: ZAP5125[, ZAP5126, …]` — suppress only the listed codes.

Suppression is **line-based** (keyed on the warning's start line) and
**warning-only** — errors are never suppressible. It is a single pure,
source-driven filter (`zapc_sema::apply_suppressions`) shared by the in-process
test path and the `zap` driver, so a sema test observes exactly what a build
produces. (A new, minimal mechanism: Zap had no prior suppression surface.)

### Policy — `--warnings-as-errors` (`-Werror`), off by default

A general build knob on `run`/`build`/`ir`: when set, any warning that survives
suppression is promoted to a **fatal** error (non-zero exit), letting a team make
the sharing lint — and every other warning — fatal in their own CI. It is **off
by default** and **never changes what the language considers legal**: the same
program compiles with or without it; only the build's exit policy differs.

### Diagnostics

- **ZAP5125** (`shared mutable global is not @shareable`) — a non-fatal warning
  at a read/write of a mutable, non-`@shareable` module global.
- **ZAP5047 / ZAP5041** — reused for a misapplied `@shareable` (wrong target /
  arguments).

### Verification

Sema unit tests cover every fires/silent case: a bare mutable global's read,
write and augmented-assign; reference-typed and `auto`-typed globals; a `const`
global (silent); a `@shareable` user struct vs the same struct unmarked; every
built-in shareable type; a shadowing local and plain locals (silent); the
init-pre-pass exemption; the marker's wrong-target/argument rejections; and the
`# noqa` suppression (bare, code-specific, unrelated-code, and per-line
isolation), plus a standalone test of the `apply_suppressions` filter. IR tests
assert a `@shareable` struct reaches the reflection registry and that
`reflect_has("<builtin>", "shareable")` folds to a constant with no runtime call.
Driver integration tests (host-safe, via `zap ir`) assert the lint warns but the
build succeeds by default, that `--warnings-as-errors`/`-Werror` makes it fatal,
that a `const` global and a `# noqa`-suppressed site stay non-fatal even under
`-Werror`. An end-to-end golden (`shareable_reflect`) checks runtime
`reflect_has` for a marked struct, an unmarked struct and the built-ins.

## D-0114 — Runtime data-race detector (`--race`): native happens-before, sliced (I#665, epic #661)

This settles **locked-design point 6 of D-0112 (#661)** — the runtime `-race`
detector, the *dynamic* backstop for the light concurrency model. The light
model (D-0112) deliberately does **not** synchronize shared mutable module
globals; D-0113 (#664) added the *static* sharing lint (ZAP5125) that flags the
obvious unsynchronized accesses at compile time. `--race` is the *dynamic*
complement: at test time it observes the actual interleavings a run exhibits and
reports a true data race — two accesses to the same shared location, at least
one a write, with no happens-before edge between them — with a source location.
It is in the spirit of Go's `-race` and Clang/LLVM ThreadSanitizer (TSan).

Like the lint, `--race` is a **diagnostic, never a dialect** (D-0112 point 4):
off by default, enabled per-invocation on `zap run/test/build/ir --race` (alias
`-race`), and it **never changes what the language accepts** — only whether
accesses are instrumented and checked at run time.

### Decision 1 — a Zap-native happens-before detector, NOT LLVM/Clang TSan

The open question in #665 was whether to build on `-fsanitize=thread` (TSan) or a
Zap-native vector-clock detector. **We build native.** TSan is rejected for this
runtime, for reasons that are structural rather than incidental:

- **TSan assumes pthreads; Zap concurrency is user-space coroutines.** The
  scheduler (D-0, #47) is an M:P:G work-stealing runtime whose context switches
  are `swapcontext` on GC-allocated green stacks (`switch_to_g` in `zaprt.c`).
  To TSan, two coroutines time-sliced onto **one** OS thread are one thread, so
  a race between them is invisible unless **every** switch is annotated with
  `__tsan_switch_to_fiber` / `__tsan_create_fiber` / `__tsan_destroy_fiber`.
  That is a deep, fragile coupling to TSan's fiber ABI at the hottest point of
  the scheduler, and it has to be exactly right or the detector silently misses
  races (worse than no detector).
- **TSan assumes libc `malloc`; Zap objects live on the GC heap.** TSan tracks
  shadow memory for `malloc`'d regions and intercepts the allocator. Zap values
  are `GC_malloc`'d (conservative Boehm) or Immix-allocated (precise, D-0009),
  not visible to TSan's interceptors, and TSan vs. a moving/scanning collector
  (bdwgc's own stop-the-world, Immix evacuation) is a known-bad interaction —
  two runtimes each wanting to stop threads and walk stacks.
- **Whole-program rebuild + overhead profile.** TSan requires compiling the
  program *and* the entire C runtime with `-fsanitize=thread`, a fixed shadow VM
  mapping, large binaries, and a 5–15× slowdown — and after all that it would
  still be blind to coroutine switches without the fiber annotations above.
- **Go's own precedent points native.** Go did not simply pass `-race` to the C
  compiler; it ported TSan's race *algorithm* into the Go runtime and has the
  compiler emit explicit `raceread`/`racewrite`/`raceacquire`/`racerelease`
  hooks tied to Go's scheduler and sync primitives. Zap is in exactly that
  position, and already has the two things that make it tractable: the scheduler
  funnels **every** context switch through `switch_to_g`, and (post #662/#663)
  **every** shared-global access funnels through a single pair of lowering
  helpers (`name_lvalue` read / `store_name` write).

The native detector is a **vector-clock happens-before** engine (Lamport/
Fidge–Mattern, the Go/TSan model): one logical clock per goroutine `G`; a
per-synchronization-object clock; **release** on a "send"-side sync op and
**acquire** on the matching "receive"-side op propagate clocks; each instrumented
memory location keeps shadow state (last writer `G` + its clock, last readers);
an access races iff it is not ordered after every conflicting prior access.

### Decision 2 — instrumentation scope

Instrument exactly what the light model calls "shared", widening later:

- **v-first: module globals.** The only shared mutable state the model admits
  today (D-0112). Scope is **exactly the ZAP5125 set** — a mutable, non-const,
  non-`@shareable` module global (scalar *or* reference). A `const` global never
  races; a `@shareable`-typed global (user `@shareable` struct or a built-in
  `Atomic`/`Mutex`/`WaitGroup`/`Once`/… from `BUILTIN_SHAREABLE_TYPES`) is an
  asserted-safe cell and is **not** instrumented — so an `Atomic`-guarded
  counter is clean *by construction* (its accesses are atomic ops on a
  shareable-typed cell), exactly mirroring the lint.
- **later: shared heap objects** reachable across coroutines (object headers get
  shadow state; the instrumented access points move from the global helpers to
  field/element load/store). Out of scope until the global case is proven.

**Happens-before edges** come from the sync primitives, which all already funnel
through runtime C: coroutine **spawn** (parent→child), **channel** send/recv
(D-0, #47), **`Mutex`** lock/unlock and **`WaitGroup`**/`Once` (#103), and
**`Atomic`** ops (#176, each a release+acquire on its own cell). The engine
serializes its own shadow-state updates under a single detector lock: a
test-time diagnostic optimizes for **obvious correctness over speed**, which
also sidesteps the hardest native-detector bug (racing on the detector's own
metadata under real `MAXPROCS>1` parallelism).

### Decision 3 — overhead budget

`--race` is a **test-time** tool, never a production build mode. Budget: a
single-digit-to-~10× slowdown on an instrumented run is acceptable (Go-class),
because it runs under `zap test`/`zap run`, not in shipped binaries. A default
(no-`--race`) build is **byte-identical** to today — no instrumentation is
emitted and the `main` prologue is unchanged (golden-safe), the same discipline
#664 used for the reflection fold.

### Scope — this is sliced; #665 is recommended for promotion to its own epic

Per #665 ("a larger, likely multi-slice effort — it may be promoted to its own
epic once scoped") and the workspace rule that a multi-issue feature gets an
Epic with trackable sub-issues, the full detector does **not** land as one
reviewable PR: the vector-clock engine + happens-before hooks across the
~17k-line scheduler-coupled runtime, validatable only in CI, is precisely the
case that should be reviewed in focused pieces. The slicing is **recommended to
the maintainer** (not unilaterally created).

**v1 (this PR, I#665) — the design + the flag + the harness.** Lands:
- this decision (D-0114);
- the `--race` / `-race` flag plumbed end-to-end on `run`/`build`/`ir`/`test`
  (off by default; help text; parse tests). Until the engine lands the flag is
  **accepted but inert**, surfaced with an explicit one-line notice rather than
  silently ignored, so default builds and all existing goldens are unaffected;
- the racy-vs-clean fixture pair as the walled-garden spec for the detector
  (`tests/race/`), with the expected report documented for the engine slice.

**Deferred (recommended sub-issues under #665-as-epic):**
1. **Access instrumentation. ✅ Landed — I#677 (slice 1).** Behind `--race`,
   emit `__zap_race_read` / `__zap_race_write(slot, name_id, line, col)` calls at
   the ZAP5125 access sites in lowering (the `expr` global read / `store_name`
   write), to no-op runtime stubs; ZIR unit tests assert emitted/not-emitted ==
   lint scope (host-testable). See the slice-1 note below.
2. **Happens-before engine. ✅ Landed — I#678 (slice 2).** The per-`G` vector
   clock (`G.race_gid` + a gid-indexed clock table), per-sync clocks, and the
   single-lock shadow-state check + report formatting + non-zero exit, in
   `zaprace.inc.c`; HB hooks at spawn and `Mutex` lock/unlock (enough for the
   #665 "Done when"); racy fixtures → reported with location, mutex/atomic-guarded
   → clean. CI-gated golden under both collectors. See the slice-2 note below.
3. **Breadth. ✅ Landed (edges + hardening) — I#679 (slice 3).** Channel
   (rendezvous + buffered), `WaitGroup` (`done`→`wait`) and `Once`
   (`once_end`→every waiter) HB edges, all wired in the runtime; `MAXPROCS>1`
   validation of the single-lock engine across the whole fixture set; a
   deterministic report enrichment (each racing access also names its coroutine
   function). **Shared heap-object instrumentation is split out** into its own
   slice-4 issue (#684; shadow state on heap objects + field/element lowering is a
   materially larger, GC-coupled change — "the big one" this issue flagged); see
   the slice-3 note below. Full multi-frame green-stack traces depend on the
   I#475 green-stack unwinder and are deferred with it.
4. **Shared heap objects. ✅ Landed — I#684 (slice 4).** Extends instrumentation
   from the ZAP5125 module-global set to **shared heap objects**: user-source
   struct-field and list-element load/store now emit the access hooks under
   `--race`. Shadow state is keyed on the **stable object-header identity +
   sub-index** (not the raw, relocatable field/element address), making it
   survive precise-Immix evacuation (#120) by construction, with a
   `zap_race_on_move` evacuator hook as the general relocation path; the slice-3
   happens-before engine and single lock are unchanged. A shared-heap race
   (list element or struct field) is now reported with a location and exits
   non-zero; a `Mutex`/`concurrent`-collection-guarded one stays clean. See the
   slice-4 note below.

### Done-when (v1, satisfied by this PR)

The `--race` surface exists and is plumbed on every relevant subcommand, is off
by default, never changes legality, and the design (native, scope, budget,
slicing) is recorded; the racy/clean fixtures are checked in as the detector's
walled garden. The *detection* behaviour (racy → reported with location;
`Mutex`/`Atomic`-guarded → clean) is specified here and realized by deferred
slices 1–2.

### Verification (v1)

Host-only (Docker/LLVM down locally; CI is the runtime gate): driver CLI parse
tests cover `--race`/`-race` on run/build/ir/test, composition with other flags,
off-by-default, and the `test --doc --race` rejection; `cargo build`/`test`,
`cargo fmt --all`, and clippy are clean. No grammar/SPEC-legality change (CLI +
runtime only). No core defects were uncovered.

### Slice 1 landed — I#677 (access instrumentation)

Behind `--race`, AST→ZIR lowering now emits a race access hook at exactly the
ZAP5125 set, calling runtime functions that are **no-op stubs** for now (the
happens-before engine is slice 2, #678). The flag, inert in v1, is now wired
through lowering; the accepted-but-inert notice is removed.

- **Emission predicate = lint scope.** A `__zap_race_read` is emitted at the
  `expr` global-read site, and a `__zap_race_write` inside `store_name` (the four
  name-target store sites: `=`, `+=`, chained, tuple-leaf), **iff** the name is a
  **mutable, non-`@shareable` module global** (scalar *or* reference), is **not**
  shadowed by a local, and the access is **not** in the single-threaded
  module-init pre-pass (`@__zap_init_globals`). This mirrors sema's ZAP5125
  predicate exactly (`share_lint_globals` ∧ `resolves_to_module_global` ∧
  `scopes.len() > 1`), recorded per-global at slot registration as a `racy` bit
  (`!const ∧ !shareable`). Crucially the gate is **broader than #663's write
  barrier**: it fires for a scalar global too (the canonical `int64` counter
  race), not only the pointer case `ty.is_ptr()` gates.
- **ABI.** `__zap_race_{read,write}(void *slot, i64 name_id, i64 line, i64 col)`:
  `slot` is the global's data-segment slot (the conflict location), `name_id` the
  global's slot index (a stable id), and `line`/`col` the access span's byte
  range for the engine to resolve to a source location. Emitted via the same
  `Inst::Call` mechanism #663 uses for `zap_gc_write_barrier`; codegen declares
  the externs next to it, **only** when the ZIR actually contains such a call.
- **Runtime.** A new `zaprace.inc.c` (`#include`d unconditionally by `zaprt.c`)
  defines both hooks as exported no-op stubs, collector-independent; slice 2
  fills in the vector-clock engine there.
- **Golden-safe invariant preserved.** With `--race` **off** lowering emits zero
  hooks and codegen declares no externs, so the ZIR and the `main` prologue are
  byte-identical to today (asserted by a unit test that compares the race-off ZIR
  to the default `lower_module` output). A `--race` build differs only by the
  added no-op calls.
- **Tests.** Exhaustive host-safe ir unit tests (`crates/ir/src/lib.rs`) over
  scalar/ref global, `const`, user `@shareable` struct, shadowing local,
  init-prepass, and read vs each write form (plain/aug/chained/tuple); a
  CI-gated golden (`crates/driver/tests/golden.rs`) that a `--race` build of each
  `tests/race/*.zap` links and runs identically to a non-`--race` run (the stubs
  are inert). Built-in-`@shareable` exclusion shares the `name_is_shareable` path
  and is covered end-to-end by the `clean_atomic.zap` golden.

### Slice 2 landed — I#678 (happens-before engine + reporting)

The slice-1 no-op stubs are replaced by a real **Zap-native happens-before /
vector-clock** engine in `zaprace.inc.c`, so the #665 v1 "Done when" holds: a
racy program is **reported with a source location** and exits non-zero, while a
`Mutex`/`Atomic`-guarded version is clean.

- **Engine.** Each coroutine `G` carries a vector clock, indexed by a dense
  goroutine id (`G.race_gid`, assigned at spawn and grown as coroutines are
  created). Each synchronization object (a `Mutex`) carries a clock for
  release/acquire. Each instrumented slot keeps shadow state — a per-coroutine
  **write** clock and **read** clock, plus the most recent writer/reader's source
  span for the report. An access **races** iff it is not ordered-after every
  conflicting prior access (write–write or read–write) under happens-before
  (the DJIT+ full-vector-clock check).
- **Happens-before edges (minimal v1 set).** **spawn** — the parent's clock is
  copied into the child at creation (`zap_race_on_spawn`, from
  `zap_spawn`/`zap_spawn_detached`); **`Mutex`** — `unlock` = release (publish
  the holder's clock into the lock), `lock` = acquire (join the lock's clock into
  the locker), hooked in `zap_mutex_lock`/`zap_mutex_unlock`; **`Atomic`** —
  clean by exemption (a `@shareable` cell is not instrumented at all). Channel /
  `WaitGroup` / `Once` edges, and tracking the **main/native thread's** own
  accesses, are slice 3 (#679) — which is why the `WaitGroup`-joined `main` read
  in the `clean_*` fixtures stays clean without a join edge: v1 tracks races
  **between spawned coroutines**, and an access from an untracked context (no
  `G`) is skipped.
- **Single detector lock.** All engine state (every vector clock, slot shadow
  state, the gid/name tables) is serialized under one `race_mu`, taken via the
  preemption-guarded `zap_np_lock` so a signal-preempted holder cannot deadlock a
  switched-in sibling on the same M. Obvious correctness over speed; safe under
  `MAXPROCS>1`. The release/acquire **order** comes from the real `Mutex` and the
  scheduler's direct handoff, not from `race_mu`.
- **Reporting.** On the first racing access the engine prints a diagnostic
  naming the global (resolved from `name_id` via `__zap_race_register_global`,
  emitted per-global in `main` under `--race`) and both accesses' source byte
  spans (the slice-1 `line`/`col` ABI — byte offsets, not true line/column),
  then `_exit(66)` (Go's race-exit code). No heap address, pointer, or timing
  value is printed, so the report is a stable golden. The verdict is
  **schedule-independent** (it reflects the absence of an ordering edge, not a
  particular interleaving). This is diagnostic output (STABILITY: not stabilized).
- **Codegen.** Two more generated-code entry points join slice 1's read/write
  hooks, emitted in `main` under `--race`: `__zap_race_enable()` (arm the engine
  before any spawn) and `__zap_race_register_global(idx, name)`. All carry the
  `__zap_race_` prefix, so the "race ZIR minus the race hooks == off ZIR"
  invariant and the byte-identical non-`--race` build are preserved; the spawn
  and `Mutex` edges are wired entirely in the runtime (no LLVM declaration).
- **Tests.** The host-safe ir unit tests gain bootstrap coverage (enable +
  per-global registration emitted in `main`, only under `--race`). The CI-gated
  golden (`race_detector_reports_races_and_clears_clean_programs`,
  `crates/driver/tests/golden.rs`, both collectors) now asserts the real
  verdicts: `racy_counter` / `racy_read_write` / `racy_write_write` report a race
  on `counter` (location-tolerant, no nondeterministic value) and exit non-zero;
  `clean_mutex` (100000), `clean_atomic` (100000), `clean_single` (50000) run
  clean and print their exact total.

### Slice 3 landed — I#679 (detector breadth: channel / WaitGroup / Once edges, hardening)

Widens the slice-2 engine from the minimal spawn + `Mutex` edge set to the rest
of the light model's synchronization, plus hardening. All new edges are wired
**entirely in the runtime** (the scheduler and `sync.*` primitives call the
engine directly), so codegen emits nothing new and a non-`--race` build stays
byte-identical; the hooks are inert until an access hook / register-global arms
the engine, exactly like the slice-2 spawn/`Mutex` edges.

- **Channels (scheduler, #47).** A send happens-before the matching receive.
  - *Rendezvous* (unbuffered, or the direct sender↔waiting-receiver hand-off a
    buffered channel also takes) transfers the sender coroutine's clock into the
    receiver's at the hand-off (`zap_race_chan_xfer`).
  - *Buffered* splits the edge across the physical ring-buffer slot: the producer
    stamps the slot with its clock (`zap_race_chan_buf_store`, an **overwrite** so
    a later reuse of the same slot fabricates no edge), the consumer joins it on
    drain (`zap_race_chan_buf_load`). This models send-of-value-k → receive-of-k.
    The weaker back-pressure edge (receive-k → send-of-k+capacity) is deliberately
    **not** modeled: omitting a real edge only makes the detector more eager to
    report, never hides a race — the safe direction for a test-time tool. (The
    async-signal `chan_offer_word` delivery path is **not** hooked: taking
    `race_mu` in a signal context is unsafe, and signal-delivered values are out
    of scope.)
- **`WaitGroup` (#103).** Every `done()` (the decrement) publishes the caller's
  clock into the group (`zap_race_wg_release`); every `wait()` that returns
  observes it (`zap_race_wg_acquire`, on both the fast path and the woken path).
  So all `done()`s happen-before a `wait()` returns. An incrementing `add(+n)`
  carries no edge.
- **`Once` (#103).** The winner's `once_end` publishes its clock
  (`zap_race_once_release`, before any loser is woken); every loser's
  `once_begin` that returns 0 — whether it parked until completion or arrived
  after — observes it (`zap_race_once_acquire`). So the initializer happens-before
  every `once_begin` return past it. The winning caller needs no edge (it ran the
  initializer itself).
- **Parked-coroutine reach.** The slice-2 lazy-gid logic is factored into
  `race_vc_of_g(G*)` so a hand-off edge can reach a *parked* counterpart (a
  channel peer blocked in `copark`, a `wait()`er) that is not the running
  coroutine. The **main/native thread stays untracked** (no `G`): this slice does
  not add main-thread tracking, so a genuine main-vs-coroutine race remains the
  documented v1 limitation, and the pre-slice-3 `clean_*` fixtures (whose `main`
  reads after a join) stay clean for the same reason. The new `clean_*` fixtures
  therefore put **both** the synchronizing write and read in spawned coroutines,
  so each new edge is genuinely exercised rather than masked by an untracked
  `main`.
- **Hardening — `MAXPROCS>1`.** The single global `race_mu` is validated under
  true OS-thread parallelism across the whole fixture set (a second golden runs
  every fixture with `ZAP_MAXPROCS=4`). The verdict is schedule-independent, so a
  parallel run must match the serial one exactly; the single lock is left as is
  (correct and simplest — only a perf trade-off, acceptable for a test-time
  tool).
- **Hardening — reports.** The report now also names each racing access's
  coroutine function (`G.name`, a deterministic address-free identifier) beside
  its id and byte span. Full per-access **multi-frame stack traces** need the
  green-stack unwinder tracked by I#475 and are deferred with it.
- **Shared heap objects — SPLIT OUT.** Extending instrumentation beyond module
  globals to heap objects (shadow state on object headers + instrumenting
  field/element load/store in lowering) is a materially larger, GC-coupled change
  — shadow keyed by heap address interacts with Immix evacuation (#120), and the
  lowering touches many sites. Per this issue's own guidance ("the big one … may
  itself be sub-sliced"), it is filed as its own **slice-4** issue of epic #665 (#684)
  (one-issue-one-PR), where the "a shared-heap race is reported with a location"
  done-when belongs. Nothing here works around its absence.
- **Tests.** New `tests/race/` fixtures: `clean_chan_rendezvous` (43),
  `clean_chan_buffered` (1098, cap-8 ring reused ~125×), `clean_waitgroup` (77,
  a coroutine joiner), `clean_once` (246, guarded init read by two coroutines),
  and `racy_chan` — a **soundness guard** that a channel present in a program does
  not fabricate an edge between two coroutines that race on a global (the race
  must still be reported). A second CI golden
  (`race_detector_correct_under_parallelism`) runs the whole suite under
  `ZAP_MAXPROCS=4`. A host-safe guard (`race_flag_is_honored_by_zapc_binary`)
  asserts `zapc ir --race` emits a `__zap_race_write` hook and a plain `zapc ir`
  emits none — a loud regression tripwire for the #678 dropped-flag silent no-op.

### Slice 4 landed — I#684 (shared heap-object instrumentation)

Widens *what* is instrumented from the ZAP5125 module-global set to **shared heap
objects**, without touching the slice-3 happens-before model. The hard part was
not the lowering but keeping shadow state correct across a **moving GC**: the
slice-2/3 engine keys shadow by a stable data-segment slot address, but a heap
location's address is **not** stable — precise-Immix evacuation (#120) relocates
objects, so an address-keyed shadow map would alias or lose state across a GC.

- **Shadow key = stable object identity, not raw address.** The `RaceSlot`
  conflict key becomes the pair **(`slot`, `sub`)**. For a heap access `slot` is
  the **object header** pointer and `sub` the field/element index; for a module
  global it stays the data-segment address with `sub = 0` (unchanged). Keying on
  the header's identity is relocation-safe **by construction**: the v1 evacuator
  moves only `zap_desc_atomic` **leaf buffers** (a container's backing buffer,
  string / numeric-array data) — never the precise, marked-in-place header
  object (user structs get a `ZAP_TD_PRECISE` descriptor; a `list`/`dict`/`set`
  header has a pointer child, so it too is marked in place). So a `list`'s
  backing buffer can be evacuated freely and `(list header, index)` is invariant
  across the move — side-stepping the alias/loss hazard with **no object-header
  surgery**.
- **Why not a per-object header shadow word.** The alternative the issue floats —
  a shadow word on the object header that the evacuator copies — was **rejected**:
  the 16-byte object header is fully occupied (`desc|mark` in word 0, payload
  `size` / forwarding-target in word 1), so adding a word is a core-GC **layout**
  change (header size, 16-byte payload alignment, the Boehm layout, the
  allocator, and line-marking). That is core-collector work beyond a tooling
  slice; per the AGENTS.md golden rule we do **not** hand-roll header surgery the
  GC is unaware of. Stable-identity keying needs none.
- **Relocation path (`zap_race_on_move`), collector-agnostic.** As the general
  mechanism (and the issue's requested "evacuator updates the side table on the
  copy path"), the precise-Immix evacuator (`zap_evac_copy`) calls
  `zap_race_on_move(old, new, size)` for **every** object it moves, before it
  installs forwarding; the engine re-keys any shadow entry whose base lies in the
  moved payload range by the move delta. Because the keyed bases are precise
  headers / data-segment globals that v1 never moves, no entry is ever in a moved
  range today, so it is a **no-op migration** in v1 — but it keeps the table
  correct should the movable set ever widen to header objects, and it means the
  detector *participates in every evacuation* while shadowed objects are live.
  Boehm never moves, so never calls it: one definition, both collectors.
- **Hook ABI (additive, off-path byte-identical).** New
  `__zap_race_read_field` / `__zap_race_write_field(void *base, i64 sub,
  ZapStr *name, i64 line, i64 col)`; `name` is a static string literal naming the
  location (`Point.x`, `list element`) for the report. The module-global
  `__zap_race_{read,write}` 4-arg hooks are unchanged, so the existing global
  goldens' report text ("module global `…`") is untouched; heap reports read
  "shared heap location `…`". Every new call still carries the `__zap_race_`
  prefix, so the "race ZIR minus the race hooks == off ZIR" byte-identity
  invariant holds and a non-`--race` build is unchanged.
- **Instrumentation scope decision — INSTRUMENT-ALL, list + struct.** Lowering
  emits the heap hooks at every **user-source** reference-struct field and
  list-element load/store under `--race` (a *value* struct is inline/stack —
  unshareable by reference — and is skipped; compiler-generated struct methods
  like `__eq__`/display are not user accesses and are not instrumented). We chose
  **instrument-all** over cross-coroutine escape analysis because `--race` is an
  off-by-default, test-time diagnostic with a Go-class slowdown budget: soundness
  over speed, and escape analysis is a separate, larger effort that risks **false
  negatives** (missed races), which is worse than slow. An object only one
  coroutine touches simply never conflicts (single-coroutine shadow) → no false
  positive. **dict/set element** (key-based identity + rehash moving entries),
  **numeric-array element**, and **interface/boxed payloads** are a recorded
  **follow-up** (their stable key is the hash key, not a slot index — a distinct
  design question), out of scope here; the Done-when surface (list element +
  struct field) is covered.
- **Granularity caveat.** A list element is keyed by its raw (pre-normalization)
  index, so `xs[-1]` and `xs[len-1]` are distinct shadow keys for the one element
  — a documented v1 limit (it can only *miss* a race via one odd mixed-index
  pattern, never fabricate one).
- **Tests.** New `tests/race/` fixtures: `racy_heap_list` and `racy_heap_struct`
  (a shared list element / struct field raced by two coroutines → **reported**
  with a location, non-zero exit), `clean_heap_mutex` (same list element behind a
  shared `Mutex` → clean, 100000), `clean_heap_concurrent` (a shared
  `concurrent.Counter`, a `@shareable` type → exempt from instrumentation → clean,
  100000), and `clean_heap_evac` — the **relocation fixture**: a `Mutex`-guarded
  shared list mutated while garbage churn + `gc.collect()` drive evacuation out
  from under the running coroutines, so a shadowed object is live across a moving
  GC; clean and deterministic (40000) under both collectors. All run under the
  existing dual-collector and `ZAP_MAXPROCS=4` goldens. A shared-heap race being
  reported with a location is the slice-3 "Done when" line that was deferred to
  here. No core defects were uncovered.

## D-0115 — `@cache` built-in: memoization as `zap expand`-visible Zap over module-level state (I#666, epic #661; supersedes the D-0109 `@cache` deferral)

**Status:** Accepted. Closes the language work of epic #661 (module-level state)
by delivering its motivating consumer, the built-in **`@cache`** decorator.
Supersedes the `@cache` deferral in D-0109.

**Context.** D-0109 deferred `@cache` because memoization needs module-level
persistent state and that was not a language feature: a `zap expand`-visible,
type-checked implementation was impossible, and a hidden codegen-level store
would be a language-bypassing workaround (against the language-first policy).
Epic #661 then added exactly that state — module `const` (#658/D-0112), mutable
module globals (#662), precise-Immix static roots + write barrier (#663), and
the `@shareable` marker + ZAP5125 sharing lint (#664/D-0113). `@cache` is now
buildable honestly.

**Decision.** `@cache` is a **free-function decorator** that memoizes by the
decorated function's typed argument tuple. It is **generative** (D-0036):
applied to `def f(...)->R`, it is expanded **before sema** (in the driver's
behavioral-decorator pass, the same fold as user `before`/`after`/`wrap`, so it
stacks bottom-up with them) into ordinary, type-checked, `zap expand`-visible
Zap — **never a hidden compiler store** (a hard project rule):

- `@derive(Hash, Eq) struct f$Key { <one field per parameter> }` — the typed
  argument tuple, as a *named* struct. A named key-struct (with derived
  structural hash/eq) is used rather than a raw tuple key, because a bare tuple
  dict key currently ICEs (reported as **#680**, an independent core defect);
  the named-struct dict-key path is fully supported. This is a design choice,
  not a workaround for #680 — it does not touch the broken path.
- `@shareable struct f$Cache { bytes lock; dict[f$Key, R] data }` — the store. A
  bare mutable module dict would trip the #664 **ZAP5125** sharing lint; wrapping
  it in a `@shareable` struct (guarded by a `Mutex`) is the sanctioned
  shared-mutable form (D-0113).
- `f$Cache f$cache = f$Cache(sync.mutex(), {})` — an eagerly-initialized module
  global (#662).
- a wrapper with `f`'s exact signature: build the key, lock, return a hit;
  otherwise unlock, compute `f$orig(...)`, lock, insert, unlock, return.

**Key (value-hashability).** The key is the argument tuple, and it must be
**value-hashable**. In v1 every parameter must be an **integer, `bool`, or
`str`** — the exact set the generated key-struct's `@derive(Hash, Eq)` hashes by
*value* (`str` is a reference but is hashed/compared by content). A **reference
type** — a user `struct`/`enum`, or a collection — is **rejected** (not keyed by
identity), with the dedicated **ZAP5056** diagnostic. This is deliberate: a
`struct`/`enum` key would otherwise be hashed by **identity**, so two
equal-but-distinct arguments would never hit and the cache would *silently give
no benefit while looking correct* — the exact footgun called out in review — and
in fact `@derive(Hash, Eq)` cannot hash a nested struct field by value today, so
an accepted reference key would surface a confusing error about the internal
`<fn>$Key` struct instead. `float`/`bytes`/`char`/`complex`/`bigint`, a bare
tuple, an optional, and a function value are likewise not v1 keys; so are a
variadic/`**kwargs` collector, a zero-parameter/no-return/generic function, and
any `@cache` argument — all **ZAP5056**, never an ICE. The check is an
**allowlist** (only the value-hashable primitives pass), because a user
struct/enum name is an arbitrary identifier that a denylist could not catch;
value-hashable types not yet listed (e.g. a tier-1 `enum`) are a safe, clear
false-negative, and widening the set — or adding structural struct/enum keys
once `@derive(Hash)` hashes nested structs by value — is a future extension.

**Eviction (v1).** **Unbounded for the process lifetime.** The global is an
immortal GC root (#661/#663 note), so every entry stays reachable until the
process exits — a deliberate, documented **memory cost**, not a leak. This is
the simplest correct v1; a bounded/LRU variant (`@cache(maxsize=...)`) is a
possible future extension and is why v1 rejects arguments rather than silently
ignoring them.

**Concurrency.** The store is shared across coroutines, so it is guarded by a
`Mutex` (the `@shareable` assertion is honest because every access holds the
lock). The miss result is computed **outside** the lock: holding it across the
user call would deadlock a recursive `@cache` function (the recursive call
re-enters the wrapper and re-takes the lock) and would serialize unrelated
computations. The lock therefore guards only the dict bookkeeping — the same
choice as CPython's `functools.lru_cache`. Consequence: under contention two
coroutines may both miss and both compute a given key (the second insert wins);
for a pure function this is a benign recompute, not a correctness bug. The
single-coroutine goldens observe exactly-once computation.

**GC.** Entries are reachable from the immortal global, so they live until the
process exits (or an eviction policy removes them, if one is ever added).

**Alternatives rejected.** (a) A hidden compiler-level memo table — violates the
language-first / `zap expand`-visible rule (the whole reason D-0109 deferred).
(b) A raw tuple key — ICEs today (#680) and, once fixed, is equivalent to the
named key-struct; the key-struct additionally gives a stable name in
`zap expand` and reuses the ordinary `@derive(Hash, Eq)` path. (c) A string key
built from the arguments — lossy/ambiguous and a workaround for #680; rejected.

**Tests.** Driver unit tests (store synthesis, one key field per parameter,
bottom-up stacking with a behavioral decorator, every ZAP5056 rejection, method
rejection, no-op when absent); runtime goldens (memoize-once observable effect
count, distinct/order-sensitive argument entries, bottom-up stacking,
unhashable-parameter compile-fail). Observability is by effect count, never
timing or heap bytes.

**Docs.** SPEC §16 (moved `@cache` into the v1 built-in set), STABILITY (moved
out of the deferred set), PYTHON_DIFFERENCES (the `functools.cache` row),
CHANGELOG, and this decision. Diagnostic **ZAP5056** added; **ZAP5055** keeps
`@inject` only.

## D-0116 — Bare `raise` (re-raise) in an `except` handler (I#657, Python parity D-0007)

**Status:** Accepted. Implements the canonical Python re-raise, closing a
language-parity gap under the locked D-0007 exception model.

**Context.** `raise EXPR` (and `raise EXPR from cause`, D-0103) already lowered,
but a **bare `raise`** — re-raise the exception currently being handled — was
rejected at AST→ZIR lowering with the generic `ZAP6001` umbrella ("bare 'raise'
(re-raise) is not supported yet"). Bare `raise` is the idiomatic Python
re-raise and appears in the locked `design/0004-decorators.md` `retry` example
(`if i == times - 1: raise`); the gap surfaced while implementing the
behavioral-decorator `wrap(call)` form (#653), whose shipped goldens worked
around it with the bound `raise e` form. It is a general `raise`-statement
lowering gap, independent of decorators.

**Decision.** A bare `raise` inside an `except` handler re-raises the exception
that handler caught, **preserving its type and value/identity**. It re-throws
the *same* in-flight exception object the landing pad holds — through the shared
`zap_raise` unwinding entry, the exact path a bound `raise <obj>` inside a
handler uses — so no fresh base `Exception` is fabricated. This is strictly more
faithful than the bound `raise e` workaround, which re-wraps the handler's
message string in a base `Exception` and loses the original type.

- **Innermost wins.** The lowerer tracks a per-function stack of the exception
  objects for the handler bodies currently being lowered (pushed for the
  duration of each `except` body, including constructs lowered inline within it
  — an inner `try`/`finally`). A bare `raise` re-raises the top entry, i.e. the
  innermost dynamically-enclosing handler's exception, matching Python's
  "currently handled exception". A bare `raise` in an inner `finally` that runs
  while an outer handler is active re-raises the outer handler's exception
  (Python-correct).

- **No active exception → compile error (ZAP6002), not a runtime error.** Python
  defers an out-of-context bare `raise` to a runtime `RuntimeError: No active
  exception to re-raise`. Zap's active-exception tracking is **lexical and per
  function**, which makes the impossible cases statically provable, so Zap
  rejects them at compile time with a dedicated diagnostic **ZAP6002**
  ("re-raise outside a handler"): a bare `raise` in a `try` body, in an
  `else`/`finally` not handling an exception, at top level, or in a function
  merely *called* from a handler. This is a deliberate, safe deviation: it
  cannot misfire (a bare `raise` that would reach a runtime error in Python is
  simply caught earlier, with a clearer message), and it never ICEs or
  miscompiles. The flip side is that Zap does **not** implement Python's
  dynamic, cross-call-frame re-raise (a helper function bare-raising the
  caller's in-flight exception) in v1; that would need a runtime
  current-exception slot and is out of scope here.

- **Traceback.** Type and value/identity are preserved now. Full traceback
  fidelity across the re-raise rides on the green-stack unwinder (I#475) and is
  a follow-up, consistent with the "(eventually) its traceback" note in #657.

**Grammar.** Unchanged — `GRAMMAR.ebnf` already admits a bare `raise` (the
operand after `raise` is optional); this was a lowering gap, not a syntax one.

**Docs.** SPEC §10 (the re-raise form is now supported, with its semantics and
the ZAP6002 cases), STABILITY (re-raise moved into the supported surface),
CHANGELOG, and this decision. Diagnostic **ZAP6002** added; **ZAP6001** stays
the generic lowering umbrella.

## D-0117 — The scheduler's GC stack-bottom update is lock-free (I#223)

**Status:** Accepted. A runtime fix for the aarch64 multicore GC deadlock; it
changes the lock discipline of the M:N scheduler's context-switch path.
**Superseded in mechanism by D-0161 (#885):** the per-switch `set_bottom` this
decision made lock-free was removed altogether, because moving the bottom around
the switch is itself unsound (the "both bottoms are valid" argument below holds
only when the bottom is consistent with the captured `sp`, which the update
cannot guarantee). The lock-free / no-allocator-lock requirement on the switch
path stands, and is satisfied trivially: the switch path now calls nothing in the
collector.

**Context.** The conservative (gc-boehm) collector scans each OS thread's stack
from its current SP to a cold-end "stack bottom". Because a coroutine runs on a
GC-managed *green* stack, the scheduler must retarget that bottom on every
context switch (`switch_to_g` → `set_bottom` → `GC_set_stackbottom`), so the
collector scans the green stack the coroutine actually runs on rather than a
wild range spanning the green and native stacks. `set_bottom` wrapped
`GC_set_stackbottom` in `GC_call_with_alloc_lock` "as bdwgc advises", i.e. it
took the **global allocator lock on every switch**.

That created a lock-ordering inversion with the allocator (I#223). The bdwgc
allocator lock is also held, briefly, inside `GC_MALLOC`/`GC_generic_malloc_many`.
A coroutine can be left descheduled while momentarily holding it; resuming *any*
coroutine then went through `switch_to_g` → `set_bottom`, which demanded the same
lock. The only thread that could release the lock could be rescheduled only
through the path that first required it ⇒ an unbreakable deadlock. It was
confirmed by two gdb `thread apply all bt` captures on a 32-vCPU Graviton box
(2026-11-05): worker coroutines blocked in `GC_generic_malloc_many`, one M
blocked in `set_bottom` from `switch_to_g`, no collection in flight, `main`
parked in `chan_recv`. x86's stronger memory ordering and the small hosted arm
CI runner mask it; the fixtures reproduce it only on a high-core aarch64 box.

**Decision.** `set_bottom` updates the GC stack bottom **without the allocator
lock**: it calls `GC_set_stackbottom(m->gc_handle, sb)` directly. The hot switch
path no longer takes any global GC lock, which breaks the inversion — the
scheduler can always resume whatever coroutine holds the allocator lock, which
then releases it, so progress is guaranteed.

This is safe because:

- With a cached, non-NULL thread handle, `GC_set_stackbottom` reduces to a single
  aligned pointer store to the thread's stack cold-end (the thread-table lookup —
  the only part that needs the lock — is skipped). The store is atomic/tear-free
  on every supported arch.
- It runs on the M's **own** thread while that thread is active. Boehm's
  stop-the-world suspends threads at instruction boundaries, never mid-store, so
  a concurrent collection observes either the old or the new bottom — and **both
  are valid**: a running coroutine's register roots are captured by the STW
  register snapshot, and its stack roots live on the green stack, which is itself
  a `GC_MALLOC` object kept reachable through its `G` (registered in `g_all`) and
  so conservatively scanned as heap regardless of which bottom the collector read.
  No root is missed in the window.

**Collector-agnostic.** Under gc-immix `GC_set_stackbottom` is an inert shim and
`GC_call_with_alloc_lock` is already a no-op, so the switch path was never a
lock there; this is a no-op for immix and removes the inversion for boehm. The
`no_preempt` guard around allocation is retained as defense in depth.

**Scope / confirmation.** This addresses the gdb-confirmed lock-ordering
deadlock. It is **not** claimed to resolve the separately characterised aarch64
multicore use-after-free also tracked under #223/#431 (reclamation /
root-visibility), which is a distinct facet. Definitive confirmation that the
deadlock is gone is a re-run of the `zap-stress` goldens under load on the
high-core Graviton box (#650); it cannot be reproduced on x86 or the laptop. The
three `.skip_arch` aarch64 quarantines (PR #445) stay in place until that re-run
confirms the fix.

**Docs.** CHANGELOG, STABILITY (§7 aarch64-Linux note updated to point at this
fix pending confirmation), and this decision. Grammar/spec unchanged (runtime
only).

## D-0118 — Supported `spawn` callable forms: named function, user-struct method, first-class function value (I#475, epic #469)

**Status:** Locked — closes the `spawn` callable-forms gap left open by D-0094
(the `scope(timeout=…)` decision). Together they complete I#475.

**Context.** The grammar and SPEC §12 always admitted `spawn server.handle(conn)`
and closure spawns, but lowering accepted only `spawn named_fn(positional…)` and
rejected everything else with `ZAP5076`. First-class function values and closures
now exist (D-0067/I#163: a single-pointer GC closure record `{code_ptr, cap…}`),
so the receiver/closure capture the intended forms need is mechanically available.

**Decision.** `spawn <call>` accepts exactly three callable forms, all with
**positional arguments only**:

1. **Named top-level function** — `spawn worker(ch)`. The existing fast path:
   a direct `Inst::Spawn` on the function symbol, no thunk.
2. **User-struct method call** — `spawn server.handle(conn)`. Desugared to a named
   `Inst::Spawn` on the mangled method (`Struct__method`) with the receiver
   captured as argument 0. Only a concrete, statically-resolved struct method
   qualifies; a built-in-container, string, Python, interface (dynamic dispatch),
   atomic, or generator receiver is rejected (`ZAP5076`).
3. **First-class function value** — `spawn f(x)`, where `f` is a variable, field,
   or expression of `fn(...)->...` type (a bound lambda, a closure, or a
   function value). Lowered through a generated, per-signature thunk
   `$spawnthunk$<sig>(closure, args…)` whose body is one indirect
   `CallClosure` on the captured closure record. The thunk is a plain top-level
   function, so the existing named-spawn trampoline hosts it as the coroutine
   body and its catch-all landing pad routes a child failure/cancellation to the
   owning scope exactly as for a named spawn.

**Capture and GC rooting.** The receiver, every argument, and the closure record
are evaluated **eagerly in the spawning coroutine** (D-0034), before the child
runs. A value-struct receiver/argument is deep-copied (`copy_for_pass`, D-0051)
so it outlives the spawning frame; a reference struct, a closure record, and any
pointer argument are GC pointers stored into the spawn environment and traced by
its precise descriptor (D-0048). A closure captured its own free variables at its
creation, so a later mutation of a captured local is not observed by the child.

**Positional-only (v1 restriction).** `spawn` fills no defaults and accepts no
keyword or spread arguments, for every form; the argument count must match the
callee arity exactly. This mirrors the pre-existing named-function restriction
and keeps capture unambiguous. Relaxing it (defaults / keywords in `spawn`) is a
possible later increment, not a gap.

**Rejected form.** A bare lambda *literal* operand (`spawn (lambda: ...)()`) is a
compile error (`ZAP5076`): a lambda literal has no type without a function-typed
context, which a spawn site does not supply (the same limit as a normal call
position). The documented idiom is to bind it to a name first
(`auto f = lambda: ...; spawn f()`). This is an intentional restriction, not an
implementation gap — the capability is reachable through the function-value form.

**Diagnostics.** sema has no first-class-function type (a lambda infers
`Unknown`), so it classifies the callee structurally (and rejects the bare lambda
literal, keyword/spread arguments, and a named-function arity mismatch with a
span); IR lowering is the precise gate and emits the same `ZAP5076` for a form
that slips through (a non-`fn` value, a non-struct-method receiver, a generator
method, an arity mismatch). `Inst::Spawn` gains an optional display `name` so a
`ScopeTimeout` pending report (D-0094) names a method as `Struct.method` and a
function value by its source callee, never the internal `$spawnthunk$…` symbol.

**Rationale.** Reusing the closure-record call ABI and the existing spawn
trampoline keeps the change almost entirely in IR lowering (one generated thunk;
no new runtime entry point, no new `Inst` beyond a display name), so cancellation,
`finally`/`with` cleanup, failure propagation, and the timeout machinery compose
with the new forms for free — they travel the same coroutine boundary as a named
spawn.

**Docs.** SPEC §12, `design/0005-concurrency.md`, CHANGELOG, and this decision.
Conformance: `spawn_forms` (SCOPE-5: the three forms join and capture correctly)
and `spawn_forms_timeout` (SCOPE-6: method + function-value spawns compose with
`scope(timeout=…)` — the deadline cancels them and the named pending report lists
each by identity; `finally`/`with` cleanup under cancellation is covered
form-independently by `scope_timeout`/`scope_cleanup`). Grammar unchanged (grammar
already admitted these calls; this is lowering/sema).

## D-0119 — A NULL allocator result is out-of-memory: the runtime aborts cleanly, never hands NULL to generated code (I#697)

**Status:** Accepted. A runtime robustness fix; it defines what the allocator
does on heap exhaustion. Collector-agnostic, no surface-language change.

**Context.** Generated code stores into an allocation result **without a null
check** — the allocation site is `call zap_alloc…` immediately followed by a
store through the returned pointer. Under gc-boehm, `GC_MALLOC` /
`GC_MALLOC_ATOMIC` return `NULL` on heap exhaustion (bdwgc's default `GC_oom_fn`
returns `0`), and the wrappers (`zap_alloc`, `zap_alloc_desc`, `zap_obj`,
`zap_buf`, `zap_ptrbuf`) returned that `NULL` unchecked. The result was a wild
nil-deref **SIGSEGV at address 0** instead of a diagnosable error. This was
pinned down from a native core on a 32-vCPU Graviton box (#650): the
`concurrent_queue_mpsc_coro_stress` golden, run under the stress harness's
artificial `GC_FREE_SPACE_DIVISOR=40` tight-heap knob, faulted at
`Queue$int64__push` on `str x9,[x0]` with `x0 = 0` — `x0` being the return of a
`zap_alloc(8)` a few instructions earlier (the inner `Some(v)` Optional box) with
no intervening write. The **same binary without the divisor knob is 200/200
clean** at the same core count: genuine heap exhaustion under a deliberately tiny
heap, not a GC correctness race. (Distinct from the #223 deadlock, D-0117.)

The precise (gc-immix) allocator already `abort()`ed on OS map failure and on the
`ZAP_GC_HEAP_LIMIT` cap, but with several ad-hoc messages and no uniform
"allocation returned NULL" guard.

**Decision.** A `NULL` allocator result means out of memory, and the runtime
**prints a clean `zap: out of memory` to stderr and `abort()`s** (nonzero exit,
core left for triage) rather than returning `NULL` to generated code. One
collector-agnostic helper, `zap_oom(detail)`, is the single exit for every
exhaustion path:

- **Boehm:** each wrapper checks the `GC_MALLOC`/`GC_MALLOC_ATOMIC` result and
  calls `zap_oom(NULL)` on `NULL`.
- **Immix:** the block-map and large-object-map failures, the `ZAP_GC_HEAP_LIMIT`
  mapped-memory and live-set caps, and a defensive guard on the
  `zap_gc_alloc_sized` result all route through `zap_oom`, so both collectors
  fail identically.

**Why abort, not a catchable exception.** OOM is process-fatal here. At the
raising allocation site the mutator holds unrooted temporaries, so unwinding
through `zap_panic` (the `raise`/exception path) would itself need to allocate
and traverse unsafe state. `abort()` is already this runtime's convention for
non-recoverable faults (the list-sort, bytes, deque, and container paths). A
future catchable `MemoryError` is a possible increment, not a gap.

**Scope.** Robustness only. It converts a wild nil-deref SIGSEGV into a clean,
diagnosable abort; it does **not** address any underlying GC-state race, and it
is independent of the #223 deadlock fix (D-0117).

**Docs.** CHANGELOG (Fixed), STABILITY (§7 runtime-fault note), and this decision.
Test: `crates/driver/tests/gc.rs::immix_oom_aborts_cleanly_not_segfault` forces
OOM deterministically via `ZAP_GC_HEAP_LIMIT` (an unbounded live set) and asserts
a clean `out of memory` message with a nonzero exit, not a SIGSEGV. The boehm
`GC_MALLOC`-NULL path shares the same `zap_oom` guard (bdwgc exhaustion is not
deterministically reproducible in a unit test). Grammar/spec unchanged (runtime
only).

## D-0120 — gc-boehm async-preempt STW guard is a seq-cst atomic, not plain `volatile` (I#693, I#213)

**Status:** Locked — a runtime synchronization decision for the conservative
(gc-boehm) collector's interaction with async fairness preemption (ticket #172).
Hardens a real latent hazard; folds in #213 for this one flag. Does not change
the language or any observable behavior.

> ⚠️ AMENDED by D-0128 (#710): this decision's conclusion that the residual
> check→act preemption window is a **"benign fairness window"** (stated under "What
> this does and does not close" below) was later proven wrong at scale and
> **superseded** — D-0128 closes the window at the source by gating the fairness
> monitor's `SIGURG` on the STW flag. The seq-cst `g_boehm_in_stw` access this
> decision mandates still stands; only the "residual is benign, left deliberately"
> reasoning is superseded. See D-0128.

**Context.** Under gc-boehm the SIGURG fairness-preemption handler
(`zap_preempt_handler`, `crates/codegen/src/zaprt.c`) performs an *in-signal*
coroutine context switch (`copreempt`) on the interrupted worker. bdwgc stops the
world with its own thread-suspend signal and expects a thread it is stopping to
stay put. To keep the handler from switching a thread out from under the collector
mid-collection, `GC_set_on_collection_event` brackets STW and a flag
`g_boehm_in_stw` is set at `GC_EVENT_PRE_STOP_WORLD` (before any thread is
suspended) and cleared at `GC_EVENT_POST_START_WORLD` (after all resume); the
handler reads the flag and declines to switch while it is set. The SIGPROF CPU
sampler reads the same flag to stay out of a collection.

The flag was a plain `volatile sig_atomic_t`. `volatile` guarantees nothing about
cross-thread ordering: on a weak-memory architecture (aarch64 — exactly #213's
concern) the collector's store and the handler's load on another thread have no
happens-before edge, so the handler can observe a **stale 0 after STW has already
begun** and proceed into `copreempt`. This is the memory-ordering half of the
`g_boehm_in_stw` TOCTOU raised in #693 (the suspected, never-confirmed root cause
of the #295 `threading_counter` Boehm flake).

**Decision.** `g_boehm_in_stw` is accessed **only** through `__atomic` builtins
with **seq-cst** ordering — a release-ordered store at the STW bracket paired with
acquire-ordered loads in the preempt handler and the SIGPROF sampler — never plain
`volatile`. Concretely:

1. `zap_boehm_gc_event` does `__atomic_store_n(&g_boehm_in_stw, 1/0,
   __ATOMIC_SEQ_CST)`. Because PRE_STOP_WORLD runs (and this store completes)
   *before* bdwgc suspends any thread, any handler load that is ordered after it
   is guaranteed to observe 1.
2. `zap_preempt_handler` reads the guard **last** — after the cheap
   SP-in-green-range and `no_preempt == 0` checks — via
   `__atomic_load_n(..., __ATOMIC_SEQ_CST)`, so the check→act window is the few
   instructions before the swap, and the read is correctly ordered against (1).
3. The SIGPROF sampler's guard read uses the same acquire load.

These are lock-free atomic loads/stores on all supported arches (x86_64,
aarch64), so they remain **async-signal-safe** — matching the existing
`__atomic_fetch_add` on profiler counters in the same handlers. The access
pattern is the #213-recommended conversion applied to this specific flag.

**What this does and does not close.** It closes the *ordering* half: a handler
can no longer see a stale "not stopping" after STW is announced. It does **not**
turn the flag into a mutual-exclusion lock — a residual check→act window remains
(STW may begin after the handler's load but before its swap finishes). That
residual is left deliberately as a benign fairness window, because a `copreempt`
swap that races STW is **GC-root-safe regardless**, by the same invariant that
makes the lock-free switch-path stack-bottom update safe (D-0117): the registers
live at the suspend are captured by bdwgc's stop-the-world register snapshot, and
the switched-away coroutine's stack is its green stack — a `GC_MALLOC` object
reachable through its `G` in `g_all` and so conservatively scanned as heap no
matter which stack bottom the collector read. No root is missed.

**Why POSIX does not mirror Windows' mutex.** On Windows the preempt path is a
monitor-side `SuspendThread` hijack (no in-thread signal handler), so the STW
bracket additionally holds `g_preempt_stw_mu` and the monitor holds it across a
hijack — real serialization against bdwgc's `SuspendThread`-based STW (ticket #197
Q5). POSIX cannot replicate that here: `pthread_mutex_lock` is **not
async-signal-safe**, and a lock acquired in the SIGURG handler and meant to be
held across `copreempt`'s stack swap — which resumes on a *different* coroutine —
could never be released on this logical flow. The atomic guard plus the D-0117
root-safety invariant is the POSIX-appropriate equivalent.

**Verification honesty.** The #693/#295 symptom (`threading_counter` flaking under
Boehm) was never reproduced: x86 gc-boehm stayed clean at 64k iterations, and
after D-0117 the fixture passes 2000× on aarch64 Boehm. This change therefore
lands as the hardening of a **real latent ordering hazard**, not a
verified-fixed live race; definitive confirmation that the window is gone would
require an x86 gc-boehm preemption-under-load loop (CI or a box), which cannot be
run on the maintainer's Mac (no LLVM-18/libgc; Docker unusable). A new
walled-garden golden `gc_preempt_stw_stress` (MAXPROCS=2, tight-CPU spinners being
async-preempted while allocators force frequent `gc.collect()` STWs) exercises the
overlap under both collectors with a deterministic, order-independent total; it
cannot deterministically *trigger* the race but widens the net and documents the
intent. Relates to #213 (the broader volatile-as-sync audit — this settles the
STW flag) and #295 (the flake tracker).

## D-0121 — Cross-thread runtime flags use `__atomic` with an explicit ordering, not plain `volatile` (I#213)

**Status:** Locked — a runtime synchronization decision (`crates/codegen/src/zaprt.c`
and the `zapgc.inc.c` safepoint it shares a translation unit with). Weak-memory
correctness hardening; no language or observable-behavior change. Completes the
`volatile`-as-synchronization audit that #213 opened and that D-0120 began for the
single `g_boehm_in_stw` STW guard.

**Context.** The M:N runtime signals several conditions across threads with flag
variables that were declared `volatile`. `volatile` constrains only the compiler
(no fold, no reorder relative to other volatiles); it provides **no atomicity or
cross-thread ordering** at the hardware level. On x86_64 the strong TSO memory
model hides this, but AArch64's weaker model does not — a plain `volatile` load on
one thread has no well-defined relationship to a `volatile` store on another, and
nothing forces atomicity of the access. The aarch64 CI job (I#204) passing was
therefore not evidence the pattern is sound. No failure was ever traced to one of
these flags, but relying on TSO is a latent portability hazard, so #213 asked for
a deliberate pass converting the genuine cross-thread signals to `__atomic_*`.

**Decision.** For each `volatile`-as-synchronization flag, decide per field
whether it is a genuine cross-thread signal with no mutex ordering on both sides.
If so, access it **only** through `__atomic_*` builtins with an explicitly chosen
(and documented-in-place) memory order, never plain `volatile`. If a mutex,
`pthread_once`, or another happens-before already orders both sides, leave it
unchanged rather than churn it. `g_boehm_in_stw` is excluded — D-0120 already
converted it (seq-cst, because it must order the STW bracket against the handler's
observation).

*Converted — all `__ATOMIC_RELAXED`*, because each is a pure control signal that
carries **no data payload**, so no acquire/release edge is needed; RELAXED still
gives a well-defined, atomic, coherent cross-thread access (what `volatile`
lacked), and the real liveness/ordering comes from the mechanisms noted:

| Flag | Writer / reader | Why RELAXED is enough |
|------|-----------------|------------------------|
| `M.schedtick` | owning M bumps; monitor thread reads | monotone liveness counter; a stale read defers one fairness interval |
| `M.preempt` | SIGURG handler + monitor set; M + safepoint clear | advisory "please yield" latch; GC-root safety is independent of its order (D-0117); must be atomic (not just volatile) as it is written from an async signal handler |
| `g_shutdown` | shutdown sets (under `g_idle_mu` + broadcast); scheduler reads under the mutex, monitor polls unlocked | one-shot exit latch, no payload; the broadcast + timed re-poll and the monitor join give liveness/ordering — the atomic just makes the monitor's unlocked poll well-defined |
| `g_np_shutdown` | shutdown sets then kicks + joins; poller reads after each wait | exit latch; kick + bounded re-poll give liveness |
| `g_sig_shutdown` | shutdown sets then wakes + joins; signal thread reads after each wait | exit latch; wake + re-poll give liveness |
| `g_sig_delivered` | async signal handler bumps; `zap_raise_signal` spins reading it | monotone test-sync counter, no payload; `__atomic` on an aligned `sig_atomic_t` is async-signal-safe and lock-free |

`__atomic` loads/stores on an aligned `int` / `uint64_t` / `sig_atomic_t` are
lock-free on every supported arch (x86_64, aarch64), so the two flags touched from
async signal handlers (`M.preempt`, `g_sig_delivered`) stay **async-signal-safe** —
matching the existing `__atomic_fetch_add` on profiler counters and the D-0120 STW
guard.

*Left as plain `volatile` (documented in place), because each is already fully
ordered:*

- `Waiter.done` — written by the waker and read by the parked native waiter, both
  **under the channel mutex** (`coready` holds it to set + signal; `copark` holds
  it across the `pthread_cond_wait` loop). The mutex is the happens-before edge;
  the `volatile` is redundant but benign.
- `ded_runnable` / `ded_stop` — read and written **only under `ded_mu`** (the
  dedicated-M loop and `sched_enqueue`). `ded_stop` currently has no writer at all
  (dormant teardown path); when one is added it will be under `ded_mu` too.
- `g_np_started` / `g_sig_active` — the subsystem-started latches are written
  inside their `pthread_once` init (which establishes happens-before to every
  later reader) and otherwise only at post-join shutdown; no concurrent
  unsynchronized write/read pair exists.
- `g_np_t_byte` / `g_np_t_status` — netpoller self-test scratch, ordered by the
  buffered-channel send/recv that brackets the two test coroutines.
- `in_hijack` (Windows `LONG`) — a Windows-only monitor-side hijack guard
  manipulated through the Win32 interlocked preempt primitive, not a POSIX/aarch64
  concern.

**Verification honesty.** The C runtime cannot be built on the maintainer's
authoring host (no LLVM-18/libgc; Docker unusable), so clippy and the runtime
tests were not run locally — **CI is the sole gate**, as for D-0117/D-0119/D-0120.
A standalone host `cc -Wall -Wextra` snippet confirmed every `__atomic` pattern
compiles and is lock-free for `int`/`uint64_t`/`sig_atomic_t`. This is a
correctness/portability hardening with no behavior change and no reproduced
failure to point at; the aarch64 stress goldens re-enabled in the same change
(#698, see CHANGELOG) exercise the preempt/netpoller paths this touches on real
aarch64 CI. Relates to D-0120 (the STW-guard flag), D-0117 (the root-safety
invariant `M.preempt`'s RELAXED order leans on), and the platform epic #158.

## D-0122 — Tuples are hashable: usable as dict keys and set elements (I#680)
**Status:** Locked — resolves issue #680; refines D-0049 (tuple semantics) and
D-0047 (the `__hash__`/`__eq__` dict/set key protocol)
A **tuple of hashable elements is itself hashable** and may be used as a dict key
or a set element, with **structural** hashing and equality over its elements —
CPython parity (`hash((1, 2))` is defined; `d[(1, 2)]` works). This is a pure
semantics decision: no new syntax (tuple types `(int64, str)` and literals
`(1, 2)` already exist per D-0049), so `GRAMMAR.ebnf` is unchanged.

- **Mechanism — not a workaround.** A tuple already lowers as an anonymous
  value-struct aggregate (D-0049), and value-struct keys already route through
  the function-pointer key path with a per-type `__hash__`/`__eq__` (D-0047). A
  tuple key reuses that path: the compiler **synthesizes** a structural
  `__hash__(t) -> i64` (seed `0`, each element's hash folded in with
  `zap_hash_combine`) and `__eq__(a, b) -> bool` (per-element `and`) over the
  interned element layout — exactly what `@derive(Hash, Eq)` emits for a named
  struct — generated once per tuple layout and reused. **No** change to the GC /
  Immix evacuator / object header / C runtime.
- **Hashable elements:** integers (all widths), `bool`, `char`, tier-1 `enum`
  (hashed as the integer word), `str`, `bytes` (hashed/compared by value), and —
  recursively — **nested tuples** and structs that are themselves hashable
  (`@derive(Hash, Eq)` or hand-defined dunders). A tuple is hashable exactly when
  every element is.
- **Unhashable elements** — a `float`, a nested collection (`list`/`dict`/`set`,
  which have no stable hash, D-0025-style), or a struct lacking `__hash__`/`__eq__`
  — make the tuple **unhashable**: the use is rejected at compile time with a
  stable coded diagnostic (`ZAP6001`), **never** an internal compiler error. This
  mirrors CPython raising `TypeError: unhashable type` at hash time.

**Before:** `{(1, 2): 7}`, `dict[(int64, str), int64]` key operations, and the
set literal `{(1, 2)}` panicked the compiler (ICE) in `key_fn_args` — a tuple's
interned struct id has no `names[]` entry, so the named-struct key path indexed
out of bounds. Fixed in `crates/ir/src/lower.rs` (`FnLower::tuple_key_fns`).

**Known follow-ups (now resolved in D-0123):** the **typed empty set
constructor** `set[(int64, int64)]()` was still rejected (`ZAP6001` "expects an
element type name") because `set[T]()` / `channel[T]()` / `heap[T]()`
constructors accepted only a bare type *name*, not a tuple type subscript (the
set **literal** `{(1, 2)}` was fixed here); and `Optional[T]` as a key was a
general unimplemented key-op (`ZAP6001` "Phase 1 slice"). Both were pre-existing
clean diagnostics unrelated to the tuple-hash mechanism, and both are closed by
**D-0123** (#703, #704).

**Rationale:** multi-value keys are a Python staple (coordinates, composite
dict keys, memoization argument tuples); supporting them structurally is the
language-first answer and costs nothing at runtime beyond the derive machinery
tuples already share with value structs. The `@cache` built-in (#666) keys on a
synthesized named `@derive(Hash, Eq)` key-struct, not a raw tuple, so it is
unaffected and carries no dependency either way.

## D-0123 — Composite-element collection constructors, and `Optional[T]` as a dict key / set element (I#703, I#704)
**Status:** Locked — resolves issues #703 and #704; closes the two follow-ups
noted in D-0122, and extends D-0122 / D-0047 (the `__hash__`/`__eq__` key
protocol) and D-0064/D-0065 (the `Optional[T]` layout).

Two closely-related completeness items surfaced by the D-0122 (#680) tuple-key
work, fixed together in one PR. **No** change to the GC / Immix evacuator /
object header / C runtime; both are sema/lowering, reusing the existing key-fn
path. `GRAMMAR.ebnf` is **unchanged** — a collection-constructor subscript was
always `subscript ::= expr` (so a tuple `(int64, int64)` and a generic
`list[int64]` already parse); the old restriction lived only in lowering.

**Part A — typed empty collection constructors accept any element type
expression (#703).** `set[T]()` / `channel[T]()` / `heap[T]()` previously read
the element type as a bare *name*, rejecting a tuple (or any composite) with
`ZAP6001 "expects an element type name"` — inconsistent with the set literal
`{(1, 2)}` and `dict[(..), ..]` keys, which already accept tuples (D-0122). The
constructor element type is now resolved from the same type grammar
(`expr_to_type` → `resolve_ty`), so it accepts a tuple, a generic application,
or a bare name uniformly:

- `set[(int64, int64)]()` and `set[((int64, int64), int64)]()` are accepted; a
  tuple element routes through the synthesized structural key path on `.add` /
  `in`, exactly like the literal.
- An unhashable set element (a nested collection, e.g. `set[list[int64]]()`) is
  still rejected cleanly (`ZAP6001` "unhashable"), now via the same guard as the
  literal/annotation forms rather than the misleading "expects a name".
- `heap[(..)]()` stays a clean reject (a heap is ordered; a tuple has no
  ordering — the same diagnostic the `heap[(..)]` annotation already gives;
  ordered tuple/struct heap elements are a separate follow-up).
- `channel[(..)]()` stays a clean reject (a channel stores uniform words; a
  tuple is a value aggregate whose delivery across the channel ABI is not
  implemented — unlike a set/dict key, which hashes a tuple through its key
  functions; tuple channels are a follow-up).

**Superseding note (#1873).** The
[heap parity decision](decisions/stdlib/1873-heap-parity.md) supersedes the
tuple heap restriction above. A heap accepts fixed tuples whose components
are orderable and compares them lexicographically.

**Part B — `Optional[T]` (for hashable `T`) is hashable: usable as a dict key /
set element (#704, CPython parity).** `None` and a present value are both
hashable (`{None: 1, 5: 2}` in Python), so an Optional key routes through the
function-pointer key path like a tuple:

- **Mechanism — not a workaround.** `Optional[T]` already lowers as a
  tagged/niche enum value (D-0064); the compiler **synthesizes** a structural
  `__hash__(o) -> i64` and `__eq__(a, b) -> bool` over that layout (generated
  once per Optional instance and reused, the same machinery as tuple keys),
  using the shared `gen_opt_*` constructors for the tagged *and* niche layouts.
  `__hash__` returns a fixed sentinel for `None` and delegates to `T`'s hash for
  `Some(x)`; `__eq__` is true iff both are `None`, or both are `Some` with equal
  payloads — so `None` is never equal to any present value (a hash collision
  between the sentinel and a payload hash is therefore harmless).
- A bare **`None` literal** is accepted in key position — `d[None] = v`,
  `d[None]`, `None in d`, `s.add(None)`, `None in s` — by threading the
  container's key/element type into that position so the literal lowers to the
  canonical Optional `None` (extends the #564 `None`-coercion chokepoint) instead
  of the generic unsupported-expression path.
- **Hashable `T`** is anything already hashable (integers/bool/char/enum, `str`,
  `bytes`, and — recursively — tuples / `Optional` / hashable structs). An
  unhashable `T` (e.g. `Optional[float]`) is rejected at compile time with the
  same clean coded diagnostic as any other unhashable key (`ZAP6001`), **never**
  an ICE — mirroring CPython's `TypeError: unhashable type`.

Note the implicit `int → Optional[int]` (`Some`-wrapping) coercion for a plain
binding/return (`Optional[int64] k = 5`) is a **separate** design question and is
**not** part of this decision: the idiom is the explicit `Optional.Some(5)`
(D-0064), which this decision uses throughout. Only key *operations* are in
scope here.

**Rationale:** both items close the "key/element type" gaps D-0122 explicitly
flagged, finishing the CPython-parity story for composite and optional keys with
no runtime cost beyond the derive machinery already shared by tuples and value
structs.

## D-0124 — General value-rendering (repr/Display) protocol for user types, shared with `print()` (I#274)
**Status:** Locked — resolves issue #274; follow-up to I#252 (REPL v1) and I#159;
extends D-0047 (struct dunders), D-0046/D-0018 (enums), and D-0049 (tuples)
Every value renders to text through **one** protocol, shared by `print()`,
`str()`, f-strings, the REPL, and doctests. A user type that defines **no**
`__str__`/`__repr__` and no `@derive(Repr)` now gets an **automatic default
field-wise rendering** `TypeName(field=value, …)` — the `@derive(Repr)` shape —
instead of a compile error (the old `struct_to_str` "defines neither '__str__'
nor '__repr__'" error) or the REPL's `<TypeName>` placeholder.

- **One renderer, two modes (`str` vs `repr`).** The protocol follows Python's
  `str`/`repr` distinction, which affects ONLY leaf `str`/`char`/`bytes` values:
  at the **top level** of `print(x)`/`str(x)`/an f-string field a bare string is
  **unquoted** (`hello`), while **nested** inside a struct field, container
  element, or tuple element the same string is **quoted** repr-style (`'a'`),
  `bytes` render as `b'…'`, and a `char` as `'c'`. Numbers, `bool`, `float`,
  `None`, enums, structs, tuples, and containers render identically in both modes.
  The quote selection and escaping use Python's rules (single quotes unless the
  string holds a `'` and no `"`; `\`, the active quote, `
`/`
`/`	`, and C0
  controls / DEL escaped) via the runtime helpers `zap_str_repr` / `zap_bytes_repr`.
- **Struct default form.** A struct renders `TypeName(f0=v0, f1=v1, …)`, fields in
  `repr` mode (so a `str` field shows `name='a'`). The shape is identical whether
  a type opts in via `@derive(Repr)` or takes the default — both share one body
  generator. **Behaviour change:** `@derive(Repr)` previously rendered a `str`
  field *unquoted* (`Point(tag=a)`) and only supported int/bool/str fields; it now
  quotes strings (`Point(tag='a')`) and recurses through every field type.
- **Recurses through every field/element via the one renderer.** Integers, `bool`
  (`True`/`False` — fixing the old `-1`-bitpattern bug in `@derive(Repr)`'s bool
  path), `float` (`%g`-style), `str`/`char`/`bytes`, `complex`/`bigint`,
  `Optional[T]` (payload when `Some`, `None` when absent — D-0064/#498), **nested
  structs**, **tier-1 enums** (qualified canonical variant name `EnumName.VARIANT`,
  reusing the `.name` chain, D-0018), **tuples** (Python `(v0, v1)` form; a
  one-element tuple keeps its trailing comma `(v0,)`, D-0049 — **not** the internal
  `(tuple)(f0=…)` struct form), and **`list`/`dict`/`set`** (below). A nested
  user-type field renders by **calling** that type's own renderer, so a
  mutually/recursively referenced type graph terminates at **compile** time: the
  compiler synthesizes exactly one renderer function per struct/tuple/container
  layout (memoized), and a field of the same type is a plain call, not inline
  expansion.
- **Native container rendering (Python shapes).** `list` → `[v0, v1]`, `dict` →
  `{k0: v0, k1: v1}`, `set` → `{v0, v1}`, with **Python-exact empty forms** `[]`,
  `{}` (empty dict), and `set()` (an empty set is `set()`, never `{}`). Each
  element/key/value renders in `repr` mode (so string elements are quoted:
  `['a', 'b']`, `{'k': 'v'}`), and containers nest and carry structs/tuples/enums
  recursively. The renderer is a synthesized per-container-type ZIR function that
  reuses the tested list-iteration (`iterate_list`), `zap_set_items`, and the typed
  `zap_dict_keys_*` / `zap_dict_get_*` entry points — no bespoke runtime walk.
- **The asymmetry #274 fixes.** Before this, only `print()` reached the struct
  renderer; `str(x)` and `f"{x}"` rejected a user type outright even when it had a
  `__str__`/`__repr__`. The single renderer (`FnLower::render_value`, with the
  `render_str`/`render_repr` entry points) now backs all of them, so `print(x)`,
  `str(x)`, and `f"{x}"` are consistent.
- **Explicit overrides win.** Resolution order: `__str__` (preferred) → `__repr__`
  (hand-written or `@derive(Repr)`) → the compiler default. An override applies
  everywhere the protocol is used.
- **Mechanism — not a workaround.** Lowering over the existing string runtime
  helpers (`zap_str_concat`, the per-scalar `*_to_str`, `iterate_list`) plus two
  small added string helpers (`zap_str_repr`, `zap_bytes_repr`, legitimate
  rendering primitives). The synthesized renderers are ordinary ZIR functions
  appended to the module, like the tuple/`Optional` key functions (D-0122/D-0123).
  **No** change to the GC / Immix evacuator / scheduler / object header.

**Tier-3 data-carrying enums — RESOLVED by #706 (addendum below).** Originally
deferred (a clean `ZAP6001` at lowering); a tier-3 enum value now renders
structurally through this same protocol. See the **#706 addendum** at the end of
this entry.

**Interface values — RESOLVED by #707 (addendum below).** Originally deferred (a
clean `ZAP6001` at lowering, since rendering needs dynamic dispatch to the
concrete type's renderer); an interface value now renders through this same
protocol via an itable renderer slot. See the **#707 addendum** at the end of
this entry.

**Out of scope (clean coded compile error — `ZAP4024` at sema for a bare value,
`ZAP6001` at lowering for such a field — never an ICE; a #274 follow-up):**
- **Object identity / address form** (`<TypeName @ 0x…>`): explicitly **not**
  built — it would require an object-identity/address intrinsic that does not
  exist, so the structural field-wise form is used for everything.

**Known v1 limitations (documented).**
- ~~**`char` container *elements* render as their codepoint integer.**~~
  **RESOLVED by #709 / D-0125:** `char` is now a distinct IR type (`Ty::Char`),
  so a collection tells a `char` element from an `int32` one and renders it
  Python-style (`list[char]` → `['a', 'b']`). The symmetric `int32`-scalar /
  field rendering-as-a-char bug is fixed at the same time (an `int32` renders as
  a decimal everywhere). `bool` elements were never affected (`bool` is `Ty::I1`,
  distinct; `Elem::Bool` keeps its identity, `list[bool]` → `[True, False]`).
- **Cycle handling: no guard (still deferred, the remaining half of #707).** The
  renderer recurses structurally with **no** cycle guard, so a cyclic object graph
  would recurse without bound — exactly like a hand-written recursive `__repr__`,
  and unlike CPython's `reprlib` guard (which covers only built-in containers). A
  `seen`-set guard needs an object-identity key usable to recognize an
  already-visited object. Although `is`-identity shipped (#611 / PR #660), a cycle
  still cannot be fed through the supported surface: a self-referential
  `Optional[Self]` struct field does not lower yet (a pre-existing codegen
  limitation), and mutable collection back-edges would require rebinding a
  container into itself. So the guard remains latent and deferred — close it when a
  cycle first becomes constructible. Tracked as the still-open half of #707.
- **String `repr` escaping is ASCII-focused.** Non-printable non-ASCII codepoints
  are not escaped (the UTF-8 bytes pass through) — a documented simplification vs.
  CPython's `\xNN`/`\uXXXX` for non-printables; printable ASCII and Unicode match.

**Rationale:** making every value printable with a sensible default — identical in
`print`, `str`, f-strings, the REPL, and doctests, with the Python `str`/`repr`
quoting distinction and Python container shapes — is a Python-staple ergonomic and
the language-first answer to #274. It costs nothing at runtime beyond the string
concatenation a hand-written `__repr__` would do, reuses the `@derive(Repr)` shape,
and keeps the opt-in dunders as the override path. Tier-3 enums (now shipped,
#706 below), interface values, and a cycle guard were separable and tracked as
follow-ups rather than rushed into one user-facing semantics change.

**#706 addendum — tier-3 data-carrying enums render structurally (D-0046).**
A tier-3 data-carrying enum value now renders through this same protocol, so
`print`/`str`/f-strings/the REPL/doctests show a structural form instead of the
old `ZAP6001` deferral error:
- `EnumName.Variant(field=value, …)` for a data-carrying variant — fields always
  labelled (`Shape.Circle(r=2.0)`, `Shape.Rect(w=3.0, h=4.0)`), each rendered in
  `repr` mode (so a nested `str`/`char`/`bytes` payload quotes) — and
  `EnumName.Variant` (no parentheses) for a payload-free variant (`Shape.Unit`).
- **Mechanism:** one tag-dispatch renderer synthesized per enum (memoized), the
  tier-3 analogue of the struct default renderer — it switches on the enum's `i32`
  tag (mirroring the tier-1 `.name` discriminant→name chain) and, per variant,
  emits the variant name plus each payload field through the shared value renderer.
  A recursive enum (`enum Expr: Add(Expr l, Expr r)`) renders recursively by
  *calling* the same memoized renderer through its pointer child, terminating at
  compile time — no bespoke runtime walk, no new runtime support.
- **Niche `Optional`-shaped enums** (I#154, D-0064 #4) have no physical tag; they
  render via a null test (reusing the tested niche reinterpret). An `Optional`
  value itself is still intercepted earlier (rendered as its payload / `None`), so
  that path is unchanged; a *user* niche enum not named `Optional` renders
  `Enum.Variant(field=value)` / `Enum.Empty` the same way.
- **Explicit overrides still win:** a hand-written `__str__`/`__repr__` on the enum
  is resolved before the synthesized renderer, exactly as for a struct.
- After #707 (addendum below), only the **cycle guard** remains deferred.

**#707 addendum — interface values render by dynamic dispatch (the itable renderer
slot).** An interface value is a `{data, itable}` fat pointer (D-0016) whose
concrete type is erased, so it cannot resolve a static renderer symbol the way a
concrete `print(point)` does. It now renders through this same protocol, replacing
the old `ZAP6001` deferral: `print(s)` where `Shape s = Circle(r=2.0)` renders
`Circle(r=2.0)`, consistent across `print`/`str`/f-strings/the REPL/doctests.
- **Mechanism:** each per-interface dispatch table (itable) gains one extra slot
  past its `N` method slots — the **renderer slot** — holding the *concrete*
  type's renderer (the same one a direct render resolves: an explicit
  `__str__`/`__repr__`/`@derive(Repr)`, the tier-3-enum structural renderer, or the
  default field-wise form). The lowerer synthesizes and records that renderer at
  each concrete→interface coercion (where the fat pointer is built); codegen places
  it in the `(concrete, iid)` itable. Rendering an interface value emits a new
  `Inst::IfaceRender` (its exception-edge form `IfaceRenderInvoke`, since a
  renderer may raise) that loads the renderer slot and calls it with `data` as
  `self` — the exact dynamic-dispatch shape interface *method* calls use (D-0016),
  reusing the existing itable machinery rather than a bespoke path.
- **Dynamic, and it recurses:** two concrete types behind one interface variable
  each dispatch to their own renderer; and because the concrete type's renderer
  renders its fields through the one protocol, a struct behind an interface renders
  its tier-1 enum, **tier-3 enum (through #706's renderer)**, tuple, quoted `str`,
  and container fields exactly as a concrete value would.
- **Explicit overrides still win** through the interface: the renderer slot holds
  the concrete type's `__str__`/`__repr__` when it defines one.
- **Scope — only structs sit behind an interface today.** Interface conformance
  (D-0016) is structural over **structs** only: a tier-1 or tier-3 enum does not
  conform to an interface even when it has the methods (and a tier-1 enum is an
  unboxed integer, so it could not be the fat pointer's `data`). So #707 renders
  the concrete *structs* that can sit behind an interface; the tier-1/tier-3 enum
  renderers are exercised through the interface as struct *fields*. Whether enums
  should conform to interfaces is a separate D-0016 design question, tracked on its
  own issue — not part of this Display follow-up.
- **Still deferred:** the recursive **cycle guard** (needs a constructible cycle,
  which the supported surface still cannot produce; see the limitation above) — the
  remaining open half of #707.

## D-0125 — `char` is a distinct IR type (`Ty::Char`), fixing the `char`/`int32` render conflation (I#709)

**Decision.** Introduce `Ty::Char` as a distinct ZIR type for the Zap `char`,
instead of lowering `char` to `Ty::I32` (which it had shared with `int32`). The
distinction is purely at the IR **identity** level: `char` is still physically an
`i32` codepoint, and every behavioural path treats it exactly like `int32` —
`int_width()` is `Some(32)`, codegen maps it to the LLVM `i32` type, and
arithmetic, comparison, coercion, hashing, GC, and the collection word layout are
byte-identical. The *only* thing the distinct type buys is that the value layer
can tell a `char` apart from an `int32`, which the Display protocol (D-0124) needs.

**Why.** D-0124 shipped with a documented limitation: because `char` and `int32`
were the same IR type, the renderer could not distinguish them, so (1) a `char`
in a collection rendered as its decimal codepoint (`list[char]` → `[97, 98]`
instead of `['a', 'b']`) and (2) — symmetrically — an `int32` *scalar* or
*struct field* rendered as a *character* (because `render_value(Ty::I32)` mapped
to the char form). A contained element-tag fix (as used for `bool`, whose
`Ty::I1` is already distinct) cannot fix this: value/inference paths
(`[c for c in s]`, `[s[0], s[1]]`) see only the element type, and a blanket
`Ty::I32` → char mapping would wrongly flip `list[int32]`. The only consistent
fix is a distinct type threaded through lowering.

**What it touches.** `resolve_ty` maps `char` → `Ty::Char`; the `char` sources
(`s[i]`, `chr()`/`char()`, string iteration) yield `Ty::Char`; `elem_kind` maps
`Ty::Char` → a new `Elem::Char` (a char-tagged `i64` word — same suffixes,
read-back word, hashing, and GC as `Elem::I64`, distinguished only for
rendering, exactly mirroring `Elem::Bool`); `render_value` renders `Ty::Char`
Python-style and `Ty::I32` as a decimal; `render_elem_repr` renders an
`Elem::Char` element as a quoted char; and `print(char)` now routes through the
value renderer (so `print(s[0])` shows `H`, not `72`). Every match that treated
`char` as an integer because it was `Ty::I32` (truthiness, `heap[char]`, atomic
add/sub, module-call argument coercion) explicitly admits `Ty::Char` so
behaviour is preserved. There is still **no `char` literal** — `char` values
arise only from the runtime sources above.

**Result.** A `char` renders `'a'` in every position (scalar, struct field,
tuple element, list/set element, dict key **and** value); an `int32` renders as a
decimal everywhere. **Invariants held (regression-tested):** a `char` dict key /
set element hashes and compares byte-identically (the D-0122 `_i64` key path —
`char_dict_key_roundtrip.zap` round-trips keys built by iteration and probed via
`char()`/`chr()`/`s[i]`); `char` arithmetic/comparison/coercion and all `int32`
behaviour are unchanged except the rendering fix. Sema already distinguished
`char` from `int32` (e.g. it rejects `char + int` and `list[int64] = [s[0]]`), so
this change makes the IR agree with sema rather than inventing any new
user-visible semantics. No grammar change (GRAMMAR.ebnf untouched).

## D-0126 — stdlib `crypto`: validated asymmetric-key metadata/import + P-256 ECDSA (ES256) and Ed25519 sign/verify (I#643)

**Decision.** Extend the `crypto` module (hashing/HMAC/CSPRNG from #105/D-0056;
RSA PKCS#1 v1.5 from #628/D-0102) with a validated asymmetric-key surface for the
JWT library (zaplang-io/jwt). The supported interface is **free functions over
PEM / raw JWK components**, matching the module's existing shape — no opaque
handle, no raw OpenSSL state exposed:

- `crypto.key_info(pem) -> KeyInfo` — a new built-in **prelude value struct**
  `KeyInfo { str kind; int64 bits; str curve; bool is_private }`. `kind` is
  `"RSA"` / `"EC"` / `"Ed25519"`; `bits` is the RSA modulus size (so an RS256
  consumer can enforce ≥ 2048, RFC 7518 §3.3) or 256 for P-256 / Ed25519;
  `curve` is `"P-256"` for an EC key (`""` otherwise); `is_private` is whether
  the PEM is a private key. It validates and is the gate: an unparseable,
  unsupported (e.g. RSA-PSS, whose base id is not `EVP_PKEY_RSA`), or encrypted
  key raises a catchable `ValueError`. `KeyInfo` is built from four native
  getters exactly as `gc.stats()` builds `MemStats` (D-0058) and emits no code
  when unused; the prelude is injected on the `"key_info"` / `"KeyInfo"` needle.
- `crypto.rsa_public_key_pem(n, e)` / `p256_public_key_pem(x, y)` /
  `ed25519_public_key_pem(x)` -> SubjectPublicKeyInfo PEM `bytes`. RSA `n`/`e`
  are validated as usable public params (`n` odd and positive, `e` an odd
  integer > 1, components bounded); P-256 `x`/`y` must be exactly 32 bytes and
  lie on the curve (`EC_KEY_set_public_key_affine_coordinates` + `EC_KEY_check_key`
  reject off-curve / infinity); Ed25519 `x` must be exactly 32 bytes.
- `crypto.p256_sha256_sign(private_pem, msg) -> bytes` /
  `p256_sha256_verify(public_pem, msg, sig) -> bool` — ES256.
- `crypto.ed25519_sign(private_pem, msg) -> bytes` /
  `ed25519_verify(public_pem, msg, sig) -> bool` — pure Ed25519.

**ES256 signature encoding.** The **only** exposed ES256 representation is the
**JOSE fixed-width 64-byte `r || s`** form (RFC 7518 §3.4): each of `r` and `s`
is the 32-byte big-endian coordinate. DER `ECDSA-Sig-Value` is **never**
surfaced; it is converted internally through OpenSSL's `ECDSA_SIG` (`BN_bn2binpad`
on sign, `ECDSA_SIG_set0` + `i2d` on verify). A DER-encoded signature handed to
the verifier has length ≠ 64 and is therefore rejected (`false`), so the
JOSE-vs-DER distinction is unambiguous and needs no separate public conversion
substrate.

**Ed25519.** Pure Ed25519 over the **original message** (RFC 8032), via a
one-shot `EVP_DigestSign` with no digest — never Ed25519ph and never an implicit
SHA-256. Public keys are exactly 32 bytes; signatures exactly 64 bytes.

**Binding.** Algorithm / key-family / role binding is strict. Signing loads only
a **private** key of the exact family (a public PEM fails the private read →
`ValueError`); verification loads only a **public** key of the exact family and
returns `false` on any family / curve / length mismatch — never a panic, never a
silent reinterpretation as another primitive. Key loading never prompts on
stdin: a zero-returning passphrase callback makes encrypted keys fail
deterministically.

**Why.** The JWT library cannot enforce RS256 key sizes, separate private/public
roles, validate EC curves/points, or import public JWKs without a supported
native path; doing ASN.1/key-inspection or curve arithmetic in the library would
bypass the golden rule. OpenSSL already backs `tls` and the RSA signer, so the
bignum/ASN.1/curve work reuses it rather than reimplementing security-sensitive
primitives. Free functions (not an opaque handle) keep the surface identical to
the rest of `crypto`; JOSE-only ES256 is the fully-specified JOSE form (RFC 9864)
and the simplest unambiguous contract. JWK JSON/base64url policy stays in the
non-core library; only native key construction and cryptographic validation live
in stdlib.

**What it touches.** `crates/syntax` (the `KeyInfo` prelude struct + injection
needles), `crates/sema/src/modules/crypto.rs` (type/arity checks; `key_info`
returns `Named("KeyInfo")`), `crates/ir/src/lower/modules/crypto.rs` (result
typing, throwing classification, the `KeyInfo` struct build), the codegen
runtime-symbol declarations, and the OpenSSL-backed C in `crates/codegen/src/zaprt.c`.
Native `EVP_PKEY` objects are freed before return (no leaks); the GC `bytes`
result is the last allocation, mirroring the hash one-shots. No grammar change
(GRAMMAR.ebnf untouched). The separate RSA-wrapper key-family bug (#642) is out
of scope and untouched. Goldens (`crypto_asym`, `crypto_asym_binding`) cover
bidirectional OpenSSL/RFC known-answer interop, valid-vs-below-minimum RSA size
distinction, and the exhaustive negative matrix (wrong family/role/curve,
malformed/truncated encodings, invalid points/lengths, JOSE-vs-DER mistakes,
tampering).

## D-0127 — GC north star: "Immix++" (concurrent + generational Immix with FFI pinning) (epic #714)

**Status:** Locked

Sets the long-term direction for Zap's garbage collector. Design depth lives in
[`docs/design/gc-immixpp.md`](docs/design/gc-immixpp.md); this entry records the
locked decisions. Tracked by epic #714; the hard concurrent-evacuation piece is
deferred to #713. No code change is implied by this entry — it fixes direction.

**Locked decisions:**

1. **Immix is the one production collector.** `gc-immix` (precise, moving,
   region-based) stays the single production collector and the default. It
   evolves along a concurrency roadmap and gains a generational layer; it is
   never swapped out for another collector.

2. **Collector choice is always explicit; no implicit switching.** `--gc=boehm`
   is a documented opt-in only. The runtime never auto-swaps to Boehm (or any
   other collector) because a program uses FFI or anything else. (Consistent with
   the "one obvious way" principle; cf. the #610 close.)

3. **Latency via phased concurrent Immix (keep compaction, add concurrency).**
   The lesson imported from Go is *concurrency*, not non-movement.
   - **Phase 1 — concurrent/incremental marking** (SATB write barrier; safepoints
     and precise stack maps already exist). Marking is the long pole of the pause,
     so this captures most of the latency win; evacuation stays STW. Realistic
     near-term target (≈ G1 on Immix's substrate).
   - **Phase 2 — concurrent evacuation** (read/load barrier; ≈ Shenandoah/ZGC) is
     **deferred to #713**, pursued only if Phase-1 evacuation pauses still bite.
     Person-decade-class; design toward it, don't promise it.

4. **Generational via Sticky Immix (non-copying).** Add generational behaviour
   with sticky mark bits: **promotion = the mark/age bit staying set (no copy,
   object never moves)**; reclaim-in-place at line/block granularity. Minor-cycle
   cost scales with the young set, capturing the copying-nursery cost profile
   *without* copying — keeping Immix's reclaim-in-place edge over G1. The
   remembered-set write barrier (old→young) is designed together with the Phase-1
   SATB mark barrier (§8): pay the barrier mechanism once, serve both.

5. **FFI non-moving need = pinning + a non-moving arena, not a collector swap.**
   Objects C holds must not move while held. Solve by generalizing the existing
   #120 pin pass into a scoped user/FFI pin API plus a non-moving FFI arena
   (coordinate #539 FFI-11 / #553). **Invariant preserved in every phase: a
   pinned object is never evacuated** (the Phase-2 load barrier does not help C,
   which never executes it). FFI and the concurrency roadmap are independent
   tracks meeting only at this pin invariant; FFI ships on today's STW collector,
   not gated on Phase 2 and vice versa.

6. **Boehm = CI correctness-oracle + bring-up/FFI fallback, never a production
   peer.** Keep it in CI as an independent differential oracle (it characterized
   #223 as collector-agnostic) and as a portable fallback during new-arch/OS
   bring-up. **Explicit `--gc=boehm` only, never implicit.** **Sunset condition:**
   once Immix pinning + the FFI arena prove out and precise rooting is solid on
   all target arches, demote Boehm to dev/CI-only or retire it (its live
   maintenance cost, e.g. the #710 livelock, is what the sunset retires). Stop
   spending design budget making it a latency/throughput peer.

**Design principle (why Immix — the §6 rule).** Copying-vs-mark-region is decided
**per block by occupancy**: *opportunistic evacuation* copies only the sparse,
low-survival blocks (where copying's O(survivors) pays and defragmentation is
worth it) and marks-in-place the dense blocks (where copying would be wasted).
This beats both always-copy (G1-young, over-applies copying) and never-move
(CMS/Go, fragments). Crucially, **evacuation is never mandatory**: it is a
first-class OOM safety valve — under memory pressure the collector degrades
full evac → partial evac → **mark-only** (no to-space needed) rather than failing,
so reclamation always makes progress and defragmentation stays best-effort.

## D-0128 — The fairness-preemption monitor must not signal a worker during a gc-boehm stop-the-world (I#710, follow-up to I#223)

**Status:** Locked — a runtime synchronization decision for the conservative
(gc-boehm) collector's interaction with async fairness preemption (ticket #172).
Closes a real, reproduced multicore hang + use-after-free; no language or
observable-behavior change. Supersedes the "benign residual window" reasoning of
D-0120 with evidence.

**Context.** Under gc-boehm the #172 fairness monitor (`zap_monitor_main`,
`crates/codegen/src/zaprt.c`) runs on its own thread and, every ~10 ms, sends
`SIGURG` to any worker M that has not rescheduled; the handler
(`zap_preempt_handler`) performs an *in-signal* coroutine context switch
(`copreempt`) on the interrupted worker. bdwgc stops the world with its own
thread-suspend signal and must suspend every mutator cleanly. The monitor sent
`SIGURG` **unconditionally** — including at workers that the collector was in the
middle of suspending.

D-0120 added `g_boehm_in_stw` and made the *handler* decline to `copreempt` while
a collection is in progress, but declared the residual check→act window (the
handler observes "not stopping", then STW begins before its swap) **GC-root-safe
and benign**. I#710 proves that conclusion wrong at scale: on real 32-vCPU boxes
(aarch64 **and** x86_64), the three concurrency stress goldens
(`concurrent_queue_mpsc_coro_stress`, `concurrent_queue_mpsc_thread_stress`,
`immix_evac_coro_stress`) fail under gc-boehm at `MAXPROCS≈32-64`,
`GC_FREE_SPACE_DIVISOR=3` — as a **hang** (`main` spinning in
`GC_generic_malloc_many` with every worker parked in bdwgc's suspend handler) and
as a **queue-node use-after-free** surfacing on the consumer as
`called unwrap on an Optional.None value`. Disabling parallel marking
(`GC_MARKERS=1`) does not help; neutering the `SIGURG` send entirely makes the
coro stress run 800+ iters clean where it otherwise hangs/crashes by ~iter 100.
So the trigger is the monitor firing into a live collection, not the queue, the
scheduler, the allocator lock (#694), or parallel marking.

**Decision.** The monitor **gates the preempt signal on the STW flag**: under
gc-boehm (`#ifndef ZAP_GC_IMMIX`) it sends `SIGURG` only when
`__atomic_load_n(&g_boehm_in_stw, __ATOMIC_SEQ_CST)` is 0. Preemption is otherwise
unchanged, so a long-running coroutine is still preempted for fairness — just
never while a collection is suspending the world. This closes the hazard **at the
source** (the thread that initiates the stray signal), collapsing the exposure
from "any `SIGURG` across the whole STW duration" to the sub-microsecond window
between the monitor's gate-load and PRE_STOP_WORLD; the handler's own seq-cst
`g_boehm_in_stw` re-check (D-0120) still declines `copreempt` inside that residue,
so no in-signal stack-swap can overlap a collection. immix has no signal-based STW
(`GC_call_with_alloc_lock`/suspend are compile-time no-ops there), so its branch is
untouched and the default collector is unaffected.

**Why the monitor, not a bigger redesign.** The alternatives — making gc-boehm
preemption request-only (flag + yield at the next cooperative point) or adding a
lock-free handshake so the collector waits out an in-flight handler — are larger
and, for the handshake, unsound: `copreempt` swaps to the scheduler and never
returns to clear a per-M "in handler" flag, so a collector that waited on it would
deadlock. The monitor gate is the minimal change that removes the demonstrated
trigger while preserving the #172 guarantee; if a residual ever surfaces, the
escalation (request-only boehm preemption, accepting a fairness cost only for
pathological no-alloc/no-park loops under the non-default collector) is recorded
here as the fallback.

**Verification honesty.** Causation is box-confirmed on a 32-vCPU x86 box
(preemption-off ⇒ 800+ clean vs. hang/crash at ~iter 100 with it on); the arm
box reproduced the identical hang signature. The C runtime cannot be built on the
maintainer's authoring host (no LLVM-18/libgc; Docker unusable), so **the gated
build's 0-failure must be confirmed on a many-core box with preemption ENABLED**
(`stress.sh boehm`/`immix` and the three goldens at `MAXPROCS=32`,
`GC_FREE_SPACE_DIVISOR=3`) before this is considered verified against the live
race — the same acceptance posture as D-0117/D-0120. The three aarch64
`.skip_arch` sidecars are removed in this change on the strength of the x86
causation proof; a Graviton re-run is the maintainer's final sign-off. A new
walled-garden golden `concurrent_queue_gc_preempt_stress` (producers pushing while
forcing explicit `gc.collect()` STWs, deterministic order-independent total)
documents the intent and runs on x86 + hosted arm CI, though few-core CI cannot
deterministically trigger the race. Relates to #223 (the parent race), #694
(D-0117, the lock-free switch path), #700 (D-0120, the handler-side guard this
completes), #701 (D-0121), and #295.

## D-0129 — `except*` exception-group handling: split a group by type, bare-for-single remainder (I#605, epic #614 D13)

Zap already **raises** an aggregate `ExceptionGroup` when a `scope:` collects two
or more concurrent child failures (D-0045, SPEC §12). It could not **handle** one
declaratively — the only recourse was `except ExceptionGroup as eg` for the whole
group, with no way to route sub-exceptions by type. #605 adds Python 3.11's
`except*`, adapted to Zap's bare-for-single raising rule.

**Decision.**

- **Grammar.** `try_stmt` gains `except* <type> [as NAME]` clauses. A `try` is
  **all-`except` or all-`except*`** — mixing is rejected (`ZAP3001`). An
  `except*` clause **requires a type**; a bare catch-all `except*:` is rejected
  (`ZAP3001`). The `*` binds to the keyword (`except* E`, canonical) with or
  without surrounding whitespace on input; `zap fmt` normalizes to `except* E`.
- **Semantics.** Each `except*` clause peels the in-flight group's sub-exceptions
  matching its type (subclasses included) into a fresh sub-`ExceptionGroup`, binds
  `NAME` to that **group** (always a group, even for a single match), and runs its
  handler. **Every** matching clause runs, in source order (unlike plain `except`,
  first-match-only). A **bare** (non-group) exception is matched as a one-element
  group, so `try/except E` (single failure) and `except*` (fan-out) coexist. After
  the last clause the **unmatched remainder auto-re-raises**: nothing when empty,
  the single survivor **bare** (so a plain enclosing `except E` still catches it,
  honoring bare-for-single), or a fresh `ExceptionGroup` when two or more remain. A
  handler that itself raises replaces the group and abandons the remainder (as
  plain `except` does); `finally` still runs.
- **Representation.** The `ExceptionGroup` type is retained and now **carries its
  real sub-exception objects** — `ZapException` gains a `children` field (a
  `ZapList` of exception pointers, traced precisely), which `except*` splits by
  type and `eg.exceptions` iterates. Previously the group carried only a rendered
  message string; the children are required to partition by type id. Children are
  kept sorted by message (the existing render order), so the message,
  `.exceptions`, and goldens are deterministic regardless of scheduling.
  `eg.exceptions` surfaces the sub-exception messages as a `list[str]` for manual
  inspection, resolved off the stashed exception object exactly like `.cause`
  (#604/D-0103).

**Lowering.** The landing pad runs `begin_catch` once, binding the exception. A
runtime `zap_eg_remaining` yields a mutable working set (the group's children, or
`[exc]` for a bare exception); each clause calls `zap_eg_split` (peel matches into
a sub-group, compact the remainder in place, null when nothing matched) and runs
its handler, falling through to the **next** clause's split (not out of the
`try`). After the last clause `zap_eg_finalize_remainder` decides the re-raise
(null / single-bare / group). The one `begin_catch` is balanced by exactly one
`end_catch` on both the clean-exit and re-raise edges, and by a per-clause
`Cleanup::EndCatch` (ordered before `finally`) on any early `return`/`break`/
`raise` inside a handler — mirroring the single-`except` handler-throw path.

**Why bare-for-single remainder (vs. Python's always-a-group).** Python always
re-raises the remainder as an `ExceptionGroup`. Zap's scope raises bare-for-single
/ group-for-many (D-0045), and a single surviving sub-exception re-raised bare is
what lets a plain enclosing `except E` catch it — keeping the two handling styles
interoperable. Only a two-or-more remainder stays a group.

**Testing / verification.** sema positive + negative unit tests (mixing →
`ZAP3001`, bare `except*:` → `ZAP3001`, unknown type, all-star accepted), parser
and `zap fmt` round-trip tests, and five end-to-end goldens (routing with
`.exceptions` iteration, partial match + bare remainder caught by an outer plain
`except`, single-bare one-element group, no-match whole-group propagation,
nested `try`/`except*`). The C runtime cannot be built on the maintainer's
authoring host (no LLVM-18; Docker unusable), so the codegen + golden layer is
gated on **CI** (the host leg covers parser/sema/lowering/fmt). Part of the
CPython grammar-parity pass (epic #614, decision D13).

## D-0130 — dict/set iteration is over a key snapshot (no mutation-during-iteration error)

`for k in d` (and set iteration) iterates a **snapshot** of the container's keys
taken at loop entry (`zap_dict_keys`), in hash order (D-0056). Inserting or
deleting keys during the loop is therefore safe and never raises — it simply does
not change what the current pass sees (the snapshot still yields every key that
was present at entry). This diverges from CPython, which raises
`RuntimeError("dictionary changed size during iteration")`.

**Why.** Snapshot iteration is memory-safe and predictable, avoids
iterator-invalidation faults entirely, and fits Zap's stance that built-in faults
are catchable and behavior is defined rather than UB (D-0007). A live iterator
with a modcount guard would add per-step cost and a new failure mode for no
semantic gain over the snapshot. The cost is that a program relying on CPython's
guard to catch an accidental concurrent mutation will not see that error in Zap.

Confirmed and pinned by the epic #374 CPython differential probe
`tests/diff/probe_other_dict_mutate_iter.zap` (kept as `# diff: diverge`) and the
golden `tests/golden/dict_mutate_during_iter.zap`. Resolves the dict-mutation
item of the #374 decision batch (#743). (Decided 2026-11-07.)

## D-0131 — stdlib `crypto`: constant-time byte comparison (`crypto.constant_time_eq`, I#729)

`crypto.constant_time_eq(a, b) -> bool` returns whether two byte sequences are
equal, comparing them in time **independent of their byte contents**. Both
arguments accept `str` or `bytes` (they share the `ZapStr*` byte-data ABI);
empty inputs are valid and two empty inputs are equal. It is backed by OpenSSL's
`CRYPTO_memcmp` (already linked `-lssl -lcrypto` for `tls`/RSA, D-0102/D-0126),
which compares every byte with no early-out and no data-dependent branch — unlike
libc `memcmp`, which the compiler or CPU may short-circuit on the first differing
byte.

**Guarantee (precise).** For **equal-length** inputs the running time is
independent of the byte *contents*: a caller cannot learn through timing how many
leading bytes matched. A **length difference** is reported as a mismatch
(`false`) and the length itself is **observable** — the implementation's only
early return is on the (non-secret) length, and it **never branches on byte
contents**. In the target use case — comparing a computed HMAC/MAC against a
presented one — the digest length is a public constant, so the length channel
leaks nothing secret. What is explicitly **not** guaranteed: hiding the input
lengths, and any timing property for the surrounding allocation/marshalling
rather than the comparison itself. NUL bytes are ordinary content, never
terminators; a trailing NUL changes the length and so makes inputs unequal.

**Why.** HMAC (symmetric) signature verification must compare the computed MAC
against the presented signature without leaking, through timing, how many leading
bytes matched. In pure Zap a library can only write an XOR-accumulate loop, which
the compiler/CPU may still optimize or short-circuit; there is no language- or
stdlib-level guarantee of data-independent timing. `zaplang-io/jwt` shipped
exactly such a loop with an explicit "no constant-time guarantee" note; this
primitive lets it offer and document a genuine constant-time HMAC comparison
(unblocks zaplang-io/jwt#11 item 8). A vetted primitive (`CRYPTO_memcmp`) is
preferred over a hand-rolled loop so the guarantee does not rest on compiler
behavior. Asymmetric paths (RS256/ES256/EdDSA) verify inside OpenSSL and are
unaffected.

Registered in sema (`crates/sema/src/modules/crypto.rs`, two `str|bytes` args →
`bool`), lowered through `zap_crypto_constant_time_eq` (i64 0/1, normalized to
`i1` by `call_bool`; non-throwing — a length mismatch is `false`, never a panic),
and implemented in `crates/codegen/src/zaprt.c` alongside the other OpenSSL-backed
crypto entries. Pinned by the golden `tests/golden/crypto_constant_time_eq.zap`,
which exhaustively fixes the equality semantics (equal, same-length first/middle/
last-byte differences, length differences and prefixes, empty and single-byte
inputs, `str`/`bytes` equivalence, high bytes, embedded NULs, and a realistic
HMAC-digest comparison). **Experimental**, like the rest of `crypto`.
(Decided 2026-11-07.)

## D-0132 — stdlib `crypto`: key derivation (PBKDF2/HKDF), URL-safe tokens, and the rest of SHA-2 (I#762–I#765)

Four primitives that close the most-cited gaps from the crypto stdlib gap review
(Discussion #758, epic #761), each spanning the usual four facets — sema
(`crates/sema/src/modules/crypto.rs`), IR lowering
(`crates/ir/src/lower/modules/crypto.rs`), codegen declarations
(`crates/codegen/src/modules/crypto.rs`) and the C shim
(`crates/codegen/src/zaprt.c`) — with a golden per primitive. Batched into one
PR (maintainer decision: small, closely-related stdlib additions, one CI run).

**`crypto.pbkdf2_hmac(hash_name, password, salt, iterations, dklen=0) -> bytes`**
(I#762). PBKDF2-HMAC password-based key derivation, matching the argument order
and defaulting of Python's `hashlib.pbkdf2_hmac`. This is the first sound
password-storage primitive in the stdlib — before it, an auth/login library had
to hand-roll a KDF (forbidden by the core-library golden rule) or store something
insecure. Backed by OpenSSL `PKCS5_PBKDF2_HMAC` (already linked for `tls`/RSA, no
new dependency). `dklen == 0` means the backing hash's native digest length; a
smaller `dklen` truncates and a larger one is the standard block-expanded output.

**`crypto.hkdf(hash_name, ikm, length, salt="", info="") -> bytes`** (I#763).
RFC 5869 extract-and-expand — the standard way to turn one high-entropy secret
into one or more sub-keys (JOSE ECDH-ES, signed/encrypted-cookie schemes, key
splitting). Backed by OpenSSL's `EVP_PKEY_HKDF` derive interface. `length` must
be in `1..=255*HashLen` (else `ValueError`). An empty `salt` is replaced
explicitly with the RFC-mandated HashLen zero string so the output is identical
across OpenSSL versions regardless of their no-salt default; `info` defaults to
empty. The argument order (`length` before the optional `salt`/`info`) follows
I#763 so the common two-argument call `hkdf(hash, ikm, length)` reads naturally;
Python has no HKDF, so there is no stdlib shape to mirror.

**`crypto.token_urlsafe(nbytes) -> str`** (I#764). The single most common
web-security primitive (session IDs, CSRF tokens, reset/verification links, API
keys): `nbytes` bytes from the OS CSPRNG (the existing `zap_crypto_fill_random`
path: getentropy → /dev/urandom → BCrypt), base64url-encoded **without padding**,
mirroring Python `secrets.token_urlsafe`. The URL-safe base64 is encoded inline
in the shim over the `-_` alphabet (the general `bytes`↔base64url helper, #771,
is a separate nice-to-have and is not a blocker). The returned string is ~1.3×
`nbytes`; `nbytes == 0` is `""`.

**`crypto.sha384` / `crypto.sha224`** (I#765), one-shot (hex) **and** streaming
(`sha384_new`/`sha224_new` + `update`/`hexdigest`/`digest`), mirroring the
existing `sha256`/`sha512` surface exactly. These complete the SHA-2 family and
extend the **self-contained** FIPS 180-4 hash core in `zaprt.c` (not OpenSSL,
consistent with the existing hashes): SHA-384 runs the SHA-512 compression
function from a different IV and truncates to 48 bytes, SHA-224 runs SHA-256 from
a different IV and truncates to 28 bytes, so only new algorithm tags
(`ZAP_CRY_SHA384`/`ZAP_CRY_SHA224`), IV initializers and digest-length/block-size
entries are added — the block/update/finalize machinery is shared. `sha384`
unblocks the JOSE ES384/RS384/PS384 algorithm family in the non-core JWT library.

**Decisions.** The KDFs accept the SHA family by name — `sha1`, `sha224`,
`sha256`, `sha384`, `sha512` — matching the hashes the module already exposes;
`md5` is deliberately excluded (never appropriate for a KDF). An unknown
`hash_name` raises a catchable `ValueError`. `password`/`salt`/`ikm`/`info`
accept both `str` and `bytes` (the shared `ZapStr*` byte-data ABI), like the
existing HMAC functions. Bad numeric arguments raise `ValueError`:
`iterations <= 0` and negative `dklen` for PBKDF2, `length <= 0` or
`length > 255*HashLen` for HKDF, and negative `nbytes` for `token_urlsafe`. The
KDFs are **throwing** (lowered as `Invoke` inside a `try`); the derived key is a
fresh `bytes`/`str` value built last, after the OpenSSL objects are freed, so no
GC safepoint runs across the derive calls.

Pinned by the goldens `tests/golden/crypto_sha2_extra.zap` (FIPS/NIST SHA-384/224
KATs for `""`, `"abc"`, the 896-bit two-block message, plus streaming ==
one-shot across a chunk boundary, non-destructive finalize, and `str`/`bytes`
equivalence), `crypto_pbkdf2.zap` (RFC 6070 PBKDF2-HMAC-SHA1 cases 1/2/3/5/6 —
the 16 777 216-iteration case 4 omitted on time grounds — plus SHA-256/SHA-512
vectors from CPython, native vs explicit `dklen`, truncation/expansion, and the
error cases), `crypto_hkdf.zap` (all of RFC 5869 Appendix A A.1–A.7 plus a
SHA-512 vector, empty-vs-non-empty salt, and the length bounds), and
`crypto_token_urlsafe.zap` (unpadded base64url length for several `nbytes`, a
URL-safe alphabet with no padding, a clean round-trip through
`base64.urlsafe_decode`, distinctness, and the negative-`nbytes` error). The
nice-to-have follow-ups (#766 streaming HMAC, #767 `randbelow`/`choice`, #768
RSA-PSS, #769 extra ECDSA curves, #770 SHA-3/BLAKE2, #771 hex/base64url helpers)
and the out-of-scope decisions (#772–#775) remain tracked on epic #761.
**Experimental**, like the rest of `crypto`. (Decided 2026-11-08.)

## D-0133 — stdlib `crypto`: streaming HMAC, `randbelow`, SHA-3/BLAKE2, RSA-PSS + RS384/512, ECDSA P-384/P-521, and hex/base64url helpers (I#766–I#771)

The six **nice-to-have** follow-ups of the crypto gap-review epic #761
(Discussion #758), batched into one PR (maintainer decision). Each spans the
usual facets — sema, IR lowering, codegen declarations, `zaprt.c` — with a
golden; the encoding helpers add no C. These round out the demand-shaped
`crypto` surface into deliberate families; the essential four shipped in D-0132.

**Streaming HMAC (#766).** `crypto.hmac_new(hash_name, key) -> bytes` (an opaque
handle), `crypto.hmac_update(h, data)`, `crypto.hmac_hexdigest(h) -> str`,
`crypto.hmac_digest(h) -> bytes` — the incremental counterpart to the one-shot
`hmac_sha256`/`hmac_sha512`, mirroring the streaming-hash handle exactly
(non-destructive finalize; a handle may be digested more than once and keeps
accepting updates). Implemented over the existing self-contained HMAC core: the
handle is a pointer-free `zap_hmac_ctx` living inline in a GC `bytes` buffer
(kept fed with `ipad || data`, with the `opad` retained for finalize), so the
precise collector traces and frees it with no leak. Supports the SHA family the
hash core implements (`sha1`/`sha224`/`sha256`/`sha384`/`sha512`); an unknown
name raises `ValueError`.

**`crypto.randbelow(n) -> int` and `crypto.choice(seq) -> T` (#767).**
`randbelow` is a uniformly random integer in `[0, n)` from the OS CSPRNG,
rejection-sampled to avoid modulo bias (mirrors Python `secrets.randbelow`);
`n <= 0` raises `ValueError`. `choice(seq: list[T]) -> T` returns a uniformly
random element of a list, element-generic over `T` (mirrors `secrets.choice`).
**Decision:** `choice` reuses the exact mechanism already proven by
`random.choice` — sema returns the list's element type `T`, and the lowerer draws
a CSPRNG index (`zap_crypto_list_index`, which reuses `randbelow`'s unbiased
sampling) and then reads it with the list's typed element getter
(`zap_list_get_*`), the same lowering as `l[i]` — so no new generic machinery is
introduced. An empty list raises a catchable `ValueError`.
[The #1814 update](decisions/stdlib/1814-random-parity.md) gives both choice
functions value-copy semantics. The crypto form accepts a concrete `list[T]`.
The random form also accepts other indexed sequences and raises `IndexError`
when they are empty.

**SHA-3 and BLAKE2 (#770).** `crypto.sha3_256`/`sha3_512`/`blake2b`/`blake2s`,
one-shot hex. **Decision (the issue's open question):** these come from OpenSSL
`EVP_Digest` rather than a hand-ported Keccak/BLAKE2, so — unlike the
self-contained SHA-1/2 + MD5 core — these specific hashes depend on OpenSSL
(already linked). **One-shot only** in this cut: the streaming handle model
stores a pointer-free context inline in a GC buffer, which an opaque
`EVP_MD_CTX*` cannot do without a finalizer, and no consumer needs streaming
SHA-3/BLAKE2 yet; streaming is deferred rather than introducing a leaking or
finalizer-bearing handle. BLAKE2b defaults to 512-bit and BLAKE2s to 256-bit,
matching Python `hashlib` defaults.

**Streaming deferral superseded by [#795](decisions/stdlib/795-scoped-digests.md).**
The streaming constructors use `with`-bound OpenSSL contexts.

**RSA-PSS and larger PKCS#1 v1.5 (#768).** `crypto.rsa_pss_sha256_sign`/`_verify`
(+ `_sha384_`/`_sha512_`) for RSASSA-PSS, and `crypto.rsa_sha384_sign`/`_verify`
+ `rsa_sha512_*` for PKCS#1 v1.5 RS384/RS512. OpenSSL `EVP_DigestSign`/`Verify`
with `EVP_PKEY_CTX_set_rsa_padding`; for PSS the salt length is the digest length
(`RSA_PSS_SALTLEN_DIGEST`) and MGF1 uses the same hash (the JOSE convention).
Same contract as the existing RSA entries (#642): an ordinary RSA key is required
(RSA-PSS-only keys stay excluded), signing raises `ValueError` on failure,
verification is a plain boolean. PSS signatures over one message differ (random
salt) yet all verify; RS384/RS512 are deterministic.

**Additional JOSE ECDSA curves (#769).** `crypto.p384_sha384_sign`/`_verify`
(ES384, JOSE 96-byte `r||s`), `crypto.p521_sha512_sign`/`_verify` (ES512, 132
bytes — P-521's 521-bit coordinates round up to 66 bytes each), and
`crypto.p384_public_key_pem`/`p521_public_key_pem` (validated JWK x/y import).
The same validated path and DER↔JOSE fixed-width conversion as P-256 (#643),
generalized over (curve NID, coordinate width, digest); DER is never surfaced;
`key_info` already reported these curves. Wrong-curve keys raise on sign and
verify `false`; off-curve / wrong-length coordinates are rejected on import.

**Encoding helpers (#771).** `crypto.hex(data) -> str` (lowercase, like Python
`bytes.hex()`), `crypto.unhex(s) -> bytes`, `crypto.b64url_encode(data) -> str`
(unpadded, URL-safe `-_`), `crypto.b64url_decode(s) -> bytes` (padding optional).
**Decision on placement:** the language already has `hex` and `base64` modules
with exactly this functionality, so these are thin `crypto`-namespace aliases
that lower to the existing `zap_hex_encode`/`zap_hex_decode`/`zap_base64_encode`
(urlsafe, no padding)/`zap_base64_decode` runtime — **no new C** — surfacing them
where a caller holding a digest as `bytes` expects them (the gap flagged by the
raw-HMAC work #153). `unhex`/`b64url_decode` raise a catchable error on malformed
input; `hex`/`b64url_encode` never throw. The
[Base-N decision (#1923)](decisions/stdlib/1923-base64-parity.md) specifies the
current decoder validation and `ValueError` contract.

Across both KDF-family decisions (D-0132, D-0133) the KDFs/HMAC accept the SHA
family by name and reject unknown names and bad arguments with catchable
`ValueError`; `str` and `bytes` are interchangeable. Pinned by the goldens
`crypto_hmac_stream.zap`, `crypto_randbelow.zap`, `crypto_hash_families.zap`,
`crypto_rsa_pss.zap`, `crypto_ecdsa_curves.zap`, `crypto_encoding.zap`, and
`crypto_choice.zap` (NIST SHA-3 / reference BLAKE2 KATs; RFC 4231 HMAC via the
streaming path; RS384/RS512 fingerprints and OpenSSL-produced PSS/ECDSA
signatures verified for interop; JOSE signature widths; role/family/curve
binding; encoding round-trips and malformed-input rejection; `choice` membership,
single-element determinism, full-coverage over many draws, element-generic str
lists, and the empty-list raise). The out-of-scope decisions (#772 AEAD, #773
X.509/TLS, #774 PK-encryption/DH, #775 scrypt/Argon2) remain tracked on epic
#761. **Experimental**, like the rest of `crypto`. (Decided 2026-11-08.)

## D-0134 — stdlib `crypto`: dispositions for the remaining gap-review items (I#772–I#775)

Epic #761's gap review (Discussion #758) flagged four items as explicit in/out
decisions rather than silent omissions. All four are now decided.

**`scrypt` — accepted (I#775).** `crypto.scrypt(password, salt, n, r, p, dklen=64)
-> bytes`, OpenSSL `EVP_PBE_scrypt`, mirroring Python `hashlib.scrypt` (positional
rather than keyword-only args; `dklen` defaults to 64). `n` must be a power of two
greater than 1, `r`/`p`/`dklen` must be positive, and OpenSSL's memory limit is
its default (≈32 MiB, so e.g. `n=16384, r=8, p=1` is fine); a bad parameter or a
derivation failure raises a catchable `ValueError`. `pbkdf2_hmac` (#762) having
landed was the stated prerequisite. Pinned by `crypto_scrypt.zap` with the RFC
7914 §12 KATs. **Argon2 — deferred:** it is not in OpenSSL's stable API across the
versions we target and would pull a new dependency, so it waits on its own
dependency decision; revisit only with a concrete driver.

**AEAD symmetric encryption — accepted, implementation to follow (I#772).**
`crypto.aes256gcm_encrypt`/`_decrypt` and `crypto.chacha20poly1305_encrypt`/
`_decrypt` over OpenSSL `EVP_*` (`EVP_aes_256_gcm` / `EVP_chacha20_poly1305`).
**Decision:** accept now rather than defer — AEAD is the universal building block
the first encryption-shaped consumer (JWE, signed/encrypted session cookies,
secrets-at-rest, AWS SSE-C) will need, OpenSSL is already linked, and pre-shipping
it removes the precise "gap discovered mid-feature" failure this epic exists to
correct. #772 stays open as the `M` implementation tracker (NIST GCM + RFC 8439
KAT goldens); not scheduled in this change.

**X.509 / TLS — out of `crypto` (I#773).** Certificate parsing, chain validation
and TLS context configuration stay owned by the `net`/`https`/TLS surface, where
OpenSSL `SSL_*` is already reached directly in the runtime — mirroring Python's
`ssl`-vs-`hashlib` split. A future parsing-only need (read a cert's subject/expiry
without a handshake) files against the net/TLS area, not `crypto`.

**Public-key encryption + raw key agreement — out of `crypto` (I#774).**
RSA-OAEP/PKCS#1 encryption, ECIES, and raw ECDH/DH stay out. `crypto` exposes
asymmetric **sign/verify** (JOSE/JWT, CloudFront drivers); there is no driver for
public-key *encryption*. The one realistic future need — ECDH-ES for JWE — is
better served by a **scoped** ECDH primitive plus the existing `hkdf` (#763),
added only inside a concrete JWE/ECDH-ES effort (which would also activate the
AEAD above).

**Experimental**, like the rest of `crypto`. (Decided 2026-11-08.)

## D-0135 — stdlib `crypto`: AEAD symmetric encryption (AES-256-GCM, ChaCha20-Poly1305, I#772)

Implements the AEAD surface accepted in D-0134. Four free functions over OpenSSL
EVP, mirroring the shape of Python's `cryptography` `AESGCM`/`ChaCha20Poly1305`:

```
crypto.aes256gcm_encrypt(key, nonce, plaintext, aad="") -> bytes    # ciphertext || tag
crypto.aes256gcm_decrypt(key, nonce, ciphertext, aad="") -> bytes   # raises on tag mismatch
crypto.chacha20poly1305_encrypt(key, nonce, plaintext, aad="") -> bytes
crypto.chacha20poly1305_decrypt(key, nonce, ciphertext, aad="") -> bytes
```

**Shape decisions.** The **key is 32 bytes** (AES-256 / ChaCha20 are both
256-bit) and the **nonce is 12 bytes** (96-bit — the GCM standard IV and the
RFC 8439 IETF ChaCha20-Poly1305 nonce); a wrong length raises `ValueError`. The
**16-byte tag is appended to the ciphertext** (`output = ciphertext || tag`),
matching the `cryptography` convention, so a caller passes the whole blob back to
decrypt. `aad` is optional (defaults to empty). `key`/`nonce`/`plaintext`/`aad`
accept `str` or `bytes`; results are binary `bytes`.

**Authenticated-decryption contract.** Decrypt verifies the tag *before*
returning: a ciphertext shorter than the tag, or any tampering of
ciphertext/tag/AAD/nonce or a wrong key, raises a catchable `ValueError` — it
**never returns unauthenticated plaintext**. Backed by OpenSSL
`EVP_aes_256_gcm` / `EVP_chacha20_poly1305` with `EVP_CTRL_AEAD_SET_IVLEN` /
`GET_TAG` / `SET_TAG` (already-linked `-lssl -lcrypto`, D-0102/D-0126).

**Nonce management is the caller's responsibility** (as in `cryptography`): a
`(key, nonce)` pair must never repeat for GCM/Poly1305. A random 12-byte nonce
from `crypto.random_bytes(12)` is the intended idiom; a nonce-management helper
is out of scope here. Pinned by `crypto_aead.zap`: the NIST AES-256-GCM
zero-key/nonce tag vector, the RFC 8439 §2.8.2 ChaCha20-Poly1305 vector,
round-trips with/without AAD, and the authentication-failure + length-validation
paths. **Experimental**, like the rest of `crypto`. (Decided 2026-11-08.)

## D-0136 — stdlib `crypto`: private-key PEM builders from private JWK components (I#778)

The symmetric counterpart to the public-key PEM builders (#643, D-0126): import a
**private** JWK and emit an unencrypted PKCS#8 `BEGIN PRIVATE KEY` PEM, so a
downstream library can do private-JWK *signing* without hand-rolling ASN.1/DER
(forbidden by D-0126 — all key construction goes through OpenSSL).

```
crypto.rsa_private_key_pem(n, e, d, p, q, dp, dq, qi) -> bytes
crypto.p256_private_key_pem(d) -> bytes        # 32-byte scalar; public point derived
crypto.ed25519_private_key_pem(d) -> bytes     # 32-byte seed
```

**Shape & validation.** All components are `str`/`bytes` big-endian octets, as the
public builders already take `n`/`e` and `x`/`y`. OpenSSL does every check: RSA is
assembled from the full CRT set and run through `RSA_check_key` (`p·q == n`,
`e·d ≡ 1`, and the CRT exponents/coefficient), so an inconsistent set raises
`ValueError`; P-256 takes just the scalar `d`, validates `1 ≤ d < n`, derives the
public point `d·G` and runs `EC_KEY_check_key`; Ed25519 takes the 32-byte seed via
`EVP_PKEY_new_raw_private_key`. A malformed/out-of-range component raises a
catchable `ValueError`, mirroring the public builders. Output is PKCS#8 via
`PEM_write_bio_PrivateKey`. Unblocks private-JWK signing in the `jwt` library
(zaplang-io/jwt#11 item 9), the same stdlib-first pattern as #729→#757. Pinned by
`crypto_private_key_pem.zap` (build → `key_info` → sign/verify round-trip against
the public PEM, plus malformed-component rejection). **Experimental**, like the
rest of `crypto`. (Decided 2026-11-08.)

## D-0137 — `float64` as a collection VALUE: dict values, heap & channel elements (I#800, Phase 1)

> ⚠️ AMENDED by D-0138 (2026-11-09): the Phase-2 float **dict-key / set-member**
> ruling landed as **reject-`NaN`** (canonicalize `-0.0`→`+0.0`, raise a catchable
> `ValueError` on `NaN`), **not** the canonicalize-`NaN` ruling tentatively
> *recommended* in the "Still unsupported (deliberately)" note below (which also said
> the ruling "will be recorded here" — it was recorded in D-0138 instead). The
> value-position rules in this entry (dict values, heap/channel elements) still stand.
> See D-0138.

`float64`/`float` is now a first-class *value* in a dict value, a heap element,
and a channel element — the value positions that need no hashing. This extends
`list[float]` (I#569, D-0100) to the remaining containers whose element is only
*stored* (dict value, channel) or *ordered by value* (heap), lifting the `ZAP4027`
guard for those shapes:

```
dict[str, float64]   d = {}      # float VALUE — OK
dict[int64, float64] t = {1: 1.5}
heap[float64]        h = heap[float64]()      # cmp="min"/"max"
channel[float64]     c = channel[float64](n)
```

Like `list[float]`, every float element reuses the **uniform 8-byte collection
word** by reinterpreting the `double`'s bits (`zap_f64_bits`/`zap_f64_from_bits`);
floats are not GC pointers, so the dict `val_ptr` / channel `elem_ptr` stay `0`
and precise GC never follows them. New typed runtime entry points carry the
`double`: `zap_dict_{set,get}_{i64,str,fn}_f64` + `zap_dict_values_f64`;
`zap_heap_{push,pop,peek}_f64`; `zap_chan_{send,recv}_f64`. The element kind
`Elem::F64` is admitted in these value positions through `value_elem_kind` in
lowering; dict **keys** and set **members** still go through `elem_kind` and keep
rejecting floats.

**Heap ordering of floats.** A `heap[float64]` orders by IEEE value under a
documented **total order** (`zap_f64_total_cmp`): `-0.0` and `+0.0` tie, and
**every `NaN` sorts as greater than all non-`NaN` values** (so in a min-heap a
`NaN` drains last, in a max-heap first). Defining NaN's position is required —
IEEE `<`/`>` leave it unordered, which would break the heap invariant — so this
is a conscious ruling, not an accident of the comparator.

**Still unsupported (deliberately):**

- **Float dict KEYS and set MEMBERS** (`dict[float64, _]`, `set[float64]`) need a
  hashing + equality ruling on `NaN` (`!= itself`) and the `-0.0 == 0.0` pair.
  Because Zap floats are value words with no object identity, Python's
  identity-based `NaN` dict behaviour cannot be reproduced, so the ruling is a
  genuine design choice staged as **I#800 Phase 2** (keep raising `ZAP4027` until
  then). The recommended ruling — canonicalise `-0.0 → +0.0` and all `NaN` bit
  patterns to one canonical `NaN`, then hash/compare by the canonical 64 bits —
  will be recorded here when the maintainer decides.
- **`f32`/`float32` collection elements** anywhere remain deferred (ticket #49).
- **bigint / complex** collection elements remain rejected by the sibling guard
  (`ZAP4024`), unrelated to this change.

Verified by the `dict_float_value`, `heap_float`, and `channel_float` goldens
(full-codegen + ARM CI), host sema coverage (`float_value_collections_ok`,
`floating_collection_slots_are_diagnosed`, `bigint_complex_collection_elements_still_rejected`),
and host lowering coverage (`crates/ir` `float_collection_tests`). (Decided
2026-11-08.)

## D-0138 — `float64` as a dict KEY and set MEMBER: reject-NaN semantics (I#803, I#800 Phase 2)

`float64`/`float` is now a first-class **dict key** and **`set` member**,
completing I#800 — the hashed positions D-0137 deferred pending a ruling on `NaN`
and `-0.0`:

```
dict[float64, str] prices = {}   # float KEY — OK
set[float64]       seen   = set()
```

**Equality / hashing ruling (reject-NaN).**

- **Finite floats:** a float key/member is canonicalised **`-0.0 → +0.0`** before
  it is stored, hashed, or compared, so `0.0` and `-0.0` collide to a single
  key/member (Python `==` parity). After canonicalisation a float's IEEE bits are
  hashed and compared as a plain `i64` word (`KEY_I64`): with `-0.0` collapsed and
  `NaN` excluded, float equality **is** bit-equality, so the existing integer-key
  hash/probe machinery is reused unchanged — no new keykind, no per-element
  comparator.
- **`NaN`:** **rejected at runtime** on *any* use as a dict key or set member —
  insert, lookup (`d[k]`), membership (`in`), and `del d[k]` each raise a
  **catchable `ValueError`** (`zap_panic_typed(ZAP_EXC_VALUE_ERROR, …)`, the same
  mechanism as float division-by-zero and negative shift counts), with the message
  `"NaN cannot be used as a dict key"` / `"NaN cannot be used as a set member"`.
  There is **no** silent `NaN` slot and it is **not** a process abort.

**Rationale.** Python's `nan != nan` dict behaviour relies on *object identity* —
a `nan` inserted under one object is findable only via that same object. Zap
floats are value words with no identity, so replicating it would leak an
unreachable, unremovable entry on every `nan` insert. Rejecting `NaN` keeps the
hashed positions total and well-defined. Under the longer-term capability/bounds
framing (Discussion I#801) this is simply the `Hashable`/`Equatable` semantics of
`float64`.

**Mechanism.** The canonicalise-and-reject step is a single runtime helper
(`zap_f64_key_word`) shared by every float key/member entry point:
`zap_dict_{set,get}_f64_{i64,ptr,f64}`, `zap_dict_{del,contains,keys}_f64`, and
`zap_set_{add,contains}_f64`. The key travels as a `double` and the stored word is
its canonical bits; `key_ptr`/`elem_ptr` stay `0` (a float is not a GC pointer).
Lowering now classifies a `Ty::F64` key/member as `Elem::F64` directly in
`elem_kind` (its `val_suffix`/`key_suffix` are already `f64`), so with D-0137's
value positions `float64` is admitted in **every** collection position; only
`f32`/`float32` (ticket #49) and bigint/complex (`ZAP4024`) stay rejected.

**Sets have no element removal** today (`set` supports construct / `add` / `in` /
iterate / `len`), so the `NaN`-on-delete rule is exercised through the dict `del`
path; it applies to a future `set.discard`/`set.remove` by construction (same
helper).

Verified by the `dict_float_key` and `set_float_member` goldens (construct,
insert, read-back, update, `del`, `-0.0`/`0.0` collision, `NaN` rejection caught
via `try/except ValueError`, iteration), host sema coverage
(`float_key_member_collections_ok`, the trimmed `floating_collection_slots_are_diagnosed`
f32-only negatives, `bigint_complex_collection_elements_still_rejected`), and host
lowering coverage (`crates/ir` `float_collection_tests`). (Decided 2026-11-09.)

## D-0139 — Capability/bounds model for collection-element typing: adjectival capabilities, interface refinement, conditional auto-derivation (RFC #801, epic #812)

**Status:** Locked — master record for RFC [#801]; implemented across epic #812
(this entry is its foundation, issue #805). Rationale and the full round-by-round
discussion live on Discussion #801; the normative model is here.

### The model: existing interfaces as container bounds, not a new type system

What a built-in collection requires of its element — a `dict` key must hash and
compare, a `heap` element must order, a `set` member must hash — is expressed as a
**bound on compiler-known structural interfaces**, reusing the D-0047 machinery
(`__eq__` / `__cmp__` / `__hash__`, structural and compile-time-checked per
D-0016) that already doubles as a generic bound (D-0017/D-0064, `def sum[T: Add]`).

This is a **unification, not a new type system.** It replaces the separate,
hand-maintained enumerated element-type guards (`check_numeric_container_type` /
`check_float_container_value`, `ZAP4024`/`ZAP4027` in `crates/sema/src/lib.rs`)
with the one interface-as-bound mechanism the user-struct half already uses. The
user-facing surface added by the whole epic is exactly **one** new primitive:
interface refinement (`interface X: Y`, issue #806); everything else is wiring the
existing checker to the existing interfaces.

### Capability vocabulary — the adjectival family

The capability (bound) names are the **adjectival `-able` family**, matching
Python's `collections.abc.Hashable` and reading as English in a bound
(`[K: Hashable]`):

| Capability   | Contract (D-0047 dunder)         | Refines      |
|--------------|----------------------------------|--------------|
| `Equatable`  | `__eq__(self, other) -> bool`    | —            |
| `Hashable`   | `__hash__(self) -> int`          | `Equatable`  |
| `Comparable` | `__cmp__(self, other) -> int`    | `Equatable`  |

- **`Comparable` is the single total-order name.** The RFC's first draft listed
  both "Orderable" and "Comparable"; they collapse to **`Comparable`**. "Orderable"
  is retired — do not use it in new docs, comments, diagnostics, or code.
- **`Hashable` and `Comparable` both refine `Equatable`** (the mechanism is #806):
  - `Hashable: Equatable` because the Hashable *contract* is defined relative to
    equality — the `a == b ⟹ hash(a) == hash(b)` invariant (D-0047) is meaningless
    without `Equatable`. No sound consumer needs hash-without-equality *at the
    bound level*; hash-only use (bloom filters, hash-sharding, sketches) takes a
    hash *function*, not the `Hashable` bound.
  - `Comparable: Equatable` is free — in Zap a single `__cmp__` yields equality at
    `__cmp__ == 0`, so a `Comparable` type is `Equatable` with zero extra code.
- Because refinement carries the supertype, a **single bound suffices** for every
  collection shape: `dict`/`set` key = `Hashable` (which pulls in `Equatable`),
  `heap` element = `Comparable` (which pulls in `Equatable`). Zap therefore needs
  **neither bound conjunction (`T: A + B`) nor union (`T: A | B`)** for these
  cases; both stay out (conjunction remains the deferred follow-up it already was;
  `|` would be disjunction — the wrong operation and separately unwanted).

### `Storable` is compiler-internal, not a user-facing capability

"Can the runtime hold a slot of `T` (a slot representation + a GC trace map)" is
**representation readiness**, not a semantic capability a type *provides*, and it is
**never exposed to the programmer.** No user-writable type can fail it for a
permanent reason — value structs and scalars are stored **inline** (so a
"Referenceable" rename would be wrong), and function values are genuine
first-class values (D-0067), not "a verb" needing a special capability. The only
things not yet storable in a collection are **built-in scalars whose slot is not
yet lowered** — `f32`/`float32`, `bigint`, `complex` — and those are an honest
**"not-yet-lowered" diagnostic (a representation gap), not a type law.** The stale
`ZAP4027`/`#49` wording that framed `f32`-in-container as a type rule is corrected
when the guards are converted (issue #807); the `#800`/`#803` `float64` rulings
(D-0137/D-0138) are the `Hashable`/`Equatable` semantics of `float64` under this
framing and are preserved.

### Auto-derivation of `Equatable` + `Hashable` for value aggregates

- **Value structs (D-0051) and tuples (D-0049) auto-derive `Equatable` *and*
  `Hashable`, conditionally and overridably** (Swift-style conditional synthesis):
  a value aggregate is `Equatable`+`Hashable` **iff every field/element is.** A
  non-conforming field (e.g. a mutable `list`) simply makes the aggregate
  non-`Hashable`, producing an **actionable error at the point of use, never a
  silent slot** — self-protecting against the mutable-key footgun, exactly as
  Python makes a tuple-containing-a-list unhashable.
  - Float fields inherit the #803 reject-`NaN` / canonicalize-`-0.0` semantics for
    free.
  - **Override is all-or-nothing:** hand-writing `__eq__` *or* `__hash__`
    suppresses synthesis of the whole pair; the existing Eq-without-Hash guard
    (D-0047) keeps the two consistent.
- **`Comparable` stays explicit** (`@derive`, lexicographic by declaration order):
  a total order is a *choice*, not inherent — Swift and Rust likewise do not
  auto-synthesize it. Auto-`Comparable` is reserved for types with a *canonical*
  total order (tier-1 enums, below).
- **Reference structs (D-0023) stay explicit** for all of these: identity is their
  Python default, and value-equality is a conscious opt-in.
- This **changes pre-1.0 behavior**: value-struct keys today require an explicit
  `@derive`. The explicit form stays valid (now redundant). Implemented in #808.

### Enums

- **Tier-1 enum** (all bare constants, unboxed int, D-0018): `Equatable` and
  `Hashable` are **intrinsic** (backing-value identity, non-overridable; repeated
  values are aliases per D-0018). `Comparable` is **auto by backing int**, and
  **overridable** via `__cmp__` — an override may reorder members but must stay a
  strict total order over distinct members (no ties, or it would break intrinsic
  equality). This is the canonical-total-order case that earns auto-`Comparable`.
- **Tier-3 enum** (data-carrying, tagged value aggregate, D-0018/D-0046): same rule
  as a value struct — `Equatable`/`Hashable` auto-conditional on the payload
  fields; `Comparable` explicit (tag-then-fields). Implemented in #809.
- **Decoupled from #731.** Enum-as-container-element needs only that the compiler
  *knows* these capabilities intrinsically — **not** interface *conformance*.
  Enum→interface *value* (#731) is a separate Full-OO feature the capability model
  does not depend on.

### `Repr` is a separate category (display protocol), automatic + total + overridable

`Repr`/`Display` (D-0124) is **not** a membership capability and keeps its noun
name. Every type gets an **automatic, total, overridable** `__repr__` (Java
`toString` model): the default is a **structural field-form, never an address**
(the precise GC moves objects), and `__str__` falls back to `__repr__`. This
retires the old `str(struct)` rejection. `Repr` is independent of refinement and
of #806 — it can land any time after this record (issue #810).

### User-defined generic containers (issue #811, closes the epic)

The capability vocabulary is usable as a **bound on a user generic container's
type parameter**, exactly as on the built-ins — `struct BST[K: Comparable, V]`,
`struct HMap[K: Hashable, V]` — with no new surface (it reuses the D-0017/D-0064
`[T: Iface]` bound syntax). This makes the model uniform across built-in and user
containers:

- **Checked at instantiation.** A concrete type argument satisfies a capability
  bound by the *same intrinsic rule* a built-in element position uses: scalars,
  `str`/`bytes`, `float` and tier-1 enums satisfy all three; a `value struct` /
  tier-3 enum satisfies `Equatable`/`Hashable` by its auto-derive (#808/#809) or a
  declared dunder set, and `Comparable` only with an explicit `__cmp__` /
  `@derive(Ord)` (ordering is never auto); a reference struct never auto-derives;
  mutable collections (`list`/`dict`/`set`/`heap`/`channel`) and `bigint`/`complex`
  satisfy none. A non-satisfying argument is a compile error that **names the
  capability and the blocking reason** — for a value aggregate, the offending
  field — never symptom-level wording. Enforced in monomorphization (one re-derived
  rule for built-in and user containers alike), the same place the I#164 interface
  bounds are checked.
- **Body may use the bound.** Inside a method of a bounded generic type, the
  capability's methods (and its refined supertypes') resolve on a value of the
  bounded type parameter — the user-container counterpart of the bounded-free-
  function body check (static dispatch after monomorphization; a method's own
  type parameter of the same name shadows the enclosing one). Calling a method the
  bound does not provide is rejected at definition.
- **Explicit dunder calls on intrinsic instances (I#820, resolved).** Calling a
  capability dunder *by name* (`k.__cmp__(x)`, `k.__eq__(x)`, `k.__hash__()`) on a
  value of a bounded type parameter lowers for **every** type the capability
  admits, not only user types that carry the method symbol: when the parameter is
  monomorphized to a scalar / `char` / tier-1 enum / `float` / `str` / `bytes`, the
  dunder lowers to the same primitive the operator surface (`<`, `==`) and the
  dict/set key path already emit (three-way `zap_str_cmp` / integer compare /
  `FCmp`; `zap_i64_hash` / `zap_str_hash` / the `#803` float key word). So the
  method and operator surfaces agree for every type a capability admits. (This
  closed a pre-existing I#164 limitation that also affected bounded free
  functions.)

### Scope wall and cost

- **Container-element typing only.** The framework does **not** extend to
  primitive/operator semantics. There is **no `Numeric` meta-capability**;
  `NaN`/`-0.0` treatment stays inside `float64`'s concrete implementation, never
  "owned" by a capability. The existing D-0047 operator bounds (`def f[T: Add]`)
  predate this and are unaffected.
- **Zero runtime cost:** every capability check is compile-time only (monomorphized
  static dispatch, D-0064). Operation-inherent costs (the `NaN` guard, `-0.0`
  canonicalization) exist regardless of how they are framed.

### Relationship to D-0047 `@derive` tokens

D-0047's `@derive(Eq, Ord, Hash, Repr)` generators are the *derivation* surface;
`Equatable`/`Hashable`/`Comparable` are the *bound/capability* surface, and
`Ord` is the derive-token spelling of the `Comparable` order. The two surfaces
describe the same underlying structural interfaces; aligning the derive-token
spellings with the adjectival family (if at all) is a pre-1.0 ergonomic follow-up
tracked with the user-facing-surface work (#811), **not** part of this record —
`@derive(Eq, Ord, Hash, Repr)` stays valid throughout the epic.

### Epic #812 sequencing

`#805 (this record) → #806 (interface refinement — keystone) → { #807 guard
conversion, #808 → #809 auto-derive + enums, #810 Repr } → #811 user-facing
containers + diagnostics`, run serially (sema-heavy; parallel work would churn
CI). Nothing past #806 begins until it lands; #810 (Repr) is independent of #806.

(Decided 2026-11-09. Refs: Discussion #801 (RFC + three resolved-positions
rounds), D-0047, D-0016, D-0017/D-0064, D-0051, D-0049, D-0018/D-0046, D-0124,
D-0137/D-0138.)

## D-0140 — Shared-mutation safety: no-UB guarantee via always-on guards; no CAS-by-default; `--race` stays opt-in; mutable globals must be shareable
**Status:** Locked

The light concurrency model (D-0112) admits unsynchronized shared mutable state;
D-0113 (`@shareable` + the `ZAP5125` lint) is its *static* diagnostic and D-0114
(`--race`) its *dynamic* one. This entry settles the question those two left
open: **what is Zap's memory-safety contract for built-in collections under
concurrent access, and how is it delivered** — without a GIL, and for code
ported from Python that unconsciously relied on GIL-implied atomicity (a shared
`list.append`/`dict` write that CPython serialized for free).

The framing that drove the decision: the GIL was never really a design choice —
it is the bill for CPython's non-atomic reference counting and a refcount-
exposing C ABI, and over 30 years it silently became an *unwritten correctness
contract* that both C-extension authors and pure-Python authors depend on
without it being in any spec. Zap must not recreate that trap in mirror image:
an implementation artifact that provides an undocumented guarantee becomes a
de-facto spec you can never remove.

### Decision 1 — Keep the collection tiers; **no CAS-by-default**

Built-in `list`/`dict`/`set` stay **sequential and single-thread-optimal**;
lock-free/CAS structures stay **opt-in** (`concurrent.Counter`/`Queue`, the
`@shareable`-carrying types). Making every built-in a CAS structure by default
was rejected as the worst of three worlds:

- **Permanent single-thread tax.** ~99% of (especially Python-ported) code is
  single-threaded; a CAS append is a barrier'd retry loop even for one coroutine.
  That is precisely CPython free-threading's single-thread regression — baked in,
  and unlike CPython's, not removable by a build flag. It directly undercuts
  Zap's reason to be AOT-compiled.
- **It silently degrades sequential semantics.** Lock-free collections cannot
  cheaply promise exact `len`, coherent/ordered iteration, or Python's
  insertion-order `dict` — so it would weaken the guarantees *all* code relies on
  to serve the concurrent minority.
- **It does not even fix the target bug.** `counts[k] = counts.get(k, 0) + 1` is
  still a lost-update race under a *perfect* concurrent dict (two linearization
  points), exactly as it was never safe under the GIL. Maximum cost, residual
  incorrectness.

### Decision 2 — The no-UB guarantee rides on cheap **always-on guards**, in every build

Zap is a GC'd, memory-safe runtime (Java/Go family, not C). It therefore makes a
crisp, **shippable, release-build-inclusive** promise:

> **A data race in Zap can never corrupt memory or produce an out-of-thin-air
> value.** Structural-mutation races fail fast with an explicit error in every
> build; all other races are logic bugs, caught by `--race` at test time.

Two mechanisms, split by where the danger actually is:

- **Scalars and pointers — safe for free.** On the supported targets (x86-64,
  aarch64) an aligned machine-word load/store is atomic in hardware, so a raced
  read of an `int64`/pointer global yields a **stale** value, never garbage
  (the Java-memory-model guarantee). No instrumentation; no cost.
- **Multi-word structural mutation — a cheap always-on guard.** Growing a `list`
  updates `{ptr, len, cap}` non-atomically; a concurrent `append` can tear that
  into a use-after-free on the old backing array (a genuine segfault, strictly
  worse than a logical race). A **best-effort "writer-active" flag** on the
  corrupting mutators (list grow, dict rehash) — one non-atomic branch, the Go
  `map` concurrent-write-throw technique — turns that corruption into a clean
  `fatal: concurrent list modification`. It is a *guard* (deterministic, always
  on, ships in release), **not** a detector; a missed best-effort read is
  acceptable because the mechanism's job is to prevent corruption, not to prove
  race-freedom.

This is distinct from, and complementary to, D-0114: the guard is the always-on
memory-safety floor; `--race` is the opt-in test-time tool that finds the
*logical* races the guard does not (e.g. the lost-update above). D-0113's
`@shareable`/`ZAP5125` lint remains the free compile-time static catch.

### Decision 3 — `--race` stays **opt-in**, never the default (reaffirms D-0114)

`--race` is a **compile-time toggle with a runtime bill**: it changes codegen to
emit instrumentation hooks, but the cost (Go-class 5–10× slowdown + memory
overhead, D-0114) lands on every memory access of the *running* binary. It is
also **probabilistic** — it reports only the races that actually interleave on
an observed run. Both facts rule it out as a default:

- a default-on run would ship (or dev-loop) the 5–10× bill, defeating AOT;
- default-on without interleaving coverage is **false comfort** — green would
  read as "race-free" while races sleep.

So `--race` stays per-invocation opt-in (`zap run/test/build/ir --race`), **off
by default**, and is **recommended in CI**. A **randomized/chaos scheduler** mode
under test — seeded preemption to explore distinct interleavings per run — is the
high-leverage way to make an opt-in `--race` a real signal; the scheduler hook
already exists (preemption, #183). It is recorded here as a **tracked follow-up,
not a commitment**.

### Decision 4 — Mutable module globals must be `@shareable`, with an `@unshared` escape

A **mutable module-level global whose type is not `@shareable`** is a **hard
error** (a new code, `ZAP3019`). This is the one construct whose sharing hazard
is *unconditional* — a module global is definitionally reachable from every
function body, including every coroutine, regardless of how the program runs —
so it earns a legality rule where a warning suffices everywhere else.

- **Scope line (why only globals).** The error fires on the **declaration site**,
  not each access (no whole-program analysis, LSP-friendly). It applies **only to
  mutable module globals**: `const` globals are always fine (they cannot race),
  and locals / fields / parameters / heap objects shared by passing stay under
  the `ZAP5125` *warning* (D-0113), because their sharing is *conditional* on
  whether the value actually escapes — a hard error there would reject correct
  single-threaded code. So: hard error only where sharing is a static certainty,
  warning where it is a possibility.
- **The `@unshared` escape.** A binding-level marker that asserts "this global is
  not shared across coroutines," downgrading it to the `ZAP5125`-warning regime
  (or clean) so a single-threaded program keeps the Python shape without forcing
  an `Atomic`/`Mutex` wrapper:
  ```python
  @unshared
  int64 count = 0        # asserted single-coroutine; `count += 1` compiles
  ```
  It is a **trusted, unverified** assertion (like `@shareable`), with `--race`
  as the backstop. Note the asymmetry: `@shareable` attaches to a **type** (a
  `struct`, asserting a capability), `@unshared` attaches to a **binding**
  (asserting this global's usage) — complements at different levels, not twins.
- **Reconciliation with D-0112 point 4.** Point 4 bundled two promises: (i)
  safety diagnostics never change legality, and (ii) no mode/flag forks the
  language. This breaks **(i)** for this one construct but fully preserves
  **(ii)** — there is no `--concurrency-safe` switch; the same source compiles
  identically for every user and every flag. It is a *fixed* rule about what a
  well-formed program is, not a dialect. **D-0112 point 4 is amended
  accordingly** (annotated there).
- **Relationship to the CAS plan.** Once the `concurrent.*` CAS structures land,
  they (carrying `@shareable`) plus `Atomic`/`Mutex` are the sanctioned types for
  a mutable global; `@unshared` covers the genuinely single-threaded case. The
  rule enforces at the one place a library author can otherwise ship a
  shared-state footgun that every consumer inherits.

### Positioning among precedents

C/C++ (races are UB → corruption) is rejected. Rust (`Send`/`Sync`, compile-time,
zero-cost) is the gold standard but needs an aliasing type system Zap does not
have. Zap lands in the **Java/Go** band — a memory-safe runtime where a race is
bounded (stale value / fatal guard), never UB — with Go's split of cheap
always-on guards + opt-in `--race`, and Java's "no out-of-thin-air" scalar
guarantee from word atomicity.

### Follow-ups (tracked separately, not implemented here)

1. **Always-on writer-guard** on `list`/`dict` structural mutators + the
   documented word-atomicity guarantee — a tracked issue (the guard is a
   decision to implement; it is not yet in the runtime).
1a. **The `ZAP3019` global rule + `@unshared` marker** (Decision 4) — parser,
   sema diagnostic, and reflection, a tracked issue; the error should suggest
   `Atomic`/`Mutex`/a `@shareable` type or `@unshared`.
2. **A normative memory-model document** (D-0034 is still "DRF-SC, formal spec
   later"): the exact happens-before edge set, the rule that everything else
   sharing mutable state is a race, and the sanctioned fix per pattern. The open
   sub-question is whether **`scope:` join** is a child→parent happens-before edge
   (D-0114 lists spawn/channel/Mutex/WaitGroup/Once/Atomic, not join explicitly);
   a candidate for a GitHub Discussion RFC.

(Decided 2026-11-10. Refs: D-0008, D-0034, D-0066, D-0112 (point 4 amended here),
D-0113, D-0114; prompted by a GIL / Python-free-threading design discussion.)

## D-0141 — Memory model: happens-before edge set, DRF-SC, bounded races, SC-only atomics
**Status:** Locked

D-0034 fixed the *principle* (DRF-SC, "formal spec later"); since then the
happens-before edge set accreted inside the `--race` detector (D-0114 + its
slice-3 breadth, I#679) and the racy-case guarantee was settled in D-0140. This
entry **consolidates those into one normative statement** and settles the two
points that were still implicit — the `scope:`-join edge and the ordering of
`Atomic` operations — so the model is readable in one place rather than
reverse-engineered from the detector. It supersedes D-0034's "formal spec later"
placeholder (D-0034's DRF-SC principle stands; this is its specification).

### 1. Happens-before edges (the complete set)

A Zap program's execution is ordered by **happens-before**, the transitive
closure of:

- **Program order** within a single coroutine.
- **Spawn:** a `spawn`/`spawn detached` happens-before the first statement of the
  spawned coroutine (parent → child).
- **Scope join:** a **joined** child's execution happens-before the continuation
  of the `scope:` that owns it, at the dedent (child → parent) — where "joined"
  means it ran to completion, or was cooperatively cancelled and **drained**
  (`on_error=Cancel`, deadline, or exception unwind). A child that never drains is
  **detached, not joined** — see §2 — and gains no such edge. A `spawn detached`
  coroutine is likewise owned by the implicit **root scope** and joins (gains the
  edge) only at program exit.
- **Channel:** a send happens-before the matching receive (D-0031, #47).
- **Mutex / RWMutex:** an `unlock` happens-before the next `lock` that acquires it.
- **WaitGroup:** a `done` happens-before the `wait` it releases.
- **Once:** the initializer happens-before every call that observes it complete.
- **Atomic:** every `Atomic` operation participates in a single total order; an
  `Atomic` write happens-before every `Atomic` read that observes its value
  (§3).
- **Module init:** module-level `const`/global initialization happens-before
  `main`, in import-topological + source order (D-0112 point 2).

This is the exact edge set the `--race` detector enforces (D-0114), now stated as
the language guarantee rather than an implementation detail.

### 2. `scope:` join — cooperative cancel, and the sever rule

Cancellation is **cooperative** (D-0044): a `Cancelled` exception is injected at
cancellation points (suspend points / explicit `checkpoint()`), and the child
unwinds through ordinary `finally`/`with` cleanup. So a child cancelled at a
deadline or by a sibling failure runs to its next checkpoint, then unwinds — and
the join covers **all** of its writes, cleanup included. The edge is about
**visibility, not completeness**: the parent observes, consistently and un-torn,
whatever the child wrote before it stopped; the child's state may be **partial**
(interrupted mid-work), and the program owns whether that partial state is
*meaningful*. This matches trio/Kotlin/Swift nurseries.

**The sever rule (uncooperative child).** A child that never reaches a
cancellation point — a tight compute loop with no safepoint-delivered cancel, or
a blocking FFI/syscall — cannot be joined and must not be force-killed (freeing a
coroutine mid-instruction, especially mid-FFI or holding a lock, is the unsafe
move Java deprecated `Thread.stop` for). The model's answer is **sever, not
exit**: at the grace deadline the scope **detaches** the stuck child — reparenting
it to the root scope exactly like `spawn detached` (it becomes an orphan that
leaks until it finishes, surfaced to observability) — and raises `ScopeTimeout`
to the caller per D-0094. The severed child therefore has **no join edge** to the
caller's continuation; a caller that reads its partial state after `ScopeTimeout`
is racing (bounded by D-0140, caught by `--race`). The idiomatic race-free
pattern is **collect-by-return** (each child returns a value the scope gathers,
read after a clean join), never shared mutation across siblings.

**Process exit is reserved for signal-driven shutdown only** —
`scope(cancel_on=[SIG…], grace=…)`, where the process is terminating anyway. A
per-request `scope(timeout=…)` in a long-running server must never escalate to
process exit: one faulty endpoint must not kill in-flight healthy requests.

> **Runtime divergence (tracked, zaplang-io/zap#825).** The current runtime does
> **not** yet implement the sever rule: `scope(timeout=, grace=)` reuses the
> signal hard-exit timer and `_exit(1)`s the whole process when a child does not
> drain within grace (`zap_grace_timer`), and a no-`grace` scope-timeout hangs the
> join indefinitely (`scope_join`). Both violate D-0094's "exception is the single
> outcome channel." This decision records the **intended** semantics; #825 tracks
> aligning the runtime (sever + `ScopeTimeout`; process exit only on signal
> shutdown).

### 3. `Atomic[T]` is sequentially consistent — SC-only, no ordering parameter

`Atomic` operations (`load`, `store`, `fetch_add`, `compare_exchange`, …) are
**sequentially consistent**: they take **no memory-ordering argument**, and there
is no `Relaxed`/`Acquire`/`Release`/`AcqRel` surface. The model is Go
(`sync/atomic`, SC since Go 1.19) and Java `volatile`, **not** C++/Rust's ordering
menu.

Rationale:
- **Guarded + Python-readable.** `Relaxed` is the most error-prone construct in
  systems concurrency (reorderings, out-of-thin-air) and is unreadable to the
  Python-dev audience. One mental model — "atomics form a single global order" —
  is the whole point.
- **The menu buys almost nothing on Zap's targets.** On aarch64, acquire/release
  compile to the *same* `ldar`/`stlr` as SC (ARMv8 RCsc), so only `Relaxed`
  (plain `ldr`/`str`) is cheaper — and that gap is the barrier on hot counters,
  which structured concurrency usually routes around (per-coroutine accumulate,
  combine at the scope join). On x86-64 SC costs at most one store→load fence on
  atomic *stores*; loads and RMW are free.
- **It keeps this spec to one sentence** (§1's Atomic edge). The menu would force
  formalizing relaxed semantics — a research-grade burden (C++'s OOTA problem is
  still open).
- **It matches the shipped detector** (D-0114 models each `Atomic` op as
  release+acquire on its cell).

**Deferred, not rejected:** if a real benchmark ever shows an SC atomic is a
measured bottleneck on aarch64, weaker orderings may be added behind a
**separate, explicitly-expert surface** (a distinct method/type), never as a
default-visible argument on `Atomic[T]`, and gated on that measurement. Lock-free
`concurrent.*` collection *internals* that want weaker orderings live in the C
runtime (`zaprt.c`), which may use any orderings and expose only the SC-safe API.

### 4. Guarantee for racy programs (from D-0140)

A **data-race-free** program is **sequentially consistent** (D-0034). A program
*with* a data race is **not** undefined — unlike C/C++. Per D-0140 a race is
**bounded**: scalars/pointers are word-atomic (a raced read is stale, never
garbage), structural mutation of a built-in collection fails fast with a `fatal:`
guard rather than corrupting, and no execution fabricates an out-of-thin-air
value. A race is a **logic bug** (caught by `--race`), never a memory-safety or
UB hole. This is the Java/Go-family guarantee, stated — a deliberate improvement
over memory models that leave racy programs wholly undefined.

### Implementation follow-ups (tracked separately, not changed here)

1. **Confirm `scope:`'s join funnels through the instrumented WaitGroup
   done/wait hooks** (D-0114 slice 3), so the detector actually observes the §1
   scope-join edge; if `scope:` uses a distinct join primitive, add a scope-join
   hook. Today the detector names spawn/channel/Mutex/WaitGroup/Once/Atomic, not
   `scope:` explicitly.
2. **Main/native-thread tracking** — still a documented detector limitation
   (#679): accesses from the untracked root context are skipped, so a
   root-scope-join → `main` edge is not yet exercised. Fold into #684 or its own
   slice.
3. **Align the scope-timeout runtime with the §2 sever rule** — tracked in
   **zaplang-io/zap#825**: today `scope(timeout=, grace=)` `_exit(1)`s the process
   and a no-`grace` timeout hangs the join; the fix is sever-and-`ScopeTimeout`,
   with process exit reserved for signal-driven shutdown.
4. The reader-facing normative prose now lives in **`docs/MEMORY_MODEL.md`**
   (added with this decision); still link it from **SPEC §(concurrency)** so
   programmers reach it from the spec.

(Decided 2026-11-10. Refs: D-0008, D-0031, D-0033/D-0044, D-0034 (specified here),
D-0045, D-0066, D-0094, D-0112, D-0114, D-0140; zaplang-io/zap#825; prompted by a
GIL / Python-free-threading design discussion. SC-only atomics and the scope-join
edge (joined vs severed) are the new settlements.)

## D-0142 — Scope-timeout deadlines SEVER a non-draining child; `_exit` is signal-only (#825)
**Status:** Locked — fixes a core-runtime defect in the deadline half of D-0094;
refines D-0094's `grace` and the D-0044 cancellation model. Cross-refs D-0044,
D-0045, D-0094, and the memory-model decision D-0141 (`docs/MEMORY_MODEL.md`,
`zaplang-io/zap#826`), which depends on this *severed-not-exited* behavior.

**The defect.** D-0094 says a `timeout` deadline cancels cooperatively and then
raises `ScopeTimeout`. It implicitly assumed children *drain* after the
cooperative cancel (`Cancelled` injected at a channel op / `checkpoint()`). A child
that never reaches a cancellation point — a tight compute loop with no safepoint,
or a blocking FFI/syscall — never drains, and the runtime did the wrong thing:

- with `grace=<ms>`, it reused the **signal-shutdown hard-exit timer** and
  `_exit(1)`'d the **whole process**; and
- with no `grace`, the join **hung forever**.

For a long-running server this is catastrophic: one endpoint whose child ignores
cancellation (`_exit`) kills every concurrent healthy request, or (hang) ties up
the handler forever. Neither matches D-0094's contract that *every* failure
surfaces as a catchable exception.

**Ruling — sever and leak, never force-exit, never hang.** On a non-shutdown
`scope(timeout=T[, grace=G])` deadline the scope tree is cancelled cooperatively as
before (running `finally`/`with`). If a child has **not** drained by the grace
deadline it is **severed**: detached from its scope and reparented to nobody —
exactly `spawn detached` accounting (Go goroutine semantics: abandoned at process
exit, not counted in the program-exit join). A severed child is a **leaked orphan**
that runs to its own completion; it is surfaced to observability (a stderr leak
diagnostic and a `severed (leaked)` label in the `coroutine_dump`). The runtime
**never force-unwinds or frees** a severed coroutine — doing so mid-FFI / mid-lock
is unsafe (the reason Java deprecated `Thread.stop`) — and a severed orphan's later
uncaught exception (including the `Cancelled` it may still observe) is **dropped**,
never re-aborting the process. The scope then raises `ScopeTimeout` to the caller
with the pending set (D-0094), the handler catches it (e.g. returns 504), and the
process keeps serving.

**No-grace default.** A bare `scope(timeout=T)` with no `grace=` is **always
enforceable**: it uses an **implicit grace of 0** — cancel cooperatively at T, then
sever immediately whatever has not drained, then raise `ScopeTimeout`. `grace=G`
only widens the cooperative-drain window **before** the sever. The hang-forever
path is removed entirely. Consequence: a bare timeout gives **no** cooperative
drain window, so a child that has not finished unwinding at T may be severed before
its `finally`/`with` run — pass `grace=` when cleanup must be allowed to complete.

**`_exit` is reserved for signal-driven shutdown.** Process-level hard exit stays
only on the `scope(cancel_on=[SIG…], grace=G)` path (`zap_grace_timer`), where the
process is terminating in response to a shutdown signal anyway; that backstop is
unchanged. The per-scope timeout path uses a separate drain-then-sever timer
(`zap_scope_sever_timer`) that never `_exit`s. This split — two timer semantics
that had been conflated into one hard-exit timer — is the root-cause fix.

**Memory-model consequence (D-0141).** A severed child has **no happens-before
join edge** to the caller's continuation: it is detached, joined only at program
exit, so the scope dedent that raises `ScopeTimeout` does **not** synchronize with
the orphan. A caller that catches `ScopeTimeout` must therefore **not read the
orphan's partial state** — doing so is a data race (bounded, not UB; caught by
`--race`). `docs/MEMORY_MODEL.md` (D-0141, #826) records this and depends on this
decision landing severed-not-exited.

**Precedence unchanged.** A recorded child failure still outranks a block-level
`ScopeTimeout` (D-0045/D-0094): severing changes only *how* a non-draining child is
disposed, not which exception the caller sees.

**Rationale.** You cannot safely stop a thread that will not cooperate, so the only
sound options are *wait* (hang — rejected) or *detach and leak* (bounded, observable
— chosen). Reporting the timeout as a catchable exception while leaking the orphan
keeps the single-outcome-channel contract (D-0094) and turns a whole-process kill
into a per-request error.

## D-0143 — `tls`: per-connection client contexts (trust roots + client certs), mirroring Python `ssl` (#560)
**Status:** Locked — resolves issue #560, un-defers the "client certificates
(mTLS); custom CA-bundle configuration" that [[D-0062]] left deferred and
[[D-0093]] restated. Surfaced by the private-CA / mutual-TLS needs of
zaplang-io/redis#8. No grammar change (all generic module calls); same unified
post-1.1.0 OpenSSL backend and netpoller discipline as D-0062/D-0093 — this is a
**client configuration surface + per-connection trust isolation**, not new crypto.
This decision adds **no public TLS *server* client-auth surface** (that is the
client half only); the mTLS golden drives an internal, non-stable test scaffold.

Before this, the only trust knobs were process-wide `SSL_CERT_FILE`/`SSL_CERT_DIR`,
which cannot isolate concurrent dials and cannot carry a client certificate. The
API **mirrors Python's `ssl` module context model** (the maintainer ruling), which
also settles replace-vs-augment by letting the caller pick via the constructor.

- **Surface (`tls`).**
  - `create_default_context()` → an opaque client **context** handle (`bytes`, a
    new ATOMIC `ZapTlsCtx` wrapping its own `SSL_CTX`). Analogue of
    `ssl.create_default_context()`: **preloads the system trust store**, verify +
    hostname checking ON. The **augment** base.
  - `SSLContext()` → a client context whose trust store starts **empty** (trusts
    only what is later loaded), verify + hostname checking still ON. Analogue of
    `ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)`. The **replace** base.
  - `load_verify_locations(ctx, cafile[, capath])` → **additively** add CA trust
    from a PEM bundle file and/or a hashed-cert directory (`SSL_CTX_load_verify_locations`,
    additive exactly like Python). Either argument may be `""` (omitted); at least
    one must be given, else `ValueError`.
  - `load_cert_chain(ctx, certfile[, keyfile])` → a client certificate(-chain) and
    private key for **mutual TLS** (`SSL_CTX_use_certificate_chain_file` +
    `use_PrivateKey_file` + `check_private_key`). `keyfile` omitted/`""` means the
    key is in `certfile` (Python's keyfile-defaults-to-certfile).
  - `connect(host, port, ctx)` → dial `host:port` using the context (an **optional
    trailing `ctx` argument** on the existing `connect`); SNI + hostname identity
    are still checked against `host`, so a context is reusable across hosts and
    never has a host baked in. The 2-argument `connect(host, port)` is **unchanged**
    (a fresh system-roots verified context) and `connect_insecure` is untouched.
- **Per-connection isolation (the headline property).** Each context owns its own
  `SSL_CTX` and therefore its own `X509_STORE`. Two contexts loading different
  private CAs **cannot bleed trust**, and nothing mutates the process-global
  `SSL_CERT_FILE`/`SSL_CERT_DIR`, so concurrent dials with different CAs are safe.
- **Lifetime.** The context's `SSL_CTX` is **reference-counted** exactly as the
  server listener's (D-0093): the context handle holds one ref, released by a GC
  **finalizer** (contexts have no explicit close, matching Python); each
  `connect(…, ctx)` takes its own ref (after the TCP socket is up, so a connect
  failure leaks nothing) that `close_conn` releases — a conn safely outlives the
  context. On **any** failed setup or handshake, the SSL, the borrowed `SSL_CTX`
  ref and the socket are all released; a bad cert/key path or a mismatched pair
  raises a clear, catchable error rather than crashing.
- **Replace vs augment, chosen by constructor.** `SSLContext()` + a private CA
  trusts **only** that CA (a server whose anchor was not loaded is rejected);
  `create_default_context()` + a private CA trusts **both** the system roots and
  the added CA. This is the replace/augment question resolved by which constructor
  the caller uses, per the ruling.
- **Python-fidelity adaptations (recorded, not divergences).** Zap module calls
  carry no `PROTOCOL_*` enum and expose no raw client socket, so: `SSLContext()`
  is implicitly a client context (there is no protocol argument), and passing a
  context to a dial is an **optional `connect(host, port, ctx)` argument** rather
  than Python's `ctx.wrap_socket(sock, server_hostname=…)` — Zap's `connect`
  already fuses the TCP connect and the TLS wrap. Names (`create_default_context`,
  `SSLContext`, `load_verify_locations`, `load_cert_chain`) match `ssl` verbatim.
  Encrypted-private-key passwords (`load_cert_chain(..., password=)`) and `cadata`
  remain deferred.
- **Same OpenSSL API / CI** as D-0062/D-0093 (`TLS_client_method`,
  `SSL_CTX_set_min_proto_version` floor TLS 1.2, `SSL_VERIFY_PEER`,
  `SSL_set1_host`), no version `#ifdef`. Exhaustive hermetic goldens (offline CA
  fixtures, no outbound network) cover: two concurrent private-CA servers with no
  trust bleeding; mTLS accept-valid / reject-absent / reject-wrong; invalid
  CA/cert/key paths and a mismatched key pair; replace-vs-augment; and
  hostname-mismatch / expired-cert rejection through a context.

**Still deferred (from D-0062, unchanged):** ALPN / HTTP/2; session resumption /
0-RTT; OCSP stapling; TLS protocol/cipher policy knobs; encrypted-key passwords;
a public TLS *server* client-auth (mTLS-server) surface.
## D-0144 — GC-free functions skip the shadow frame; safepoints are inlined back-edge/entry polls (#568)

**Problem.** An external language review (#568) measured that the default calling
convention paid a structural GC/preemption tax even in code that touches no
managed references: recursive `fib(38)` ran ~1.70 s (C 0.16 s), and a dict+string
workload only ~1.3× faster than Python. Inspecting the generated machine code, the
cause was not a missing optimizer flag (`-O2` changed nothing) but the emission
itself — **every** call set up a GC tracking frame, and a non-inlinable
`zap_safepoint` call sat at the **top of every basic block** (so `fib` paid it
three times per call), each call re-reading thread-local state inside the runtime.

**Decision.** The precise-GC (gc-immix) calling convention changes in two ways;
Boehm, which emits no safepoints, is unaffected.

1. **Skip the shadow frame for provably-GC-free functions.** A function with no
   managed reference on any path — no heap-pointer SSA value, no reference-local
   (an `alloca` whose slot *holds* a GC pointer), and no by-value aggregate root —
   gets **no** shadow-stack frame (no link/unlink, no `zap_shadow_head_addr`
   push/pop). Key enabler: an `alloca`'s dest is a **stack address**, not a heap
   reference, so it is no longer given a root slot (the collector never relocates a
   stack pointer, and any GC pointer the slot holds is tracked through the
   reference-local cell). Before this, a scalar local or parameter spilled to an
   `alloca` — e.g. `fib`'s `int64 n`, lowered to `alloca i64` — made the
   `Ptr`-typed alloca dest a spurious root and forced a frame onto otherwise
   GC-free code; that is exactly the "even an integer-only function sets up a GC
   tracking frame" the review (#568) reported. The test is **conservative**: the
   frame is skipped only when no managed reference can appear on **any** path;
   anything that could hold, create, or pass a GC reference keeps the frame. A
   wrong skip would miss a root, so "when in doubt, keep the frame" is the rule
   (covered by an IR regression test asserting a GC-using function still links a
   frame).

2. **Safepoints are INLINED flag-check polls at function entry and loop headers,
   not a call at every block.** A poll is now:

   ```
   if (zap_gc_wanted | zap_collecting | zap_preempt_any) zap_safepoint();
   ```

   emitted inline as three `volatile` loads of exported runtime flags, an OR, and a
   branch (hinted unlikely) to the out-of-line `zap_safepoint` slow path — whose
   semantics are unchanged. The `volatile` loads cannot be hoisted out of a loop,
   so a back-edge poll re-reads every iteration. Polls are emitted **only** at the
   function entry and at every loop header (the target of a DFS back-edge), not at
   the top of every block. This is sufficient for cooperative stop-the-world and
   async preemption: every call chain polls at a callee's entry (so deep recursion
   still polls), and every CFG cycle contains a back-edge target that polls once
   per iteration (so a tight, call-free loop still reaches a safepoint). The
   per-call frame setup and the redundant per-block safepoint calls — the measured
   overhead — are gone from GC-free code, while root tracking, STW liveness, and
   preemption are preserved.

**`zap_preempt_any`.** Async preemption previously relied on `zap_safepoint`
reading the per-M `m->preempt` latch via the thread-local `cur_m`. Inlined code
cannot read `cur_m` safely (a coroutine may have migrated OS threads, and a cached
TLS base would point at the wrong M — the I#223 hazard that already forces
`zap_shadow_head_addr` to be a call). So the fairness monitor publishes a single
exported global `zap_preempt_any`, recomputed once per ~10 ms tick as the OR of
every M's `preempt` latch (the monitor is its sole writer, so there is no race).
The inline poll loads it; the slow path still does the precise per-M check and
yields. A stale `1` only costs an extra slow-path call that finds nothing; the flag
clears within one tick of the last preemption being consumed, so preemption
granularity is unchanged.

**TLS lookups on the hot path.** The review's "2 non-inlined thread-local lookups
per call" are the `zap_shadow_head_addr` push/pop of the shadow frame. For GC-free
functions these disappear with the frame (point 1). For functions that **do** hold
GC references the push/pop stay a non-inlinable call **on purpose**: it re-resolves
the thread pointer on the current M so a coroutine that migrated at a safepoint
pushes/pops the correct M's slot (I#223). This is not changed; it is load-bearing
for correctness under migration, and GC-free code — the review's complaint — no
longer pays it at all.

**Benchmarks.** A standing perf-bench harness (`crates/driver/tests/perf.rs`) runs
`fib`, a tight GC-free loop, a leaf-call loop, and the dict+string workload under
CI, checks each result, and records wall-clock as a TREND (appended to the GitHub
Actions run summary), asserting only lenient machine-independent floors — never an
exact time (the GC-golden determinism rule, extended to perf). The deterministic
win/regression guards are the codegen IR tests (no frame + one entry poll for a
GC-free function; frame retained for a GC-using one). This harness is also the
baseline for the GC Immix++ epic (#714), whose barrier (#716) and pacer/telemetry
(#721) work adds mutator-side cost that needs this harness to measure.

**Safety.** Covered by the existing preemption / GC-stop-the-world stress goldens
(`preemption.zap`, `gc_preempt_stw_stress.zap`,
`concurrent_queue_gc_preempt_stress.zap` — a tight GC-free loop must still yield at
its back-edge safepoint under both collectors) plus a new test that runs a
frame-skipped recursive function under concurrent forced collections and asserts
the unique correct result with no hang.

## D-0145 — one-object strings, cached dict-key hashes, interned string literals (#837)

**Problem.** Following #568/#835 (D-0144), which fixed `fib`/loops, a string-keyed
`dict` workload (build + look up 200k `str → int`, keys `f"k{i}"`) was the one
microbenchmark still ~2× slower than CPython. The within-run split
(`dict_string ≈ dict_int + fstring_only + remainder`) located the cost in three
places, none of them the hash table itself (int-keyed dict already beats CPython):

1. **The dict entry did not cache the key hash.** `zap_dict_get`/`set` re-ran the
   key hash on every operation, and `zap_dict_resize` recomputed the FNV hash of
   **every** live key on each of ~18 power-of-two grows, plus a `memcmp` on every
   probe.
2. **Every `ZapStr` was TWO GC objects** — a header plus a separately allocated
   char buffer — so 200k live string keys kept ~400k objects live (all traced on
   every collection), and every constructed string was two allocations.
3. **String literals re-allocated on every use.** `Inst::StrConst` emitted a fresh
   `zap_str_new` at each use site even though the bytes are a compile-time
   constant, so the `"k"` prefix of `f"k{i}"` paid two allocations on each of
   400k iterations.

**Decision.** Three independent, ranked changes (the maintainer chose the full
scope; the string-ABI change (2) is the invasive one and is recorded here).

1. **Cache the 64-bit key hash in `ZapEntry`.** Each full slot stores the hash of
   its key alongside `{state, key, val}`. `set`/`get`/`del`/`has` compute the hash
   once and gate the (possibly expensive) `memcmp` / `__eq__` on a cheap
   hash-word match first; `resize` rehashes from the stored hash and never
   recomputes FNV / `__hash__`. The cached word is derived only from the key
   bytes, so it is correct for every key kind — int, string, tuple (#702/#680),
   `@derive(Hash)` struct (D-0047), and float (NaN rejected / `-0.0`→`+0.0`
   canonicalized *before* the key word is formed, so those semantics (#803) are
   untouched). The entry layout is a runtime-internal concern (codegen never
   mirrors it).

2. **One-object string layout — header + bytes contiguous (flexible array
   member).** `ZapStr` is now `{ int64_t len; char data[]; }`: the byte payload is
   allocated **with** the header as a single GC object (via `zap_gc_alloc_var`
   under Immix; one atomic block under Boehm), halving both the allocation count
   and the live-set tracing cost for string-heavy heaps. The string type
   descriptor becomes **ATOMIC** (the inline bytes carry no pointers, so the
   collector never scans them; evacuation copies the whole object by its stored
   object size, and the moving collector may relocate a string since all
   references to it are rewritten — relocation-transparent). Every `s->data`
   read site is unchanged (the flexible array decays to `char *`, recomputed from
   `s` on each access, so it stays correct after a relocation); only the
   construction sites (one `zap_str_alloc` + copy, replacing header+buffer) and
   the descriptor change. Strings remain immutable and always own their bytes
   (slice/concat/f-strings copy), so one contiguous buffer never aliases another
   object; codepoint `len`/index/slice/iteration (D-0025), equality, hashing,
   `bytes`↔`str`, and JSON are all preserved. The streaming crypto hash/HMAC
   handles, which reused a `ZapStr`'s `data` to hold a pointer-free context, now
   store that context INLINE in the one-object payload. A few non-GC borrowed
   string *views* on the C stack (transport hostnames, HTTP verbs) that had
   pointed `data` at external bytes become stack objects with the one-object
   layout (`ZAP_STACK_STR`), kept off the GC heap so no relocation occurs while a
   transport routine holds the pointer across a blocking park.

3. **Intern string literals.** `Inst::StrConst` lowers each distinct literal to
   ONE never-freed constant-global `ZapStr` `{ i64 len, [N x i8] bytes }` (matching
   the one-object layout), reused at every use instead of re-allocating via
   `zap_str_new`. The static-data pointer is non-heap, so the moving collector
   leaves it untouched, and concat/format always allocate a fresh result so they
   never mutate or free the shared constant. Interning is **transparent**: `str`
   is a value type with no observable identity — `is` on `str` is a compile error
   (ZAP4073, #611) — so same bytes sharing one object changes nothing
   semantically. Value `==` and dict/set keying are by value, unaffected. This is
   a pure allocation optimization.

**Scope note.** The f-string lowering still builds each value-bearing piece with
its own render (`zap_i64_to_str`) and a pairwise `zap_str_concat`; with (2) each
such piece is now a single allocation and with (3) the literal pieces cost none, so
`f"k{i}"` drops from six allocations per iteration to two. Fusing the remaining
render+concat into a single sized format buffer is a self-contained follow-up: the
general N-way join helps only f-strings with ≥4 pieces (it adds a carrier for the
2-piece benchmark), and the fused formatter is a separate optimisation.

**Tests.** New goldens `dict_string_keys_stress` (string-keyed dict forced across
many resizes; cross-construction key equality), `str_one_object_layout`
(construction, codepoint len/index/slice/iteration, concat, `in`, equality, empty,
multibyte, `bytes` byte-length, f-strings), and `str_literal_interning` (interning
is transparent — value `==` holds and concat/format are non-destructive on the
shared constant across many reuses). A structural codegen IR test asserts a literal is one interned
constant with no per-use `zap_str_new`. The existing `dict`, `dict_float_key`,
`tuple_dict_key`, `char_dict_key_roundtrip`, `crypto_streaming`,
`crypto_hmac_stream` and string/JSON goldens are the regression net for the layout
change. `crates/driver/tests/perf.rs` gains `dict_int` and `fstring_only` next to
`dict_string` so each CI run reports the #837 within-run split (lenient floors
only — never an exact time, per the GC-golden determinism rule).

## D-0146 — `AtomicArray[T]`: atomically CAS-able indexed pointer slots (#844)

**Status:** Accepted. **Tier:** Experimental (D-0076). **Depends on:** D-0066
(`Atomic[T]`), D-0008/D-0009 (precise moving Immix), D-0078 §4.4 (the
no-packed-pointers invariant), D-0113 (`@shareable`).

**Context.** `Atomic[T]` (D-0066) provides compare-and-swap only on a single
struct *field*. A lock-free structure whose shape is an *array* of CAS-able
pointer slots — chiefly the O(1) bucket directory of the split-ordered concurrent
map (#184) — cannot be expressed on top of it: a `list[T]` element is a
non-addressable value word (runtime `zap_set_items`, reallocated on growth) and
there is no fixed inline array of `Atomic` cells (see #844 for the analysis).

**Decision.** Add a built-in generic reference type `AtomicArray[T]` (a runtime
object in the `channel[T]`/`list[T]` class, `Ty::AtomicArray`), constructed
`AtomicArray[T](cap)` and offering seq_cst `load(i) -> T`, `store(i, v)`,
`compare_and_swap(i, old, new) -> bool`, and `len() -> int64`. All operations are
sequentially consistent (`__atomic_*`), matching `Atomic[T]`. CAS is
**pointer-identity**, like every `concurrent.*` structure.

**GC safety (the load-bearing point).** The slot buffer is allocated with the
pointer-scanned allocator (`zap_ptrbuf`: `GC_MALLOC` under conservative Boehm,
precisely traced under moving Immix) and the `ZAP_TD_ATOMICARRAY` descriptor
marks and *forwards* every non-null slot during the stop-the-world trace, exactly
like a `list[T]` of references. So reclamation leans entirely on the tracing
collector — no hazard pointers, epochs, or new barrier — which is sound because
evacuation is stop-the-world (no CAS races a relocation) and the mutator observes
moves load-at-use (D-0078 §4.2–4.3). The binding invariant (D-0078 §4.4) holds:
a stored pointer always lives in a genuine reference slot, never a packed integer
(reference elements use the `_ptr` runtime entry points; the collector never sees
a tagged word).

**Scope (v1).** Element types are a reference type or `int64` (the map needs
reference slots; a counter/index needs `int64`). `bool`/`char`/`int32`/float/
enum/value-struct/tuple elements are a follow-up. No growth (fixed capacity); a
growable or typed-nested-element surface is additive. `@shareable` (D-0113), so
`AtomicArray[T]` may back a mutable module global. aarch64-Linux inherits the
node-liveness caveat tracked by #223/#650 like the other node-allocating
concurrent structures.

**Alternatives rejected.** Extending `list[T]` with per-element atomics (mixes
atomic and non-atomic access on a reallocating buffer — unsafe); a fixed fan-out
of named `Atomic` fields + an index `match` (a workaround simulating the missing
primitive, barred by the language-first rule). Building the concurrent map on a
lock around a plain `dict` (the sharded/hybrid design) was declined upstream in
favour of a fully lock-free map, which requires this primitive.

## D-0147 — `ConcurrentMap[K, V]`: a lock-free, resizable hash map (#184)

**Status:** Accepted. **Tier:** Experimental (D-0076). **Depends on:** D-0146
(`AtomicArray[T]`), D-0066 (`Atomic[T]`), D-0078 (concurrent module + the
no-packed-pointers GC-safety invariant), D-0008/D-0009 (precise moving Immix).

**Context.** D-0078 shipped a lock-free `Counter` + MPSC `Queue` and deferred the
map. The map is the remaining headline surface; the maintainer chose a **fully
lock-free, resizable** map (not a sharded-mutex hybrid), which D-0146 unblocked by
providing the atomically CAS-able pointer array its bucket directory needs.

**Decision.** Add a prelude generic reference type `ConcurrentMap[K: Hashable, V]`
(mirroring the bare prelude `Queue[T]`), constructed `new_concurrent_map[K, V]()`,
with `put`, `get(k) -> (Optional[V], bool)` (comma-ok), `delete(k) -> bool`,
`contains(k) -> bool`, `get_or(k, default) -> V`, and an approximate `length()`.
`@shareable` (D-0113). No new syntax; concurrency is in the type name.

**Algorithm.** A **split-ordered hash table** (Shalev & Shavit): one lock-free
singly linked list of all entries, kept sorted by the **bit-reversed hash**, plus
a bucket directory — an `AtomicArray[MNode[K,V]]` of sentinel-node pointers
(D-0146) — giving O(1) entry into the list. Resize is **lazy and lock-free**: a
bucket's sentinel is created on first use by splitting its parent bucket, and
growing `size` (doubled on load) adds sentinels without ever moving an entry. The
only mutable per-node field is its `next` link (a single-word `Atomic` reference,
CAS-updated); keys and values are **immutable per node**, so `put`/`delete`
publish a new node at the front of the key's split-order group — an update or
tombstone shadows the older node — and no multi-word atomic is needed, leaving `V`
unconstrained.

**GC safety.** Reclamation leans entirely on the tracing moving collector
(D-0078 §4.3): shadowed/unlinked nodes are collected once unreachable; CAS is
pointer-identity and ABA is moot (a referenced node is never reclaimed). Every
stored pointer lives in a genuine reference slot (node links and the `AtomicArray`
slots) — never a packed integer (D-0078 §4.4).

**v1 scope / limits (documented).** Fixed maximum bucket count (`size` doubles
lazily up to it); shadowed (updated) and tombstoned (deleted) nodes are **not
physically reclaimed** until the whole map is unreachable (an update-/delete-heavy
workload grows the backing list — physical unlink is a follow-up); `length()` is
approximate (racy by construction); no consistent-snapshot iteration (a lock-free
map has none, matching the Queue's honest surface). aarch64-Linux inherits the
node-liveness caveat (#223/#650) like every node-allocating concurrent structure.

**Alternatives rejected.** A sharded `Mutex`+`dict` (simpler, full `dict` surface,
but lock-based — declined in favour of fully lock-free). Harris/Michael
marked-pointer physical deletion (the mark bit is a tagged pointer, barred by
D-0078 §4.4); tombstone + shadowing achieves lock-free delete within the
invariant, deferring physical reclamation. In-place value update via
`Atomic[Optional[V]]` (only single-word for reference `V`; rejected so `V` stays
unconstrained).

## D-0148 — `ConcurrentSet[K]` and the Treiber `ConcurrentStack[T]` (#184)

**Status:** Accepted. **Tier:** Experimental (D-0076). **Depends on:** D-0147
(`ConcurrentMap`), D-0146 (`AtomicArray`), D-0066 (`Atomic`), D-0078 (lean-on-GC).

Rounds out the #184 concurrent-collections surface with two small additive
prelude types, both `@shareable` (D-0113), pure Zap, no runtime-C:

- **`ConcurrentSet[K: Hashable]`** — a membership wrapper over
  `ConcurrentMap[K, bool]` (`new_concurrent_set[K]()`; `add`/`contains`/`remove`/
  `length`). Every lock-free, resizable, and GC-safety property of the map
  (D-0147) carries over unchanged; the stored `bool` is unused. A dedicated
  value-free split-order set is a possible later memory optimization.
- **`ConcurrentStack[T]`** — a lock-free **Treiber stack** (`new_concurrent_
  stack[T]()`; `push`, comma-ok `pop`). One `Atomic[CStackNode[T]]` head; push
  and pop are each a single-CAS retry loop. Reclamation leans on the tracing
  moving GC (D-0078 §4.3): a popped node is collected once unreachable, CAS is
  pointer-identity, and ABA is moot (a still-referenced node is never reclaimed,
  so its address is not reused under a stale CAS).

**Not done here:** a concurrent **priority queue / heap** — a lock-free heap is a
fundamentally different structure (skip-list or array-based) sharing none of this
machinery, and gets its own design ticket if demanded. Deletion/reclamation
limits inherited from D-0147 apply to the set; the stack has none (pop unlinks).
aarch64-Linux inherits the node-liveness caveat (#223/#650).

## D-0149 — no `inline` keyword; inlining is the toolchain's job (LLVM -O2 + LTO runtime boundary + codegen open-coding) (#841)

**Problem.** The C runtime (`zaprt.c`) is compiled to its OWN object file and
linked against the program object. The program is emitted and optimized as its own
LLVM module first, so the hot runtime fast paths — `zap_dict_get_str_i64` /
`zap_dict_set_*`, `zap_str_concat`, `zap_i64_to_str`, … — are opaque **external
declarations** at the program's optimize step and can never be inlined. Every
`d[k]` pays an out-of-line call (the costs measured in #837; the "`-O2` changed
nothing for the runtime calls" observation in #568/D-0144). This is the single
broadest performance lever left in the gap-to-Go set (#837/#839/#840/#841/#842):
it benefits every runtime call, not just dict/string.

**Decision — the language surface stays clean; performance comes from the
toolchain, not annotations.**

1. **Zap exposes NO `inline` keyword and no user-facing inlining pragma.**
   Inlining is entirely the optimizer's job. LLVM `-O2` already inlines Zap-level
   `def`s; there is no programmer-visible knob and there will not be one. A
   language that lets the author annotate `inline` ties the surface to one
   backend's heuristics and ages badly; keeping it out means the only contract is
   observable behaviour, and the toolchain is free to inline more (or less) over
   time with no source change.

2. **LTO extends the optimizer's reach across the program↔runtime boundary
   (this issue).** Under the `ZAP_LTO` build flag the program is emitted as **LLVM
   bitcode** (`Module::write_bitcode_to_path`, inkwell `llvm18-0`), the runtime is
   compiled to bitcode (`clang-18 -O2 -emit-llvm -c`), the two are **merged into a
   single module with `llvm-link`**, that module is optimized with **`opt -O2`**
   (which unambiguously runs the inliner over the whole module — `clang -O2` on a
   bitcode input codegens it but does not reliably re-run the IR optimizer), and
   `clang` codegens + links the result. Merging explicitly — rather than passing
   a `.bc` plus `-flto` and
   relying on the linker's LTO plugin — is what actually produces the
   cross-module inline: with one module the inliner sees both sides, and it needs
   no gold/lld plugin (an early `clang -flto program.bc zaprt.c` attempt did NOT
   inline — clang codegen'd the program bitcode on its own and `-O2` merely
   unrolled the hot loop, leaving the runtime calls out of line, which the
   `tests/lto.rs` disassembly assertion caught). One more step is required: clang
   stamps `target-cpu`/`target-features` on every runtime function while the
   inkwell program module carries none, and LLVM's inliner refuses to inline a
   callee whose features are not a subset of the caller's — so even after the
   merge the thin wrappers would not inline. The merged module therefore has
   those attributes **stripped from every function** (in-process via inkwell)
   before `clang -O2`, leaving it uniformly attribute-free so it codegens at the
   triple's default baseline (no feature lost) and the inliner crosses the
   boundary. Everything stays on **LLVM 18**
   (the inkwell program IR and the `clang-18`/`llvm-link` runtime bitcode must
   match — no version skew). The single merged module is a deterministic,
   closed-world inline; ThinLTO (to bound per-program optimize time on large
   programs) is a follow-up refinement. **The runtime bitcode is cached** —
   compiled + stripped once per (runtime source, collector, portable, clang,
   triple) and reused across every build (published by atomic rename under
   `$ZAP_LTO_CACHE`) — because it does not depend on the program; otherwise the
   whole runtime was recompiled at `-O2` and the whole merged module re-stripped
   for every program, which made an LTO golden/test run (hundreds of programs)
   crawl. The program bitcode is stripped up front too, so the merged module
   needs no per-build strip.

3. **Codegen open-coding of the hottest ops is the next lever (#842),** sequenced
   AFTER this issue and the dict-layout change (#840): once the structure lands,
   the compiler emits the fast path for the very hottest ops directly, so even the
   call-site disappears. Same principle — the toolchain, not the source.

**Runtime fast/slow split (so LTO has something small to inline).** Crossing the
boundary is necessary but not sufficient: LLVM's cost model will not inline a
*monolithic* runtime function (e.g. the ~300-byte dict probe) into a hot loop
even once the modules are merged. So the hot runtime ops are structured as a
small `always_inline` **fast path** + a `noinline` **slow path**: `zap_dict_get`
now inlines a first-probe IDENTITY check (word identity for int keys; pointer
identity for interned / same-object string keys — exactly the repeated `d["k"]`
case, D-0145) and tail-calls the out-of-line `zap_dict_get_slow` for value
comparison, probing, tombstones, misses and user-struct (`__eq__`) keys.
Identity is only ever a *sufficient* condition for equality, so the fast path
never returns a wrong answer. The fast path folds into the typed `zap_dict_get_*`
wrappers, which the LTO cross-module inliner then pulls into generated code; the
slow path stays a call. This also speeds the ordinary object-link build (the
wrapper carries the fast check inline), so the runtime source is no longer
byte-for-byte identical to pre-#841 — only the LTO *flag's* default-off
no-op-ness is (see Gate / default).

**Gate / default.** LTO is behind the `ZAP_LTO` environment build flag, read in
`build_executable` exactly like `ZAP_PORTABLE` (no new parameter threaded through
every caller). When unset, the build takes the **unchanged object-link path** —
compile the program to an object, compile the runtime, link — so turning the
flag off is a true no-op on the build *mechanism* (the runtime fast/slow split
above is a plain source change that applies to every build). The default is **OFF**: the LTO link is
slower and, unlike the long-exercised object-link path, is newly introduced, so a
toolchain image / CI opts in with `ZAP_LTO=1` (and `ZAP_LTO_CC=clang-18`) rather
than it defaulting on before it has soaked. Flipping the default on for release
builds is a one-line follow-up once CI has carried it.

**Correctness (preserved under whole-program LTO).**
- `zap_shadow_head_addr` keeps `__attribute__((noinline))` and must stay an
  out-of-line call even under LTO: it resolves the per-thread `zap_shadow_head`
  TLS slot on the CURRENT thread, and folding it into a cached thread-pointer base
  would make a migrated coroutine push/pop the wrong thread's shadow stack and
  free live objects (I#223 / #568). LTO honours the `noinline` function attribute;
  a test asserts it.
- The GC-frame + safepoint discipline (D-0144) is unchanged: the shadow-frame
  alloca escapes via `*zap_shadow_head = &frame`, so `-O2` cannot promote it away,
  and inlining a runtime call that contains a safepoint preserves the safepoint.
- The runtime bitcode is compiled with **`-fexceptions`** so clang does not
  blanket-mark its C functions `nounwind`. `zaprt.c` reaches `__cxa_throw`
  (`zap_raise`, `zap_scope_exit`, the `except*` group machinery), so those
  functions genuinely participate in Itanium unwinding. Without the flag, every
  C function is `nounwind`; once merged with the program, `opt -O2` trusts that
  attribute, rewrites the program's `invoke`s to the runtime into plain `call`s,
  deletes the landing pads, and any caught Zap exception unwinds past every
  handler to `std::terminate`. This is an **LTO-only** hazard — the object-link
  path never merges the two modules or re-runs the optimizer — so the flag is
  added only to the LTO runtime-bitcode compile (`lto_runtime_bitcode`), leaving
  the default build byte-for-byte unchanged.

**Tests.** `crates/driver/tests/lto.rs` is the deterministic guard: it builds a
hot `dict[str,int64]` read/update loop with and without `ZAP_LTO`, disassembles
both binaries, and asserts the baseline calls `zap_dict_get_str_i64` out of line,
the LTO binary has **no** such call (inlined), and the LTO binary **still** calls
`zap_shadow_head_addr` (noinline honoured) — arch-agnostic across the x86-64 and
aarch64 legs. `crates/driver/tests/perf.rs` gains an LTO-vs-non-LTO trend for
`dict_int`/`dict_string` (speedup reported; only a lenient no-regression floor
asserted, per the GC-golden determinism rule). CI re-runs a small, representative
golden slice under `ZAP_LTO=1` on both collectors — `dict_word_count` (the
inlined fast paths), `coroutines` (ucontext switch + GC shadow stack),
`concurrent_counter_coro_stress` (GC safepoints under concurrency) and
`except_star_routing` (exception unwinding across a `scope`/`spawn` boundary) —
via the `ZAP_GOLDEN_ONLY` allowlist in `golden.rs`. The full corpus runs under
the default object-link build: re-linking every program under `opt -O2` added
minutes per leg for no extra coverage, and the slice above exercises the
LTO-specific surface (inlining, GC/safepoints, exception unwinding).

## D-0150 — LTO strips the dead runtime at link time (`--gc-sections`), not by IR internalize (#841)

**Context.** The `ZAP_LTO` build (D-0149) merges the WHOLE C runtime (`zaprt.c`
— http/json/crypto/regex/yaml/…) into every program so the cross-module inliner
can pull the hot fast paths in. But a single-module `opt -O2` cannot then DROP
the parts a given program never calls: the runtime functions have external
linkage, so they are not provably dead, and the linker keeps them. Result: even
a `dict`+`print` program linked an LTO binary carrying the entire runtime —
measured **430 KB**. Smaller binaries matter beyond disk: less to `mmap`/page in
at `exec`, which cuts cold-start latency (e.g. the AWS `provided.al2023` Lambda
base, where the portable profile already targets startup, D-0082).

**Decision.** Under LTO (default; opt out with `ZAP_LTO_NO_PRUNE`), compile the
merged module with `-ffunction-sections -fdata-sections` and link with
`-Wl,--gc-sections`, and DROP `-rdynamic`. The linker then garbage-collects
every function/datum section no retained section references — roots are `main`,
the GC's `.init_array` constructors, and anything address-taken — so the dead
runtime never reaches the binary. `dict_word_count` fell **430 KB → 76 KB
(5.7×)**; both binaries produce identical output. `-rdynamic` is dropped because
it exports every global to `.dynsym`, anchoring it as a GC root and defeating the
strip; this trades away the profiler/fault symbolication of Zap function names
(#78/#77) in a pruned build, exactly as the portable/static profile already does
(D-0082) — `ZAP_LTO_NO_PRUNE` restores both the full runtime and `-rdynamic`.

**Why not prune in IR (`internalize` + `globaldce`) before `-O2`.** That would
also cut per-program *optimize* time (opt sees a smaller module: measured ~6×)
and shrink further (~8×). It was implemented, then **rejected**: internalizing
the runtime flips its scheduler / GC / race-detector globals to internal
linkage, and `-O2` then assumes nothing outside the module observes them and
hoists/caches loads another thread mutates. The full golden corpus under LTO
caught the miscompile — clean `--race` fixtures reported false races (exit 66)
and concurrent goldens hung. Link-time `--gc-sections` is **sound** because it
never re-optimizes: `opt -O2` runs with the runtime at external linkage, so
codegen for live code — and the threaded runtime — is byte-for-byte what it was.
The size win is kept; cutting per-program *optimize* time soundly needs true
ThinLTO (import only referenced functions) and is a separate future item — the
acute CI cost is already handled by the scoped `ZAP_GOLDEN_ONLY` LTO step
(D-0149), so optimize time now only affects per-program builds under a future
default-LTO flip.

**Tests.** `crates/driver/tests/lto.rs` gains
`lto_pruning_drops_dead_runtime_and_shrinks_binary`: it builds the hot-dict
fixture under LTO and under `ZAP_LTO_NO_PRUNE` and asserts the pruned binary is
well under half the un-pruned one (measured ~5.7×; a conservative 2× bound keeps
it non-flaky). The existing inline/`noinline` guard still passes (pruning does
not touch optimization), and CI's scoped golden slice runs under `ZAP_LTO=1` on
both collectors.

## D-0151 — Escape analysis: stack-allocate non-escaping leaf values (#839)

**Status:** Accepted. **Relates:** D-0143/D-0144 (#568 frame-skip & inlined
safepoint), #838 (one-object `ZapStr`), #663/#672 (precise Immix static roots),
#92 (finalizers), #714 (GC north star). **Discussion:** zaplang-io/zap #849
(debate & rationale).

A conservative escape-analysis pass over the ZIR (`crates/ir/src/escape.rs`, run
from `lower_module_opts` after lowering and before codegen, so it applies to the
AOT path, the REPL JIT, and `zap ir`) lowers a heap allocation whose produced
value **provably does not escape its function** to a stack allocation instead of
a GC heap allocation.

**v1 scope.** Stack allocation applies ONLY to non-escaping values that are both
(a) **leaf / pointer-free** — holding no outgoing heap pointers — and (b)
**finalizer-free**:
- a **reference struct** (D-0023, not a `value struct` / tuple / interface-box
  cell) all of whose fields are scalar (`!Ty::is_ptr`) → `Inst::StackStruct`
  (an entry-hoisted `alloca` + zero-init, #91);
- a transient **f-string** `Inst::StrBuild` (pointer-free atomic `str`) → an
  inline stack buffer of `K = 64` bytes with a runtime heap spill when the summed
  length exceeds `K` (`zap_strbuild_into`). `StrBuild` also folds the former
  left-folded `zap_str_concat` chain into one allocation (#837 lever-3(b)).

**Conservatism.** The escape lattice is monotone to *escape*; any allocation
site, callee, or alias the pass does not understand resolves to *escape* (heap).
A value escapes if it is returned, stored into a heap object / collection / global
slot or a non-local (address-captured) slot, captured by a closure, boxed behind
an interface, or passed to any call that may retain it. A callee retains unless it
is on a tight allowlist of pure readers/probes proven not to retain, alias, or
return a pointer argument (`zap_dict_get`/`_contains`, `zap_set_contains`,
`zap_list_get`, `zap_str_len`/`_concat`/`_eq`/`_hash`, `zap_fmt_*`, `zap_render*`);
every closure/interface dispatch, `spawn`, and user call is opaque, hence
retaining. A wrong "does not escape" is a use-after-free, so ambiguity always
fails safe to the heap.

**Size caps** (tunable; all fail safe to heap): per-allocation `MAX_STACK_ALLOC`
= 256 B, per-function `MAX_FRAME_BUDGET` = 4096 B summed over **distinct static
sites** (a promoted site in a loop is one entry-hoisted slot, reused each
iteration), and the string bound `K` = 64 B. Zap is stricter than Go (64 KB
implicit / 32 B string) because coroutines run on fixed OS-thread stacks rather
than growable goroutine stacks.

**GC safety (moving Immix).** A stack slot is never relocated by the collector.
A `StackStruct` holds no outgoing heap pointers, so it is excluded from the
shadow-frame roots (keeping the D-0144 frame-skip) — sound because the value does
not escape and there is no interior root to miss. A stack `StrBuild` keeps its
ordinary direct-root slot, because it may **spill to a heap string** at run time
when the join exceeds the inline buffer, and that spill must be a precise root
(rooting the stack-buffer case is harmless — the collector validates each root
against the heap-block registry and ignores a stack pointer). Every ZIR node that
defines a pointer value is registered in codegen's `inst_dest` so its result is
rooted at the def site. Safe across a GC safepoint and across a `spawn`/`scope`
boundary (a spawned/scoped argument has escaped). `is` identity is preserved
(distinct allocation ⇒ distinct stable stack address).

**Deferred.** Pointer-holding non-escaping structs (v2 — require the precise
static-root scanner, #663/#672, extended to scan a stack object's interior heap
fields as roots). Finalizable objects (#92 — today only `Ty::Py`, itself a
pointer) stay permanently heap. A `readline`-style reader-cooperation ABI for
line-by-line file reads (v1.1).

**Verification.** ZIR-level assertions both directions; a dual-collector golden
(`escape_stack_promote_gc`) keeping a stack struct and a transient f-string key
correct across forced `gc.collect()` under churn (contents only, never heap
bytes); the `fstring_only` / `dict_string` perf benches (#568 harness). Verified
on an LLVM-18 host under both collectors. No `GRAMMAR.ebnf` change — escape
analysis is invisible to syntax and to observable semantics.

## D-0152 — run the LLVM middle-end `-O2` pipeline before object emission (#857)

**Status:** Accepted. **Amended by D-0157 (#867):** this decision optimizes the
*program* module on the non-LTO path but left the *runtime* translation unit
(`zaprt.c`) at `-O0`; D-0157 compiles that runtime TU at `-O2` by default (with
`--debug` → `-O0`), closing the gap. **Relates:** D-0143/D-0144 (#568 frame-skip
& inlined volatile safepoint poll), D-0149/D-0150 (#841 LTO `opt -O2` on the
merged module), #714 (GC/perf north star), #839/D-0151 (escape analysis).
**Problem:** #857 — compute-bound Zap was ~6× slower than Go.

**Problem.** `zapc` emitted LLVM IR and handed it **straight to the backend** —
`TargetMachine::write_to_file(module, FileType::Object, …)` — with no middle-end
pass pipeline run first. `write_to_file` is `llc`-equivalent: it runs instruction
selection / register allocation / scheduling but **not** the IR transform passes
(`mem2reg`/SROA, instcombine, GVN, LICM, …), which live in the `opt` pipeline and
were never invoked. Consequently every local — emitted as an `alloca` — stayed in
its stack slot: a tight GC-free loop (`s = 0; for i in 0..N: s += i`) reloaded and
stored its induction variable and accumulator to memory every iteration
(`i` at `0x8(%rsp)`, `s` at `0x10(%rsp)` in the `objdump`), ~6× slower than Go's
register-only loop. This was the single highest-leverage compute lever left: it
helps **every** function with loop/temporary locals.

**Decision.** The normal (non-LTO) native build runs the new-pass-manager
`default<O2>` pipeline on the program module (`Module::run_passes`, inkwell
`llvm18-0`) **before** `write_to_file`, in `compile_object`. Loop/temporary
scalar locals are register-promoted (`mem2reg`/SROA) to SSA and the hot loop stops
round-tripping to the stack. `$ZAP_OPT_LEVEL` (`0`/`1`/`2`/`3`/`s`/`z`) overrides
the level for A/B measurement; `$ZAP_NO_OPT` skips the pipeline entirely (the
byte-for-byte pre-#857 behaviour) for bisecting a suspected mis-optimization.

**Reconciliation with LTO (D-0149/D-0150).** The two optimize paths do not
overlap and never double-opt: the default path emits a native **object**
(`compile_object`) and now optimizes it here; the `ZAP_LTO` path emits **bitcode**
(`compile_bitcode`, no in-module opt) and optimizes the program⊕runtime *merged*
module with `opt -O2` later. The `-O2` applied to generated code is therefore the
**same pipeline on both paths**; LTO additionally inlines the runtime across the
boundary.

**GC safety (precise moving Immix, D-0144).** `-O2` runs over generated code on
the LTO path already, where the GC / `--race` / preemption goldens are green, so
running it on the program module alone is a subset of an exercised configuration.
The invariants the optimizer must not break hold structurally:
- **Shadow-stack root stores survive.** The shadow-frame `alloca` is address-taken
  via `*zap_shadow_head = &frame` — it escapes to an external function — so
  `mem2reg`/SROA cannot promote it away and the per-root stores are not dead; a
  collection walking the shadow stack still finds every root.
- **Safepoint polls are not hoisted, reordered or deleted.** Each poll loads
  `zap_gc_wanted`/`zap_collecting`/`zap_preempt_any` with **volatile** loads
  (D-0144): LICM cannot hoist a volatile access out of a loop, DCE cannot drop it,
  and a volatile memory op keeps the loop itself from being deleted — so a tight
  GC-free loop still polls every iteration (the `*preempt*` / `gc_*_stress`
  goldens stay live). The cold slow path's `zap_safepoint` is an opaque external
  call, never eliminated. Register promotion applies only to the *non-escaping
  scalar* locals, which carry no GC meaning.

Only the GC-meaningless scalars move to registers; nothing a collection reads is
weakened. Gating the pipeline to provably-GC-free functions (#568) was the
fallback had an invariant failed; it was not needed.

**Secondary, deferred.** Coalescing the three per-iteration safepoint-poll flag
loads into one word (or polling every N iterations) is a separable follow-up
(#857 "Secondary"), tracked apart from this pipeline change.

**Verification.** Codegen IR tests (deterministic, machine-independent): the raw
translation keeps `i`/`s` in `alloca`s with no phi (reproduces the defect), and
after the pipeline the hot GC-free loop promotes them to SSA `phi` with **no**
`alloca` while the volatile back-edge safepoint poll survives; a GC-using function
still keeps its shadow frame and root stores under `-O2`. Wall-clock trend in
`crates/driver/tests/perf.rs` (`tight_loop`/`fib`); the full GC / `--race` /
preemption golden suites gate the invariants. No `GRAMMAR.ebnf` change — the opt
pipeline is invisible to syntax and to observable semantics.

## D-0153 — link libpython only when the program `import python`s (#852)

**Context.** Every compiled Zap binary hard-linked `libpython3.12` as a
`NEEDED` dynamic dependency — even a trivial `def main(): print(0)` that never
`import python`s. `readelf -d` on the empty program listed `libpython3.12.so.1.0`
among its NEEDED libs, so `ld.so` had to locate, `mmap` and relocate libpython
(several MB) at **every** process start. A `strace -f -c` showed the Zap-vs-Go
startup gap (~5 ms vs ~3 ms) dominated by userspace loader work (the `.so`
mmap/reloc), not syscalls, and libpython is the heaviest of those objects. It
also meant a program with nothing to do with CPython refused to start without a
matching libpython present — at odds with the portable / AL2023 story (I#287,
#287). CPython embedding backs the `import python` interop (D-0012, #27); its
`zap_py_*` C-API calls are lowered **only** for a bound `import python` alias
(`crates/ir/src/lower.rs`), so a program without that import references no
libpython symbol — the NEEDED entry was pure dead weight.

**Decision.** Make the CPython link **conditional on the import graph**. The
front end module-links the whole local import graph into one module before
codegen (D-0081), and `modlink` keeps every `import python` item (it drops only
Zap `import <name>`), so a single scan of the merged module answers whether the
*whole program* reaches `import python` (`program_uses_cpython`). `build_executable`
embeds CPython — emitting the `libpython` NEEDED and the `pkg-config
python3-embed` cflags/libs — **only** when that scan is true (and neither the
portable profile nor Windows has already opted out). Otherwise it takes the
exact same `-DZAP_NO_CPYTHON` path the `--portable` profile (I#287/D-0082) and
Windows v1 (I#198) already use: the runtime's `import python` entry points
compile as catchable-error stubs (`zap_py_unavailable` → `zap_panic`, an ordinary
catchable `Exception`) and no libpython links. A non-Python program also no
longer probes `pkg-config` at all, so it builds on a host without `python3-dev`.

**Reused, not new.** This adds no new link profile — it auto-selects the existing
stub path for non-Python programs. The explicit `--portable` / `ZAP_PORTABLE`
override is unchanged and still forces the no-CPython path regardless of the
import graph; the portable/al2023 story (I#287) is untouched. The REPL JIT
(`jit.rs`) still embeds CPython unconditionally: it builds incrementally and
cannot know the final import graph ahead of time, and interactive startup cost is
not the concern here.

**Scope.** libpython only. The sibling defect that OpenSSL/PCRE2/zlib are also
eagerly linked (#853) is separate and deliberately out of scope — those stay on
the common link line.

**Verification.** `crates/driver/tests/link_cpython.rs` (walled garden, via
`readelf -d`): (a) a program that does NOT `import python` has **no** `libpython`
NEEDED entry and still runs; (b) a program that DOES `import python` still links
libpython (the `python_interop` golden covers that it still runs under the full
CI build with `python3-dev`); (c) the `--portable` stub path still raises a
**catchable** exception when `import python` is used (caught by `except
Exception`, exit 0). The ELF assertions skip on non-Linux / without `readelf`;
CI's Linux leg exercises them. No `GRAMMAR.ebnf` change — the link gate is
invisible to syntax and to the observable semantics of any program (a non-Python
program never referenced libpython; a Python program links it exactly as before).

## D-0154 — link OpenSSL/PCRE2/zlib only when the program reaches them (#853)

**Context.** The sibling of D-0153. Beyond libpython, every compiled binary also
eagerly hard-linked the optional C backends used by parts of the stdlib —
**PCRE2** (`libpcre2-8`, regex), **zlib** (`libz`, `zlib`/`gzip`), and **OpenSSL**
(`libssl`/`libcrypto`, the `tls` module, the OpenSSL-backed `crypto` primitives,
and the http `https://` client) — even when the program used none of them.
`readelf -d` of `def main(): print(0)` listed all of them `NEEDED`, so `ld.so`
mapped and relocated each at every process start, and the binary refused to run
without them present (startup-floor / footprint / portability cost in #853).

**Decision.** Drive the optional-backend `NEEDED` set from the program, exactly
as D-0153 does for CPython. `build_executable` lowers the program and scans every
`Call`/`Invoke`/`FuncAddr` for each backend's runtime **seam symbols**
(`program_backend_use`); a backend's library is linked only when its seam is
reached, otherwise that backend's `zaprt.c` code is compiled out behind
`-DZAP_NO_PCRE2` / `-DZAP_NO_ZLIB` / `-DZAP_NO_OPENSSL` and references no symbol
of it. The scan is the exact symbol the generated code references, so there are
no false negatives — a reached backend is always linked.

**Seam mapping (precise, erring toward over-linking never a miss).**
- `libpcre2-8` ⟺ `zap_regex_*`. zlib-independent.
- `libz`       ⟺ `zap_zlib_*` / `zap_gzip_*`. The net/http runtime does not use
  zlib, so http does not drag it in.
- `libssl` + `libcrypto` ⟺ `zap_tls_*`, `zap_http_*`, or an OpenSSL-backed
  `zap_crypto_*`. The http client embeds its `https://` path inline (the URL is a
  runtime string, so https cannot be ruled out at compile time), so ANY http use
  is treated as needing OpenSSL — conservative but sound. The self-contained
  `zap_crypto_sha*` / `md5` / streaming-hash / `hmac_*` / CSPRNG family is pure C
  (verified: no OpenSSL symbol is referenced below the OpenSSL region in
  `zaprt.c`) and is EXCLUDED, so a program that only hashes links no OpenSSL.

**No stubs (unlike D-0153).** CPython needed catchable-error stubs because the
explicit `--portable` profile can drop libpython while a program still `import
python`s. Here a program that reaches no backend seam references none of the
gated symbols, so the compiled-out functions are simply absent — no stub needed.
The regex/zlib entry points DO keep a tiny catchable-error `#else` stub (so the
seam still links if ever reached under the gate); OpenSSL, whose TLS path is
threaded through the shared `net` read/write via a `ZAP_CONN_TLS` tag, instead
guards only those TLS branches (the plaintext path stays) and compiles the TLS
transport + crypto block + http client out wholesale.

**Scope / interaction.** Independent of and composed with D-0153 (a `print(0)`
now links none of libpython/libpcre2/libz/libssl/libcrypto). The explicit
`--portable` / `ZAP_PORTABLE` profile is unchanged and still statically links
whatever the program reaches. The REPL JIT keeps linking everything (it builds
incrementally and cannot know the final program). As a side benefit on the
default (non-LTO) path the whole runtime is recompiled per build, so compiling
the backend code — chiefly the heavy OpenSSL headers — out of a non-using build
also trims that compile.

**Verification.** `crates/driver/tests/link_optional_libs.rs` (walled garden, via
`readelf -d`): a no-backend program links none of the five optional libs and
runs; regex links only libpcre2, zlib only libz (no cross-contamination); the
self-contained `crypto.sha256` links no OpenSSL (exclusion-set guard); and
OpenSSL-backed crypto (`crypto.blake2b`), `tls.connect`, and `http.get` each link
`libssl`/`libcrypto`. Validated on the LLVM-18 box (empty/sha256/regex/zlib build
and run; blake2b exercises the OpenSSL-on path). ELF assertions skip on non-Linux
/ without `readelf`; a missing `-dev` package skips that case. No `GRAMMAR.ebnf`
change — the gate is invisible to syntax and to observable semantics.

## D-0155 — coalesce the three safepoint-poll flags into one word (#860)

**Context.** The inlined back-edge safepoint poll (D-0143/D-0144, #568) loads
three separate exported `volatile int` globals every iteration —
`zap_gc_wanted`, `zap_collecting` (zapgc.inc.c) and `zap_preempt_any` (zaprt.c) —
ORs them, and branches to the out-of-line `zap_safepoint` slow path when any is
set. On `bench/perf-compare/loop_sum.zap` (30M iterations) that is **90M loads**
of three globals that are almost always zero. Once D-0152 (#857) register-promotes
the loop locals, these three poll loads are the visible remaining per-iteration
cost of a tight loop — carved out of #857 as "Secondary" and tracked as #860.

**Decision.** Pack the three advisory flags into three **bit lanes of one**
`volatile uint32_t zap_safepoint_flags` (zaprt.c), so the poll is a **single**
`load volatile i32` + `icmp ne i32 %f, 0` + hinted branch (`Cg::gc_safepoint`),
down from three loads + two ORs + compare. The load stays `volatile` (so D-0152's
`-O2` middle-end still cannot hoist it out of the loop) and the opaque
`zap_safepoint` slow path is unchanged. **Nothing about when a safepoint is taken
changes** — same entry + loop-header placement (D-0144 `safepoint_blocks`), same
frequency, same latency. Only the flag *encoding* changes, so a coalesced-word
false positive (any lane set) is the same harmless extra slow-path visit as
before: the slow path still does the precise per-M preempt check and the GC
handshake under `zap_stw_mu`.

```
ZAP_SP_GC_WANTED  0x1   /* a collection is due (set by alloc)        */
ZAP_SP_COLLECTING 0x2   /* a collection is in progress               */
ZAP_SP_PREEMPT    0x4   /* some M has a pending fairness preemption   */
```

**Concurrent writers (why this is the substance of the change).** The three
lanes have three independent writers: the allocator sets GC_WANTED
(`zap_account_refill`, large-object alloc); the collector sets COLLECTING and
clears GC_WANTED at collection start and clears COLLECTING at the end
(`zap_collect_now`); the fairness monitor republishes PREEMPT every ~10 ms tick
as the OR of every M's `preempt` latch. With one shared word a plain store would
read-modify-write the whole word and clobber another writer's lane, so set/clear
are **atomic bit RMW** — `__atomic_fetch_or` / `__atomic_fetch_and`, `RELAXED`
(these are advisory flags whose slow path re-checks the precise per-M /
per-collection state under the STW mutex; `m->preempt` is itself a RELAXED latch,
D-0121). The monitor's PREEMPT publish becomes a conditional lane set/clear via
the same atomics. Reads use `zap_sp_test(mask)` — a RELAXED atomic load of the
word masked to the lane(s), a single aligned 32-bit load, the same cost as the
old per-flag read; `zap_sp_test(A | B)` tests "any of A, B", so a combined
`zap_gc_wanted || zap_collecting` check is one masked load.

**Read-site sweep.** Every runtime read of the old flags was rewritten to a
lane test (`zap_safepoint` fast path and collector STW spin loops in zapgc.inc.c;
the profiler-signal guard in zaprt.c), and the two old `volatile int` definitions
were removed — a single missed read site still testing an old separate global
would be a silent missed-collection / missed-preempt bug, so the sweep is
complete (grep of both runtime files shows no remaining `zap_gc_wanted` /
`zap_collecting` / `zap_preempt_any` outside historical comments). Codegen now
declares and loads the single `@zap_safepoint_flags` symbol instead of three.

**Build split.** The word is defined in zaprt.c (not zapgc.inc.c) and on BOTH
builds, because the shared fairness monitor publishes the PREEMPT lane under Boehm
too; under Boehm the GC lanes are unused and compiled code never reads the word
(Boehm preempts via a direct signal switch, not the inline poll).

**Verification.** `crates/codegen/src/lib.rs`:
`safepoint_poll_is_a_single_coalesced_load` asserts a single-poll function emits
exactly ONE `load volatile i32` of `@zap_safepoint_flags` and none of the three
old symbols; `gc_free_loop_keeps_backedge_safepoint` additionally asserts the
volatile-load count equals the poll count (one load per poll).
`crates/driver/tests/safepoint_coalesce.rs` (objdump, toolchain-gated like
`lto.rs`) confirms it survives to machine code: the hot loop references
`zap_safepoint_flags` (one load per `zap_safepoint` slow-path call) and the final
binary references none of the three old symbols. The GC / `--race` / preemption
goldens (`gc.rs`, `preemption.zap`, `gc_preempt_stw_stress.zap`,
`concurrent_queue_gc_preempt_stress.zap`) stay green — correctness unchanged. The
`perf.rs` `tight_loop` wall-clock is a trend signal (no exact-time assertion,
per the GC-golden determinism rule); the measured per-iteration win shows only
once D-0152 register-promotes the loop, but the change is correct and mergeable
independently. No `GRAMMAR.ebnf` change — invisible to syntax and observable
semantics.

## D-0156 — bucketed / struct-of-arrays dict & set layout with per-slot hash tags (#840)

**Context.** `dict`/`set` was open-addressing with linear probing over a **flat**
`ZapEntry[]` — `{ uint8 state; int64 key; int64 val; uint64 hash }`, 32 bytes per
slot (the cached `hash` added by #837/D-0145). Every probed slot dragged a whole
32-byte entry into cache, and every non-matching full slot was inspected in full.
The #837/#838 forensics (Discussion #858) showed the `dict_int` isolation bench —
int keys, hash already cached, no string cost — still ran ~0.7× Go's map: a
structural table-mechanics gap, not a hashing or string cost. That is #840.

**Two prototypes, picked with numbers.** A standalone C microbench of the table
in isolation (the dict/set code is pure C) compared three layouts on the exact
`perf.rs` workload (100k sequential insert then lookup, int and string keys) plus
collision and tombstone-churn scenarios, each verified against a checksum:

| workload (ns/op)             | flat (old) | full bucketed | SoA (chosen) |
|------------------------------|-----------:|--------------:|-------------:|
| int insert+lookup (dict_int) |       73.1 |          69.4 |     **32.4** |
| int lookup ×10               |       27.9 |          42.8 |     **16.2** |
| string insert+lookup         |       94.9 |          89.1 |     **80.5** |

The **full bucketed** layout (Go `hmap`/`bmap`: 8-slot buckets, 8-wide SIMD tag
scan) was *eliminated* — more complex (overflow/resize/iteration rewrite) AND
slower here than SoA on every workload: at a 0.75 load factor the probe chains
are short, so the fixed 8-wide tag load never pays off and the bucket scatter
hurts first-probe hits. The **struct-of-arrays** alternative won decisively.

**Decision.** The slot array is **one `zap_ptrbuf` buffer in SoA form**, carved
into four parallel regions `tags[cap] (1B) | keys[cap] (8B) | vals[cap] (8B) |
hashes[cap] (8B)` — 25 bytes/slot (set omits `vals`: 17 bytes/slot). State folds
into the tag byte: a slot's **tag** is the top 8 bits of its hash, biased out of
two reserved sentinels — `0` EMPTY, `1` TOMB — so a real key's tag is always
`>= 2` and can never alias a sentinel. A probe scans only the dense 1-byte `tags`
stream (64 slots per cache line, SIMD-friendly); a tag mismatch rejects a slot
with one byte compare, and a tag MATCH *always* falls through to the definitive
compare — never a false hit.

**Int keys skip the hash gate.** On a tag hit an int key compares its word
directly (`keys[j] == key` is definitive — equality there needs no hash), so the
int path never reads the `hashes` region at all. That is the lever that turned a
naive SoA (which read all four arrays on every first-probe hit and *regressed*
pure lookup ~13%) into a 1.7–2.3× win: int lookup touches `tags` + `keys` only.
A **string/struct** key keeps #837's full-hash gate before the `memcmp`/`__eq__`.
`hashes[]` is still written on every insert so `resize` rehashes from the stored
hash (no FNV / `__hash__` recompute) and `copy` is a single `memcpy` of the whole
buffer (slot indices preserved). The split fast/slow `zap_dict_get` (D-0149) is
kept: the inlinable fast path is "first probe, tag hit, key found by identity".

**Semantics are byte-for-byte preserved** (the walled-garden bar). Insertion is
unchanged, overwrite/`del`+tombstone/tombstone-reuse/`len`/growth thresholds
(0.75 load, power-of-two) are unchanged, `@derive(Hash)`/`@derive(Eq)` struct keys
(D-0047) and float-key NaN-reject / `-0.0`→`+0.0` (D-0138) are untouched.
Enumeration order stays **unspecified** (hash/probe order, D-0059); all existing
dict/set goldens are order-independent and stay green unchanged. New stress
goldens (`dict_int_stress`, `dict_collision_stress`, `set_stress`, `dict_edge`)
add resize-under-load, long-probe-chain collisions, tag-collision discrimination
(a distinct key sharing a tag must not alias), tombstone churn + reuse, and the
empty/singleton edges.

**GC.** The entries buffer stays ONE atomic `zap_ptrbuf` allocation, so the
precise collector still forwards it with a single `zap_process_slot(&d->buf)`,
then re-derives the region bases from the (possibly relocated) buffer and walks
the pointer `key`/`val` words of each full slot (`tag >= 2`) — gated on
`key_ptr`/`val_ptr` exactly as before. A `KEY_FN` `__hash__`/`__eq__` callback can
relocate the buffer mid-probe, so every probe re-derives its region bases from
`d->buf` (the same re-read discipline the flat layout got from `d->entries[j]`);
the callback-free int/str paths have no intervening store, so the optimiser hoists
those loads. Syntax-checks clean under both `ZAP_GC_IMMIX` and Boehm.

**No language, grammar, or ABI-surface change** — a pure runtime data-structure
change in `crates/codegen/src/zaprt.c` (+ the GC trace in `zapgc.inc.c`). The
`dict[K,V]`/`set[T]` entry points and their signatures are unchanged, so no
codegen change was needed. `design/RUNTIME-ABI.md` already documents the exact
`dict` probing scheme / load factor / tombstones as **unspecified** (§"What is
NOT guaranteed"), so this layout is within the stated contract.

## D-0157 — the C runtime compiles at `-O2` by default; `--debug` builds it at `-O0` (#867)

**Status:** Accepted. **Relates:** D-0152 (#857 — the program module's own
`default<O2>` middle-end pipeline), D-0149/D-0150 (#841 — the opt-in `ZAP_LTO`
cross-module inlining path), #714 (GC/perf north star), D-0156 (#840 — SoA dict).
**Amends:** D-0152's "normal (non-LTO) native build" characterisation — that
decision optimized the *program* module but left the *runtime* translation unit
at `-O0`; this decision closes that gap. **Amended by D-0160 (#869):** the
`x86_64`-only target gate described below was removed once the aarch64 `-O2`
crash was root-caused and fixed in the runtime; the `-O2` default now applies on
every target.

**Problem.** On the default (non-LTO) object-link path the C runtime
(`zaprt.c` — the whole dict/set/string/GC machinery, one translation unit) is
compiled as its OWN object and linked against the program object. The `cc`
invocation in `build_executable` (`crates/codegen/src/lib.rs`) passed **no `-O`
flag**, so the system `cc` built the entire runtime at **`-O0`**. #857/D-0152
optimized the *program* module (`default<O2>` before `write_to_file`), but every
hot generated op still called into an **unoptimized runtime** — the single
biggest remaining Zap-vs-Go gap measured on the perf box. At `-O0` the typed
accessors (`zap_dict_get_i64_i64`, …) are stack-spilled with ~5 out-of-line
helper calls per lookup (`zap_key_hash`, `zap_tag`, `zap_d_tags`/`keys`/`vals`);
at `-O2` the `static inline` table accessors fold in and the `always_inline`
fast path (D-0149/D-0156) collapses to ~47 register-allocated instructions with
one call.

**Evidence (zap-ci EC2 box, c7i, LLVM-18, main @0e52dcd).** `dict_int` (200k
int-keyed inserts + lookups), pinned best-of-25 median:

| runtime opt     | median | vs Go (22.5ms) |
|-----------------|-------:|---------------:|
| `-O0` (previous)| 26.9ms | slower         |
| `-O2` (default) | 19.0ms | **faster**     |

Compile time for one program: `-O0` ≈ 0.73s, `-O2` ≈ 3s (the runtime TU is
large). True cross-module LTO (`ZAP_LTO`, D-0149/D-0150) fully inlines the
accessor into `main` but measures ≈ `-O2` (18.5ms) for ~5× the build time.

**Decision.** The default (non-LTO) path compiles `zaprt.c` at **`-O2` on
`x86_64`** (`runtime_opt_flag(false, true)` → `cmd.arg("-O2")` on the runtime `cc`
invocation, which compiles `rt_path` — and the Windows A1/A3/A4 TUs — at that
level; the already-codegen'd program object is only linked, so its code is
unaffected). `zap build --debug` (and `zap run --debug`) passes `-O0` instead
(`runtime_opt_flag(true, _)`), for fast iteration — the `cargo` debug/release
intuition. The flag is plumbed `CLI → parse_compile → compile_for → backend →
build_executable(debug)`; it defaults OFF (optimized). `zap test` harness binaries
build with the default optimized runtime (they are executed, not iterated on).

**Target gate: `-O2` default is x86_64-only (for now). — SUPERSEDED by D-0160
(#869): the gate was removed; this paragraph is the history.** The `-O2` default
applies ONLY to `x86_64`, where #867 measured it and CI validated it (the `full`
job's whole golden + conformance suite is green at `-O2`). On every other target
— notably **`aarch64`** — the runtime stays at `-O0`. At `-O2` the aarch64 runtime
**miscompiles the POSIX `ucontext` coroutine switch**: the `scope_cleanup`
conformance program SIGSEGVs (signal 11) under BOTH collectors (so it is the
runtime C, not the GC — the `arm64` `gc-boehm` AND `gc-immix` legs both failed on
the first #868 push). The classic hazard — a value live across `swapcontext`
cached in a callee-saved register the switch path does not round-trip the way
`-O2` assumes, which x86_64's allocation tolerates and aarch64's does not. Keeping
non-x86_64 at `-O0` is exactly `main`'s pre-#867 behaviour there, so it is a strict
no-regression hold, not a workaround that hides a fault: the aarch64 `-O2`
miscompile is reported as a core defect in **I#869** and left for the maintainer
to assign; extending the `-O2` default to aarch64 is gated on that fix. `--debug`
is `-O0` on every target. (This is the arch gate added after the first #868 CI
run surfaced the aarch64 crash; the x86_64 win and the flag are unchanged.)

**Why not `-flto` / default-on LTO.** The perf data shows LTO ≈ `-O2` here (the
hot dict fast path is already small and the accessor's cost is table mechanics,
not the former program↔runtime call) for ~5× the build. So `-flto` is **not**
added and `ZAP_LTO` stays **opt-in and unchanged** (D-0149/D-0150): under
`ZAP_LTO` the runtime bitcode is compiled at `-O2` in `lto_runtime_bitcode`
regardless of `--debug`, and the merge + `opt -O2` are untouched. `--debug` is a
no-op on the LTO path (LTO is a release/perf path by nature).

**Relationship to D-0152.** D-0152 optimizes the *program* module; this optimizes
the *runtime* TU. They are orthogonal: `--debug` deliberately lowers ONLY the
runtime opt level (the dominant compile-time cost — the runtime TU is large; the
program module's `opt -O2` is comparatively cheap). The program module's own
level stays governed by D-0152's `ZAP_OPT_LEVEL` / `ZAP_NO_OPT` env knobs, which
`--debug` does not touch.

**GC / correctness.** `-O2` on the runtime TU is a strict superset of an
already-exercised configuration: the `ZAP_LTO` path (D-0149) already optimizes
the runtime at `-O2` (as bitcode) with the GC / `--race` / preemption goldens
green, and the precise-Immix invariants hold structurally — the shadow-frame
`alloca` escapes via `*zap_shadow_head = &frame` (not promotable), safepoint polls
are volatile (not hoistable/removable), and `zap_shadow_head_addr` / `zap_key_hash`
keep `__attribute__((noinline))`. Observable semantics are identical at `-O0` and
`-O2`; `--debug` changes only build time vs. run speed.

**Tests.** `crates/driver/tests/runtime_opt.rs` is the deterministic behavioural
guard: it builds a hot `dict[int64,int64]` loop in the default mode and under
`--debug`, disassembles `zap_dict_get_i64_i64`, and asserts the default build
inlines the `static inline` table accessors (no out-of-line call survives) while
`--debug` does not (a call survives + strictly more calls), with the `noinline`
`zap_key_hash` called out of line in both as the anchor. It runs on every target
(the `x86_64`-only gate was removed by D-0160) and skips cleanly where `objdump`
is absent. `crates/codegen/src/lib.rs`'s unit test pins `runtime_opt_flag`'s exact
flags (`-O2` default, `-O0` under `--debug`; toolchain-independent), and `crates/driver/src/cli.rs` covers `--debug` parsing
on `run`/`build`/`ir`.

**Build-time: the runtime object is cached.** The runtime TU does not depend on
the program, so recompiling it for every build — ~3s at `-O2` vs ~0.7s at `-O0` —
would have made a golden / `zap test` run (hundreds of builds) pay that cost
hundreds of times, landing the `-O2` default CI-slow. So the default object-link
path now compiles `zaprt.c` to a cached `.o` ONCE per (runtime source, `-O`
level, collector, backend gates, CPython profile, `cc`, triple) and just LINKS it
thereafter — the object-link analogue of the LTO bitcode cache
(`lto_runtime_bitcode`), in `native_runtime_object`. The cache lives under
`$ZAP_RT_CACHE` (default a stable temp subdir); the key hashes every
compile-relevant input (so the `-O2` default and `--debug` `-O0` get distinct
entries, as do the x86_64/aarch64 `-O` split and each backend-gate profile), and
entries are published by atomic rename so the parallel golden pool never reads a
torn object (a lost race recompiles the same bytes). Only compile-relevant flags
enter the object; link-only flags (`-l*`, `-static`, `-rdynamic`) stay on the link
step. Windows keeps the inline compile (stubbed, not the hot path). Guarded by
`crates/driver/tests/runtime_cache.rs` (warm build reuses the object without
recompiling and runs identically; a changed compile input busts the key).

**No grammar or ABI change.** `--debug` is a build flag, invisible to syntax and
to observable semantics; `GRAMMAR.ebnf` and `design/RUNTIME-ABI.md` are unchanged.

## D-0158 — Scope-bound, non-moving, escape-checked arena / region allocation (#553)

**Status:** Accepted (design; implementation follows review). **Relates:**
D-0151 (#839/#850 escape analysis — this is its compile-time dual), D-0127 /
`docs/design/gc-immixpp.md` (#714 region-policy model + pinned/non-moving "(FFI
arena)" region tag), `docs/design/c-ffi.md` (§2 pin/root rules, §5 lifetimes, §9
allocator strategy, Appendix A), #539 (C FFI epic), #544 (FFI-4 pin across a
section), #551 (FFI-11 segregated C arena). **Discussion:** zaplang-io/zap #871
(design debate & rationale). **Doc:** `docs/design/arena.md` (authoritative
spec). **Gate:** the OPEN-QUESTIONS deferral ("revisit after precise GC lands")
is satisfied by I#116/I#120.

A **scope-bound, non-moving, escape-checked arena**: a lexical block inside which
leaf objects are bump-allocated from the GC's own region pool and freed as a unit
at block exit — never by the collector. The principled primitive behind "pin a
buffer across a C section" (#544) and the segregated C arena (#551), and an
accelerant for the FFI epic (#539).

**Decisions (v1).**

1. **Surface.** `with arena(size=?, cap=?) as a:` — reuses the existing `with`
   context-manager grammar (#185), no new keyword, rejects reusing `scope:`
   (that is a concurrency-lifetime axis; arena is an allocation-lifetime axis,
   kept orthogonal). Allocation is explicit and handle-targeted (`a.alloc(T, n)`
   / `a.new(T, …)`), never ambient. No manual `alloc`/`free`, no `a.extend`.
2. **`with`-head only.** A detached `arena()` (`a = arena()`, returned, stored)
   is a **compile error** — a detached arena has no bounding scope, so its
   regions would leak or be reclaimed nondeterministically, defeating the
   deterministic-free guarantee. Enforced statically at construction. An arena is
   a **`@scoped` resource**: an affine value consumed exactly once, by a `with`
   head or by a move into another `@scoped` type's field (scopedness contagious
   through ownership, owner teardown auto-runs owned fields' `__exit__` in reverse
   construction order). `@scoped` is a general language feature (its own RFC) with
   arena as first consumer and composites like `arena_dict` as later ones; arena
   v1 is **not** blocked on it (the base arena owns no `@scoped` fields, so needs
   only the degenerate `with`-head-only construction check, implementable
   standalone).
3. **Sizing / growth.** `size` = initial-reservation hint, rounded up to the GC
   region granularity (32 KB block), default one region; `cap` = hard byte
   ceiling, raises `MemoryError` past it, default unbounded. Growth is automatic
   in region units (no manual extend); a >region allocation is a humongous
   contiguous run. A statically-known `size > cap` is a **compile error**
   (`ZAP5132`) — a contradiction the compiler can see should not become a latent
   runtime failure; the check fires only when both args fold to constants, and a
   runtime `size > cap` fails `arena()` open instead.
4. **Escape rule = the compile-time dual of D-0151.** A value region-bound to `a`
   may not outlive `a`'s block (return / store into a longer-lived slot / closure
   capture / interface box / `spawn`/`scope:` crossing). Reuses D-0151's escape
   lattice (`crates/ir/src/escape.rs`); changes the boundary from function to
   arena block and **inverts the consequence** — an escape is a hard compile
   error, never the D-0151 heap fallback (there is no safe fallback: the memory
   is gone at block exit). Ambiguity fails safe to *reject*.
5. **Reach (v1): intra-function only.** Arena values may be passed only to the
   proven-non-retaining allowlist D-0151 keeps; the one carve-out is a C `extern`
   call, which **borrows** the pointer for the call's duration (allowed — the
   arena guarantees non-move). C retaining a pointer past the call/block is NOT
   statically caught: it is the existing `c-ffi.md` §2.2 programmer contract
   (use a rooted handle for retained pointers), the single documented sharp edge.
6. **Leaf-only objects (v1).** Arena objects must be pointer-free (`bytes`,
   scalar `@repr(c)` structs, numeric arrays) — the D-0151 v1 restriction. This
   erases outgoing-pointer tracing and the `arena → young` write-barrier coupling
   to #714, while still covering FFI buffers *and* index-linked arena-local data
   structures (links expressed as scalar indices into the arena, not GC
   pointers).
7. **Coroutine-local.** Bump pointer unshared, handle not `@shareable` (D-0113),
   `spawn`/`scope:` crossing is an escape (free from decision 4). Parallel
   allocation is a deferred need, to be served by per-worker sub-arenas, not a
   shared atomic cursor.
8. **Block-scoped free only.** No `a.reset()` in v1; loop reuse uses the
   nested-`with`-block idiom.

**GC soundness (precise moving Immix, D-0151/D-0127).** The arena is served from
the GC region pool and tagged pinned/non-moving (gc-immixpp §4), so arena objects
never evacuate (the evacuator's existing mark-in-place set, c-ffi §2.2 Rule 1).
Bulk free returns the regions to the pool as a unit; the collector never reclaims
arena objects (they are live-by-scope, and C may hold invisible pointers).
`heap → arena` surviving the block is precisely an escape and is forbidden by
decision 4 — that static rule is what makes the bulk free sound. `arena → heap`
cannot exist under leaf-only (decision 6), so the collector never traces out of
the arena and the §8 generational barrier is not involved. On today's Phase-0 STW
collector every root is rescanned each cycle, so there is no missed-edge hazard.

**Sequencing.** #553 is **not** on the #714 critical path. Leaf-only v1 needs from
#714 only a region-lifecycle API (tag pinned/non-moving, claim/bulk-return from
the fungible pool) — a subset of the region-tag model, no generational barrier —
so it lands on today's Immix as the first consumer of that model, co-designing
the API. Pointerful arena objects (v2) are the only piece that waits for #714's
generational write-barrier.

**Deferred** (each gated on need): a `@noescape` parameter annotation (D-0089
surface) to thread arena values through Zap helpers — verified in the callee,
visible in the signature, preferred over inferred interprocedural non-retention;
pointerful arena objects (v2, behind #714 §8); per-worker sub-arenas for parallel
allocation; `a.reset()` mid-block recycle; arena-local typed collections
(`arena_dict()` etc.).

**No grammar change.** `with` (#185) and inline parameter annotations (#458 /
D-0089) already exist; the `with`-head-only constraint on `arena()` is a sema
rule, not a grammar production. `GRAMMAR.ebnf` is unchanged.

## D-0159 — `@scoped` affine resource marker (with-bound RAII) (#876)

**Status:** Accepted (design frozen with the maintainer; implementation in this
PR). **Relates:** D-0069 / #185 (the `with` context-manager protocol —
`__enter__`/`__exit__`), D-0151 (#839/#850 escape analysis — reused), D-0113
(`@shareable`, the struct-marker-decorator precedent), D-0158 / `docs/design/arena.md`
(#553 arena — the first `@scoped` consumer). **Discussion:** zaplang-io/zap #874
(RFC — design debate & rationale). **Doc:** `docs/design/scoped.md` (authoritative
spec).

A **`@scoped` affine, with-bound resource marker**: a struct whose values must be
bound by a `with` block (or owned by another `@scoped` value) and are torn down
deterministically at scope exit, enforced **statically**. This generalizes the
leak-free guarantee the #553 arena needs (D-0158) into a reusable language
feature and underlies composite scoped types such as `arena_dict` (#873).

**Why.** Zap's `with` is a Python-faithful context-manager protocol (D-0069): any
struct with `__enter__`/`__exit__` is a context manager, and — exactly like
Python — a manager can be constructed *detached* (`a = arena()`), in which case
its cleanup never runs. For cleanup-critical RAII (arena, locks, DB transactions,
`pin()` #544) the managed resource is not on the GC heap, so a dropped-on-the-floor
value is a real leak the collector cannot reclaim. `@scoped` closes that hole
statically, with the guarantee visible in the type rather than inferred from a
body (the same visible-over-inferred principle as #553's `@noescape`).

**Decisions (frozen; the six #876 open questions).**

1. **Surface = decorator.** A struct is marked with the `@scoped` decorator,
   reusing the existing struct-decorator surface (the `@shareable` precedent,
   D-0113); `StructDef` already carries `decorators`, so there is **no grammar
   change** (`GRAMMAR.ebnf` unchanged). Rejected: a marker interface/trait (more
   machinery; conflates the "must define `__enter__`/`__exit__`" *well-formedness*
   rule with interface conformance) and a new keyword (a grammar production and a
   reserved word for a niche, expert-facing property).
2. **Auto-teardown = compiler drop-glue, reverse construction order.** An owner's
   teardown auto-runs each owned `@scoped` field's `__exit__` in reverse
   construction order (Rust `Drop`-glue / Python `ExitStack`), *in addition to* the
   owner's hand-written `__exit__` body, on every exit path. The hand-written
   `__exit__` is the owner's own cleanup; the drop-glue guarantees owned scoped
   fields are released regardless, so an owned scoped field can never be forgotten.
   Rejected: author-must-call-with-compiler-verification (reintroduces the
   forget-to-cleanup hole for owned fields).
3. **Affine checker narrow + reuse escape machinery.** The affine check is scoped
   narrowly to `@scoped`-typed values — **not** general linear typing — so the
   cost is contained. The no-escape leg reuses the D-0151 escape lattice
   (`crates/ir/src/escape.rs`) with the boundary set to the `with` scope and the
   consequence inverted to a hard compile error (never the D-0151 heap fallback —
   the resource is gone at block exit); ambiguity fails safe to reject. The
   consume-exactly-once leg is a small dedicated check layered on top (the escape
   pass models reachability, not use-counts).
4. **No move/consume syntax.** Ownership transfer into a `@scoped` field
   (consumer (b)) is plain assignment; "assigned into exactly one `@scoped` field,
   else error" is sufficient because the affine checker already proves
   single-consumption. No new surface syntax. Rejected: an explicit
   `move`/`consume` keyword (redundant ceremony + a grammar change).
5. **Implicit-`@scoped` owners must hand-write both `__enter__` and `__exit__`.**
   A struct that becomes `@scoped` only by owning a `@scoped` field (contagion,
   below) is subject to the same well-formedness rule as an explicitly-marked one:
   it must hand-write both methods. The compiler does **not** synthesize a trivial
   pair. This keeps the rule uniform and the owner's setup/teardown explicit; the
   drop-glue of decision 2 still guarantees the *owned* fields are torn down.
6. **Single issue, not an epic.** One coherent sema/type-system feature (marker +
   well-formedness + affine/consume + contagion + auto-teardown lowering + tests)
   landing in one PR; the pieces do not ship independently. Fits AGENTS.md's "do
   not split into unnecessary S-sized issues."

**Core rules (full spec in `docs/design/scoped.md`).**

- **Well-formedness.** A `@scoped` struct (marked or contagious) **must** define
  both `__enter__` and `__exit__`; absence is a compile error
  (`ZAP5127: @scoped struct 'X' must define both __enter__ and __exit__`).
- **With-head-only construction** (`ZAP5128`). A freshly produced `@scoped` value
  may appear only as a `with` head or as the RHS of an assignment into a `@scoped`
  field; bare construction, `return` of a fresh value, or store into a non-scoped
  slot is a compile error. A fresh `@scoped` value consumed by neither consumer is
  caught here (it is never bound), giving the affine "consumed-exactly-once"
  guarantee for construction sites.
- **No escape** (`ZAP5129`). A `with`-bound `@scoped` value may not outlive its
  `with` scope: returning it, storing it into a longer-lived slot, or passing it
  across a call / `spawn` / `scope:` boundary is a compile error — the arena's
  coroutine-local rule (D-0158 decision 7) generalized.
- **Contagion.** A struct owning a `@scoped` field is itself `@scoped`,
  transitively (cf. Rust: owning a `Drop` type makes you `Drop`).

Three new diagnostics: `ZAP5127` (well-formedness), `ZAP5128` (with-head-only /
affine construction), `ZAP5129` (escape, incl. `spawn`/`scope:` crossing).

**Relationship to #553.** The arena is the first `@scoped` consumer. Arena v1's
degenerate with-head-only check (D-0158 decision 2) is **subsumed** by this
mechanism once it lands; the full affine/contagion/auto-teardown machinery is what
unblocks composite `@scoped` types (`arena_dict` #873). Arena v1 itself is not
blocked on, and not modified by, this feature.

**No grammar change.** The surface is a struct decorator with no new syntax and no
`move`/`consume` keyword; every rule is a sema/type-system check or a
`with`-lowering addition. `GRAMMAR.ebnf` is unchanged.

## D-0160 — a coroutine finds its M through its G, never by re-reading the `cur_m` thread-local after a park; the `-O2` runtime default applies on every target (#869)

**Status:** Accepted. **Extended by D-0163 (#891):** the "never hold a thread-local's
address across a park" rule now holds for EVERY runtime thread-local by construction
(fresh accessors), not just `g_bootstrap`. **Relates:** D-0157 (#867 — the `-O2` runtime default;
**amended**: its `x86_64`-only target gate is removed), D-0013/D-0031 and
`design/0005-concurrency.md` (the M:N scheduler, `ucontext` coroutines), D-0117
(#223 — lock-free `set_bottom` on the switch path). **Defect report:** I#869
(root cause and evidence in the issue's diagnosis comment); the separate gc-boehm
stack-bottom/`sp` race found while cross-checking on x86_64 is I#885 and is NOT
addressed here (fixed separately by D-0161).

**Problem.** The scheduler resumes a parked coroutine on whichever worker M picks
it up, so a coroutine can start on one OS thread and finish on another. The
coroutine bootstrap (`g_bootstrap`, `zaprt.c`) ran the coroutine body and then
did `m = cur_m` ("re-read after migration") to swap back into the scheduler
context of the M running it. `cur_m` is a `__thread` variable. On **aarch64 at
`-O2`** GCC computes a thread-local's *address* once (`mrs x20, tpidr_el0` + the
`cur_m` offset) and keeps it in a callee-saved register for the whole function;
`swapcontext` saves and restores callee-saved registers, so after the body parked
and was resumed on another thread the register still held the **old thread's**
`&cur_m`. The "re-read" loaded the old M, and the finishing coroutine swapped into
that M's `sched_ctx` while the old thread was still running on it: two threads on
one scheduler stack → SIGSEGV / `*** stack smashing detected ***`, ~every run of
any program whose coroutines park and then finish (the `scope_cleanup`
conformance case; a 64-coroutine park-then-return program fails 40/40). It is not
the collector (both `gc-boehm` and `gc-immix` failed), not a `swapcontext`
register clobber, and not `makecontext` misuse. x86_64 executables address TLS as
`%fs:off` on every access (the post-body read is a fresh load), so they do not
show it; an x86_64 `-fPIC`/local-dynamic build can (the toolchain caches the
`__tls_get_addr` result). It only appeared when #867 raised the runtime to `-O2`;
at `-O0` every access recomputes the address.

**Decision.**
1. **`G` records the resuming M.** `G` gains `struct M *run_m`. `switch_to_g` —
   the only function that enters or re-enters a coroutine — stores `g->run_m = m`
   immediately before swapping the coroutine in, on every switch-in, so while a
   coroutine runs it names the M it is running on. `g_bootstrap` takes the M to
   swap back into from `g->run_m` after the body returns; it no longer touches the
   `cur_m` thread-local after the body. `run_m` is read from the heap-allocated
   `G` through an opaque body call, so no compiler can cache it across the park the
   way it can a TLS address. It is a plain pointer (Ms are runtime-infrastructure
   memory, not GC heap) and is not in the precise-GC descriptor.
2. **The contract is written down.** The `cur_m` declaration carries the rule: do
   not hold `&cur_m` (or anything derived from the thread's TLS base) across a
   point where the coroutine can park; read it once and use it only up to the
   park (`cosched`/`copark`/`zap_np_enter..leave` already do). An audit of the
   `-O2` aarch64 disassembly found `g_bootstrap` to be the only site that reuses a
   TLS-derived address across a park (the rest are the no-preempt allocation
   brackets, which by construction cannot switch).
3. **The `x86_64`-only gate on the `-O2` default is removed.** `runtime_opt_flag`
   is `-O2` unless `--debug`, on every target; the `arm64` CI leg now exercises
   the optimized runtime.

**Alternatives considered.** (a) A `noinline` `cur_m` accessor at the one site —
verified to fix the crash (200/200 runs), but it leaves correctness resting on an
attribute the optimizer is allowed to ignore under future inlining/LTO; keeping
the M in the `G` removes the dependence on the compiler's TLS addressing model
entirely. (b) A `volatile`/compiler-barrier around the swap — does not help: the
cached value is an address held in a callee-saved register, not a memory
operand. (c) Compiling the runtime with a flag that disables thread-pointer
caching — there is none on aarch64 GCC; a build-flag fix would also not protect
other toolchains. (d) Keep the gate — leaves the real defect latent (it still
reproduces on an x86_64 `-fPIC` build) and aarch64 permanently slower.

**Tests (written first; red before the fix on aarch64).**
`tests/golden/coroutine_park_migrate_exit.zap`: many rounds of many coroutines
that park once or twice and then return, on the multi-worker scheduler — crashes
every run on aarch64 at `-O2` before the fix. Two toolchain-independent
source-contract unit tests in `crates/codegen/src/lib.rs`: `g_bootstrap` must not
reference `cur_m` after `g_entry_fn(g)`, and `switch_to_g` must set `g->run_m`
before the swap-in. `runtime_opt_flag` is pinned `-O2` by default / `-O0` under
`--debug`, and `crates/driver/tests/runtime_opt.rs` now runs on aarch64.

**No grammar, runtime-ABI, or language-semantics change** — `GRAMMAR.ebnf` and
`design/RUNTIME-ABI.md` are unchanged; `run_m` is an internal scheduler field.

## D-0161 — Boehm: never move a thread's stack end across a coroutine switch; correct the captured `sp` at scan time with `GC_set_sp_corrector` (#885)

**Status:** Accepted. **Relates:** D-0117 (#223 — lock-free stack-bottom update;
**superseded in mechanism** by this decision), D-0160 (#869 — the other
coroutine-switch defect), D-0013/D-0031 and `design/0005-concurrency.md` (the
M:N scheduler, green-thread stacks and the Boehm interaction), #722 (Boehm as the
fallback collector). **Defect report:** I#885 (root cause and core-dump evidence
in the issue). gc-boehm only: gc-immix has no thread-stack scanning and was
never affected.

**Problem.** The conservative collector scans a stopped thread as
`[sp, stack_end)`: `sp` is captured by the stop-the-world signal handler at
whatever instruction the thread was executing, `stack_end` is the thread's
registered stack cold end. An M runs on two kinds of stack — its native scheduler
stack and a coroutine's green stack (a `GC_MALLOC` buffer) — so the scheduler
kept `stack_end` in step by calling `GC_set_stackbottom` in `switch_to_g`: to the
green top before the swap, back to the native top after swapping back. But `sp`
and `stack_end` cannot be changed atomically. `stack_end` moved *before* the
`swapcontext` that moves `sp` (and the swap itself is a syscall, so the gap is
long), and returned to the native top only *after* the swap back. A
stop-the-world landing in either gap saw `sp` on the native stack and
`stack_end` on a green stack: `[sp, stack_end)` became a multi-MB range spanning
other threads' stacks, libc, libgc and **unmapped holes**, and a Boehm parallel
mark thread SIGSEGV-ed reading one — with no Zap fault report, since the
faulting thread is a Boehm mark thread. D-0117's "a concurrent collection
observes either the old or the new bottom, and both are valid" was wrong: each is
valid only together with the matching `sp`. Evidence: a core from a real crash
showed M1 with `rsp` on its native stack and Boehm's `stack_end` equal to the
current coroutine's stack top (`stack + stack_size`), the faulting address
unmapped just below that coroutine's mapping; in the stress program below three of
four scheduler threads were stopped in this state at once. A program that
switches constantly spends a large fraction of its time in the gap, so it
crashed ~80% of runs on x86_64 (and ~1 in 1000-3000 for a mild coroutine
program); the window exists on every architecture and at every `-O` level.

**Decision.**
1. **`stack_end` never moves.** After a worker M is registered, its Boehm stack
   end stays the native stack top for the thread's whole life; `switch_to_g` no
   longer calls `set_bottom`/`GC_set_stackbottom` (both removed, with the cached
   `gc_handle` and the per-`G` `sb`). The switch path now calls nothing in the
   collector, so the #223 "no allocator lock on the switch path" requirement holds
   trivially.
2. **The running-coroutine case is fixed at scan time, where it is atomic.**
   The scheduler installs bdwgc's `GC_set_sp_corrector` hook (8.0+; documented for
   "a crude integration with certain coroutine implementations"; available on
   Linux pthreads for x86_64 and aarch64, in the Ubuntu 24.04 libgc 8.2.6 the CI
   uses). The collector calls it while pushing stacks — with the world stopped and
   every thread's `sp` already captured — for each thread. `zap_sp_corrector`
   checks whether the captured `sp` lies inside some live coroutine's stack buffer
   (`g_all`); if so it replaces `sp` with that M's native stack top
   (`g->run_m->native_sb.mem_base`, `run_m` from D-0160), giving the empty range
   `[native_top, native_top)`. A thread on its native stack is untouched and its
   `[sp, native_top)` is, as always, exactly right. Because the test is on the
   captured `sp` itself, it is correct at every instant of a switch, however the
   thread was caught.
3. **Nothing is lost by scanning the green stack as heap.** A coroutine's stack is
   a `GC_MALLOC` object kept reachable through its `G` in the statically-rooted
   `g_all[]`, so it is conservatively scanned in full during marking — including
   the register snapshot / signal frame the stop-the-world handler pushes on it,
   and the collecting thread's own spilled registers — exactly as a *parked*
   coroutine's stack always was. The scheduler's native frames were not scanned
   while a coroutine ran under the old scheme either (the bottom was the green
   top), and hold no GC pointers that are not also reachable from the `G`s.
4. **The hook is signal/lock safe.** It runs with the GC lock held and possibly
   the world stopped: it reads `g_all`/`G`/`M` fields without locks and allocates
   nothing; a stopped thread frozen mid-`all_add`/`all_remove` leaves every index
   below `g_all_len` pointing at a live (or NULL) `G`. Cost: O(live coroutines)
   per thread per collection, small next to marking those coroutines' stacks.
5. A side benefit: two fewer collector calls per context switch.

**Alternatives considered.** (a) Block the stop-the-world signal around the
switch (`pthread_sigmask`) — correct, but `swapcontext` installs the target
context's saved mask before it moves `sp`, so every context's saved mask would
have to carry the block and be unblocked after landing: ~4 extra syscalls per
round trip on top of the 2 `swapcontext` already costs. (b) Hold the allocator
lock across the switch (what Crystal's patched bdwgc does with a read lock) —
reintroduces the #223 lock-ordering inversion and the stock libgc has no shared
lock. (c) Wrap/defer the suspend signal handler while a flag is set — no
syscalls, but replaces the collector's handler and depends on its retry
protocol. (d) An "empty" stack end (a tiny constant) while on a green stack —
violates `lo <= hi`, trips `GC_ASSERT` in debug libgc and wraps
`GC_total_stacksize`, skewing the collection-frequency heuristic. (e) Boehm's
`GC_do_blocking` — asserts against `GC_set_stackbottom` and the coroutine
allocates while running. The corrector is the hook bdwgc provides for exactly this.

**Tests (written first; red on `main`).** `tests/golden/coroutine_switch_gc_stress.zap`:
16 coroutines that yield through the scheduler on every loop iteration while
allocating — crashed ~80% of runs under gc-boehm on x86_64 before the fix, 0 of
1000 after. Two source-contract unit tests in `crates/codegen/src/lib.rs`:
`switch_to_g` must not call `set_bottom`/`GC_set_stackbottom`, and the scheduler
must install `GC_set_sp_corrector(zap_sp_corrector)`.

**No grammar, runtime-ABI, or language-semantics change.** Requires bdwgc >= 8.0
(`GC_set_sp_corrector`); on a libgc without it the Boehm build fails to link
rather than silently regressing.

## D-0162 — Boehm async preemption: libgc entry points and the state-store→swap span are no-preempt windows (#888, #889)

**Status:** Accepted. **Relates:** D-0117 (#223 — the allocator lock and the
scheduler's switch path), D-0120/D-0121 (the Boehm async-preemption handler and
its STW guard), D-0161 (#885), the #172 no-preempt-around-allocation design.
**Defect reports:** I#888 (allocator lock stranded across a preemption) and I#889
(coroutine state clobbered by a preemption between publishing it and the swap),
both with core-dump evidence in the issues. gc-boehm only: the Immix collector
preempts cooperatively at safepoints, never asynchronously.

**Problem.** Under gc-boehm a coroutine that runs too long is preempted
asynchronously: the monitor signals the worker thread (SIGURG) and
`zap_preempt_handler` switches to another coroutine at the interrupted instruction
— unless the coroutine is inside a *no-preempt window* (`g->no_preempt > 0`, set by
`zap_np_enter()`/`zap_np_leave()`). The bdwgc allocator lock is a plain,
non-recursive `pthread_mutex_t`. A coroutine preempted while inside libgc therefore
keeps that lock across the switch, and the coroutine run next **on the same OS
thread** blocks in its first allocation on a mutex its own thread already owns: a
self-deadlock; the other workers then pile up behind the same lock and the program
hangs forever. The allocation helpers (`zap_obj`/`zap_buf`/`zap_ptrbuf`/
`zap_alloc_desc`, strings) had always been inside a no-preempt window; the other
libgc entry points that take the lock were not: `gc.collect()` (`zap_gc_collect` →
`GC_gcollect`, which holds the lock for the whole collection, so a preemption tick
lands inside it almost every time it is in flight), `GC_register_finalizer`, the
heap statistics (`GC_get_heap_size`/`GC_get_free_bytes`), the raw `zap_alloc` (which
generated code calls), the scheduler-infrastructure allocations (`ZAP_INFRA_ALLOC`),
and thread create/join/detach (`dedicated_pin` makes a thread from a coroutine; the
scope timers and the lazily-started pollers do too). Evidence from a core of a live
hang: all four scheduler threads in `GC_generic_malloc_many` on one mutex whose
`__owner` was a scheduler thread that was itself blocked on it; on that M a
`G_RUNNABLE` coroutine with `no_preempt == 0` whose stack showed a signal frame above
`GC_gcollect+17` (preempted right after the collector took the lock) and a sibling
`G_RUNNING` in the allocator. `tests/golden/gc_switch_alloc_stress.zap` hung in ~7%
of runs on x86_64 (it calls `gc.collect()` every 4000 iterations) — the main source
of intermittent red in the gc-boehm golden leg.

**Decision.**
1. **A guarded layer.** Every raw libgc entry point that takes (or may take) the
   allocator lock lives in one place in `zaprt.c`, bracketed by
   `zap_np_enter()` … `zap_np_leave()`: `zap_gc_malloc`, `zap_gc_malloc_atomic`,
   `zap_gc_collect_guarded`, `zap_gc_heap_sizes`, `zap_gc_register_finalizer`, and
   (both collectors) `zap_gc_pthread_create`/`_detach`/`_join`. The existing
   allocation helpers, `zap_alloc`, `zap_gc_collect`, `zap_gc_stats`,
   `ZAP_INFRA_ALLOC`, the arena allocator and every thread create/detach/join site
   now call these. The layer is delimited by `ZAP_GC_GUARDED_LAYER_BEGIN/END`
   markers.
2. **The wall is enforced.** Two source-contract tests in `zapc_codegen` assert that
   the raw names (`GC_gcollect`, `GC_register_finalizer`, `GC_get_heap_size`,
   `GC_get_free_bytes`, `GC_MALLOC[_ATOMIC]`, `GC_pthread_*`, raw `pthread_create`/
   `pthread_detach`) occur **only** inside the layer, and that each layer function
   opens the window before and closes it after its raw call — so a new unguarded call
   is a failing test, not a 1-in-15 hang. (A `#pragma GCC poison` was considered and
   rejected: gc.h defines several of these names as macros, and poisoning an existing
   macro warns on every build.)
3. **Cost.** A `no_preempt` increment/decrement around calls that already take a
   mutex; the preemption tick that lands inside is deferred (the monitor re-signals),
   exactly as for allocation.

**Alternatives considered.** (a) Refuse to preempt when the interrupted PC is inside
libgc — incomplete: the lock is also held while libgc is inside libc (`mmap`,
`memset`, `pthread_mutex_unlock`), where the PC is not in libgc's text. (b) Ask
bdwgc whether this thread holds the lock — the lock and `I_HOLD_LOCK` are
`GC_INNER` (hidden); not available from the stock libgc. (c) A recursive allocator
lock — not ours to change in stock libgc, and would let a stranded coroutine's
half-finished collection state be re-entered. (d) Only guard `zap_gc_collect` (the
observed site) — leaves the other entry points as latent copies of the same hang.

**Part 2 (#889): the state-store → swap span is a no-preempt window.** Validating
Part 1 exposed a second hang from the same family. A coroutine that switches away
tells the scheduler why by storing `g->state` (`G_DEAD` in `g_bootstrap`,
`G_PARKED` in `copark`, `G_RUNNABLE` in `cosched`) and then calling `zap_ctx_swap`;
`switch_to_g` dispatches on that state when the swap returns. `cosched` and `copark`
cleared `no_preempt` *before* the swap and `g_bootstrap` never raised it, so the whole
span (PLT stub, glibc's context save, an `rt_sigprocmask` syscall: microseconds) was
preemptible. A preemption landing there made `copreempt` overwrite the state with
`G_RUNNABLE` and switch away; when the scheduler later resumed the coroutine inside
the signal handler it set `G_RUNNING`, the handler returned, and the interrupted
sequence then performed *its* swap with `state == G_RUNNING` — a state `switch_to_g`
has no branch for. An exiting coroutine was never reclaimed (`g_live` never reached
0: hang at join; or `Uncaught exception: stack overflow` from a stale view), a
parking one never had its `parkmu` unlocked nor was woken. Evidence: core with the
only live coroutine `G_RUNNING`, saved `rip` at the exit swap in `g_bootstrap`, all Ms
idle, and stale `zap_preempt_handler` / `__restore_rt` frames on its stack.
Decision: every swap site (`g_bootstrap`, `cosched`, `copark`, `copreempt`) calls
`g_enter_switch_out(g)` — raise the depth, then a compiler signal fence — BEFORE the
state store and does not clear it; `switch_to_g` clears it right after the swap
returns, once the coroutine is stopped (the depth is per-`G`, so it cannot leak to a
sibling); `galloc` resets it for recycled `G`s.

**A testing knob.** The preemption slice (10 ms) is a compile-time constant, so these
windows are hit about once per thousands of runs by default. `ZAP_PREEMPT_SLICE_US`
(POSIX only; 20 µs ≤ value < 1 s, otherwise ignored) shortens it so a golden can make
the preemption signal land thousands of times more often. The default is unchanged. At
very small slices (≤100 µs) a further ~3-5% SIGSEGV remains (and ~8% on `main`
with the knob): a separate latent problem at extreme preemption density that is
reported, not addressed here; the goldens use 250 µs, where the old runtime fails
~95% of runs and the fixed one 0 of 300.

**Tests (written first; red on `main`).**
`tests/golden/gc_collect_preempt_stress.zap` (+ `.env`): coroutines calling
`gc.collect()` back to back while others allocate on the multi-worker scheduler —
hangs on `main` under gc-boehm. `tests/golden/coroutine_preempt_window_stress.zap`
(+ `.env`, 250 µs slice): ping-pong pairs and a stream of short-lived children that
compute past a slice and then park / exit — fails ~95% of runs on the old runtime
(`stack overflow` exceptions and hangs), 0 of 300 on the fixed one. Source-contract
tests: `raw_libgc_calls_appear_only_inside_the_guarded_layer`,
`guarded_layer_wraps_every_raw_call_in_a_no_preempt_window`,
`every_switch_out_site_is_a_no_preempt_window_until_the_swap` (each swap site raises
the window before storing state and does not clear it itself) and
`switch_to_g_ends_the_switch_out_window_after_the_swap`.

**No grammar, runtime-ABI, or language-semantics change.**

## D-0163 — Runtime thread-locals are reached only through fresh accessors; the Boehm preemption handler requires the interrupted PC to be program text (#891, #223)

**Status:** Accepted. **Relates:** D-0160 (#869 — the `g_bootstrap` instance of this
hazard; **extended**), D-0162 (#888/#889 — the no-preempt windows that this makes
reliable on aarch64), D-0161, I#223 (the aarch64 multicore GC investigation whose
32-core re-run found both halves), D-0144/I#159 (generated code already reaches the
shadow head through `zap_shadow_head_addr()` for the same reason).

**Problem.** A coroutine is resumed on whichever OS thread picks it up. On aarch64 at
`-O2` the compiler computes a thread-local's *address* (`mrs tpidr_el0` + offset) once
per function and keeps it in a callee-saved register; `swapcontext` restores that
register unchanged when the coroutine is resumed on another thread, so any access to the
thread-local after a park touches the thread the coroutine *left*. D-0160 fixed this for
`g_bootstrap`; the same hazard was live at every other site:
- **gc-boehm: the no-preempt bookkeeping.** `chan_block` takes a lock (`zap_np_lock`),
  parks (`copark`) and afterwards runs more `zap_np_lock/unlock`. The inlined
  `zap_np_*` read `cur_m->current->no_preempt` through the pre-park thread pointer, so
  the depth was applied to whatever coroutine was running on the OLD thread; the real
  one could drop to 0 *inside* a lock or inside libgc, the async-preemption handler
  switched it away there, and the allocator lock was stranded (I#888's hang, which the
  guarded layer alone did not cure on aarch64: 105/120 clean, 13 hangs, 2 aborts; the
  disassembly shows `mrs x21, tpidr_el0` at entry and `add x0, x21, ...` after
  `bl copark`).
- **gc-immix: `zap_self`.** `zap_safepoint` starts with a cooperative `copreempt()` and
  then uses the per-thread mutator node; after migration it marked the node of the
  thread the coroutine left `PARKED` while its own stayed `ACTIVE`, and a collection
  waited for it forever (measured on a 32-core aarch64 box: a stale-TLS migration in
  200/200 `mpsc_coro` runs, hanging ~0.05% of the time).
x86_64 executables address TLS as `%fs:off` on every access, which is why none of this
showed there.

**Decision.**
1. **Fresh accessors, by construction.** The runtime thread-locals that coroutine code
   can reach — `cur_m`, `zap_self`, `zap_shadow_head` — keep private storage
   (`zap_cur_m_tls`, `zap_self_tls`, `zap_shadow_head_tls`) and are accessed only through
   a `noinline` function with a volatile asm (`zap_cur_m_slot`, `zap_self_slot`,
   `zap_shadow_head_addr`), reached through macros of the original names
   (`#define cur_m (*zap_cur_m_slot())`), so every use recomputes the thread pointer and
   neither GCC's nor LLVM's IPA can infer the accessor const/pure and merge calls. The
   no-preempt counter is read through `zap_np_slot()` (same treatment), and the
   allocation wrappers read it ONCE per allocation and use the pointer for both ends of
   the window (no park inside libgc), which keeps the hot path to one call (a naive
   per-use accessor cost ~10% on a pure-allocation microbenchmark; this one ~3%).
2. **The Boehm async-preemption handler preempts only when the interrupted PC is inside
   the program's own text** (`[__executable_start, etext)`, read from the `ucontext`;
   Linux x86_64/aarch64, always-allow elsewhere; the two bound symbols are WEAK, so a
   runtime built as a shared object — the REPL `dlopen`s it, which a strong reference
   would break with "undefined symbol: __executable_start" — falls back to
   always-allow). libgc, libc, the loader and the vdso
   are outside: that code holds the allocator lock and other thread-affine state, and a
   switch there lets the next coroutine on the thread corrupt it. A declined preemption
   keeps `m->preempt` latched and the monitor re-signals, so fairness waits one tick. The
   `no_preempt` windows (D-0162) stay the precise guard; this is the catch-all for libc /
   libgc paths nobody wrapped (the 32-core aarch64 experiment: ~1.5% failures with the
   check absent, 0/4500 present).
3. **Walled garden.** A source-contract test enumerates every `__thread` declaration in
   the runtime and fails on any not on the deliberate list (the three above plus the
   REPL-only `zap_repl_catch/exc`, which never cross a coroutine switch), and checks each
   accessor is `noinline`, contains the volatile asm and returns its storage.
   Companion tests pin `zap_np_slot`/`zap_np_enter`/`zap_np_leave` and the handler's PC
   gate.

**Alternatives considered.** (a) Mark just `zap_np_*` `noinline` — fixes the
observed site but leaves `cur_m` and `zap_self` as the next one. (b) A per-function
audit — what D-0160 did, and it missed these. (c) A compiler flag — none exists for
GCC/aarch64. (d) Only the PC check — hides the bookkeeping bug on the allocator path
but leaves non-preempting races (the `zap_self` hang) and the wrong coroutine's depth.

**Tests (written first; red on the previous runtime on aarch64).**
`runtime_thread_locals_are_reached_only_through_fresh_accessors`,
`np_bookkeeping_reads_the_thread_local_fresh_on_every_call`,
`preempt_handler_requires_the_interrupted_pc_to_be_program_text`, plus the existing
goldens `gc_collect_preempt_stress` and `coroutine_preempt_window_stress`: with D-0162
alone they failed on aarch64 (~11% of runs for the former); with this decision 150/150
on aarch64 and x86_64.

**Not addressed here.** Generated code reaches the shadow head through
`zap_shadow_head_addr()` already; any other thread-local a *compiler-emitted* function
would use across a safepoint is a codegen matter.
## D-0164 — N-D numeric arrays: static rank + multi-axis indexing (#500)
**Status:** Locked (design) / incremental implementation
First increment of the N-D arrays epic (#499) over the 1-D subset (D-0011).
An `array[T]` now carries a **static rank** (`ndim`) in its type, so indexing is
typed statically: a *full* index (one per axis) yields a scalar, a *partial*
index (fewer than `ndim`) yields a lower-rank **view**, and element-wise ops
require equal rank. The runtime `ZapArray` header already carried `ndim`/`dims`;
this makes `ndim > 1` real.
- **Construction.** A nested **rectangular** list literal builds a shaped array
  whose rank is the nesting depth and whose shape is the per-level length
  (`array[f64]([[1, 2], [3, 4]])` -> shape `(2, 2)`). Ragged (non-rectangular /
  inconsistently nested) literals are a compile error. A flat literal is rank 1,
  unchanged. Non-literal / `zeros`-style constructors stay deferred (#504).
- **Indexing.** `m[i, j]` (a tuple subscript) reaches a scalar; `m[i]` on a
  rank-`n` array is a contiguous rank-`(n-1)` row **view** that aliases the
  parent (D-0030). A full index also stores (`m[i, j] = v`, `m[i, j] += v`);
  partial-index (whole-row) stores are deferred (#501/#511). Too many indices is
  an error; out-of-range aborts (catchable index errors are a follow-up, as for
  1-D). Negative indices stay unsupported for now.
- **Attributes.** `a.ndim` (the static rank), `a.shape` (a fixed-arity
  `tuple[int64; ndim]`), `a.size` (total element count); `len(a)` is the first
  axis (NumPy semantics).
- **Element-wise / reductions.** `+`/`-`/`*` and scalar broadcast require equal
  rank and preserve it; `zap_array_check_shape` now compares the full shape
  (message: "array shape mismatch"). `sum(a)` reduces over **all** elements.
  Cross-rank/cross-shape broadcasting is #501; axis reductions are #507.
- **Typing surface.** A bare `array[T]` type annotation denotes rank 1 (the
  historical default, back-compatible); N-D values arise through inference
  (`auto`). An explicit N-D annotation syntax is a documented follow-up.
- **Deferred (noted):** N-D (axis-0) and strided array slicing (#502), f32/i32
  dtypes (#503), constructors (#504), math intrinsics (#505), division /
  scalar-on-left (#506), axis reductions + min/max/mean/prod (#507).
No grammar change (the comma subscript `m[i, j]` already parses as a tuple
index). See `design/0002-arrays.md`, SPEC §15, and `design/RUNTIME-ABI.md`.

## D-0165 — Element-wise broadcasting for numeric arrays (#501)
**Status:** Locked (design) / incremental implementation
Second increment of the N-D arrays epic (#499), over N-D shape + indexing
(D-0164). Element-wise `+`/`-`/`*` on two arrays now **broadcast** (NumPy
semantics) instead of requiring identical shapes.
- **Rules.** Shapes are **right-aligned**; each aligned axis must be equal, or
  one side is 1 (stretched), or missing — the lower-rank operand gets implicit
  leading 1s (rank extension). The result rank is the larger rank (static, from
  the type); each result dim is the larger aligned dim. Per-axis compatibility
  and the result dims are runtime values (dims are runtime).
- **Validation.** Incompatible shapes raise a catchable `ValueError` ("array
  shape mismatch", D-0007) from a throwing `zap_array_broadcast_check` the
  lowering emits before the kernel (overlaps #508). The old exact-shape
  `zap_array_check_shape` path is subsumed (equal shapes are a special case of
  broadcast).
- **Kernel (codegen, not a runtime op loop).** The element-wise kernel stays in
  codegen. It branches at run time on `zap_array_same_shape`: equal shapes take
  the existing **flat SIMD** loop (no regression on the common case); otherwise a
  **strided** loop walks the result in row-major order and maps each output
  index to each operand's window-relative offset via `zap_array_bcast_offsets`
  (stretched/missing axes contribute stride 0, re-reading the same element). The
  broadcast result is allocated by `zap_array_broadcast_new`. **Inner-axis SIMD
  for the broadcast path is a deferred perf follow-up** (the broadcast branch is
  a scalar loop for now); the flat equal-shape path is already vectorized.
- **Scalar broadcast** (`a + n`) is unchanged (NEP-50 weak scalar, D-0011/#49).
- **Deferred:** inner-axis SIMD on the broadcast path; broadcasting in
  assignment / partial-index (whole-row) stores; division and comparison kernels
  (#506). Rank stays static per the type (D-0164); no annotation change.
No grammar change. See `design/0002-arrays.md`, SPEC §15, `design/RUNTIME-ABI.md`.

## D-0166 — Complete the numeric array dtype matrix + NEP-50 promotion (#503, #890)
**Status:** Locked (design) / implemented
Extends the `array[T]` dtype set from {`f64`,`i64`,`uint8`,`bool`} to the full
matrix (third increment of the arrays epic #499, over D-0164/D-0165):
- **Floats** `f32`, `f64`; **signed** `i8`,`i16`,`i32`,`i64`; **unsigned**
  `u8`(=`uint8`),`u16`,`u32`,`u64`; `bool`. Names `f32`/`float32`, `i8`/`int8`,
  `u16`/`uint16`, … all accepted in `array[T]` construction and annotations.
- **ABI.** Every integer dtype crosses the runtime get/set/sum ABI as an `int64`
  word (get sign/zero-extends by signedness, set wraps mod 2^width per D-0005);
  every float as a `float64` word (get widens, set narrows). So `a[i]`/`sum(a)`
  are ordinary `int64`/`float64`; the compact storage width is internal. `u64`
  reinterprets its top bit through the signed `int64` word (a documented edge).
- **Storage/codegen.** 1/2/4/8-byte storage; the SIMD element-wise kernel
  loads/widens/computes/stores at each dtype's width (new `convert`/`dtype_vec`
  cases: `i16`/`i32` ints, `f32` floats with fpext/fptrunc). Codes 0..=3 keep
  their values (ABI-stable); the wider dtypes take fresh codes 4..=10.
- **Promotion (NEP-50).** A float operand forces a float result of the **widest
  float operand** (an integer never bumps `f32`→`f64`: `i64 + f32 → f32`). Two
  integers of the same signedness → the wider; **mixed** signed/unsigned → the
  signed type that holds both (the signed width if strictly wider, else the next
  signed width up: `u8+i8→i16`, `u16+i16→i32`, `u32+i32→i64`), and `u64` against
  any signed falls back to `f64` (no 128-bit int). Arithmetic never yields
  `bool` (`bool+bool→uint8`); `bool` otherwise defers to the other operand. Weak
  scalars (NEP-50): an int scalar keeps the array dtype, a float scalar keeps a
  float array's width else forces `f64`. The legacy 4-dtype results are
  unchanged subcases.
No grammar change. See `design/0002-arrays.md`, SPEC §15, `design/RUNTIME-ABI.md`.

## D-0167 — Array constructors: zeros / ones / full / arange / linspace (#504)
**Status:** Locked (design) / implemented
Fourth increment of the arrays epic (#499), over N-D shape (D-0164),
broadcasting (D-0165), and the dtype matrix (D-0166). Adds the dtype-parameterized
constructors, intercepted at call lowering like `array[T]` construction:
- **`zeros[T](shape)` / `ones[T](shape)` / `full[T](shape, value)`.** `shape` is
  an **int** (1-D) or a **tuple literal** `(d0, d1, …)` (N-D) — the arity gives
  the static rank (as D-0164 requires), while the dim *values* may be runtime.
  Varargs dims (`zeros[T](3, 4)`) are **not** accepted (NumPy parity, and keeps
  `full`'s trailing `value` unambiguous). Lowering allocates via
  `zap_array_new_nd` + per-axis `zap_array_set_dim`, then fills with
  `zap_array_fill_i`/`_f` (the value as an `i64`/`f64` ABI word).
- **`arange[T](start, stop[, step])`.** A half-open 1-D range; the length is a
  runtime value (`ceil((stop−start)/step)`, clamped to 0). `step` defaults to 1;
  a **zero step raises a catchable `ValueError`**. Integer dtypes use
  `zap_array_arange_i`, floats `zap_array_arange_f`.
- **`linspace[T](start, stop, num)`.** `num` evenly-spaced samples from `start`
  to `stop` **inclusive of both ends** (NumPy default); `num == 1` → `[start]`,
  `num <= 0` → empty. The last sample is set to `stop` exactly (no fp drift).
  `zap_array_linspace` fills in `double`; an integer dtype truncates.
All constructors accept the full dtype matrix (D-0166). A fully dynamic-rank
shape (a runtime tuple variable) stays deferred — rank must be static. No grammar
change (the subscript-call form already parses). See `design/0002-arrays.md`,
SPEC §15, `design/RUNTIME-ABI.md`.

## D-0168 — Element-wise math intrinsics over arrays (#505)
**Status:** Locked (design) / implemented
Fifth increment of the arrays epic (#499). Overloads the `math` module so its
unary functions map element-wise when given a numeric `array`, instead of only
accepting scalars.
- **Surface.** `math.sqrt(a)`, `math.exp(a)`, `math.log(a)`, `math.sin(a)`,
  `math.cos(a)`, `math.tan(a)`, `math.fabs(a)` where `a` is an array → a new
  array of the same shape; the scalar form `math.sqrt(2.0)` is unchanged. One
  namespace, dispatch on the argument type (an array vs a scalar). The remaining
  `math` unary fns (log2/log10/asin/acos/atan/floor/ceil/round/trunc) reject an
  array argument with a clear "not supported on arrays yet" error — a trivial
  follow-up that reuses the same kernel. `pow`/binary math over arrays deferred.
- **Result dtype.** Always a float: an `f32` array stays `f32`, every other dtype
  (incl. all integers) yields `f64` — matching scalar `math.*` which widens to
  `f64`. (`fabs` is therefore float-valued even on an int array; NumPy's dtype-
  preserving `abs` is separate and not added here.)
- **Codegen.** A new `Inst::ArrayUnaryOp` + a unary SIMD kernel (vector body +
  scalar remainder, mirroring `ArrayBinOp`): load each element at its dtype,
  convert to the float result dtype, apply the LLVM math intrinsic
  (`llvm.sqrt`/`exp`/`log`/`sin`/`cos`/`fabs`; `tan` = `sin`/`cos`), store.
  `sqrt`/`fabs` vectorize to hardware; the transcendentals LLVM scalarizes to
  libm. No new runtime entry points.
No grammar change. See `design/0002-arrays.md`, SPEC §15.

## D-0169 — Array true division and non-commutative scalar-on-left (#506)
**Status:** Locked (design) / implemented
Sixth increment of the arrays epic (#499). Completes the element-wise binary
operators: adds `/` and lifts the scalar-on-the-left restriction for the
non-commutative operators.
- **Surface.** `a / b`, `a / scalar`, and `scalar / a` for numeric arrays, plus
  `scalar - a` (the previously rejected non-commutative left form). The
  commutative `scalar + a` / `scalar * a` continue to reorder to `a + scalar` /
  `a * scalar`; the non-commutative `scalar - a` / `scalar / a` keep
  left-operand order so the kernel computes `scalar <op> a[i]`.
- **True division (NumPy parity).** `/` is always true division: the result
  dtype is a float regardless of the operands. An all-integer division lifts to
  `f64` (`array[i64] / 2 -> f64`, `array[i8] / array[i8] -> f64`); a float
  operand keeps its width under NEP-50 (`array[f32] / 2 -> f32`,
  `array[f32] / array[f64] -> f64`). This matches NumPy, where `/` is true
  division and `//` is floor division.
- **Divide by zero.** Because the result is always a float, a zero divisor
  follows IEEE-754 — `x/0 -> ±inf`, `0/0 -> nan` — and does **not** raise. This
  deliberately diverges from Zap's *scalar* `/`, which raises a catchable
  `ZeroDivisionError`: array ops chase NumPy semantics (where division warns but
  does not raise), and a per-element zero check would serialize the SIMD kernel.
  Decided with the maintainer on this ticket.
- **Codegen.** Reuses `Inst::ArrayBinOp` (now carrying `op: Div` and a new
  `scalar_lhs` flag) and the existing vector-body + scalar-remainder kernel; the
  non-commutative left form swaps the two arithmetic operands per lane. Division
  adds only a float-divide arm (`out` is always a float dtype, so no integer
  divide path is needed). No new runtime entry points; the runtime ABI is
  unchanged.
- **Deferred.** Floor division `//` and modulo `%` on arrays are not yet
  supported (they reject with a lowering error), and remain follow-ups.
No grammar change. See `design/0002-arrays.md`, SPEC §15.

## D-0170 — Array reductions (sum/min/max/mean/prod) with axis= (#507)
**Status:** Locked (design) / implemented
Seventh increment of the arrays epic (#499). Adds the reduction surface beyond
the existing full `sum`, plus the axis-wise form.
- **Surface — methods.** `a.sum()`, `a.min()`, `a.max()`, `a.mean()`, `a.prod()`,
  each taking an optional keyword `axis=`. Chosen over new builtin functions
  (maintainer call): `min`/`max`/`mean`/`prod` do not become reserved global
  names, and the methods are NumPy-idiomatic (`a.mean(axis=0)`). The existing
  builtin `sum(a)` stays; an array also gains `a.sum()`. `axis` is keyword-only;
  a positional argument or any other keyword is rejected.
- **Full reduction (no axis) → scalar.** `sum`/`min`/`max`/`prod` keep the array
  dtype (an integer product wraps per width, like the existing `sum`); `mean` is
  a float — `f32` for an `f32` source, else `f64`.
- **Axis reduction `axis=k` → rank-(n-1) array.** One axis collapses. On a
  rank-1 array `axis=0` (or `-1`) is the full, scalar reduction (the axis is
  still range-checked). A negative axis is normalized at runtime; an
  out-of-range axis raises a catchable `ValueError`. `keepdims` is deferred.
- **Empty reductions.** `sum → 0`, `prod → 1`, `mean → nan` (no raise, matching
  NumPy's warn-don't-raise). `min`/`max` on an empty array or empty axis raise a
  catchable `ValueError` ("reduction of an empty array"), so those forms lower
  through `throwing_call`; `sum`/`prod`/`mean` are plain calls.
- **Implementation.** No codegen/SIMD changes: reductions lower to runtime
  calls, like `sum`. The per-dtype `min`/`max`/`prod`/`mean` full reducers are
  macro-generated beside the existing get/set/sum; the axis forms are two
  runtime kernels — `zap_array_reduce_axis(arr, axis, op)` (op 0=sum/1=min/2=max/
  3=prod, result dtype = input) and `zap_array_mean_axis(arr, axis)` (float
  result) — that factor the contiguous buffer into `outer × axislen × inner`
  around the reduced axis. New runtime entry points, but the array header ABI is
  unchanged.
No grammar change. See `design/0002-arrays.md`, SPEC §15.

## D-0171 — Strided array views (the full N-D stride model) (#502)
**Status:** Locked (design) / implemented
Eighth increment of the arrays epic (#499). Makes stepped/reversed/N-D slices
real **views** by adding per-axis strides to the array — the general N-D stride
model, not a 1-D special case (maintainer call).
- **Surface.** `a[::2]` / `a[::-1]` (1-D stepped / reversed), `a[lo:hi:step]`,
  `m[lo:hi]` (N-D axis-0 window, rank-preserving), and a sliced axis inside a
  multi-axis index — `m[:, j]`, `m[lo:hi, k]`, `m[i, ::2]`. Every one is a view
  that aliases the parent buffer (a write through it is seen by the parent),
  matching NumPy basic indexing. A sliced *assignment target* (`m[:, j] = …`, a
  strided-view store) stays deferred. A zero step is a fatal error (as for a
  `list` slice).
- **ABI change.** `ZapArray` gains `int64_t *strides` after `dims`. It is `NULL`
  for every contiguous array — the common case, including every freshly
  constructed array — meaning canonical row-major strides; a non-`NULL`
  `strides` (one signed element stride per axis) marks a view, so element
  `(i0..i_{n-1})` is at `data[off + Σ i_k·strides[k]]`. The precise collector
  forwards `strides` like `dims`/`data` (an atomic int64 buffer).
- **Why NULL-is-contiguous.** It keeps the contiguous hot path and the SIMD
  kernels untouched: only the scalar get/set, the indexing/slicing view builders
  (`zap_array_index_axis` drops an axis, `zap_array_slice_axis` keeps one with a
  signed step), and a compaction helper are stride-aware. A multi-axis index is
  lowered as a left-to-right fold of these two primitives.
- **Kernels compact, not rewrite.** Element-wise ops, unary math, and reductions
  call `zap_array_contig` at entry: it returns a contiguous array unchanged and
  compacts a strided view to a fresh contiguous copy first (a read-only copy, so
  no aliasing is lost — those ops already produce fresh results). So the vector
  loops stay dense and oblivious to views; arbitrary strides are never gathered
  in-SIMD.
- **Parser/AST.** A new baseless `Expr::SliceSpec { lo, hi, step }` represents a
  slice as one element of a subscript tuple (`m[:, j]`); a lone slice still
  parses to `Expr::Slice`. This is the one grammar addition.
See `design/0002-arrays.md`, SPEC §15, `design/RUNTIME-ABI.md`.

## D-0172 — Matrix multiply `@` / `dot` for arrays (PEP 465) (#509)
**Status:** Locked (design) / implemented
Ninth increment of the arrays epic (#499); the first linear-algebra step, and it
realizes the grammar-parity decision D21 (PEP 465 `@`), superseding #613.
- **Surface.** The infix operator `@` (matrix multiply) and its in-place form
  `@=`, plus the function `dot(a, b)` (the same operation). `@` binds at `*`'s
  precedence (PEP 465). `@` is defined only for arrays: a scalar / `list` / `dict`
  operand is a "no such operator" type error.
- **Semantics (1-D / 2-D only; batched ≥3-D deferred).** 1-D · 1-D → a scalar
  dot product; 2-D · 2-D → a matrix product; a mixed 1-D/2-D operand is promoted
  to a row (left) or column (right) and its singleton axis dropped (so 2-D·1-D
  and 1-D·2-D give a 1-D vector). The result dtype is the NEP-50 promotion of the
  operand dtypes (integer accumulate for an integer result, double for a float
  result). A mismatch on the contracted axis raises a catchable `ValueError`.
- **No special-casing (D-0047).** `@` / `@=` go through the ordinary operator
  pipeline: a new `ast::BinOp::MatMul`, the dunder mapping `__matmul__` /
  `__imatmul__` in the operator-interface tables, so a user struct defining
  `__matmul__` works with no extra machinery. Arrays are intercepted in lowering
  (like `+`/`/`) and emit the matmul/dot runtime kernels rather than an
  `Inst::Bin` — no IR `BinOp` or codegen change.
- **Runtime.** `zap_array_doti`/`zap_array_dotf` (1-D·1-D scalar) and
  `zap_array_matmul(a, b, out_dtype)` (array result); operands are compacted to
  contiguous first (reusing #502's `zap_array_contig`). No array-header ABI
  change.
No new grammar beyond `@` / `@=` at `term` / `aug_op`. See `docs/GRAMMAR.ebnf`,
`design/0002-arrays.md`, SPEC §15.

## D-0173 — Array matmul: automatic kernel dispatch (own-blocked vs BLAS) (#904)
**Status:** Locked (policy) — **implemented by #904 (D-0181)**
The matmul/`dot` kernel from D-0172 is a correct **scalar** baseline; this locks
how Zap gets it **fast**. The guiding principle: **the language optimizes for
you** — `a @ b` picks the fastest available kernel automatically, with an
explicit programmer override for those who want control.
- **Default = automatic dispatch** on `(dtype, shape, effective-CPU budget)`. No
  flags, no tuning, for the common path.
- **Both kernels linked by default.** The binary ships *both* an own blocked +
  SIMD kernel and a BLAS hand-off; the runtime chooses. The binary-size cost of
  linking both is explicitly accepted here (a deliberate exception to Zap's
  usual lean-binary stance, because matmul performance is a headline "NumPy
  refugees" differentiator).
- **Dispatch policy:** tiny `n` → own unrolled kernel (BLAS call overhead not
  worth it); large float/complex → BLAS; integer (exact) / `i64` beyond 2^53 /
  a build without BLAS → own kernel (BLAS routes integers through `f64`, which
  is inexact past 2^53). The own kernel is the **jitter-safe default** — it runs
  on Zap's own Ms, respects `MAXPROCS` natively, and has no thread pool to
  misconfigure.
- **BLAS defaults to pinning at Zap's CPU budget** (`openblas_set_num_threads(
  MAXPROCS)`) rather than its own default (which reads node cores), but the
  thread count stays **overridable** — a programmer who knows better can set it.
  The default matters because a default-threaded BLAS under a k8s CFS quota
  measured p99 80 ms vs p50 2.3 ms (a 35× tail) from CFS-throttle vs its spin
  barriers. The pinning default builds on #905 (container-aware `MAXPROCS`); for
  now it is explicitly overridable, not forced.
- **Programmer override:** a way to force own-kernel / force BLAS / set threads,
  for people who want control. Exact surface TBD in the RFC.
Benchmarks (naive vs own-blocked vs BLAS × dtype × size, GFLOP/s, AWS c7i.xlarge
4-vCPU Sapphire Rapids/AVX-512) and the full rationale are in #904; the RFC for
the dispatch thresholds / BLAS-dependency / override surface is
[discussion #906](https://github.com/zaplang-io/zap/discussions/906). Part of
epic #499; relates to #905, D-0172.

## D-0174 — Array shape ops: reshape / transpose / flatten / concatenate / stack (#511)
**Status:** Locked (design) / implemented
Tenth increment of the arrays epic (#499): the NumPy shape surface over the N-D
stride model (D-0171).
- **Surface (maintainer call).** The unary ops are **methods** — `a.reshape(...)`,
  `a.transpose()`, `a.flatten()` — plus the **`a.T` attribute** (alias of
  `a.transpose()`), matching the reductions-as-methods choice (D-0170). The
  n-ary ops are **builtins** over a list of arrays — `concatenate([...], axis=)`,
  `stack([...], axis=)` — matching `sum`/`dot`.
- **reshape(d0, d1, …)** — positional integer dims (static rank = argument
  count); one dim may be the literal `-1` (inferred at runtime). A **view** when
  the source is contiguous (shares the buffer), else a compacted copy; a
  total-size mismatch raises a catchable `ValueError`.
- **transpose() / .T** — reverse all axes; a **view** (a stride permutation, so a
  contiguous source becomes a strided view; 1-D is identity). A permutation
  argument (`transpose(perm)`) is a follow-up.
- **flatten()** — a fresh contiguous 1-D **copy** (row-major). `ravel` (a
  view-when-possible) is a follow-up.
- **concatenate([a, …], axis=0)** — join same-rank, same-dtype arrays along an
  existing axis (all other dims must match); result rank = input rank. **stack([a,
  …], axis=0)** — join same-shape arrays along a **new** axis; result rank = input
  rank + 1. Both are fresh contiguous copies; a shape/dtype/axis fault raises a
  catchable `ValueError`.
- **Implementation.** transpose is pure metadata (reverse dims + effective
  strides); reshape/flatten/concat/stack reuse #502's `zap_array_contig` to work
  on dense buffers, then copy (concat/stack use an outer×axis×inner block
  memcpy). A `list[array[T]]` erases the element dtype/rank in the collection
  ABI, so `concatenate`/`stack` require a **list literal** and read rank/dtype
  from the first element (each element lowered once into a fresh pointer list).
  No new grammar — the methods, `.T`, and the two builtins ride existing
  surfaces. No array-header ABI change.
See `design/0002-arrays.md`, SPEC §15. Part of epic #499; relates to D-0171,
D-0170.

## D-0175 — Boolean-mask & fancy (integer-array) indexing + `where` (#510)
**Status:** Locked (design) / implemented
Eleventh and final feature increment of the arrays epic (#499): NumPy advanced
indexing and selection. The maintainer's call was to **match NumPy fully** in a
single PR, including the deepest corners (multi-advanced-index broadcasting and
the mixed basic/advanced transpose rule), rather than a narrowed v1. Semantics
were verified against NumPy 2.5.4 before implementation.
- **Mask source (comparisons).** Element-wise `== != < <= > >=` on arrays produce
  a fresh `array[bool]` (array⊗array with broadcasting, and array⊗scalar); the
  bitwise combiners `&`/`|`/`^` and the unary `~` combine/invert bool masks.
  Integer-array bitwise (non-bool `&`) is **not** in scope here — it is a separate
  element-wise op, a sibling of D-0168/D-0169. In sema these results stay loose
  (`Unknown`) so they combine and index; the dtype lives in the ZIR lowering.
- **Ambiguous truth (NumPy rule).** The truth value of an array is ambiguous:
  `if a:`, `a and b`, `not a`, and a chained comparison `lo < a < hi` (which
  desugars through `and`) all raise a catchable `ValueError`. Masks are combined
  with `& | ~`, never `and`/`or`.
- **Boolean-mask indexing.** `a[mask]` applies `mask` to the **leading**
  `mask.ndim` axes (which must match `a`'s dims there); the result is a fresh
  **copy** of rank `1 + (a.ndim − mask.ndim)` — a 1-D array for a full-shape
  mask. `a[mask] = scalar` fills; `a[mask] = values` scatters (element count must
  match, or a single value broadcasts). A shape/rank fault raises `IndexError`.
- **Fancy integer-array indexing.** `a[idx]` gathers along axis 0: result shape
  `idx.shape + a.shape[1:]`, a **copy**; negatives wrap, out-of-bounds raises
  `IndexError`. `a[idx] = …` scatters (duplicate indices resolve last-write-wins,
  matching NumPy, not `add.at`). General `a[p0, p1, …]` mixes integer scalars,
  slices, and index arrays: the advanced index arrays broadcast together to a
  shape B, and (NumPy's transpose rule) B is placed at the advanced block when
  the advanced axes are **contiguous** in the subscript, else at the **front**,
  with the kept FULL/SLICE axes preserved in order. A boolean array used as one
  of several indices is expanded to one integer index array per axis via
  `nonzero`. All advanced results are copies (unlike a #502 slice view).
- **where.** `where(cond, x, y)` selects element-wise with full broadcasting of
  all three operands (result rank = max; `x`/`y` may be scalars, wrapped as
  1-element arrays); the result dtype is the NEP-50 promotion of `x` and `y`
  (weak scalars). `where(cond)` is `nonzero` — a `tuple` of `cond.ndim` 1-D
  index arrays.
- **Implementation.** All kernels are runtime C (the matmul/reductions pattern),
  not inline SIMD: `zap_array_cmp`/`_cmp_scalar`/`_logical`/`_lognot` (masks),
  `zap_array_mask_select`/`_mask_assign_*` (bool indexing), `zap_array_take`/
  `_scatter_*` (single-axis fancy), `zap_array_fancy` (the general engine, driven
  by a per-axis spec buffer + the list of index arrays), and `zap_array_where`/
  `_nonzero_axis`. In-place assignment maps each slot through a new general
  `zap_array_phys_nd` (N-D stride-aware), never compacting the target. No new
  grammar (comparisons, `& | ~`, subscripts, and the `where` call ride existing
  surfaces); no array-header ABI change. Deferred: integer-array bitwise element
  ops; `ravel`; `add.at`-style accumulating scatter.
See `design/0002-arrays.md`, SPEC §15. Part of epic #499; relates to D-0165
(broadcasting), D-0171 (views), D-0170. Completes the #499 feature set.

## D-0176 — Container-aware `MAXPROCS` (CFS quota / cpuset) (#905)
**Status:** implemented
Phase 0 of the array performance & acceleration epic (#914), but a general
runtime/deployment correctness fix independent of arrays.
- **Problem.** `MAXPROCS` (#172, the worker-M count) defaulted to
  `sysconf(_SC_NPROCESSORS_ONLN)`. Under a Kubernetes CFS CPU quota
  (`resources.limits.cpu`, e.g. `1000m`) the cgroup limits CPU *time*, not
  *which cores* — so `_SC_NPROCESSORS_ONLN` (and `nproc`, `/proc/cpuinfo`, even
  the affinity mask) report the **node's** core count, not the pod's budget. A
  Zap service in a `cpu: 1000m` pod on a 16-core node spun 16 worker Ms for a
  1-core budget: oversubscription, extra GC stop-the-world coordination, and
  CFS-throttle latency spikes.
- **Decision.** When `MAXPROCS` is unset the default is
  `min(online, affinity, ceil(cfs_quota / cfs_period))`, clamped to ≥ 1 — the
  JVM `UseContainerSupport` / Go `automaxprocs` approach. An explicit `MAXPROCS=`
  still overrides unchanged. This effective value is also the single budget any
  future BLAS/FFI hand-off is pinned to (#904/#914, `openblas_set_num_threads`).
- **Implementation.** All readers are **file-based** (cgroup v2 `/sys/fs/cgroup/
  cpu.max`, else v1 `cpu.cfs_quota_us`/`cpu.cfs_period_us`; affinity from
  `/proc/self/status` `Cpus_allowed_list`), so no `_GNU_SOURCE` /
  `sched_getaffinity` — the portable (no-CPython) and Windows builds still
  compile; Windows keeps `GetSystemInfo` (no cgroup). An unlimited/unknown
  source is ignored in the min.
- **`ZAP_CPU_MAX` seam.** Overrides the cgroup-v2 `cpu.max` read with a
  v2-format string ("`<quota> <period>`" or "`max`"); a diagnostic / testing
  override (used by the `maxprocs_cgroup_quota` golden to inject a 0.5-CPU quota
  deterministically) and an escape hatch for non-standard cgroup mounts.
Relates to #172 (MAXPROCS / M:N scheduler), #914 (perf epic, Phase 0), #904
(BLAS thread-pinning consumer).

## D-0177 — Vectorized reduction kernels (multi-accumulator) (#911)
**Status:** implemented
Phase 1 of the array performance & acceleration epic (#914), the reduction half
(sibling to #896, the broadcast element-wise half). A pure performance change:
no surface syntax and no semantics change.
- **Problem.** The reduction kernels (`sum`/`min`/`max`/`mean`/`prod`, whole-array
  and `axis=`, #507/D-0170) ran a scalar accumulator loop with a single
  dependency chain. These are memory-bandwidth-bound, so a one-accumulator loop
  is both un-vectorized and latency-bound on the FMA/add chain, leaving ~4–8× on
  the table (#909 calibration: we own these kernels, the ceiling is DRAM/L2
  bandwidth, not register tiling — so this is NOT the gemm story).
- **Decision.** Reduce with eight independent accumulator lanes plus a scalar
  tail, so the chain is not latency-bound and the compiler packs the lanes into
  SIMD at `-O2` (verified: the double-sum loop emits packed-double adds). This is
  the FLOOR-kernel bar from #914 ruling 5 — simple, portable C in `zaprt.c`, no
  intrinsics or target `#ifdef`s, tuning deferred.
- **Numerics.** Integer sum/prod stay **bit-identical** at any size (two's-
  complement add/mul is associative modulo 2^width); `min`/`max` are order-
  independent for non-NaN data (float NaN handling stays unspecified, as before).
  Floating-point whole-array (and last-axis) `sum`/`prod`/`mean` differ from the
  strict left-to-right fold only by IEEE-754 reassociation — within tolerance and
  the accepted cost of vectorizing a bandwidth-bound reduction. Accumulator
  WIDTHS are unchanged from D-0170: whole-array integer sum widens to int64,
  float reductions accumulate in double, while an `axis=` reduction keeps the
  element width.
- **Axis kernels.** `axis=` reduction with a contiguous last axis (`inner == 1`)
  reuses the unrolled contiguous reducers; otherwise (`inner > 1`) the kernel
  interchanges the reduced (`k`) and contiguous (`j`) loops so the innermost work
  is a contiguous element-wise accumulate over the output row (vectorized), which
  **preserves each cell's per-element accumulation order** — so every `axis=`
  reduction is bit-identical for every dtype, floats included.
Relates to #914 (perf epic, Phase 1), #507/D-0170 (the reduction surface), #896
(sibling broadcast-kernel vectorization), #909 (bandwidth-bound calibration).

## D-0178 — Vectorized broadcast element-wise kernel (#896)
**Status:** implemented
Phase 1 of the array performance & acceleration epic (#914), the broadcast half
(sibling to #911, the reduction half). A pure codegen performance change: no
surface syntax and no semantics change.
- **Problem.** Element-wise `+`/`-`/`*`/`/` picks its kernel at run time
  (`zap_array_same_shape`): equal shapes take the flat SIMD loop (`<4 x T>` body
  + scalar tail), but a *broadcast* (unequal yet compatible shapes — `m + row`,
  `m + col`, an outer product, …) fell to a **scalar** loop that called
  `zap_array_bcast_offsets` per element to decode the result index into each
  operand's window offset. One runtime call and one scalar op per element — far
  off the "the compiler owns vectorization" bar and much slower than the
  equal-shape path it otherwise resembles.
- **Decision.** Vectorize the broadcast path along the result's **innermost
  axis**, inline in codegen (consistent with the equal-shape kernel — the mixed-
  dtype/NEP-50 arithmetic lives in codegen, not the runtime, so a runtime kernel
  would have to duplicate the whole promotion matrix). Walk the result one inner
  row at a time: `zap_array_bcast_offsets` is called ONCE per row (not per
  element) to get each operand's base offset (correct for any rank, since only
  the last axis varies within a row), then the inner axis runs a `<4 x T>` vector
  body + scalar tail. Operands are compacted/contiguous, so each operand's inner
  step is either its stride (contiguous → vector-load) or 0 (stretched size-1
  axis → the value is constant across the row, splat into the lanes); no non-unit
  stride and so no gather ever arises. The kernel is specialized on the two
  booleans (`lhs contiguous?`, `rhs contiguous?`) chosen once per op, so the hot
  inner loop carries no per-lane branch.
- **Result.** The broadcast path now matches the equal-shape path's
  vectorization. `zap_array_same_shape` stays only as a cheap early-out. Results
  are unchanged (the arithmetic, dtype promotion, and true-division IEEE
  semantics are the same per-lane operations as before). A new runtime helper
  `zap_array_bcast_inner_stride` reports an operand's inner-axis step (0 or its
  stride); `zap_array_bcast_offsets` is reused unchanged.
Relates to #914 (perf epic, Phase 1), #501/D-0165 (broadcasting surface), #911
(sibling reduction-kernel vectorization), #502 (the shared stride model).

## D-0179 — Numeric acceleration seam (OpenBLAS / Apple Accelerate) (#912)
**Status:** implemented (seam; dispatch is #904)
Phase 2 of the array performance & acceleration epic (#914); locks the RFC
outcome of discussions #906/#909 (data in #904). Zap ships an own-kernel FLOOR
always, and auto-uses a BLAS/LAPACK accelerator CEILING when present — "the
language optimizes for you," with a programmer override.
- **One ABI, two providers.** A single cblas/lapacke ABI with **OpenBLAS** on
  Linux and **Apple Accelerate** on macOS (same cblas symbols). **MKL rejected**
  (non-free redistribution). OpenBLAS also brings LAPACK (for #512).
- **Default ON, build-time, per-program.** Following the pcre2/zlib seam pattern
  (#853), a program links the provider only when it reaches an accel-eligible op
  (`BackendUse::blas`, set by the matmul/accel dispatch #904): codegen defines
  `ZAP_HAVE_BLAS` + the provider macro on the runtime compile and adds the
  provider link flags (`-lopenblas` via `pkg-config` / `-framework Accelerate`)
  for that program. Detection is **best-effort**: no provider found leaves
  `ZAP_HAVE_BLAS` undefined, so `zap_accel_available()` is 0 and the `fast` tier
  **degrades to `native`** (no link error). A program with no accelerated op pays
  nothing. *(Superseded in part by D-0182: the `ZAP_NO_BLAS` build opt-out
  described below was dropped in #925.)*
- **Thread budget pinned to Zap's.** `zap_accel_ensure_threads()` sizes the
  provider's internal pool from the container-aware MAXPROCS (#905) on first use,
  never the library default (default-threaded BLAS in a 1-core pod spiked p99,
  #904); `ZAP_ACCEL_THREADS` overrides. OpenBLAS via `openblas_set_num_threads`;
  Accelerate via `VECLIB_MAXIMUM_THREADS` (it has no runtime set-threads call).
- **Provider-neutral naming** (survives replacing BLAS with an own impl — "never
  say never"): tiers `auto`/`native`/`fast` used identically by `ZAP_ACCEL`, the
  global knob, and the future `@kernel(...)` call-site; `ZAP_ACCEL_THREADS` sizes
  the pool. *(The `ZAP_NO_BLAS` build opt-out originally defined here was dropped
  — see D-0182.)* The seam's tier/thread knobs are always compiled (the
  dispatcher reads them even in a no-provider build); only the provider
  thread-pool call is gated behind `ZAP_HAVE_BLAS`.
- **Scope.** This decision is the seam only — the capability probe
  (`zap_accel_available`/`_ops`), the tier/thread knobs, and the build detection
  + link plumbing. It is **dormant until #904** wires the first caller (the
  matmul dispatch), which references the `zap_accel_*` seam and so flips
  `BackendUse::blas` on. Own floor matmul kernel is #913; linalg is #512.
Relates to #914 (perf epic, Phase 2), #904 (matmul dispatch — sharpens D-0173),
#905 (container-aware MAXPROCS), #853 (the per-program backend-link pattern),
#512 (LAPACK consumer), discussions #906/#909.

## D-0180 — Own blocked+SIMD matmul floor kernel (#913)
**Status:** implemented
Phase 2 of the array performance & acceleration epic (#914): the own-kernel
FLOOR for matrix multiply (`@` / `dot`, #509/D-0172) that the dispatch (#904)
selects for small / integer / `i64`>2^53 / no-BLAS cases. A pure performance
change; no surface or semantics change.
- **Problem.** The D-0172 kernel was a scalar triple loop that read every
  element through `mm_load_*` (a per-element dtype switch) and walked B down a
  column (stride `n`) — so it neither vectorized nor used cache, far below even a
  simple SIMD floor.
- **Decision.** Materialize A (m×kk) and B (kk×n) into contiguous
  accumulator-typed buffers once, then run the cache-friendly **`ikj`** order:
  the innermost loop is a contiguous SAXPY over a result row (`C[i,j] += a *
  B[t,j]`), which the compiler vectorizes at `-O2`. Accumulator is `double`
  (float out) / `int64_t` (integer out), as D-0172. This is the FLOOR per the
  #914 ruling — **simple blocked+SIMD, tuning deferred** (#909: a single-thread
  BLAS microkernel is ~7× from register tiling/packing, so the floor deliberately
  does NOT chase it; register/cache tiling and the BLAS hand-off are the ceiling,
  dispatched at #904).
- **Numerics.** `ikj` preserves each output cell's increasing-`t` contraction
  order, so products are **BIT-IDENTICAL** to the scalar kernel for every dtype
  and shape — integers exact, floats with no reassociation (no tolerance needed,
  unlike the #911 reductions). Runtime C, host-verifiable (`zap_matmul_f` /
  `zap_matmul_i` in `zaprt.c`); the `zap_array_matmul` entry point is unchanged,
  so no codegen/lowering change. 1-D·1-D `dot` keeps its scalar accumulator
  (tiny, order-preserving); only the matrix path changed.
Relates to #914 (perf epic, Phase 2), #509/D-0172 (matmul surface), #904
(auto-dispatch — the consumer, sharpens D-0173), #912/D-0179 (the accel seam),
#909 (own-floor-vs-BLAS calibration).

## D-0181 — Matmul auto-dispatch: own floor vs BLAS gemm (#904)
**Status:** implemented
Implements the D-0173 policy (and is the last unit of epic #914 Phase 2): `a @ b`
picks the fastest kernel for the `(dtype, shape, CPU budget)` automatically —
the own blocked+SIMD FLOOR (#913) by default, a BLAS gemm CEILING (#912 seam)
auto-selected for large float products — with a `ZAP_ACCEL` override.
- **Dispatch (in `zap_array_matmul`).** Integer out → always own (BLAS routes
  ints through f64, inexact past 2^53). Float out → BLAS iff a provider is
  linked AND (`ZAP_ACCEL=fast`, or `auto` and the work `m·n·k` is at/above the
  floor); `ZAP_ACCEL=native` forces own; below the floor → own (BLAS call
  overhead / jitter not worth it on small products). 1-D·1-D `dot` keeps its
  scalar accumulator (unchanged).
- **Floor.** Hardcoded `64·64·64` (≈ n ≥ 64 square), deliberately conservative —
  the own kernel is the jitter-safe default (no thread pool to misconfigure).
  **Tunable, not an API promise**: the 1/4/32-core ±container benchmarking in
  #904 / discussions #906/#909 will refine it (possibly per-setting).
- **BLAS path.** `cblas_dgemm` / `cblas_sgemm` (row-major), operands materialized
  into contiguous gemm-typed buffers; the pool is pinned to the container-aware
  MAXPROCS (#905) via `zap_accel_ensure_threads()` before the call, overridable
  by `ZAP_ACCEL_THREADS`, never the library default (a default-threaded BLAS in a
  1-core pod spiked p99 80 ms vs p50 2.3 ms, #904). On macOS the Accelerate arm
  uses the modern (non-deprecated) CBLAS interface.
- **Numerics.** The own floor is bit-identical to the D-0172 scalar kernel; the
  BLAS path packs/blocks and so **reassociates** — a large float `@` matches the
  scalar reference only within fp tolerance, and its exact low bits can differ
  between a BLAS build and a no-BLAS (or `native`) build. This mirrors NumPy's
  BLAS-backed `@` and is the accepted cost of the auto-ceiling; integers are
  always exact (never BLAS).
- **Linking.** `zap_array_matmul` is in `BackendUse::blas`'s scan set, so a
  program that uses `@`/2-D `dot` compiles the runtime with the provider and
  links it (pcre2/zlib pattern, #853); a program without matmul links nothing.
Relates to #904 (issue + benchmarks), D-0173 (the locked policy), #913/D-0180
(the floor), #912/D-0179 (the seam), #905 (MAXPROCS), #499/D-0011; the
own-micro-kernel tuning and linalg (#512) are follow-ups.

## D-0182 — Drop the `ZAP_NO_BLAS` build opt-out (#925)
**Status:** implemented — supersedes the `ZAP_NO_BLAS` part of D-0179
D-0179 shipped the acceleration seam with a `ZAP_NO_BLAS` build opt-out (a power
user could exclude the provider). That knob is removed: a programmer should not
have to care whether BLAS is linked.
- **Why it is redundant.** The provider is already linked **per program** only
  when the program reaches an accel-eligible op (`BackendUse::blas`, the
  pcre2/zlib pattern), and LTO/dead-strip removes it otherwise — so a program
  that does no matmul/linalg carries no BLAS without any opt-out. The
  binary-size concern `ZAP_NO_BLAS` addressed is thus already handled.
- **What stays.** Best-effort build-time detection (OpenBLAS / Apple Accelerate)
  and the runtime override `ZAP_ACCEL` (`auto`/`native`/`fast`) + the
  `ZAP_ACCEL_THREADS` pool size. `native` still forces the own kernel at runtime
  for anyone who wants no accelerator. A host with no provider still degrades
  gracefully (the `fast` tier → `native`), now purely from detection, not a knob.
- **Consequence for Phase 3.** `import linalg` (#512) is unconditionally
  LAPACK-backed — there is no "built without BLAS" mode for a programmer to hit;
  a provider is a standard part of the build environment (shipped in the CI /
  dev / distribution images).
Relates to #925, D-0179 (the seam), D-0181 (matmul dispatch), #512 (Phase 3
epic — the motivating consumer).

## D-0183 — `import linalg`: LAPACK-backed solve / inv / det (#926)
**Status:** implemented (first linalg slice)
First feature slice of the Phase 3 numeric-breadth epic (#512). `import linalg`
exposes NumPy-shaped linear algebra over numeric arrays, backed by LAPACK through
the #912 acceleration seam. This slice: `linalg.solve(a, b)` (solve `a @ x == b`),
`linalg.inv(a)`, `linalg.det(a)`.
- **Provider interface.** The **Fortran LAPACK** interface (`dgesv_` / `dgetrf_` /
  `dgetri_`), which both providers expose — OpenBLAS (Linux) and Apple Accelerate
  (macOS, NEW_LAPACK) — rather than LAPACKE, which Accelerate does not ship. LAPACK
  is column-major and Zap arrays are row-major, so each matrix is transposed into a
  column-major scratch buffer and the result transposed back (det is sign-correct
  from the pivots). A program that uses `linalg` links the provider via
  `BackendUse::blas` (the pcre2/zlib per-program pattern), exactly like matmul.
- **Precision.** This slice computes in **f64** (any input promoted; f64 result),
  one numeric path. f32-precision LAPACK (`sgesv` etc.) is a follow-up. (NumPy
  preserves f32; the diff harness pins the f64 cases.)
- **Errors.** `a` must be a square 2-D matrix and `b` 1-D/2-D with matching
  leading dim; a singular matrix (LAPACK `info > 0`) and a bad shape raise a
  catchable `ValueError` (the LinAlgError-equivalent — Zap has no separate
  `LinAlgError` type). `det` of a singular matrix returns `0.0` (as NumPy).
- **No-provider build.** The public entry points are always compiled; a build
  with no provider (the rare exotic host — normal builds ship one, D-0182) raises
  a catchable "linalg requires a BLAS/LAPACK provider". There is no programmer
  opt-out (D-0182 dropped `ZAP_NO_BLAS`).
- **Surface shape.** Matches `numpy.linalg`; the eigensolvers / decompositions /
  lstsq / norm are the next slices (#927/#928). Cross-checked against NumPy in the
  CPython diff harness.
Relates to #926 / #512 (Phase 3 epic), #912/D-0179 + D-0182 (the seam), #904
(matmul, the sibling consumer), #509/D-0172 (matmul surface).

## D-0184 — `import linalg`: LAPACK-backed cholesky / qr / svd (#927)
**Status:** implemented (linalg decompositions slice)
Second `linalg` slice of the Phase 3 numeric-breadth epic (#512): the matrix
decompositions, backed by LAPACK through the #912 seam, continuing D-0183's
column-major-transpose + Fortran-interface approach.
- **Surface.** NumPy-shaped, reduced form (NumPy `mode='reduced'` /
  `full_matrices=False`), f64 throughout:
  - `cholesky(a) -> L` — lower-triangular factor with `a = L @ L.T`; `a` SPD.
  - `qr(a) -> (Q, R)` — `a` (m×n) → `Q` (m×k) orthonormal, `R` (k×n)
    upper-triangular, k=min(m,n).
  - `svd(a) -> (U, S, Vt)` — `a` (m×n) → `U` (m×k), singular values `S` (k,
    descending), `Vt` (k×n).
- **Provider interface.** Fortran LAPACK — `dpotrf_` (cholesky), `dgeqrf_` +
  `dorgqr_` (qr), `dgesdd_` (svd) — present in both OpenBLAS and Accelerate (no
  LAPACKE, as D-0183). Column-major scratch in, transpose out; host-verified
  against Accelerate.
- **Tuple returns.** `qr`/`svd` return a tuple of arrays, unpacked
  `auto q, r = linalg.qr(a)` / `auto u, s, vt = linalg.svd(a)`. Each output has
  its own runtime entry point (each re-runs the factorization — a
  shared-factorization out-param form is a follow-up); the lowering assembles the
  tuple (the `where`/nonzero construction).
- **Determinism.** Q/R and U/Vt are sign/gauge-ambiguous — a reflection or a
  per-vector sign flip is an equally valid factorization, and the exact signs are
  provider- and routine-dependent. The well-defined, provider-portable facts
  (cholesky's exact L, the singular values, the result shapes, R's structural
  zeros) are what the goldens/contracts pin; full numeric reconstruction is
  checked by the runtime's own host harness, not the goldens.
- **Errors.** A non-positive-definite `cholesky` (`dpotrf` `info ≠ 0`), a
  non-convergent `svd`, and a bad/non-2-D shape raise a catchable `ValueError`.
- **No-provider build.** As D-0183 — entry points always compiled; a
  provider-less build raises the "requires a BLAS/LAPACK provider" ValueError.
Remaining `numpy.linalg` surface — `eig`/`eigh`/`lstsq`/`norm`/`pinv` — is the
next slice (#928). Relates to #927 / #512 (Phase 3 epic), #926/D-0183 (the first
linalg slice), #912/D-0179 (the seam).

## D-0185 — `import linalg`: eig / lstsq / norm / pinv / matrix_power (#928)
**Status:** implemented (linalg eigensolvers / least squares / norms slice)

> ⚠️ AMENDED by D-0188 (#928-eig): `eigvals` now returns a 1-D **`array[complex]`**
> (this entry returned `list[complex]` only as an explicit stopgap before the complex
> array dtype existed — a pre-1.0 signature change, superseded), and the general-matrix
> **`eig`** this entry defers is now **implemented**. See D-0188. The
> `lstsq` / `norm` / `pinv` / `matrix_power` surface in this entry is unchanged.

Third `linalg` slice of the Phase 3 numeric-breadth epic (#512), continuing the
Fortran-LAPACK + column-major-transpose approach of D-0183/D-0184.
- **Surface** (NumPy-shaped, f64):
  - `eigvals(a) -> list[complex]` — general matrix eigenvalues via `dgeev` (no
    vectors). Real matrices have real or conjugate-pair eigenvalues; LAPACK yields
    each pair consecutively, +imag member first. Order is otherwise LAPACK's (not
    sorted — matches `numpy.linalg.eigvals`).
  - `eigh(a) -> (w, v)` / `eigvalsh(a) -> w` — symmetric matrix via `dsyevd`
    (lower triangle). Eigenvalues `w` real and **ascending**; `v`'s columns are
    the orthonormal eigenvectors.
  - `lstsq(a, b) -> (x, residuals, rank, singular_values)` — minimum-norm least
    squares via `dgelsd` (SVD-based, rank-revealing). `rank` is an int; residuals
    are present only when `m>n` and the system has full column rank (else an empty
    array), mirroring NumPy.
  - `norm(a[, ord]) -> f64` — vector (1-D) and matrix (2-D). Default (`ord`
    omitted) is the 2-norm (vector) / Frobenius (matrix). Supported ords: vector
    1 / 2 / ±inf / p; matrix 1 / −1 (max/min column abs-sum), +inf / −inf (max/min
    row abs-sum), 2 / −2 (largest / smallest singular value via `dgesdd`).
  - `pinv(a)` — Moore–Penrose pseudo-inverse via the reduced SVD, reciprocating
    singular values above `rcond·σ_max` (NumPy's default `rcond = 1e-15`).
  - `matrix_power(a, p)` — integer power by binary exponentiation over the array
    matmul (#904); `p == 0` is the identity, `p < 0` inverts first.
- **`eig` deferred.** `eig` returns the eigenvectors of a general matrix — a
  **complex matrix** — which needs a complex array dtype Zap does not have (only a
  scalar `complex`). `eigvals` ships (eigenvalues fit a `list[complex]`), but `eig`
  itself is deferred and tracked until a complex array dtype exists.
- **`ord` encoding.** `norm`'s optional `ord` is a single `f64`: integer orders
  are written as `1` / `2`, the infinity orders as `math.inf` / `-math.inf`, and
  `ord` omitted lowers to a NaN sentinel the runtime reads as "default". String
  orders (`'fro'` / `'nuc'`) are a follow-up — the default already gives Frobenius.
- **`list[complex]` (a core prerequisite).** `eigvals` returns a `list[complex]`,
  which collections previously rejected. This slice adds a `complex` **value**
  element kind (`Elem::Complex`): physically a `ZapComplex` pointer word (so it
  pushes/reads/GC-traces through the `_ptr` path) that retains complex identity so
  read-back recovers `complex` (arithmetic, indexing, iteration) and Display
  renders it `(re±imj)`. Admitted in value positions (list element, dict value,
  channel element); `complex` as a hashed dict/set **key** stays a follow-up.
- **Determinism.** Eigenvector signs (`eigh`'s `v`) and the SVD-computed `lstsq`
  solution are gauge-ambiguous / fp-dependent, so the goldens/contracts pin only
  the well-defined facts (eigenvalues, singular values, shapes, rank, residual
  presence, exact integer/inf norms, the orthonormal-column pinv); full numeric
  reconstruction is host-verified against Apple Accelerate, not the goldens.
This finishes the `numpy.linalg` surface for this epic (bar the complex-matrix
`eig`). Relates to #928 / #512 (Phase 3 epic), #926/D-0183 + #927/D-0184 (the
earlier linalg slices), #912/D-0179 (the seam), #904/D-0181 (matmul, for
matrix_power).

## D-0186 — the dense complex array dtype `array[complex]` (#938)
**Status:** implemented
A dense `complex128` array dtype, `array[complex]` (`Dtype::Complex`). Unblocks
NumPy-shaped complex results in the numeric epic (#512) — `fft` (#929) and the
eigenvectors of a general matrix (`linalg.eig`, #938's sibling gap). Chosen over
the two stopgaps (a 1-D `list[complex]`, or interleaved real arrays) because the
N-D complex array is the only representation that composes (fft2/fftn, complex
`@`, element-wise spectra).
- **Layout.** Each element is 16 bytes: two contiguous `f64` lanes (real, imag),
  NumPy `complex128`. `elem_size` = 16, dtype code 11, suffix `complex`. Unlike
  every scalar dtype a complex element is not a single SIMD lane, so it never
  flows through the inline element-wise kernel or the generic get/set path.
- **Runtime-routed.** The lowering routes every complex-array operation to a
  dedicated `zap_array_*` runtime helper: `get_complex`/`set_complex` (a
  stride-aware 2-lane slot; `a[i]` materialises a heap `ZapComplex`),
  `cbinop`/`cbinop_cs` (element-wise `+`/`-`/`*`/`/`, op code 0/1/2/3, for
  array⊗array and array⊗complex-scalar — a real scalar is boxed to a complex with
  imag 0), `cneg` (unary neg), `conj`, `cabs` (→ f64 magnitudes), `sum_complex`.
  `Dtype::storage_ty` for complex is a never-used placeholder; the codegen SIMD
  kernel is untouched (it only ever sees scalar dtypes).
- **Promotion.** `complex` dominates every real dtype (`Dtype::promote` /
  `promote_scalar`): a real array / scalar against a complex one promotes to
  complex. A real operand is read as `(value, 0)`.
- **Construction.** `array[complex]([...])` from `complex` literals, or from real
  / integer literals promoted to complex (imag 0), matching
  `np.array([1, 2], dtype=complex)`.
- **First-cut scope.** Element-wise ops require **equal shapes** (dim-stretch
  broadcasting for complex arrays is a follow-up; the runtime refuses an unequal
  shape rather than miscompute). `complex` is admitted as a **value** element and
  an **array dtype**, not a dict/set key (a hashed complex key is a follow-up,
  continuing the #928 element-kind rule). Whole-array min/max/prod/mean and the
  `axis=` reductions are not defined for complex (sum is).
- **Observed via indexing.** Arrays are not printed whole anywhere in the surface;
  a complex array is observed through `a[i]` (a complex scalar, rendered
  `(re±imj)`), `.abs()`, `sum`, and shape — so no array-of-complex Display path is
  needed.
Relates to #938 / #512 (Phase 3 epic), #928/D-0185 (the `list[complex]` element
kind and the `eig`/fft complex dependency this lifts), #503/#890/D-0166 (the array
dtype matrix this extends).

## D-0187 — `import fft`: FFTs over arrays, vendored PocketFFT (#929)
**Status:** implemented

Amended by [FFT argument contract and NumPy parity](decisions/stdlib/2141-fft-parity.md).
`import fft` provides fast Fourier transforms over numeric arrays, matching
`numpy.fft`, the second Phase 3 track (#512) after the linalg slices. Builds on
the complex array dtype (#938/D-0186), which it returns.
- **Surface** (f64/complex128): `fft`/`ifft`, `rfft`/`irfft`,
  `hfft`/`ihfft`, and the `fft2`/`fftn` and real N-D families with their
  inverses. The transforms accept axis, length, and normalization options.
  `fftfreq`/`rfftfreq` return f64 sample frequencies. `fftshift` and
  `ifftshift` preserve the input dtype. See [SPEC §15](SPEC.md#15-numeric-arrays-d-0011).
- **Backend: vendored PocketFFT** (`third_party/pocketfft/pocketfft_hdronly.h`,
  BSD-3, the transform NumPy/SciPy use — arbitrary sizes, not power-of-two-
  limited). This is the **first C++ in the shipping runtime**. A thin extern-"C"
  wrapper (`crates/codegen/src/zapfft.cpp`) operates only on raw contiguous
  `double` buffers (a complex value is two lanes) — it touches no Zap runtime
  type — so `zaprt.c` (C) owns all `ZapArray` marshalling and the C++ unit owns
  only the math. PocketFFT throws on a malformed transform; a C++ exception must
  not cross into C, so every wrapper entry point is `try/catch` → an int status,
  and the C caller raises a catchable `ValueError`.
- **Build integration.** Gated by `BackendUse::fft` (a program reaching a
  `zap_fft_*` seam), exactly like the pcre2/zlib/BLAS seams: the runtime compiles
  with `-DZAP_HAVE_FFT` (so the PocketFFT-backed transforms are included, not the
  no-backend stubs), the C++ wrapper compiles to a standalone native object
  (`-x c++ -std=c++17 -fexceptions`, never merged into the program's LTO bitcode
  — the C↔C++ boundary stays an ordinary extern-"C" call), and that object links
  against the C++ stdlib already on the link line (`-lstdc++`). A program that
  does not import `fft` pulls in no C++ and the `zap_fft_*` entry points compile
  as catchable-error stubs. `fftfreq`/`rfftfreq` are pure C (no backend).
- **Determinism.** The transform is PocketFFT's, so results match NumPy within
  floating-point tolerance; the goldens pin exact 4-point impulse/constant cases
  (±1/±i twiddles) and the exact-rational sample frequencies.
Relates to #929 / #512 (Phase 3 epic), #938/D-0186 (the complex array dtype it
returns), #853 (the per-program optional-backend link gate it follows).

## D-0188 — `linalg.eig` + `eigvals` → `array[complex]` (#928-eig)
**Status:** implemented
Completes the deferred general-matrix eigenproblem from D-0185, now that the
complex array dtype exists (D-0186).
- **`eig(a) -> (w, v)`** (general matrix) via `dgeev` with right eigenvectors:
  `w` the eigenvalues (1-D `array[complex]`) and `v` the eigenvector matrix (2-D
  `array[complex]`, columns = eigenvectors), matching `numpy.linalg.eig`. `dgeev`
  returns the eigenvectors REAL-packed — a real eigenvalue's vector is its column,
  a complex conjugate pair (`wi[j] > 0`, `wi[j+1] < 0`) has vectors
  `vr[:,j] ± i·vr[:,j+1]` — which the runtime unpacks into the complex matrix.
  Two entry points (`eig_w` reusing `eigvals`, `eig_v`) assembled into a tuple by
  the lowering, like `qr`/`svd`.
- **`eigvals` migrated `list[complex]` → `array[complex]`.** D-0185 returned the
  eigenvalues as a `list[complex]` only because no complex array dtype existed yet
  (an explicit stopgap). With `array[complex]` (D-0186) it now returns a 1-D
  `array[complex]`, consistent with `eig`'s `w` and `numpy.linalg.eigvals` (an
  ndarray). Pre-1.0 signature change; the `list[complex]` element kind (`Elem::
  Complex`, #928) stays — it is still exercised by `list[complex]` literals.
- **Determinism.** Eigenvector signs/scaling are gauge-ambiguous and
  provider-dependent (`eig`'s `v`), so the tests pin the invariant cases — a
  diagonal matrix's exact eigenvalues and standard-basis eigenvectors, and
  `eigvals` of a rotation matrix (the exact ±i conjugate pair); the full
  `a @ v == w · v` reconstruction is host-verified against Apple Accelerate.
Relates to #928 / #512 (Phase 3 epic), D-0185 (the eig/eigvals slice this
completes), D-0186 (the complex array dtype `eig`/`eigvals` return).

## D-0189 — `random`: NumPy-compatible bit-exact PCG64 `Generator` (#930/#931)
**Status:** implemented
Extends the `random` module (D-0056, a module-level xoshiro256** generator with
the Python `random` surface) with NumPy's array `Generator`, **bit-for-bit
compatible with NumPy's stream**: the same seed reproduces
`numpy.random.default_rng(seed).<method>(...)` value-for-value. Verified against
NumPy 2.5.4; NumPy guarantees cross-version stream stability for the `Generator`,
so this is a durable contract.
- **Engine.** `default_rng(seed)` → a `Generator` handle. The bit generator is
  **PCG64** (XSL-RR 128→64) with NumPy's exact multiplier, step order (step then
  output) and `pcg64_srandom` seeding; the 128-bit `initstate`/`initseq` come from
  NumPy's **SeedSequence** entropy expansion (`hashmix`/`mix` with NumPy's
  constants, `generate_state(4, uint64)`). The 32-bit draw buffer that NumPy keeps
  in the PCG64 state (consumed by narrow integer draws, bypassed by 64-bit draws)
  is part of the handle, so interleaved calls match.
- **Surface.** Use `random.random(g)`, `random.normal(g, …)`, and the
  other free functions on the opaque PCG64 Generator.
  [The #1814 update](decisions/stdlib/1814-random-parity.md) gives it its own
  nominal type and binds options by overload. The four shared names select
  the NumPy signature when the first positional argument is a Generator.
- **Scalar vs array.** A draw is a scalar unless a `size=` keyword is given, which
  turns it into an array — an int (1-D) or a shape tuple (N-D, row-major
  sequential draws then reshape). `size` is a keyword (not positional) so it never
  collides with a distribution's positional parameters.
- **Distributions / sampling (each follows NumPy's exact algorithm).**
  `random`/`uniform`/`integers` (Lemire-bounded, `endpoint=`); `normal`/
  `standard_normal` and `exponential`/`standard_exponential` (256-region
  **ziggurat**, tables vendored verbatim from NumPy in
  `crates/codegen/src/ziggurat_constants.h`, BSD-3); `gamma`/`standard_gamma` (Marsaglia–Tsang /
  small-shape), `beta` (Johnk / gamma-ratio); `poisson` (Knuth multiplication for
  λ<10, PTRS transformed-rejection with NumPy's own `loggam` for λ≥10);
  `binomial` (inversion for n·p≤30, BTPE above); `choice` over an int population
  (uniform / cumulative-`p=` / no-replacement Floyd-with-hash-set + tail-shuffle),
  `shuffle` (in-place Fisher–Yates, `random_interval` masked rejection),
  `permutation` (shuffled `arange` for an int, a shuffled copy for an array).
- **Validation & verification.** The whole engine + every distribution/sampling
  path was cross-checked **bit-for-bit against NumPy 2.5.4** host-side before
  landing (the shipped `zaprandom.inc.c` through its real entry points). Misuse
  (e.g. a no-replacement sample larger than the population) aborts with a message;
  catchable `ValueError`s are a follow-up. 128-bit arithmetic uses `__int128`
  (always available in the clang-compiled runtime).
- **Scope / follow-ups.** `choice` samples an **int population** (returns
  indices); gathering from an arbitrary array `a` (NumPy `choice(array, …)`) is a
  follow-up over fancy indexing. `f32` sampling (the `_float` ziggurat tables are
  vendored but unused) and `g.method()` method sugar are follow-ups.
Relates to #930 / #931 / #512 (Phase 3 epic), D-0056 (the pre-existing xoshiro
`random`), D-0164 (N-D arrays the `size=` results use).

## D-0190 — numeric-array `sort` / `argsort`: own floor + stable/unstable kind (#932)
**Status:** implemented
NumPy-compatible sort over unboxed numeric arrays (NOT `list.sort`, the boxed
general path, which is unchanged). The **own floor** (always linked, the
`native` tier); the SIMD accelerator (#933) is a separate ceiling.
- **Surface (NumPy semantics).** `a.sort(axis=-1, kind=)` sorts **in place**
  (returns nothing); `sort(a, axis=-1|None, kind=)` returns a **sorted copy**;
  `a.argsort(...)` / `argsort(a, ...)` return a new **`array[i64]`** of indices.
  `a.sort()` is a method; `sort(a)`/`argsort(a)` are builtins (like
  `where`/`concatenate`), distinct from the `sorted()` list builtin. `axis=`
  defaults to the last axis and sorts each 1-D lane; `axis=None` sorts the
  flattened array into a 1-D result (not allowed for the in-place `a.sort()`,
  matching NumPy).
- **`kind` — the stable/unstable contract (recorded per the issue).** The
  default is **unstable** (own introsort: median-of-3 quicksort with a heapsort
  depth guard and an insertion-sort base case; `kind="quicksort"`/`"heapsort"`).
  `kind="stable"` / `kind="mergesort"` selects the **stable** floor: an **LSD
  radix** for integer dtypes (order-preserving uint64 key, sign bit flipped) and
  a **bottom-up mergesort** for floats. Sorted **values** match NumPy for every
  kind (a sorted array is a sorted array); **argsort tie-order** matches NumPy
  only for the **stable** kind (ties keep input order) — an unstable argsort's
  order among equal keys is unspecified and need not match NumPy. (Radix for the
  int-stable value path is implemented now per the issue; a SIMD-accelerated
  unstable path is #933.)
- **NaN / signed zero.** NaNs sort to the **end** and compare equal to each
  other; `-0.0 == +0.0` (both NumPy's order). The comparator is a total order
  with NaN greatest; ties resolve by stability.
- **Implementation.** A unified core computes a permutation of each 1-D lane
  (introsort / radix / mergesort over an index array); value sort applies the
  permutation (gather), argsort emits it. Lanes are gathered **stride-aware**, so
  a slice view sorts correctly and the in-place form aliases its parent. Dtype-
  generic over the full numeric matrix (f64/f32, signed/unsigned int widths,
  bool); **complex is rejected** (no total order). The kernels were verified
  bit-for-bit against NumPy host-side (`zaprt.c` `zap_array_sort_*`).
Relates to #932 / #512 (Phase 3 epic), D-0164 (N-D arrays / axis), D-0167
(the array dtype matrix). The SIMD sort accelerator (#933, behind the Discussion
#920 dispatch facility) and searching/selection — `searchsorted` / `unique` /
`partition` / `argmin` / `argmax` (#934) — build on this floor.

## D-0191 — numeric-array searching / selection: searchsorted / unique / partition / argmin / argmax (#934)
**Status:** implemented
NumPy's searching + selection over numeric arrays, own kernels (no provider),
built on the sort floor (D-0190). Methods (`a.argmin()`, `a.searchsorted(v)`,
`a.partition(kth)` in place, …) and builtins (`argmin(a)`, `unique(a)`, …),
distinct from `list`/`sorted`. Complex has no ordering → rejected.
- **`searchsorted(a, v, side=)`** — binary search into a sorted `a`; `v` a scalar
  (→ a scalar index) or an array (→ an `array[i64]` shaped like `v`); `side`
  `"left"` (default: first `i` with `a[i] >= v`) or `"right"` (`a[i] > v`).
- **`unique(a, return_index=, return_inverse=, return_counts=)`** — sorted unique
  values (NaNs collapse to one, matching NumPy ≥1.21). With any `return_*`, a
  tuple `(values[, index][, inverse][, counts])` in NumPy's order: `index` the
  first-occurrence original index of each value (from a **stable** sort),
  `inverse` the unique-index per original element (reconstructs `a`), `counts`
  the per-value multiplicity. Flattens the input (an `axis=` form is a follow-up).
- **`argmin`/`argmax(a, axis=)`** — the first-occurrence index of the min/max.
  No `axis` (or a rank-1 array) → a flattened scalar index (NumPy `axis=None`);
  an `axis` on a rank-(≥2) array → a rank-(n-1) `array[i64]`. **NaN propagates**:
  the index of the first NaN wins (both), matching NumPy. Empty → ValueError.
- **`partition`/`argpartition(a, kth, axis=)`** — **quickselect** (median-of-3,
  insertion base case) placing each `kth` in its final sorted slot (smaller
  before, larger after). `kth` is an int or an `array[i64]` sequence (negative
  indexes from the end; out of range → ValueError); `axis=` defaults to the last.
  `a.partition()` sorts in place; `partition(a, …)` returns a copy; `argpartition`
  returns an `array[i64]`. Only `a[kth]` (the kth order statistic) is pinned — the
  order of the non-kth elements is implementation-defined (quickselect), as in
  NumPy; tests assert the partition invariant, not an exact arrangement.
- **Implementation.** Reuses the D-0190 comparator (NaN to the end, `-0.0 ==
  +0.0`), stable permutation (unique) and the stride-aware lane walk (argmin/max
  axis, partition). Dtype-generic over the numeric matrix. Verified bit-for-bit
  against NumPy host-side (`zaprt.c` `zap_array_searchsorted` / `_unique_*` /
  `_argminmax*` / `_partitioned` / `_argpartition`).
Relates to #934 / #512 (Phase 3 epic, now complete bar the held SIMD ceiling
#933), D-0190 (the sort floor these build on). The SIMD sort accelerator (#933)
remains held pending the #920 dispatch-facility decision and SIMD CI hardware.

## D-0195 — numeric-array sort accelerator: vendored x86-simd-sort / Highway vqsort (#933)
**Status:** implemented
The SIMD ceiling for the array sort floor (D-0190), riding the ISA-acceleration
facility (epic #139: `cpu_features` #943/D-0192, multiversioning #944/D-0193, the
memchr pilot #945/D-0194). Previously held pending that facility; now built.
- **Kernels (vendored, the libraries NumPy uses).** x86-64: Intel **x86-simd-sort**
  (header-only `x86simdsortStatic::qsort`/`argsort`), compiled once per tier —
  AVX2 and AVX-512. aarch64: Google **Highway vqsort**, the static header-only
  `VQSortStatic`/`VQArgSortStatic` (`VQSORT_ONLY_STATIC`, no Highway dynamic
  dispatch), compiled for the NEON baseline (SVE is a follow-up). Both under
  `third_party/` (BSD-3 / Apache-2.0), headers only (+ Highway's one `abort.cc`).
- **Dispatch.** Hand-written pointer-resolve in C (`zapsortaccel.inc.c`), like the
  memchr pilot — NOT the #944 codegen cloner (these are C-runtime kernels). The
  resolver reads the shared `cpu_features` detector and picks the widest tier;
  `ZAP_ACCEL=native` forces the own floor (reusing `zap_accel_tier`). The per-ISA
  C++ objects are compiled + linked, and `-DZAP_HAVE_SIMDSORT` set, only for a
  program that reaches the sort path (BackendUse::simdsort, per-program like the
  BLAS/FFT seams); otherwise the seam falls through to the own introsort.
- **Scope.** Only the **unstable** value sort / argsort, over contiguous arrays
  (no view strides), the last axis or a flattened sort, the 6 common dtypes
  (f64/f32/i64/i32/u64/u32), at/above a length threshold (256). The stable kind,
  8/16-bit + bool + complex, strided views, non-last axes, and small arrays stay
  on the own floor. x86-simd-sort sorts NaNs last (`nans_last`); Highway counts +
  restores canonical NaN to the tail — both match the own floor / NumPy, so a
  sort is a permutation with **no fp-determinism concern** (#946): the sorted
  VALUES are identical to the floor, and the existing + large-array sort goldens
  validate whichever kernel the CI host runs (AVX2 on x86, NEON on arm; AVX-512 /
  SVE are compiled but validated on hardware, with the floor as the fallback).
- **Shipping the standalone compiler.** The vendored headers (≈119 files) are
  embedded into `zapc` by `build.rs` (a generated `VENDORED_SORT_FILES` table)
  and written beside the runtime at `zap build` time, so no source tree is needed
  on a user's machine — the same mechanism as the single PocketFFT header (#929),
  generalized to a header tree.
Relates to #933 / #139 (the facility it rides) / #512, D-0190 (the floor),
D-0192/D-0193/D-0194 (cpu_features / multiversioning / memchr pilot). Follow-ups:
the aarch64 SVE tier, 8/16-bit + stable-radix SIMD, and a perf-box benchmark to
tune the size threshold.

## D-0192 — `cpu_features` runtime detection (ISA-acceleration epic #139 / #943)
**Status:** implemented
The shared CPU-capability detection layer the whole ISA-acceleration facility
(Discussion #920) is built on: one process-lifetime-constant struct, computed
once and read-only thereafter, that every future multiversioning resolver (#944)
and every `arch.*` intrinsic reads to pick a kernel variant. First concrete
slice of #139; #944 (multiversioning codegen/dispatch) and #945 (SIMD memchr)
build on it. Design snapshot: #920 comment 4.
- **Shape.** A `zap_cpu_t { uint64_t feat[2]; uint16_t sve_vl_bytes; uint8_t
  avx10_level; uint8_t source; }` in the C runtime, published once with
  acquire/release and warmed by a constructor. `zap_cpu()` (cached pointer),
  `zap_cpu_has(idx)` (hides the word-split across `feat[2]`), `zap_cpu_has_name()`
  (stable-name query). A 128-bit set from day one removes the "is 64 enough?"
  question; levels (SVE width, AVX10) are integers, not bits, modelling the
  hardware honestly and keeping the bitset lean.
- **Single source of truth for bit positions.** The feature indices live in ONE
  shared header, `crates/codegen/src/zap_cpu_features.h`, consumed by both the C
  detector (`zapcpu.inc.c`) and codegen's Rust mirror (`cpu_features.rs`); a unit
  test parses the header and asserts the two agree, bit for bit. Drift between
  "codegen thinks AVX2 is bit 2" and "the runtime sets it as bit 3" is a silent
  mis-dispatch no single build catches — same cross-boundary footgun class as
  `inst_dest` / the `zapc_ir` re-exports. Per-arch namespacing (a binary runs on
  one arch) lets x86 and aarch64 reuse the same bit positions.
- **Curated taxonomy**, not raw silicon — a feature earns a bit only when a
  clone will dispatch on it, so bit growth tracks kernels written, not flags
  shipped. x86: `SSE2` (baseline) · `SSE42` · `AVX2_FMA` (bundled; they
  co-arrived on Haswell) · `AVX512F`. aarch64: `NEON` (baseline) · `AES` · `SHA2`
  · `CRC32` · `DOTPROD` · `I8MM` · `SVE` · `SVE2` · `SME`. The scalable SVE clone
  is a first-class member of the aarch64 clone set (`sve_vl_bytes` carries its
  runtime width), so an SVE/SME retrofit is not foreclosed (#920 comment 3).
- **Detection backends** (one C file, `#if` arms + a baseline fallback): x86
  `CPUID` leaf 1/7 **plus `XGETBV`/XCR0** — a vector tier is reported ABSENT
  unless the OS actually saves the wide state, not merely because the CPUID bit
  is set (the mandatory XCR0 gate; SSE2/SSE4.2 run on the always-saved XMM regs
  and need no gate); aarch64 Linux `getauxval(AT_HWCAP/AT_HWCAP2)` + SVE VL via
  `prctl(PR_SVE_GET_VL)`; aarch64 macOS `sysctlbyname("hw.optional.arm.*")`;
  aarch64 Windows `IsProcessorFeaturePresent`; else `GENERIC`. Baseline is
  mandatory (SSE2 / NEON), so even total detection failure yields a correct
  conservative answer, never a crash.
- **Malloc-free & reentrant.** No malloc, no constructor-dependent locks, no I/O
  on the compute path, so an ifunc resolver (#944) may call `zap_cpu()` during
  relocation, before libc init. A benign recompute race is harmless (the answer
  is identical).
- **Environment overrides are DOWNGRADE-ONLY.** `ZAP_CPU=generic` forces the
  baseline (the one knob that lets the CI / qemu matrix exercise the fallback
  clone on capable silicon); `ZAP_NO_AVX512=1` is the Intel down-clock escape
  hatch; `ZAP_DISABLE_CPU_FEATURES="avx2 sse42 …"` drops named features (NumPy's
  `NPY_DISABLE_CPU_FEATURES` precedent). They may only ever CLEAR bits, never set
  one — adding a feature the silicon lacks would reintroduce a SIGILL — and the
  override logic is structurally AND-NOT-only, with the baseline re-asserted so
  the floor is never emptied.
- **Programmer exposure: stable NAMES only.** A read-only `sys.cpu_has("avx2")` /
  `sys.cpu_source()` / `sys.cpu_sve_vl()` introspection surface, keyed by stable
  documented names (stability on the names, not the churning internal bit
  indices); an unknown or arch-foreign name is false, never an error. This is for
  diagnostics/observability — dispatch itself stays hidden and remains internal
  to #944. The flat `sys.cpu_*` spelling fits the existing module seam; a nested
  `sys.cpu.*` / `arch.cpu.has` facade is a later ergonomic wrapper.
- **Testing.** The detection core is split into pure, host-independent helpers
  (x86 bit-assembly + XCR0 gating, aarch64 HWCAP mapping, the name tables, the
  env downgrade), exercised with synthetic inputs by a standalone C harness
  (`zapcpu_test.c`, driven by a cargo test) so x86 and aarch64 paths are both
  covered on any one host — no single CI box can fake the other arch's silicon.
  The header/Rust agreement and per-arch dense-numbering invariants are Rust unit
  tests. On-silicon per-clone selection under `qemu -cpu` rides the 4-box CI
  matrix (an acceptance criterion carried forward into #944/#945).
Relates to epic #139, Discussion #920 (comment 4), and the deferred `arch.*`
curated-intrinsics surface specced in #139. Consumed by #944 and #945.

## D-0193 — function multiversioning: `@multiversion` clones + pointer-once-init dispatch (ISA-acceleration epic #139 / #944)
**Status:** implemented
The dispatch mechanism the ISA-acceleration facility is built on (Discussion
#920 §6–§7): `@multiversion(...)` on a free function compiles one clone per
CPU-feature tier and a runtime resolver that picks the best clone the host
supports, reading the `cpu_features` detector (#943, D-0192). Builds on #943;
the first client is SIMD memchr (#945). Design: #920 §6, §7, comment 3.
- **Surface.** `@multiversion("avx2", "sse4.2", "default")` — positional tier
  NAMES, stable `cpu_features` names (#943): x86 `sse2`/`sse4.2`/`avx2`/`avx512f`,
  aarch64 `neon`/`aes`/`sha2`/`crc32`/`dotprod`/`i8mm`/`sve`/`sve2`/`sme`, aliases
  accepted. **Experimental** (STABILITY §3.1). The standalone `@target_feature`
  building block and its unsafe-to-call-directly rule are a documented follow-on
  (each clone is internally a target-feature function, but only the dispatcher is
  public, so a clone is never called unguarded).
- **A `default` tier is MANDATORY** (**ZAP5133** on its absence) — there is never
  a "no implementation for this CPU" hole. A program targets one arch, so the
  other arch's tiers are simply never selected (their names are not that arch's);
  codegen ignores them and leaves their clone at baseline.
- **Clones are the body stamped N times**, differing only by LLVM
  `target-features` (`+avx2,+fma`, `+sve`, …). They are `noinline` so the
  dispatched call survives to runtime (rule #3: a multiversioned fn is an
  inlining barrier), and they are the ONE exception to the I#841 target-feature
  strip (the `$mv$` symbol marker) so their features survive LTO — stripping
  them would silently demote every clone to baseline. Only clone bodies carry a
  feature; the resolver + dispatcher stay baseline (rule #4: no feature leak →
  no SIGILL in the dispatcher).
- **Dispatch default = pointer-with-once-init** (#920 §7): a per-group global
  caches the resolved clone pointer (null until first call); the dispatcher loads
  it, and on the first call an inline resolver `select`s the highest-priority
  supported clone (via `zap_cpu_has`), caches it, then indirect-calls it — one
  load + one indirect call steady-state, and the call is coarse (dispatch once at
  the top of a kernel, not a hot leaf). **GNU `ifunc`** (the zero-steady-state
  x86-Linux optimization) is a documented follow-on: inkwell 0.5 cannot express
  an `ifunc` global (it would need raw `llvm-sys` FFI), and the design classes it
  as an optimization over the portable pointer path, weak on macOS/Windows (#224).
- **Scalable (SVE) clone stays first-class** (#920 comment 3): a tier is a
  feature axis (`scalar | NEON | SVE`), not width-indexed; the taxonomy carries
  `sve`/`sve2`/`sme` and the runtime SVE width (`sve_vl_bytes`, #943), so an
  SVE/SME lowering is not foreclosed.
- **Pipeline placement.** Lowering emits the clone `Func`s + an `MvGroup` per
  multiversioned function (arch-agnostic); codegen builds the resolver +
  dispatcher from the group, reading the taxonomy mirror `cpu_features.rs`
  (locked to the #943 C header). Callers invoke the public name unchanged — the
  dispatcher IS that symbol — so no call site changes.
- **Validation under LTO/`-O2`, not just debug** (#920 §7, the #845 lesson): the
  clones' surviving `target-features`, the exception-unwind through the baseline
  dispatcher (it carries a `uwtable`), and the resolver running correctly are all
  exercised by the `full`/`arm64` CI + the `qemu -cpu` matrix, where a feature is
  faked absent to prove the baseline path and no SIGILL. Correct variant
  selection is CI/qemu-gated; a dispatch bug is invisible on the dev machine.
Relates to epic #139, Discussion #920 (§6, §7, comment 3), D-0192 (`cpu_features`,
the detector it reads). Consumed by #945 (SIMD memchr).

## D-0194 — SIMD memchr/memmem: the first multiversioned kernel (ISA-acceleration epic #139 / #945)
**Status:** implemented
A SIMD byte/substring search in the C runtime — the FIRST multiversioned kernel,
proving the clone + resolver + `cpu_features` dispatch pattern end to end on a
real, high-traffic operation before the facility grows. Builds on #943 (D-0192).
Design: #920 §4, comments 2 & 5.
- **Dispatch is hand-written C**, not the #944 `@multiversion` codegen cloner:
  that multiversions *Zap* functions, whereas `memchr` is a C-runtime hot path.
  Both ride the same `cpu_features` detector (#943) — the facility has two faces
  (Zap-level and C-runtime), one detection layer. The pattern is
  pointer-with-once-init (#920 §6a): a resolver reads `zap_cpu_has`, picks the
  widest supported clone, and caches the function pointer (a benign first-call
  race recomputes the identical pointer; malloc-free, lock-free).
- **Clones** (`zapmemchr.inc.c`): `scalar` (the GENERIC floor) · `SSE2` (the
  guaranteed x86-64 floor, so the x86 fallback is never scalar) · `AVX2` (the
  runtime-detected x86 upgrade — the one real dispatch decision) · `NEON` (the
  guaranteed aarch64 floor). The AVX2 clone carries `__attribute__((target("avx2")))`
  so this baseline-compiled TU may contain AVX2 codegen.
- **Horizontal reduce follows #920 §4**: x86 exports a compare bitmask and finds
  the first match with count-trailing-zeros; NEON has no movemask, so it detects
  "any match in this 16-byte block" with a horizontal max, then locates the lane.
  Same algorithm, different horizontal primitive — never designed to the x86
  `movemask` spelling (which is how portable SIMD layers end up slow on ARM).
- **memmem rides memchr**: scan for the needle's first byte with the dispatched
  SIMD memchr (clamped to `[pos, hn-nn]`), verify the rest with memcmp — the
  memchr-crate / glibc strategy. Only memchr is multiversioned; memmem is one
  scalar driver over it.
- **Client.** `zap_str_find_bytes` (hence `str.find` / `in` / `index`, and the
  substring paths) routes through `zap_memmem_off`, replacing the former
  O(n*m) memcmp-at-every-offset scan. Same observable result (first offset or -1;
  empty needle → 0); no user-facing surface change (no grammar/STABILITY entry).
- **LTO safety.** The SIMD clones' `_mvsimd_` name marks them for the I#841
  `strip_target_attrs_bitcode` EXEMPTION (alongside #944's `$mv$` clones), so the
  AVX2 clone keeps its `+avx2` through LTO — otherwise the backend could not
  legalize the AVX2 instructions the bitcode already carries (the green-debug /
  broken-LTO failure mode, #845). The clones are reached only via the function
  pointer, so they are never inlined into a baseline caller regardless.
- **Testing.** A standalone C harness (`zapmemchr_test.c`, run by a cargo test)
  checks every available clone against a scalar reference across all lengths that
  cross the vector width (0, 1, w-1, w, w+1, multi-block + tail), the needle at
  start/middle/end/absent, byte value 0, and first-match-wins; and `zap_memmem_off`
  against a brute-force search over many needle lengths, overlapping matches,
  needle-longer-than-haystack, and the empty needle. On-silicon clone selection
  under `qemu -cpu` and the `-O2`/LTO build ride the CI matrix (the sole gate for
  the arch SIMD paths — a dispatch bug is invisible on one dev machine). An
  end-to-end string-workload measurement (per the dict isolation-vs-end-to-end
  lesson) before claiming the perf win is a follow-up.
Relates to epic #139, Discussion #920 (§4, comments 2 & 5), D-0192
(`cpu_features`), D-0193 (the `@multiversion` facility; this is its C-runtime
sibling). A later SVE first-faulting-load clone is future work.

## D-0196 — floating-point determinism model: contraction/reassociation policy, `--fp` flag, `math.fma` (#946)
**Status:** implemented
Zap's whole-language floating-point determinism model: when the compiler may
change the rounding STRUCTURE of FP code for speed, the `zapc` flag that controls
it, and the explicit `fma()` operation. Orthogonal to the ISA-dispatch facility
(#139) — this governs all scalar/array float arithmetic, with the array kernels
(#896/#911/#913) as clients. Design snapshot: Discussion #920 comments 5 & 6.
- **Compile-time `--fp=<level>` policy, three levels — no source opt-in to speed:**

  | level | contraction (FMA) | float reassociation | reproducibility |
  |---|---|---|---|
  | `strict` | off | off | bit-exact vs IEEE-754, incl. no FMA |
  | **`default`** | on | off | fixed-grouping reductions, cross-platform |
  | `fast` | on | on (warned) | none — width-dependent |

  Codegen stamps the matching LLVM fast-math flags (`contract`, and `reassoc`
  under `fast`) on every scalar and vector float arithmetic instruction
  (`FpPolicy::fast_math_flags`, locked by a unit test). Speed is the default;
  turning it off (`strict`) is the only knob, and `fast` warns in the compiler
  log. It is a `zapc` flag, NOT a runtime env var — contraction is an AOT codegen
  choice that cannot be un-baked at run time, and it is orthogonal to `ZAP_ACCEL`.
- **Integer and float `min`/`max` reassociation: unconditionally on**, no flag.
  Confirmed from codegen: fixed-width ints lower to plain LLVM `add`/`mul` with no
  `nsw`/`nuw` (two's-complement wrap → exactly associative); Python-level `int` is
  arbitrary-precision bigint (never overflows → associative); narrow int-array
  `sum` widens to i64 (NumPy upcast). So only FP contraction/reassociation is
  policy-gated.
- **No `@fast_math` annotation.** An opt-in-to-speed attribute contradicts
  speed-by-default; the useful inverse, a `@strict_fp` bit-exact region, is
  deferred (not in v1).
- **`math.fma(x, y, z)`** — the explicit fused multiply-add: one rounding of
  `x*y + z`, requested by name, bit-identical on every target (C99 libm `fma`,
  which is correctly rounded and uses the hardware FMA where present). Independent
  of the implicit-`x*y+z` contraction default — for deliberate FMA (determinants,
  Kahan compensation). A runtime wrapper (`zap_math_fma`) on the existing `math`
  seam, so it is Experimental alongside the rest of the Tier-? stdlib surface.
- **Deferred to the array-kernel clients (#896/#911), not this PR:** the pinned
  width-independent *pairwise/tree* grouping for float `sum`/`dot`/`mean` under
  `default`. This D-#### fixes the POLICY (the determinism promise is defined
  against the specified grouping, width-independent, NumPy `np.sum` model); the
  grouping's implementation lives in the reduction kernels and is verified on the
  CI matrix there.
- **Scope of v1 here:** the `--fp` flag + fast-math stamping, `math.fma`, the
  integer-reassoc confirmation, and this record. The spelling is `--fp` on
  `zap`/`zapc` `run`/`build`; `ir` ignores it (it never codegens).
Threaded driver → codegen as `FpPolicy` (in `zapc_ir_core`, re-exported from
`zapc_ir`). Relates to Discussion #920 (5 & 6); clients #896/#911/#913. NOT a
sub-issue of #139 (float semantics, not dispatch).

## D-0197 — `http.req_headers`: enumerate the raw request header block (#960)
**Status:** implemented
The stdlib `http` server surface exposed request headers only by name
(`http.req_header(req, name)`), so an arbitrary / custom header (e.g.
`X-Custom-Thing`) could never be *discovered* — only fetched when its name was
already known. This blocked full request-header access in the fastzap web
framework (zaplang-io/fastzap#25, which otherwise snapshots only a fixed standard
subset). Per the language-first rule the capability belongs in the stdlib, not in
a fastzap workaround. New accessor:

```
http.req_headers(req) -> list[(str, str)]
```

- **Shape — a `list[(str, str)]` of `(name, value)` pairs**, not a `dict`. A dict
  cannot represent a repeated header name without folding, and its iteration order
  is unspecified; a list of pairs preserves both duplicates and order. It is the
  exact shape and lowering of `dict[str, str].items()`, so it iterates naturally
  with `for name, value in http.req_headers(req):`.
- **Ordering — received (wire) order**, preserved. The parser walks the raw header
  block (the bytes between the request line and the terminating blank line) top to
  bottom, so the Nth pair is the Nth header line as received.
- **Duplicates — preserved as separate pairs**, never combined. Two
  `X-Custom-Thing:` lines yield two pairs. (Folding duplicates into a single
  comma-joined value per RFC 9110 §5.3 is a lossy, caller-specific policy; the raw
  enumeration keeps the information and lets the caller decide.)
- **Case — names returned verbatim** (original wire case). Case-insensitive
  *discovery* stays with the existing `http.req_header(req, name)`, which is
  unchanged (and, for a duplicated name, still returns the FIRST occurrence). A
  field line is one with a non-empty name before its first `:`; a blank or
  colon-less line is skipped; the value is the bytes after the first `:` with
  leading spaces/tabs trimmed — the same trimming the by-name lookup applies.
- **No new `Ty` / no grammar change.** Pure module call, like the rest of the
  `http`/`net` surface (D-0056). Backed by three infallible runtime accessors on
  the parsed handle (`zap_http_req_header_count` + positional
  `zap_http_req_header_name` / `zap_http_req_header_val`); the `list[(str, str)]`
  is assembled in IR lowering (`FnLower::lower_http_req_headers`, mirroring
  `lower_dict_items`) so the `(str, str)` tuple's GC/field layout is the
  compiler's own, not hand-built in C. Empty header block ⇒ empty list.
- **Scope.** The server-side read/enumerate side only. Setting *response* headers
  (#279), client *request* headers (#280) and the request-line version (#486) are
  separate, already-shipped, and untouched. `http` stays **Experimental**
  (STABILITY.md §4.4), so this is an additive surface change under the pre-1.0
  regime. Unblocks zaplang-io/fastzap#25.

## D-0198 — `@request_source`: framework-declared request-derived parameter injection (#959)
**Status:** Locked — extends [[D-0092]] (reflection-driven handler adapters) with
the per-parameter source injection D-0092 explicitly deferred. Builds on [[D-0089]]
(signature reflection) and [[D-0087]] (`@app.get` registering decorators). Unblocks
zaplang-io/fastzap#24 (the open half of D-FZ-0008).

D-0092 bound `Depends(...)` injection plus positional pass-through of the
handler's framework value (the Request), and deferred path/query/body extraction
to the framework, warning that binding them in the compiler "would require a
compiler-known Request extraction protocol, coupling the language to one
framework's API." This decision adds that capability **without** the coupling: the
compiler learns a generic *source-resolver* protocol; the framework supplies the
resolvers and names the sources.

### Decision — `@request_source` resolvers + a marker-default on the parameter
A framework marks its extraction resolvers with a new core annotation,
`@request_source`, on a top-level function whose shape is
`fn(Request, str, …) -> T` — the framework value, the source **key**, then any
extra marker arguments. A handler declares a request-sourced parameter the
FastAPI-canonical way: a **default that calls such a resolver**.

```zap
@request_source
def Path[T](Request req, str name) -> T: ...
@request_source
def Query[T](Request req, str name, T fallback) -> T: ...

@app.get("/items/{id}")
def get_item(Request req, int id = Path(), str q = Query("")) -> Response:
    return Response.json({"id": id, "q": q})
```

At the `@app.get` decoration site the adapter desugar (`crates/driver/
decorator_desugar.rs`, the same pre-sema pass that handles `Depends`) rewrites each
sourced parameter into an injected local and **drops it from the seam**:

```zap
def get_item$adapter(Request req) -> Response:       # still the fn(Request)->Response seam
    int id$src = Path(req, "id")                      # Resolver(request, "name", marker-args…)
    str q$src  = Query(req, "q", "")
    return get_item(req, id$src, q$src)
```

### Why this surface (the design decision, user-chosen)
Three mechanisms were weighed — a default-marker `Path()`/`Query()`, a param
decorator `@source(resolver)`, and an annotation-type `Path[int]`. The
default-marker form was chosen because it is **byte-for-byte FastAPI's canonical
style** (`id: int = Path(...)`), reuses the existing `Depends`-style param-default
classifier (smallest, most consistent change), and needs **no new grammar** (a
function decorator + an ordinary parameter default both already parse). The
annotation-type form (`Path[int]`) was rejected as the heaviest and the closest to
the coupling D-0092 warned against (the core would need marker generic types + a
type→resolver registry).

### Framework-agnostic by construction
The core recognizes only the **`@request_source` annotation**, never the resolver
names (`Path`/`Query`/`Body`/…). The source vocabulary, the extraction logic, and
the coercion all live in the framework's resolvers. The compiler contributes only
the wiring: find the resolver call in the default, forward `(request, "<param>",
<marker args…>)`, and bind the result at the parameter's declared type (so a
generic resolver is instantiated and a non-`str` source is typed/coerced by normal
inference — a generic return type is inferred from the binding type).

### Mechanism
- `@request_source` is a **compiler-recognized built-in** annotation
  (`BUILTIN_DECORATORS`): target a function, no arguments (else `ZAP5048`/`ZAP5047`).
  Pure metadata — `DECORATED_NO_CODE`, so the resolver body lowers unchanged.
- The desugar snapshots the set of `@request_source` functions, then classifies a
  handler parameter whose default **calls** one as `Source`. A handler with any
  `Source` (or `Depends`) parameter is registered via the synthesized adapter.
- The resolver is called with the handler's first **pass-through** parameter (the
  Request), the parameter name as the key, and the marker's own positional args.
  The `Source` parameter is **not** an adapter/seam parameter.

### Scope boundary (v1)
- A `Source` parameter needs a pass-through Request to resolve against; a handler
  that declares none is a clear `ZAP5048` (implicit-Request synthesis is a
  follow-up).
- Request-source injection is a **handler-adapter** facility: a `@request_source`
  parameter inside a `Depends` **provider** has no per-request scope to resolve in
  and is rejected (`ZAP5048`), as is a keyword marker argument (the forwarded call
  is positional). A default that calls a non-`@request_source` function is an
  ordinary default (unchanged pass-through), not an error.

### No grammar change
`GRAMMAR.ebnf` is untouched: the surface is an existing function decorator plus an
ordinary parameter default (D-0038). Coverage: six `decorator_desugar` host tests
(injection + seam-drop + forwarded args, `Depends` composition, missing-Request,
source-in-provider, keyword-marker, and the non-source regression), three `sema`
tests (`@request_source` accepted / args-rejected / wrong-target), and the
`request_source_inject` golden (CI full-LLVM + arm64) proving `str`/`int64`
sources, a forwarded `Query` fallback, and `Depends` composition inject and run
end to end.

## D-0199 — `arch.x86_64` / `arch.aarch64` curated intrinsics module + `hash.crc32c` (ISA-acceleration epic #139 / #962)
**Status:** implemented
The programmer-facing Tier-2 escape hatch of #139 (design/0032 §1–§2, ratified
D-0079): a curated, architecture-specific module that exposes CPU intrinsics by
their familiar C names, each lowering to the matching hardware instruction, plus
a portable friendly wrapper. Off the default surface (an explicit `arch.*`
import); casual code never sees it. **Experimental** (STABILITY §3.1), additive,
post-1.0 (D-0076).
- **Namespacing & import.** Two importable modules `arch.x86_64` / `arch.aarch64`
  (dotted built-in names). `import arch.x86_64 as x86` then `x86.crc32c_u64(..)`;
  the receiver alias resolves to the canonical module via an import-alias map
  shared by sema and lowering (`zapc_syntax::arch`). An un-aliased `import
  arch.x86_64` binds the last path segment (`x86_64`). The bare `arch` facade is
  reserved for the portable `cpu.has` query (#963), not shipped here.
- **No silent fallback (D-0079 rule 0.3).** `import arch.x86_64` is a hard error
  (**ZAP3019**) off an x86-64 build and `import arch.aarch64` off aarch64, caught
  in the driver's module linker (the only place the active `--target` arch is in
  scope). The portable way to carry both arches in one source is a `when
  target.arch` cfg guard (D-0079 §4, already shipped), which removes the dead
  arm's import before it can error.
- **v1 surface (the minimal memory-safe core, D-0079 §1).**
  `crc32c_u8/u16/u32(crc,v)->uint32`, `crc32c_u64(crc,v)->uint64` (CRC32C
  single-step), `popcount_u32/u64(v)->uint32`, `prefetch(buf: bytes|str[,
  locality:int])`. All three families are **memory-safe** — none performs a
  load/store the compiler cannot see — so none is behind an `unsafe` gate. The
  over-reading SSE4.2 string compares that *would* need one (D-0079 §6.4,
  Phase 4) are deferred, and Zap has no `unsafe` construct yet to gate them
  (reported as a prerequisite, not worked around).
- **CRC32C IS CASTAGNOLI, not ISO CRC32 (D-0079 §6.6).** `crc32c_*` and
  `hash.crc32c` are Castagnoli (poly 0x1EDC6F41, the SSE4.2 / aarch64-CRC
  instruction's polynomial). They are never the ISO/zlib CRC32 (0x04C11DB7) that
  `zlib.crc32` / gzip (D-0060) use; the name is always `crc32c`, never a bare
  `crc32`. Hardware-accelerated ISO CRC32 (PCLMULQDQ folding) stays out of scope
  and, if ever wanted, belongs to the zlib module.
- **Lowering.** Each intrinsic lowers to a thin `zap_arch_*` runtime shim
  (`zaparch.inc.c`) over a `target(...)`-attributed compiler builtin, so the C
  compiler emits the exact instruction (x86 SSE4.2 `crc32`, aarch64 CRC32C ext;
  `POPCNT`/`CNT`; `PREFETCHh`/`PRFM`) and LTO inlines the shim into the caller —
  the "call" disappears at -O2. The word ABI is uniform (`i64` in, natural width
  out), so no argument width ever needs narrowing at the call site. The x86 and
  aarch64 `crc32c_*` symbols are both declared but each arch defines only its
  own; the other arch's symbol is never referenced (its module cannot be imported
  off-target) and links away. A pre-SSE4.2 x86 CPU (or a non-CRC aarch64) traps
  (SIGILL) on `crc32c_*` — the honest hardware contract.
- **`hash.crc32c(data: bytes|str) -> uint32`** (new `hash` module) is the one v1
  friendly wrapper (D-0079 §6.8): a portable full CRC32C checksum (reflected,
  init 0xFFFFFFFF, final XOR 0xFFFFFFFF), implemented as a software table. A
  software fallback is correct *here* (and only here) because the result is
  bit-identical to folding the hardware `arch.*.crc32c_u8` intrinsic — the
  question is "what is the checksum?", not "did I get the hardware instruction?".
- **Tests.** Host: the `zapc_syntax::arch` alias-collection unit tests; sema arg
  arity/type + alias-resolution tests; driver modlink off-target-import (ZAP3019,
  both arches) and cfg-guarded on-target tests. CI (full/arm64): the
  `arch_crc32c` / `arch_popcount_prefetch` / `hash_crc32c` goldens (a cfg-selected
  arch, the hardware step folded == the wrapper == the canonical check value
  0xE3069283, popcount exact, prefetch a no-fault hint), and a standalone C unit
  test (`zaparch_test.c`) proving the hardware intrinsics against an independent
  bitwise CRC32C ground truth, the u16/u32/u64 steps against folding u8 over LE
  bytes, and the wrapper's bit-identity with the raw intrinsic.
Relates to epic #139, Discussion #920, design/0032 (D-0079), D-0192
(`cpu_features`), D-0060 (ISO CRC32, kept distinct). Pairs with #963 (the
user-facing `@target_feature` / `cpu.has` surface). The `unsafe` construct the
over-reading Phase-4 ops need is reported as a prerequisite.

## D-0200 — user-facing `@target_feature` + `arch.cpu_has` + the `unsafe:` block (ISA-acceleration epic #139 / #963)
**Status:** implemented
The programmer-facing language surface on top of the already-shipped
`@multiversion` codegen (#944, D-0193) and `cpu_features` detector (#943,
D-0192): a power user can now write their own feature-gated function, query CPU
features from Zap, and call a feature-gated function safely through an explicit
`unsafe:` block. The compile-time half (`when target.*` cfg) already shipped
(D-0079 Phase 1). **Experimental** (STABILITY §3.1), additive, post-1.0.
- **`unsafe:` block — a new compound statement (new keyword `unsafe`).** An
  ordinary block (its own lexical scope, lowered exactly like a normal block, no
  runtime effect) that additionally *permits* the operations which are "unsafe to
  call directly". It is Rust's `unsafe { … }` model: a compile-time
  acknowledgement that the programmer upholds an obligation the type system
  cannot verify. **It does NOT widen memory safety** — the v1 `arch.*` intrinsics
  (D-0199) are all memory-safe and need no `unsafe`; `unsafe:` exists to gate the
  SIGILL-risking `@target_feature` calls (and, later, the over-reading SSE4.2
  string ops of D-0079 Phase 4). `when`-style, Python-suite grammar
  (`unsafe:` NEWLINE INDENT … DEDENT). Hard keyword (additive per D-0076; no
  existing source used `unsafe` as an identifier).
- **`@target_feature("feat")` — the building block.** On a free function, it
  compiles the body with that CPU feature enabled (reusing the `Func.target_feature`
  channel a `@multiversion` clone uses, so the LLVM `target-features` stamp +
  `noinline` + LTO-survival all come for free). Exactly one positional feature
  name from the `cpu_features` taxonomy (`MULTIVERSION_TIERS`); `"default"` is a
  @multiversion tier, not a feature, and is rejected (**ZAP5134**).
- **Unsafe-to-call-directly rule (same as Rust).** Calling a `@target_feature`
  function on a CPU lacking the feature is a SIGILL the type system cannot rule
  out, so a direct call is rejected (**ZAP5134**) unless it is inside an `unsafe:`
  block — where the programmer asserts the feature is present, typically after an
  `arch.cpu_has(...)` guard. The permission is lexically scoped to the block (it
  does not leak past it). For automatic *safe* dispatch across CPUs, `@multiversion`
  remains the answer (its clones are called only by the resolver, never
  unguarded), so a `@multiversion` function stays safe to call with no `unsafe`.
  The `cpu.has` guard is the programmer's *soundness* obligation inside `unsafe:`;
  the compiler does not treat the guard as lifting the `unsafe` requirement (Rust's
  model), which keeps the rule simple and free of fragile dominator analysis.
- **`arch.cpu_has(name: str) -> bool` — the Zap-level CPU query.** Lives in the
  portable `arch` facade (D-0079 §2), compiles on every target, and reuses the
  #943 detector (`zap_sys_cpu_has`, same runtime semantics as `sys.cpu_has`). The
  curation value-add over the raw `sys.cpu_has`: a **string-literal** feature name
  is validated against the taxonomy at compile time (a typo is a compile error,
  not a silently-`false` query); a non-literal name is accepted and checked at
  runtime. Enables a manual guarded dispatch (`let f = if cpu.has(...): a else: b`)
  and is the guard before an `unsafe:` `@target_feature` call. v1 takes a string
  (consistent with the `@multiversion`/`@target_feature` string taxonomy); the
  `.feature` dotted-enum spelling sketched in #139 is a possible future layer.
- **Module-linker fix (load-bearing arch imports).** The linker drops ordinary
  stdlib `import` lines from the merged module (stdlib members resolve by the
  literal module name), but an `arch.x86_64 as x86` import's **alias is the
  receiver a call dispatches on**, with no literal name to fall back on — so arch
  imports are now preserved through the merge (`zapc_syntax::arch::arch_submodule`
  gate) and reach sema and lowering, which build the alias map from them. Without
  this an aliased `arch.*` call failed to resolve on the real build path (it
  worked only on the import-preserving sema test path). This also makes the
  D-0199 goldens pass end to end.
- **Pipeline.** Parse (new `unsafe:` statement; `@target_feature` is an existing
  decorator shape); sema (unsafe-depth context, `@target_feature` validation +
  the unsafe-call rule, `arch.cpu_has` name validation); lowering stamps the
  single feature onto the `Func` and the codegen `apply_tier_features` +
  LTO-strip exception (a `zap-keep-target-features` sentinel marks a standalone
  `@target_feature` function so its features survive the I#841 strip, since its
  symbol has no `$mv$` marker). Validated under -O2/LTO, not just debug (#920 §7,
  the #845 lesson), via the `target_feature_dispatch` golden.
- **Tests.** Host: parser (`unsafe:` → `Stmt::Unsafe`), fmt round-trip, sema
  (`@target_feature` validation incl. reject `"default"`/unknown/arity/wrong-target;
  the unsafe-to-call rule — rejected outside `unsafe:`, allowed inside, does not
  leak; `arch.cpu_has` typo/type rejection; `@multiversion` regression). CI
  (full/arm64): the `cpu_has` golden (`ZAP_CPU=generic` → deterministic `False`s)
  and the `target_feature_dispatch` golden (a `@target_feature` kernel called in
  an `unsafe:` block behind a `cpu.has` guard, same result as the portable path,
  no SIGILL, under LTO).
Relates to epic #139, Discussion #920, design/0032 (D-0079), D-0192/D-0193
(`cpu_features` / multiversioning it builds on), D-0199 (the `arch.*` intrinsics
it pairs with). The over-reading SSE4.2 string ops that also need `unsafe:`
(D-0079 §6.4, Phase 4) remain deferred; `unsafe:` is now in place for them.

## D-0201 — grammar-production coverage gate: every `docs/GRAMMAR.ebnf` production needs a compiling example or a tracked gap (#469 / epic #374)

**Problem.** `docs/GRAMMAR.ebnf` is hand-maintained and the compiler's parser,
sema, and AST→ZIR lowering are separate hand-written stages. Nothing tied a
production the grammar *advertises* to a construct the compiler actually
*accepts end to end*, so the spec could silently outrun the implementation: a
production could be added (or left untested) with no example anywhere, and a
construct could parse yet be rejected by sema or fail lowering with nothing
noticing. This is the exact failure mode behind recent spec↔impl surprises
(e.g. zap#959, the fastzap-blocking #960), and #469 tracks closing it. I#396
made the grammar *structurally* load-bearing (`crates/syntax/tests/grammar.rs`:
EBNF well-formedness + an accept/reject corpus through the **parser**), but left
two holes: no *completeness* requirement (more than half the ~119 productions
had no corpus citation), and parser-only depth (no sema, no lowering).

**Decision.** Add a second, production-indexed gate,
`crates/driver/tests/grammar_coverage.rs`, that for **every** nonterminal
reachable from the `module` start symbol requires exactly one coverage entry:

- a **`Compiles`** example — a minimal, self-contained program exercising the
  production that passes the whole **host front end**: lex → parse → `when
  target.*` resolution (`zapc_syntax::cfg::resolve_cfg`) → sema
  (`zapc_sema::check`) → AST→ZIR lowering (`zapc_ir::lower_module`). Everything
  up to — but not including — LLVM codegen runs on the host with no toolchain
  (crate `codegen` is the only LLVM-gated workspace member), so the gate rides
  CI's existing host `cargo test` job alongside the conformance (I#376) and
  differential (I#375) harnesses — no new CI job, and a `docs/GRAMMAR.ebnf` edit
  already triggers that job (I#396 `changes` arm); or
- a **`TrackedGap`** example — a program that is grammatical per the EBNF yet the
  front end rejects *today*, pinned with a reason in `GAP_NOTES` and a tracking
  reference. The gate asserts the gap still diverges, so when the implementation
  catches up the test fails and the maintainer graduates it to `Compiles` (the
  same ratchet as `grammar.rs`'s `KNOWN_DIVERGENCES`).

So **adding a production to `docs/GRAMMAR.ebnf` now forces a matching coverage
entry** (a compiling example or a tracked, reasoned gap) or CI goes red. The
examples are inline Rust string literals, not `tests/conformance/` `.zap`
fixtures, for the same reason I#396 chose inline: `TrackedGap` programs are
deliberately unimplemented and must not be swept up by `zap test` / `zap fmt
--check`, and keeping each production's status in one place documents the
spec↔impl frontier.

**Scope / limits (first cut).** The host bar is parse+sema+lowering, which
catches parser gaps (e.g. `select`, still unimplemented — the sole family of
`TrackedGap` entries), sema rejections, and lowering (AST→ZIR) rejections, but
**not** pure LLVM-codegen gaps (ZIR→object), which need the dev container; those
remain the job of the golden/conformance end-to-end runs in CI's `full`/`arm64`
collectors. One example per production is required, not exhaustive per-production
coverage — this is a floor against silent drift, not a replacement for the
claim-indexed conformance suite (I#376) or the accept/reject parser corpus
(I#396), which it complements. The corpus was seeded from the #469 grammar-gap
scan's production × minimal-example sweep and is maintained by hand thereafter.

Relates to #469 (close Stable spec↔impl gaps), epic #374 (correctness
hardening), I#396 (load-bearing grammar), I#376 (spec-conformance suite), I#375
(CPython differential suite).

## D-0202 — module-qualified construction of seam-exposed prelude generics: `concurrent.Queue[T]()` (#996)
**Status:** implemented
Follow-up to [[D-0078]] (the `concurrent` lock-free collections). D-0078 shipped
the MPSC `Queue[T]` as a bare prelude generic built with the free function
`new_queue[T]()`, and ruled module-qualified *generic* construction
(`concurrent.Queue[T]()`) out of scope because a module-qualified constructor
call carries no type argument and the monomorphizer keys on **bare** names. #996
revisits exactly that ergonomic gap (Option 2 of the issue): make the natural
dotted spelling work, without touching the monomorphizer's keying.

- **The two natural forms now work**, alongside the unchanged bare form:
  ```
  concurrent.Queue[int64] q = concurrent.Queue[int64]()   # explicit T
  concurrent.Queue[int64] q = concurrent.Queue()          # T from the annotation
  Queue[int64]            q = new_queue()                 # bare (unchanged)
  Queue[str]              q = new_queue[str]()            # bare (unchanged)
  ```
- **Mechanism: pure front-end sugar, not a new monomorphizer capability
  (minimal Option 1-flavoured realization of Option 2).** A single shared table
  (`zapc_syntax::seam`) maps a seam generic `(module, Type)` to the bare prelude
  free constructor the monomorphizer already knows — today the one row
  `("concurrent", "Queue") -> "new_queue"`. From it, two rewrites:
  1. the **type-annotation head** `concurrent.Queue[T]` is normalized to the bare
     prelude `Queue[T]` (sema `resolve_type`, mono `apply_subst`);
  2. the **constructor callee** `concurrent.Queue[T](...)` / `concurrent.Queue(...)`
     is rewritten to `new_queue[T](...)` / `new_queue(...)` in constructor-call
     position (sema `check_call`, mono `rewrite_call`).
  Everything downstream — the generic-call type-check, the monomorphizer's
  explicit-type-arg and inferred-from-expected paths, and lowering — then runs
  **unchanged** on the bare names. The monomorphizer still keys only on bare
  names (the D-0078 constraint is preserved, not relaxed); `concurrent.Queue[int64]()`
  and `new_queue[int64]()` produce the *same* `new_queue$int64` specialization,
  and distinct element types never collapse. This mirrors the existing twin-facet
  idiom (the `concurrent` sema/lowering facets): the recognition logic lives in
  one place and is consulted by both front-ends.
- **No new grammar.** The expression `concurrent.Queue[int64]()` and the type
  `concurrent.Queue[int64]` are both already admitted by the grammar (a dotted
  `type_name`, a `[type_args]` subscript, a call); D-0078 declined them only as a
  *meaning*, not a *syntax*. This decision assigns the meaning, so `GRAMMAR.ebnf`
  needs only a clarifying note on `named_type`, not a production change.
- **`new_queue[T]()` stays the underlying constructor (back-compat).** It is not
  deprecated; the dotted form is the ergonomic surface over it. Existing code and
  goldens (`concurrent_basic`, the MPSC stress fixtures) are untouched.
- **Scope: `Queue` only, this change.** The siblings `ConcurrentSet[K]` /
  `ConcurrentStack[T]` (built by `new_concurrent_set()` / `new_concurrent_stack()`)
  fit the same table in one row each, but their natural dotted spelling is itself
  an open naming question (`concurrent.ConcurrentSet` reads redundantly; whether
  the surface should instead be `concurrent.Set` / `concurrent.Stack` is a
  maintainer call) — so they are a **documented follow-up**, not silently folded
  in here. `concurrent.Counter()` is non-generic and unaffected (it keeps its
  existing module-constructor path, D-0078); the dotted-generic sugar deliberately
  does **not** fire for it.
- **Ill-formed forms diagnose exactly as the bare form.** Because the sugar is a
  pure callee/head rewrite, every spelling produces byte-identical diagnostics to
  the `new_queue` it desugars to (locked by a sema equivalence test). Arity misuse
  (`concurrent.Queue[int64](5)`) is rejected in lowering (ZAP6001) exactly as
  `new_queue[int64](5)` is; a bare `concurrent.Queue` used as a value is rejected
  in sema (ZAP3001) since the sugar fires only in call position. An unknown/extra
  element type (`concurrent.Queue[Nope]()`, `concurrent.Queue[int64, str]()`) is a
  pre-existing property of the bare generic-free-function path (not caught before
  codegen for `new_queue` either) and is out of scope for #996 — the equivalence
  test pins that dotted never diverges from bare here.
- **Tests.** Host: `zapc_syntax::seam` unit tests (table + callee desugar); sema
  (explicit / inferred / str payload / distinct instances / bare back-compat /
  dotted≡bare diagnostics / `Counter` is not a seam generic); mono (dotted explicit
  & inferred desugar to the bare `new_queue$T` instance, distinct `int64`/`str`/`bool`
  instances, bare back-compat). CI (full/arm64): the `concurrent_qualified_queue`
  golden (explicit + inferred + str + bool + bare, FIFO + comma-ok + drain) and two
  compile-fail goldens (`_arity`, `_not_constructible`).

Relates to epic #967 (language gaps), Discussion #965, D-0078 (`concurrent`),
#184 (lock-free collections). Sibling #983 (re-skin `deque`/`oset`/`bisect` as
real generics) is separate and unaffected.

## D-0203 — seam calling convention: opt-in keyword / default argument binding for built-in module functions (#998 / epic #967)

**Problem.** Built-in (seam) module functions — the hand-written check/lower
pairs in `crates/sema/src/modules/*.rs` and `crates/ir/src/lower/modules/*.rs` —
were **positional-only**. They read `args[i].value` by position and never
consulted `args[i].name`, so a seam call *tolerated* keyword syntax but **ignored
the names**: `zlib.compress("hi", bogus=9)` was silently accepted (the keyword
bound positionally, the typo lost — a quiet correctness footgun), and keyword
reordering (`compress(level=9, data="hi")`) bound by position and mistyped. User
functions, by contrast, already do full name-based binding, defaults, and
validation (unknown keyword → `ZAP4023`). This is why the stdlib fakes optionality
with arity overloads (`zlib.compress(data, level?)` via `args.get(1)`) instead of
Python-shaped signatures.

**Decision.** Give seam methods an **opt-in** declared parameter list and a shared
binder that brings them the user-function calling convention. A migrated check
function calls `zapc_sema::modules::bind_seam_args(checker, module, method,
&["p0", "p1", …], args, span)` with its parameter names in declared order; the
helper:

- binds positionals left-to-right and each keyword to the parameter of that name;
- **rejects an unknown keyword with the same `ZAP4023`** a user function emits
  (`'<module>.<method>' has no parameter named '<name>'`), plus a duplicate-value
  (`ZAP4023`), positional-after-keyword (`ZAP4023`), and missing-earlier-parameter
  (`ZAP4025`) diagnostic;
- returns the supplied arguments **normalized to declared positional order** with
  their `name`s stripped and omitted trailing optionals simply absent, so the
  existing per-method body (`args[0]`, `args.get(1)`, the arity/type checks) runs
  **unchanged**;
- passes spread (`*`/`**`) and all-positional calls straight through, and on any
  binding error returns the arguments untouched (after the diagnostic) so every
  argument is still inferred and no cascade follows.

The lowering side has a twin, `reorder_seam_args(&["p0", …], args)` in
`crates/ir/src/lower/modules/mod.rs`: a pure, defensive reorder (sema has already
validated) so the emitted runtime call gets the arguments in the right slots —
without it, a sema-accepted reordered keyword call would miscompile. Both facets
read one declared parameter list per method, mirroring the existing twin-facet
idiom.

**Opt-in / incremental, by design.** A method that does **not** call the binder
keeps the legacy positional-only behavior (names ignored), so there is **no
blanket change** and no risk to the seam calls that pass keywords today but rely
on positional binding (e.g. `fft.irfft(r, n=4)`, `threading.Thread(target=…)`) —
those are migrated method-by-method as each gains a declared signature. The first
migrated methods are `zlib`/`gzip` `compress`/`decompress` and `zlib.crc32`/
`adler32` (the motivating examples); migrating the rest, and eventually flipping
the default so an un-migrated method *rejects* unknown keywords rather than
ignoring them, is tracked follow-up under #998/#967. As modules move from
hand-written seam Rust to real Zap/prelude functions (the #966 stdlib redesign),
they inherit the user-function convention for free and need no seam signature.

**No new grammar, no new diagnostic codes.** Keyword arguments on a call are
already grammatical (`arg ::= [IDENT "="] expr`); this assigns a meaning to the
names on a seam call. It reuses the user-function binding codes (`ZAP4023`
name-binding, `ZAP4025` arity) so a seam call and a user call report a keyword
mistake identically.

**Tests.** Host (parse+sema): `crates/sema/tests/seam_kwargs.rs` — keyword binds
by name, reorders, mixes with positionals; unknown keyword / duplicate / missing
rejected; default `level` omitted and filled by name; `gzip` shares the path;
positional calls unchanged; a wrong-typed keyword still hits the existing
`ZAP4024`. Lowering reorder verified on host (the reordered call lowers to
`zap_zlib_compress(data, level)`). CI (full/arm64): the `zlib_gzip_kwargs` golden
round-trips keyword, reordered, defaulted, and keyword-`decompress` calls
byte-identically to the positional form.

Relates to epic #967 (language gaps), Discussion #965 (language-feature §, L-5),
#298/#481 (user-fn defaults & keyword args), #601 (`**kwargs`), and the #966
stdlib redesign.

## D-0204 — seam calling convention as a framework: a shared signature registry (`zapc_syntax::seam_sigs`) + central binding (#998 / epic #967)

**Builds on D-0203.** D-0203 shipped the seam keyword/default binder and proved
it on one method by calling it *inside* `zlib`'s `check_compress`. This decision
generalizes that into a framework so **every** seam method can opt in with a
single line of data, keeping the per-method code pure. Design doc:
`design/0037-seam-calling-convention.md`.

**Decision.** The declared parameter names of seam methods live in **one shared
registry**, `zapc_syntax::seam_sigs` (its own file), consulted centrally by both
facets:

- **Registry.** `SEAM_METHOD_SIGS: &[(module, method, &[param_name])]` with a
  `seam_method_params(module, method)` lookup. It is kept **separate** from the
  per-module check/lower `.rs` files (which stay pure type/arity logic) and from
  `zapc_syntax::seam` (the unrelated generic-construction sugar of D-0202). It
  lives in `zapc_syntax` because both `zapc_sema` and `zapc_ir` depend on it and
  neither depends on the other — the same twin-facet home D-0202 established.
- **Sema.** `modules::check_builtin_module_call` looks up the signature and, when
  present, runs `bind_seam_args` (reorder keywords, fill omitted trailing
  optionals, reject unknown keyword → `ZAP4023`, duplicate / positional-after-
  keyword → `ZAP4023`, interior hole → `ZAP4025`) before dispatching to the
  per-method `check`, which then runs **unchanged** on the normalized positional
  args.
- **Lowering.** `lower::modules::lower_builtin_module_call` looks up the same
  signature and runs `reorder_seam_args` (a pure reorder; sema already
  validated) before the per-method `lower`, so a reordered keyword call emits the
  runtime call with arguments in the right slots.

Adding keyword/default support to a seam method is therefore **one registry
row**; the ~200 per-method `check`/`lower` bodies are not touched. The D-0203
per-method bind calls inside `zlib` are removed and replaced by the central path
+ registry rows, so `zlib.rs` is back to pure type/arity logic.

**Convention for rows (and its one limit).** Parameters are listed in declared
positional order with optionals **last**: the binder rejects an omitted
parameter that is followed by a supplied one (an interior hole), so only trailing
parameters may be dropped. This matches every current seam method (trailing
`level`/`headers`); a method with an *interior* optional would need a
per-parameter `required` model, which is a documented follow-up (none exists
today). Names are the user-facing keyword surface; for Experimental modules
(`http`) they may still be renamed before a Stable promise.

**Opt-in, incremental, no regressions.** A method with **no** row keeps legacy
positional-only behavior (names ignored), so keyword-taking seam calls that rely
on positional binding today (`fft.irfft(r, n=4)`, `threading.Thread(target=…)`)
are untouched until their method gets a row. Migrated here: `zlib`/`gzip`
`compress`/`decompress`, `zlib.crc32`/`adler32`, and **all of `http`** (client
verbs — the former "n or n+1 args" `headers` overload is now a named trailing
optional — plus accessors). Remaining modules migrate row-by-row; the end state
**flips the no-row default to reject unknown keywords**, killing the silent-
accept footgun everywhere, once every keyword-taking method has a row. This
converges with #966 (seam methods becoming real Zap/prelude functions, which
inherit the user calling convention for free and drop their rows).

**No new grammar, no new diagnostic codes** (reuses `ZAP4023` name-binding /
`ZAP4025` arity). Positional seam calls are byte-for-byte unchanged (the binder
fast-paths a no-keyword call and passes `*`/`**` spreads through).

**Tests.** Host: `zapc_syntax::seam_sigs` unit tests (lookup, unique rows,
distinct param names); `crates/sema/tests/seam_kwargs.rs` extended to 19 cases
across `zlib`/`gzip`/`http` (bind-by-name, reorder, mix, unknown/duplicate/
missing rejected, default-by-name, `http` client verbs with optional `headers`,
positional unchanged, wrong-typed keyword still `ZAP4024`); lowering reorder
re-verified on host through the central path. CI (full/arm64): the existing
`zlib_gzip_kwargs` golden (now driven centrally) still round-trips byte-
identically.

Relates to D-0203 (the one-method proof this generalizes), D-0202 (the
`zapc_syntax::seam` twin-facet home pattern), epic #967, Discussion #965, and the
#966 stdlib redesign.

## D-0205 — the `select` statement: CSP channel multiplexing (#1002 / epic #967)

**Context.** `select` (D-0031, `design/0005-concurrency.md`) was fully specified
in `docs/GRAMMAR.ebnf` and reachable from `module`, but unimplemented — the one
grammar-ahead-of-parser gap the coverage gate (D-0201) pinned, and the last
`KNOWN_DIVERGENCES` entry in `crates/syntax/tests/grammar.rs`. This decision
implements it end-to-end.

**Surface.** `select:` with one or more `case <op>:` clauses and an optional
`default:` (a non-blocking poll). Per the EBNF, a `case` op is a receive binding
one name (`case v = <-ch:`), a comma-ok receive (`case v, ok = <-ch:`), or a
send (`case ch <- v:`); receive cases bind **fresh case-local names** (like a
`match` arm capture), never an existing lvalue. `default` is a contextual word,
not a keyword. Semantics mirror Go: wait on all cases, proceed with the first
ready, **choose uniformly at random** among several ready, and with a `default`
run it immediately when none is ready. A closed channel counts as ready for
receive (comma-ok `ok == False`); a send case on a closed channel raises.

**Sema.** New `Stmt::Select` + `SelectCase`/`SelectOp`. Each operand must be a
channel; a receive binds `value` to the element type and the optional `ok` to
`bool`; a send checks the value against the element type. At least one case, at
most one `default`, and no `_`/dotted receive target. Reuses the channel
diagnostics `ZAP4030`/`ZAP4031`/`ZAP4032`; **one new code `ZAP4035`** for the
structural rules (empty select / two defaults / non-name receive target).

**Runtime (`zap_select`, `crates/codegen/src/zaprt.c`).** A Go-style `selectgo`:
lock every case channel in **address order** (a stable order — no deadlock when
two selects share channels), take the first ready case in a shuffled scan
(fairness), fall through to `default`, else enqueue one per-case waiter and park
**once**. The park mutex is a per-`select` `SelState.mu`: a counterpart that pops
one of our waiters must take it to CLAIM the select (a single-fire flag), and
the scheduler releases it only after the selecting coroutine has fully switched
out — so, exactly as a plain channel op gets from `copark`, a select cannot be
woken before it is parked, now across many channels. `chan_send_word`/
`chan_recv_word`/`chan_close` gained select-aware pop loops that claim a live
case or discard a dead one (already fired on another channel). Lock order is
always channel-mu then `SelState.mu`.

**Codegen / ABI.** `Stmt::Select` lowers to a **variadic** `zap_select` call
whose per-case channel pointers and send values are passed as **individual
arguments** (fixed arity per call site) — so a pointer send value is a direct
pointer argument and stays rooted by the calling frame across the park, exactly
as a plain `ch <- v` roots `v`; a `dir` bitfield (send / pointer / float) tells
the runtime which `va_arg` type to read. The chosen case's received word + ok
flag return through two out-slots, loaded straight-line (no intervening park)
with the element's own type, so no int↔pointer cast IR is needed. The call is a
`throwing_call` (it can raise send-on-closed or a scope cancellation).

**Tests.** Host: parser (`crates/syntax/src/parser.rs`) + 9 sema cases
(`crates/sema/tests/select.rs`); the `grammar.rs` corpus graduates the three
`select_*` productions to `Accept` and the coverage gate (D-0201) moves them from
`TrackedGap` to `Compiles`. CI (full/arm64): the `select_stmt` golden exercises a
`default` fall-through, ready send/receive picks, a comma-ok receive on a closed
channel, and a blocking receive woken by a spawned sender (the park/wake path),
deterministically.

Relates to D-0031 (the concurrency design), D-0201 (the coverage gate that
demanded this), epic #967, and #469/#374.

## D-0206 — tuple-typed declarations `(T, U) name = expr` parse (#1003 / epic #967)

**Context.** `docs/GRAMMAR.ebnf` makes `decl`'s leading type any `type`, and
`tuple_type` is a `type` that already works in every other type position
(parameter, return, alias). But a statement-level `(int64, str) t = (1, "a")`
failed to parse — the leading `(` was taken as a parenthesized destructuring
target (`target_tuple`, D-0049) / grouped expression, so the grammar and parser
disagreed (grammar-vs-impl scan, Discussion #1000).

**Decision — make the parser conform to the grammar** (option (a) in #1003), not
restrict the grammar. A leading `(` now also starts the speculative
declaration attempt in `try_declaration`: it parses a `type` (a `tuple_type` for
`(int64, str)`) then a `bind_target`, and **commits only on a clean parse that
reaches the declaration `=`**. A parenthesized destructuring target (`(a, b) =
t`) has no name between `)` and `=`, so the bind-target parse errors and the
attempt rolls back (errors truncated, position reset) to the
expression/destructuring path — which is why `(a, b) = (y, x)` and grouped
expression statements are unchanged. `tuple_type` in a declaration is thus the
*type*, resolved and coerced exactly as in any other position; a single-name
binding stays a plain `Let`, so sema/lowering are unchanged. No grammar edit:
the EBNF was already correct.

**Tests.** Parser: `(T, U) name`, `const (T, U) name`, nested
`((T, T), U) name`, plus a regression that destructuring/grouping still parse.
The `grammar_coverage.rs` `tuple_type` example is now the declaration form, so
the gate exercises it through parse → sema → lowering.

Relates to D-0049 (tuple destructuring targets), D-0003 (type-first
declarations), D-0201 (the coverage gate), epic #967, and #469/#374.

## D-0207 — sliced assignment `xs[lo:hi:step] = ys` (#1005 / epic #967)

**Context.** A sliced assignment target is grammatical (`target ::= atom {
trailer }`, a `trailer` admits a slice `subscript`), parses and type-checks, but
AST→ZIR lowering rejected it (*"only variable, field, and index assignment are
supported"*) — the last grammar-ahead-of-implementation reject the coverage gate
(D-0201) pinned. A single-element index store `xs[i] = v` already worked; only
the slice form of the same target was unimplemented.

**Decision — implement it** (option (a) in #1005), for `list[T]` targets, with
Python semantics:

- **Step-1 slice** `xs[lo:hi] = ys` **splices**: the region `[start, stop)` is
  replaced by *all* of `ys`, so the list may grow, shrink, stay the same, or
  (empty region) purely insert; `xs[:] = ys` replaces the whole list. Bounds are
  normalized (negative / omitted) exactly as a slice *read*.
- **Extended slice** (`step != 1`) assigns element-wise and requires the number
  of selected indices to equal `len(ys)`, else a catchable `ValueError`.
- The right-hand side is a **list** of the same element kind (v1); a non-list
  RHS or a non-list target is a lowering error.

**Mechanism.** A new `Expr::Slice` target branch in the assignment lowering (both
the plain and chained-assignment paths) calls one runtime entry point
`zap_list_set_slice(list, ys, lo, hi, step, has_lo, has_hi, has_step)`. It
snapshots `ys`'s element words first (so `xs[:] = xs` and the in-place tail shift
are safe), then splices or scatters. Element words are copied verbatim and the
pointer-ness is inherited, so it is **element-kind-agnostic** (`int64` / pointer
/ `float`) — one entry point for every `T` — mirroring the single `zap_list_slice`
read. No new grammar, no new diagnostic code (the length mismatch reuses
`ValueError`).

**Not in v1 (follow-ups):** a general iterable (non-list) RHS — Python allows
`xs[a:b] = <any iterable>`; today the RHS must be a list. Slice assignment on a
strided `array[T]` view stays its own separate NYI (numeric arrays, #502).

**Tests.** Host: `crates/sema/tests/slice_assign.rs` (step-1, full, open-bound,
extended, and the unchanged single-index store); the coverage gate's
`sliced_assignment_target` REJECTS entry graduated out (it now front-end
compiles). CI (full/arm64): the `slice_assign` golden covers same-length replace,
shrink, grow, pure insert, full `[:]`, an extended slice, pointer (`str`)
elements, and the extended-slice length-mismatch `ValueError`.

Relates to D-0030 (slicing), D-0201 (the coverage gate that demanded this), epic
#967, and #469/#374.

## D-0208 — re-skin `deque`/`oset`/`bisect` as capability-bounded generic collections (#983)

The [collections parity decision for #1753](decisions/stdlib/1753-collections-parity.md)
extends the deque API and element model described in this historical entry.

**Status:** Locked (ratified by the user 2026-11-16). Epic #967 (language gaps),
Discussion #965. Extends [[D-0139]] (the capability/bounds model for collection
elements); supersedes, for these three, the stale clause in [[D-0064]]'s I#170
update that declined a built-in-collection re-skin.

**Problem.** `deque`, `oset`, and `bisect` were **`int64`-only**. They shipped
(#102, D-0056) as hand-written opaque C handles (`ZapDeque`/`ZapOset` in
`zaprt.c`) exposed through flat seam-module functions (`deque.new()`,
`deque.pop(d) -> int64`, …) whose value was typed as opaque `bytes`. There was
no element type parameter, so a `deque[str]`, an ordered set of strings, or
`bisect` over a `list[str]` were impossible — the non-`int64` collections
ordinary code needs (referenced from #966).

**The issue's premise was wrong, and is corrected here.** #983 framed the fix as
"re-skin to monomorphized user-generic structs, like `heap[T]`." But `heap` is
**not** a monomorphized user generic: it is a **type-erased built-in collection**
(`ZapHeap` with a `kind` field) with element-kind dispatch (i64/ptr/f64), exactly
like `list`/`dict`/`set`/`channel`. D-0064's I#170 update *declined* pushing the
built-ins through monomorphization (a heap-object + indirection regression, and
*more* special-casing) — but that predates the capability model. Under the
current **D-0139** model the built-ins already **are** capability-bounded generics
over their element type (`set[T]`/`dict[K,_]` require `Hashable`, `heap[T]`
`Comparable`) with a tuned type-erased runtime underneath. So the right move is to
make `deque`/`oset` **more built-in collections of the same kind**, not user
structs — no monomorphization, no ABI regression.

**Decision.**
- **Surface.** `deque[T]` and `oset[T]` become **bare built-in collection types**
  (new `Ty::Deque`/`Ty::OSet` in sema and `zir::Ty::Deque`/`OSet` in the IR),
  spelled and used like `heap`/`set`:
  - `deque[T]()` / `deque[T](maxlen=n)`; methods `append`/`appendleft`/`pop`/
    `popleft`/`get`/`clear`, plus `len(d)`, `d[i]` indexing, and `for x in d`.
  - `oset[T]()` / `oset[T](iterable)`; methods `add`/`contains`/`get`, plus
    `len(s)`, `x in s` membership, and `for x in s` (insertion order).
  The old `deque.*`/`oset.*` **seam-module functions are removed** — pre-1.0, no
  alias (the Option→Optional precedent). `bisect` **stays a module** of free
  functions; its list argument relaxes from `list[int64]` to any `list[T]` whose
  element is `Comparable`.
- **Bounds (extends D-0139).** `deque[T]` — no element bound (any storable
  element, like `list`); `oset[T]` — `Hashable` (like `set`); `bisect` over
  `list[T]` — `Comparable` (like `heap`).
- **Runtime unchanged in shape.** The handles stay type-erased with a `kind`
  field (i64/ptr/f64) driving element-kind dispatch, the `_i64`/`_ptr`/`_f64`
  entry-point suffixing, and GC. A `deque`'s ring buffer is traced by a new
  `ZAP_TD_DEQUE` collector arm (cloned from `ZAP_TD_CHAN`: it walks
  `[head..head+len) mod cap` and traces each element word for a pointer-element
  deque); `oset` stays a plain two-pointer `{order: list, member: set}` struct
  (`ZAP_TD_PRECISE`) whose sub-containers trace their own elements, so it needs no
  new collector arm. Iteration lowers through a snapshot `list[elem]`
  (`zap_deque_items`/`zap_oset_items`), exactly like `set`/`heap`.
- **v1 element scope (follow-ups).** `deque` supports `int64`/`str`/`float64`;
  `oset` supports `int64`/`str`. Aggregate (struct/tuple) elements, and a
  `float64` `oset` element (hashable under D-0139/#803 but needing the backing
  set's `_f64` path), are **documented follow-ups** — the same incremental
  element scope `heap` has (it rejects tuple/struct elements too). In #2067,
  `deque` gained fixed-tuple elements for the bundled priority queue. The deque
  stores a traced heap copy of each tuple.

**Why not monomorphize (the issue's literal approach).** It would wrap a tuned
type-erased handle in a per-instantiation struct — a heap-object + pointer
indirection on every operation (the regression D-0064 identified) — and add, not
remove, special-casing. The type-erased-with-capability-bounds model gives the
same generic surface at no runtime cost, and `heap` is the existence proof.

**Tests.** Host: `crates/sema/tests/deque_oset.rs` (constructor forms, `maxlen`,
element bounds, method/`for`/membership typing, the removed-module-API
rejections) and a `zapc_mono` test that `deque[T]()`/`oset[T]()` in a generic
body substitute the element type (the #1013 path). CI (full/arm64) goldens:
rewritten `deque_basic`/`deque_maxlen`/`oset` on the new surface (output
unchanged), plus new `deque_str`, `oset_str`, `bisect_generic` (str + float64),
and `deque_generic_body`. `bisect`'s keyword binding (`bisect_kwargs`, D-0204) is
unchanged.

Relates to [[D-0139]] (#801/#812 capability model), [[D-0057]] (`heap[T]`, the
template), [[D-0056]] (the original seam collections), D-0204 (seam kwargs), epic
#967, Discussion #965, and #966 (stdlib consumers).

## D-0209 — stdlib `url`: URL parse / build / query-reading / reference resolution (#970 / epic #966)

**Context.** The `url` module ([[D-0056]], #335) only *percent-encoded* and built
SigV4 query strings (`quote`/`quote_path`/`unquote`/`unquote_plus`/`encode_query`/
`canonical_query`). It could not take a URL apart or read a query string into a
map — a #960-class hole: a web framework (`fastzap`) cannot route on `?a=1&b=2`
and an HTTP client cannot dissect a URL or resolve a redirect `Location`. This is
gap #1 (top blocker) of Discussion #965, tracked under the stdlib-gaps epic #966.

**Decision.** Add the decomposition half, closely mirroring Python `urllib.parse`
(`urlsplit`/`parse_qs`/`urljoin`/`urlunsplit`) with a couple of deliberate,
documented divergences toward Go `net/url` where that is more useful for routing.

- **`UrlParts` is a prelude value struct, not flat accessors.** Following the
  `DateTime` ([[D-0056]]) and `KeyInfo` ([[D-0126]]) precedent — the established
  seam convention for a multi-field result is a built-in `value struct` in
  `PRELUDE_SRC`, injected whenever the module surface is named. Fields, in order:

  ```
  value struct UrlParts:
      str scheme          # lowercased (scheme is case-insensitive, RFC-3986 §3.1)
      bool has_authority  # was there a "//" authority component?
      str userinfo        # before the rightmost '@' (may hold "user:pass")
      str host            # IPv6 stored WITHOUT brackets ("::1"), Python .hostname form
      int64 port          # -1 when absent
      str path
      str query           # undecoded (the raw "a=1&b=2"); use parse_query to read it
      str fragment
  ```

  `has_authority` is carried explicitly so `build(split(s))` round-trips an
  *empty* authority (`file:///p` keeps its `//`, distinct from `mailto:` which has
  none) — a distinction a bare empty `host` cannot express.

- **Surface.**
  - `url.split(s) -> UrlParts` — RFC-3986 decomposition. Lenient like `urlsplit`;
    a present but non-numeric / out-of-range **port raises a catchable
    `ValueError`** (Python `SplitResult.port` semantics). Because the value struct
    is eager, the port is validated at `split` time, not lazily on field access —
    a deliberate, documented stricter-than-Python choice that surfaces a bad URL
    at the parse site.
  - `url.build(parts) -> str` — the inverse (Python `urlunsplit`); round-trips a
    normalized URL (`build(split(s)) == s`). A `host` containing `:` (an IPv6
    literal, stored unbracketed) is re-wrapped in `[...]`. This single
    `UrlParts`-taking form **is** the "unsplit" of the issue; a second flat
    many-positional-argument `unsplit` is not added (the struct is the natural
    container, and from-scratch building goes through the `UrlParts(...)` ctor).
  - `url.parse_query(q) -> dict[str, list[str]]` — Python `parse_qs`: `%XX` and
    `+`->space decoding, repeated keys accumulate. **Blank values are kept**
    (`a` and `a=` both yield `a -> [""]`), matching Go `url.ParseQuery` rather than
    Python's default `keep_blank_values=False` drop — more useful for routing and
    form handling. A malformed `%XX` is left literal (lenient, like `unquote`);
    empty segments (`&&`, leading/trailing `&`) are skipped; only `&` separates
    (not `;`, matching Python ≥3.10).
  - `url.parse_query_first(q) -> dict[str, str]` — the first value per key (a
    scalar convenience over `parse_query`).
  - `url.join(base, ref) -> str` — resolve a relative reference against a base per
    RFC-3986 §5.2 (Python `urljoin`; `.`/`..` removal via §5.2.4, absolute /
    scheme-relative / query-only / fragment-only references, excess `..` clamped
    at root). Verified against the RFC §5.4 normal + abnormal vectors.
  - `url.encode_query_multi(d: dict[str, list[str]]) -> str` — the repeated-key
    query encoder (companion to `encode_query`, which is `dict[str,str]`). The
    existing `encode_query`/`quote`/`unquote` surface is left untouched.

- **Positional vs keyword (extends [[D-0204]]).** All six are rowed in
  `seam_sigs.rs`. Only `join` materially benefits from keywords — two same-typed
  `str` args, so `url.join(base=…, ref=…)` reads clearly and guards against an
  accidental swap. The rest (`split`, `build`, `parse_query`,
  `parse_query_first`, `encode_query_multi`) are single-argument and are rowed
  only for a uniform keyword-capable surface, not because they need it.

- **Runtime / GC.** All entry points are in the `url` section of `zaprt.c` (not a
  new `.inc.c`). A single RFC parser (`zap_url_split_fields`) fills slices; the
  eight `UrlParts` getters each copy out their field (re-parsing per field, the
  cheap `KeyInfo` pattern). The query readers build a dict with `zap_dict_new` +
  `zap_dict_set_str_ptr` (key/value ptr-traced); `parse_query` values are
  ptr-traced `ZapList`s. No function polls a safepoint, so every raw slice /
  scratch pointer is valid for the call's duration under both collectors
  ("allocation never collects mid-call"), matching `zap_str_concat`/`zap_strbuild`.

Relates to [[D-0056]] (the original `url`/`datetime` seam), [[D-0126]] (`KeyInfo`,
the value-struct precedent), [[D-0204]] (seam kwargs), epic #966, and Discussion
#965 (gap #1).

## D-0210 — stdlib `str`: the thin string-method set (#971 / epic #966)

**Context.** The built-in `str` method surface ([[D-0056]]-era, #284) was thin —
`upper`/`lower`/`strip`/`split`/`join`/`find`/`index`/`replace`/`startswith`/
`endswith`/`contains`/`encode` plus f-strings, slicing, `ord`, `len`. Text munging
is in nearly every program (log parsing, CLI formatting, tokenizing), so each
missing method was constant friction. Gap #2 (pervasive) of Discussion #965,
under the stdlib-gaps epic #966.

**Decision.** Add the Python-faithful (`str`) / Go-faithful (`strings`) methods
below. All operate over raw UTF-8 bytes, so ASCII classification is byte-local
and multibyte codepoints pass through untouched; returned offsets/counts are
BYTE offsets/counts (as `find`/`index` already are, coinciding with codepoints on
ASCII), while padding widths count CODEPOINTS (Python-style).

- **Split family.** `split()` with no argument splits on runs of ASCII
  whitespace, ignoring leading/trailing whitespace (Python `str.split()` / Go
  `strings.Fields`); `split(sep)` keeps the existing explicit-separator behavior;
  `split(sep, maxsplit)` caps the number of splits. `rsplit(...)` is the
  right-to-left twin. `splitlines()` splits on `\n` / `\r` / `\r\n` line
  boundaries, dropping the terminators (a trailing newline yields no final empty
  field). These stay **positional** (built-in methods, not the seam-kwargs path).
- **Search.** `count(sub)` (non-overlapping byte scan; empty `sub` → byte-length
  + 1), `rfind(sub)` (last byte offset or -1), `rindex(sub)` (like `rfind` but
  faults when absent, the same abort contract as `index`).
- **Trim.** `removeprefix(p)` / `removesuffix(s)` (Go `TrimPrefix`/`TrimSuffix`);
  `strip`/`lstrip`/`rstrip` gain an **optional char-set argument** (trim any byte
  in the set) while the no-argument whitespace form is unchanged.
- **Pad / justify.** `ljust(w[, fill])` / `rjust(w[, fill])` / `center(w[, fill])`
  (fill defaults to a space; ASCII fill byte), and `zfill(w)` (left-pad with
  `'0'`, keeping a leading `'+'`/`'-'` sign at the front). A string already at or
  beyond the width is returned unchanged.
- **Case.** `title()` (ASCII titlecase; non-letters are word boundaries),
  `capitalize()`, `casefold()` (ASCII case-fold == lowercase in v1; full Unicode
  folding is a follow-up), `swapcase()`.
- **Predicates → `bool`.** `isdigit()` / `isalpha()` / `isalnum()` / `isspace()`
  / `islower()` / `isupper()` (ASCII; each is `False` for the empty string, and
  `islower`/`isupper` require at least one cased letter, Python semantics).

**Deferred (documented follow-ups) — all now shipped.** `translate(table)` /
`format_map(dict)` / `expandtabs([n])` landed in [[D-0214]] (#1034), and
`partition(sep)` / `rpartition(sep)` (the `(str, str, str)` tuple return) in
[[D-0218]] (#1029).

**Why byte-based offsets / ASCII classification.** It matches the existing
`find`/`index`/`strip` and the `str`-is-UTF-8-bytes model ([[D-0025]]); a full
Unicode case/space database and codepoint-indexed search are a separate,
cross-cutting effort (the same `ASCII-only case folding in v1` caveat STABILITY
already records for `upper`/`lower`).

Relates to [[D-0056]] / #284 (the original `str` surface), [[D-0025]] (str is
UTF-8 bytes), epic #966, and Discussion #965 (gap #2).

## D-0211 — stdlib os/fs: filesystem gaps (stat, mutation, binary I/O, path helpers, environ) (#968 / epic #966)

**Context.** `os`/`fs` covered only the basics (env get/set, cwd, single-level
mkdir/remove, whole-file str read/write, type/size queries, `path_join`/
`basename`/`dirname`). Build tools, installers and file-processing scripts hit
the gaps immediately and had to shell out via `process.run("mv"/"find"/…)` or
could not proceed. Gap #4 of Discussion #965, under the stdlib-gaps epic #966.

**Decision.** Add the table-stakes filesystem surface, Python (`os`/`os.path`/
`shutil`) / Go (`os`/`path/filepath`) faithful, as flat seam functions (no
`pathlib` object — out of scope, matching the current seam).

- **Metadata.** `fs.stat(path) -> Stat` — the new prelude `value struct Stat`
  (`size`, `mtime`, `ctime`, `mode`, `is_dir`, `is_file`, `is_symlink`), built the
  `KeyInfo`/`UrlParts` way (a getter per field; `size` is the throwing gate, so a
  bad path raises a catchable error eagerly). `fs.mtime(path) -> int64`. `stat`
  follows symlinks (Python `os.stat`); `is_symlink` is an `lstat` test.
- **Mutation.** `fs.rename(src,dst)`, `fs.move(src,dst)` (rename, with an
  EXDEV copy+unlink fallback for a regular file), `fs.copy(src,dst)` (file
  contents), `fs.makedirs(path)` (recursive, existing dir OK), `fs.rmtree(path)`
  (recursive remove).
- **Binary I/O.** `fs.read_bytes(path) -> bytes`, `fs.write_bytes(path, data)`,
  `fs.append(path, data)` (create-or-append).
- **Environment.** `os.environ() -> dict[str,str]` (enumerate all).
- **Path helpers.** `os.path_abspath`, `os.path_realpath` (libc `realpath`),
  `os.path_relpath(path, start)`, `os.path_normpath` (lexical `.`/`..`/`//`
  collapse), `os.path_isabs`, `os.path_expanduser` (leading `~` -> `$HOME`),
  `os.sep()` (always `/`, Zap's one portable separator, accepted by every Windows
  API — consistent with `path_join`).

**Separator / case policy.** `/` is Zap's single portable separator on every
platform (the existing `path_join` convention); `os.sep()` returns it everywhere
rather than `\` on Windows. Path helpers are lexical where Python's are
(`normpath`/`relpath` do not touch the filesystem; `abspath` joins against the
cwd but normalizes lexically); `realpath` is the one that resolves symlinks.

**Deferred (documented follow-ups — the issue's own slicing).** Matching
(`fs.glob` / `fs.fnmatch`) shipped in [[D-0216]] (#1033), and `os.path_split` /
`os.path_splitext` in [[D-0219]] (#1030) — the "tuple-return design" they waited
on turned out to already exist (the D-0049 interner, as [[D-0218]] confirmed).
Still open: traversal (`fs.walk` / `fs.scandir`, #1032), which needs the iterator
protocol over a native tree walk (a design question flagged in the #965
L-cluster), and `fs.copytree` (recursive dir copy), which pairs with it.

Relates to [[D-0056]] / #97 (the original os/fs seam), [[D-0126]] (`KeyInfo`, the
value-struct precedent), [[D-0204]] (seam kwargs), epic #966, and Discussion #965
(gap #4).

## D-0212 — stdlib line-oriented input: `input()`, a buffered reader, `fs.lines` (#969 / epic #966)

**Context.** Zap had no line-oriented input. `io` was raw `open`/`read(fd,n)`/
`write`/`close_fd`, and `fs.read_file` slurps a whole file into a `str`. So there
was no interactive prompt read, no way to consume a file line by line, and no way
to stream input larger than memory. Gap #3 of Discussion #965, under the
stdlib-gaps epic #966.

**Decision.** Add the Python/Go-faithful line surface as flat functions plus one
opaque reader handle.

- **`input([prompt]) -> str`** — a global builtin (alongside `print`). Writes the
  optional `str` prompt to stdout with no trailing newline, then reads one line
  from stdin; the result excludes the trailing `\n` (and a preceding `\r`). 0 or 1
  argument. CPython's `input()`; Go's `bufio.Scanner` over `os.Stdin`.
- **Buffered reader.** `io.reader(fd) -> reader` wraps an fd in an 8 KiB read-ahead
  buffer; `io.readline(reader) -> str` returns the next line **including** its
  trailing `\n` (so a blank line reads as `"\n"` and only true EOF reads as `""` —
  the loop-termination signal), `io.readall(reader) -> str` returns the rest of
  the stream, and `io.readn(reader, n) -> str` returns up to `n` bytes. The
  streaming idiom is a read-ahead `while line != "":` loop — no whole-file slurp,
  so an input bigger than RAM is fine.
- **`fs.lines(path) -> list[str]`** — convenience: whole-file read split into lines
  with terminators stripped (`str.splitlines` semantics, reusing [[D-0210]]'s
  runtime). For files that fit in memory; stream larger ones with the reader.

**Reader shape — opaque seam handle, not a prelude value struct.** The reader
carries mutable state (fd + buffer + fill/pos + EOF), which a `value struct`
(immutable field semantics, like `UrlParts`/`Stat`) does not model. It follows the
**crypto streaming-hash precedent** ([[D-0133]]): the handle is a `bytes` value
whose buffer is a **pointer-free** C struct, so the precise/moving collector traces
and frees it with no finalizer, and the read functions take the handle as their
first argument. This is the #965 "prelude struct vs seam handle" question, resolved
to the handle by precedent.

**EOF semantics.** `io.readline`/`readall`/`readn` signal end-of-input by returning
`""` / a short read (never raising), which is what the streaming loop wants.
`input()`, being interactive, **raises** at EOF (Ctrl-D) like CPython. It raised a
catchable `RuntimeError` in the first cut (Zap had no `EOFError`); it now raises
`EOFError`, added in [[D-0215]].

**Keyword-capable (seam_sigs rows).** Each seam entry gets a `seam_sigs` row —
`io.reader(fd=…)`, `io.readline(reader=…)`/`readall`, `io.readn(reader=…, n=…)`,
`fs.lines(path=…)` — even the single-argument readers, so the whole `io`/`fs`
surface is uniformly keyword-capable ([[D-0204]], [[D-0213]]): Zap's call syntax is
Pythonic and some callers prefer named arguments. (`input` is the exception: it is
a global builtin, not a seam function, so it has no `seam_sigs` row — like
`print`.) The rows were added in the #969 follow-up PR after this decision merged.

**Deferred (documented follow-ups).** (1) Native `for line in file` — making a
stdlib handle participate in the iterator protocol ([[D-0048]]'s `__iter__`/
`__next__`) is a deeper integration than this slice; the read-ahead `readline`
loop covers the need meanwhile. (2) `sys.stdin`/`stdout`/`stderr` as stream
objects (the #965 nice-to-have). (3) ~~A real `EOFError` builtin exception, after
which `input()` switches to it from `RuntimeError`.~~ **Done** — [[D-0215]] / #1036.
Each remaining item is filed as its own issue; none has a worse workaround than
what ships here.

Relates to [[D-0056]] / #97 (the io/fs seam), [[D-0133]] (crypto streaming handle,
the opaque-handle precedent), [[D-0210]] (`str.splitlines`), [[D-0211]] (the #968
fs gaps this builds on), [[D-0204]] (seam kwargs), epic #966, and Discussion #965
(gap #3).

## D-0213 — every seam function gets a `seam_sigs` row, including single-argument ones

**Context.** [[D-0204]] made seam keyword-argument support opt-in per method (a
registry row in `zapc_syntax::seam_sigs`), migrating modules row-by-row. That left
the *authoring* question open: when a new seam function has only one argument, is a
row worth adding? #969 initially skipped the rows for its single-argument readers
(`io.readline`/`readall`, `fs.lines`) on a "nothing a keyword clarifies" rationale,
which was inconsistent with the rest of `io`/`fs` (every existing function —
`io.open`/`read`/`write`/even single-argument `close_fd`, `fs.read_file`,
`os.path_isabs` — already has a row).

**Decision.** **Every new seam function with at least one argument gets a
`seam_sigs` row, single-argument functions included.** Zap's call syntax is
Pythonic, and some developers simply prefer named arguments (`fs.read_file(path=…)`
reads as well as the positional form); a uniformly keyword-capable stdlib is worth
the one-line row. Only a **zero-argument** function has no row (there is nothing to
name — e.g. `fs.mkdtemp`, `time.monotonic`). This is the going-forward authoring
rule; it does not force an immediate back-fill of pre-D-0204 modules (that remains
the incremental migration D-0204 describes), but no *new* single-argument seam
function should ship without a row again.

**Scope.** Authoring convention only — no code or grammar change. The binder,
diagnostics (`ZAP4023`/`ZAP4025`), and the "a no-row method keeps legacy
positional-only behavior" migration mechanism are all unchanged from [[D-0204]].
Builtins (`print`, `input`, …) are **not** seam functions and remain out of
`seam_sigs`.

**Applied.** The #969 follow-up adds the missing rows (`io.reader`/`readline`/
`readall`/`readn`, `fs.lines`) and their `seam_kwargs` tests, and corrects
[[D-0212]]'s "positional by design" note. The `seam_sigs.rs` header documents the
rule so future contributors see it (`AGENTS.md` is immutable, so the convention
lives here and in that header).

Relates to [[D-0204]] (the seam kwargs framework this refines) and [[D-0212]] (the
#969 surface that prompted it).

## D-0214 — stdlib str: the remaining thin methods — translate / format_map / expandtabs (#1034 / epic #966)

**Context.** [[D-0210]] shipped the thin `str` method set but deferred
`translate`, `format_map`, and `expandtabs` as independent follow-ups. This
closes the tail of gap #2 (Discussion #965), under epic #966.

**Decision.** Add the three, Python-faithful and ASCII / byte-offset like the
rest of the set:
- `expandtabs([tabsize = 8]) -> str` — expand each `\t` to the next tab stop
  (column rounded up to a multiple of `tabsize`); `\n`/`\r` reset the column; a
  `tabsize` of 0 drops tabs. CPython `str.expandtabs`.
- `translate(table: dict[str, str]) -> str` — map each character (as a 1-char
  key) through `table`: an absent key keeps the character, a present key
  substitutes its value, and an empty value deletes the character. CPython
  `str.translate`.
- `format_map(mapping: dict[str, str]) -> str` — fill each `{name}` field from
  `mapping`; `{{`/`}}` are literal braces. CPython `str.format_map`.

**Deliberate divergences / v1 limits.**
- `translate` takes a **dict of 1-character string keys**, not CPython's
  ordinal-keyed table, so no `str.maketrans` step exists — a `dict[str, str]` is
  the natural Zap spelling and the thin-set's other methods are already
  character/byte oriented.
- `format_map` supports plain `{name}` substitution only; a conversion or
  format-spec (`!`/`:`) raises `ValueError`, left as a documented follow-up (it
  shares the field grammar with `format`/f-strings, #285). A missing field
  raises a catchable `KeyError` carrying the field name; a stray `}` or an
  unterminated `{` raises `ValueError` — matching CPython's error shape.

**Positional.** All three are `str` **methods**, not seam module functions, so
they sit outside the `seam_sigs` registry ([[D-0204]], [[D-0213]]) and take their
arguments positionally like the rest of the `str` surface.

**Tests.** Golden `str_translate` (tab expansion; translate replace / delete /
no-match; format_map substitution, literal braces, and the catchable KeyError /
ValueError); `error_codes::str_method_limits_are_rejected` pins the argument
limits (a non-dict argument → ZAP4024, wrong arity → ZAP4025); sema shape tests.

Relates to [[D-0210]] (the thin-str set this completes), epic #966, and
Discussion #965 (gap #2). `partition`/`rpartition` remain deferred to #1029 —
they need the seam tuple-return mechanism, which these three do not.

## D-0215 — `EOFError` builtin exception; `input()` raises it at EOF (#1036 / epic #966)

**Context.** [[D-0212]] shipped `input()`, which raises at end-of-input like
CPython, but Zap had no `EOFError`, so the first cut raised a catchable
`RuntimeError` as a stopgap — a visible divergence (CPython's `input()` raises
`EOFError` on Ctrl-D, a subclass of `Exception`, distinct from `RuntimeError`).
Deferred item (3) of [[D-0212]].

**Decision.** Add `EOFError` to the built-in exception hierarchy as a direct
subclass of `Exception` (CPython's placement: `EOFError < Exception`), assign it
the next stable runtime id `ZAP_EXC_EOF_ERROR = 17`, and switch `input()`'s EOF
raise to it. `except EOFError` and `except Exception` now catch end-of-input; an
unrelated `except ValueError` does not. The message is unchanged ("EOF when
reading a line").

**Wiring (the full set for a new builtin exception).** The id must agree across
every site that enumerates the hierarchy, or `except` matching silently drifts:
- `zaprt.c`: the `ZAP_EXC_*` enum value, and a `zap_exception_parent` case mapping
  it to `ZAP_EXC_EXCEPTION` (the `zap_exception_is_a` walker climbs that chain).
- `zapc_sema`: the `BUILTINS` list and the built-in-exception classifier, so
  `raise EOFError(...)` / `except EOFError` resolve.
- `zapc_ir`: `exception_type_id_name` maps the name to id 17 for codegen.
- `runtime/str.inc.c`: the CPython-interop `zap_py_exception_type_id` map (so a
  Python `EOFError` crossing the FFI boundary keeps its identity).
- `runtime/os_fs.inc.c`: `zap_input`'s raise site.

There is no type-id→name table to update: an uncaught exception prints only its
message ("Uncaught exception: …"), never a type name.

**Tests.** Golden `eoferror` (`raise EOFError` caught by name, by `except
Exception`, and NOT by `except ValueError`); the #969 `zap_cli` `input()` EOF
tests now assert a catchable `EOFError`; the full sema suite still passes with
`EOFError` in the builtin set.

Relates to [[D-0212]] (the `input()` surface that needed it), [[D-0048]] /
I#471 (the exception hierarchy + runtime ids), epic #966, and Discussion #965.

## D-0216 — stdlib fs: path matching — fnmatch / glob (#1033 / epic #966)

**Context.** [[D-0211]] deferred directory traversal and pattern matching. This
adds the matching half, gap #4's follow-up under epic #966. (Traversal
`fs.walk`/`scandir` stays #1032.)

**Decision.**
- `fs.fnmatch(name: str, pattern: str) -> bool` — whole-string shell-glob match:
  `*` (any run), `?` (any one byte), `[seq]` / `[!seq]` byte classes with `a-z`
  ranges. CPython `fnmatch.fnmatch` (ASCII / byte, case-sensitive).
- `fs.glob(root: str, pattern: str) -> list[str]` — paths under `root` matching
  the `/`-split glob `pattern`, returned **relative to `root`** and **sorted**.
  `*`/`?`/`[seq]` match within a path segment; `**` matches across directory
  levels. Dotfiles are skipped unless the segment itself starts with `.`
  (CPython `glob` rule).

**Design notes / v1 limits.**
- glob returns root-relative paths (not root-joined), so results are
  deterministic and composable; join with `os.path_join(root, p)` for a full
  path. Sorting makes the order stable across platforms (readdir order is
  unspecified).
- glob is a **self-contained** recursive runtime walk (opendir/readdir + stat),
  so it does **not** depend on the iterator-protocol traversal of #1032 — the two
  are independent. `**` does not descend through symlinked directories (matching
  CPython), which also makes a symlink cycle safe.
- A **trailing** `**` matches directories (by accumulated prefix), not files; the
  recursive idiom is `**/<pat>` (e.g. `**/*.zap`), whose trailing segment matches
  files at any depth. Neither entry raises: a bad pattern or an unreadable
  directory yields no match / `false`.
- Both are seam functions, so they carry `seam_sigs` rows ([[D-0213]]):
  `fs.fnmatch(name=…, pattern=…)`, `fs.glob(root=…, pattern=…)`.

**Tests.** Golden `glob_fnmatch` (fnmatch `*`/`?`/`[seq]`/`[!seq]`; single-level,
recursive `**`, and segment globs; the no-match case) over a mkdtemp tree; sema
shape + arity tests; seam-kwargs binding tests.

Relates to [[D-0211]] (the fs gaps this extends), [[D-0213]] (seam rows), epic
#966, and Discussion #965 (gap #4). `fs.walk`/`scandir`/`copytree` stays #1032.

## D-0217 — stdlib sys: standard streams as objects — stdin / stdout / stderr (#1035 / epic #966)

The shared stdin cursor and canonical output handles supersede the per-call
handle allocation described below. See [the sys stream decision](decisions/stdlib/1888-sys-streams.md).

**Context.** The standard streams were reachable only as raw fds
(`sys.stdin_fd`/`stdout_fd`/`stderr_fd` → 0/1/2, used with `io.*(fd, …)`). A
program could not pass "the output" around as a value or wrap stdin in the #969
buffered reader ergonomically. The #965 nice-to-have, deferred from [[D-0212]].

**Decision.** Add stream-object accessors on `sys`:
- `sys.stdin() -> reader` — a buffered reader over fd 0 (the #969 `io.reader`
  handle); read it with `io.readline`/`readall`/`readn` (and, once the iterator
  protocol covers stdlib handles, `for line in sys.stdin()`).
- `sys.stdout() -> writer`, `sys.stderr() -> writer` — opaque writer handles over
  fds 1 / 2.
- `sys.write(stream, data) -> int64` — write `data` to a writer, returning the
  bytes written (raises on an I/O error, via the existing `zap_io_write`).

The raw `sys.std*_fd()` accessors stay unchanged for code that wants the bare fd.

**Design notes.**
- The write verb lives on `sys` (`sys.write`), not `io`, to avoid colliding with
  the existing `io.write(fd, data)`; reading reuses the `io` reader verbs on the
  `sys.stdin()` handle. Both handle kinds are opaque `bytes` values (the #969 /
  crypto-handle pattern): the reader wraps the #969 reader state, the writer
  wraps just the fd (pointer-free, GC-traced).
- **Fresh per call, bind once.** Each accessor returns a new handle — no cached C
  static, which under the precise collector would be an unrooted GC pointer. Bind
  the result once (`auto out = sys.stdout()`) rather than re-fetching in a loop; a
  second `sys.stdin()` reader starts with an empty buffer and would not see bytes
  the first already read ahead.
- Positional, with a `seam_sigs` row for `sys.write(stream=…, data=…)`
  ([[D-0213]]); the zero-argument accessors take no row.

**Tests.** Golden `sys_streams` (writes to `sys.stdout()` via `sys.write`, pure
fd-1 output); driver `zap_cli` tests for `sys.stdin()` line reading over piped
stdin and `sys.stderr()` routing to fd 2; sema shape + arity and seam-kwargs
binding tests.

Relates to [[D-0212]] (the #969 reader this reuses), [[D-0056]] / #97 (the io
seam + the `std*_fd` accessors), [[D-0213]] (seam rows), epic #966, and
Discussion #965. Native `for line in sys.stdin()` awaits the iterator-protocol
work (#1031).

## D-0218 — stdlib str: partition / rpartition — the first tuple-returning str method (#1029 / epic #966)

**Context.** [[D-0210]] deferred `str.partition` / `rpartition` because a
hand-written `str`-method lowering had never returned a **tuple** before, and it
was unclear whether a str method could produce one cleanly. Last of the thin-str
deferrals; gap #2 under epic #966.

**Decision.** Add both, CPython-faithful and ASCII / byte-offset:
- `str.partition(sep) -> (str, str, str)` — split at the **first** occurrence of
  `sep` into `(head, sep, tail)`. When `sep` is absent: `(whole, "", "")`.
- `str.rpartition(sep) -> (str, str, str)` — split at the **last** occurrence.
  When `sep` is absent: `("", "", whole)` (CPython's asymmetry).
- An **empty separator** raises a catchable `ValueError` (CPython).

**The tuple return — no new mechanism needed.** The D-0049 anonymous-tuple
interner already lets a hand-written lowering build a tuple exactly as a tuple
literal does, and `process.run` (which returns `(int64, str, str)`) already
proves the module-function path. `partition` is simply the first *`str` method*
to use it: the runtime hands back a GC result object (`ZapStrPart`, three pointer
fields, precise-traced — the `ZapProc` pattern); `lower_str_method` reads its
three getters into an interned `(str, str, str)` tuple via `StructNew` +
`FieldSet`. So the "seam tuple-return enabler" that #1029/#1030 were waiting on
turned out to already exist — this PR just confirms it works from a str method,
and #1030 (`os.path_split`/`splitext`) can reuse the same path.

**Tests.** Golden `str_partition` (present / absent separator for both; the
asymmetric absent cases; destructuring `auto h, s, t = …`; the catchable
`ValueError`); `error_codes::str_method_limits_are_rejected` now pins the
argument limits (one str separator — arity → ZAP4025, non-str → ZAP4024) instead
of ZAP4080; a sema test of the destructured str-triple return.

Relates to [[D-0210]] (the thin-str set this completes), [[D-0049]] (the tuple
interner it reuses), [[D-0056]] / #97 (`process.run`, the tuple-return precedent),
epic #966, and Discussion #965 (gap #2). Clears the way for #1030
(`os.path_split` / `path_splitext`), which reuses the same tuple path.

## D-0219 — stdlib os.path: tuple-returning decomposition — path_split / path_splitext (#1030 / epic #966)

**Context.** [[D-0211]] deferred `os.path_split` / `os.path_splitext` on the
"tuple-return design", which [[D-0218]] then showed already exists (the D-0049
interner, proven by `process.run` and `str.partition`). This ships them, gap #4's
last decomposition piece under epic #966.

**Decision.** Both CPython `os.path`-faithful, returning a `(str, str)` tuple:
- `os.path_split(p) -> (head, tail)` — split at the last `/`. `posixpath.split`:
  `"/a/b/c" -> ("/a/b", "c")`, `"/a/b/" -> ("/a/b", "")`, `"c" -> ("", "c")`,
  `"/" -> ("/", "")`. The head's trailing separators are stripped unless the head
  is all separators.
- `os.path_splitext(p) -> (root, ext)` — split at the last `.` of the final
  component, with the leading-dot rule: `"/a/b.txt" -> ("/a/b", ".txt")`,
  `"/a/.bashrc" -> ("/a/.bashrc", "")`, `"a.b.c" -> ("a.b", ".c")`.

**Not `basename`/`dirname`.** `path_split` is deliberately **not**
`(path_dirname, path_basename)`: those existing helpers use POSIX-command
semantics (`basename("a/") -> "a"`, `dirname("c") -> "."`), whereas
`posixpath.split` wants `("a", "")` and `("", "c")`. So `path_split` is its own
exact-`split` implementation (two getters — head/tail — that the lowerer
assembles into the tuple via the D-0049 path, like `process.run`); `splitext` is
a matching pair of root/ext getters. Neither raises.

**Tests.** Golden `path_split` (trailing slash, no separator, root `/`, the
leading-dot and multi-dot `splitext` cases) — pure lexical, no filesystem, so
deterministic; sema shape + arity tests; seam-kwargs binding
(`os.path_split(path=…)`).

Relates to [[D-0211]] (the fs/os gaps this completes), [[D-0218]] / [[D-0049]]
(the tuple path it reuses), [[D-0213]] (seam rows), epic #966, and Discussion
#965 (gap #4). Only traversal (`fs.walk`/`scandir`/`copytree`, #1032) and the
iterator protocol (#1031) remain of the stdlib-gap follow-ups.

## D-0220 — stdlib list: mutation methods — extend / insert / remove / count / clear (#977 / epic #966)

**Context.** `list[T]` had only `append` and `sort`; the common in-place
mutations were missing (#965 L-cluster, under epic #966).

**Decision.** Add them, CPython-faithful and element-kind-generic:
- `xs.extend(other)` — append every element of another `list[T]`.
- `xs.insert(i, x)` — shift-insert `x` before index `i`, which saturates to
  `[0, len]` (a negative index counts from the end); never raises.
- `xs.remove(x)` — delete the first element equal to `x`; raise `ValueError`
  when none matches.
- `xs.count(x) -> int64` — the number of elements equal to `x`.
- `xs.clear()` — drop every element in place.

**By-value equality (remove / count).** Both scan the list comparing each
element to `x` through the same `==` path the `in` operator uses (#399) — numeric
joins, `str`/`bytes` by contents, a struct's `__eq__` — so they are
element-kind-generic with **no per-kind runtime**: the scan is lowered in-IR (the
`in` loop template). `insert`/`extend` reuse the typed `zap_list_insert_*` /
`zap_list_push_*` word paths (i64/ptr/f64); `clear` zeroes the freed slots so the
precise collector does not pin removed referents.

**Sema.** A `Ty::List` dispatch types these precisely (`count -> int64`, the rest
unit); `append`/`sort` and any other name keep the existing loose method fallback
the lowerer validates (D-0009), so no existing list-method behavior changes.

**Tests.** Golden `list_mutation` (all five over an `int` and a `str` list, so
the by-contents equality path is covered, plus the catchable `ValueError`); sema
shape + arity / element-type tests.

Relates to [[D-0049]] (the list value model), #399 (the `in` equality the scans
reuse), epic #966, and Discussion #965.

## D-0221 — stdlib datetime: date arithmetic, comparisons, weekday (#974 slice 1 / epic #966)

**Context.** `datetime` had timestamp↔civil conversion + format/parse (UTC +
host-local) but no arithmetic, comparisons, or field helpers (#965 gap #7). This
is the issue's own first slice — "date arithmetic + comparisons + `weekday` are
the cheap, high-value first slice"; the timezone database is the heavy,
correctness-critical piece, deferred to its own design-decision slice.

**Decision.** Add, over the existing naive whole-second `DateTime`:
- `datetime.add(dt, seconds) -> DateTime` — shift by a signed second count.
- `datetime.diff(a, b) -> int64` — `a - b` in seconds.
- `datetime.before(a, b)` / `after` / `equal` `-> bool`.
- `datetime.weekday(dt) -> int64` (Monday=0 … Sunday=6, Python),
  `datetime.isoweekday(dt) -> int64` (Monday=1 … Sunday=7),
  `datetime.day_of_year(dt) -> int64` (1..=366).

**UTC-timestamp domain.** `DateTime` is naive (no zone) and whole-second, so
arithmetic and comparisons go through the existing `zap_datetime_to_unix`
(`timegm`, UTC) and back — leap-year/overflow correct, and `add`/`diff`
round-trip exactly through the field getters. `weekday`/`day_of_year` recompose
the instant in UTC (`timegm`+`gmtime_r`, the same path `strftime`'s `%A`/`%j`
uses), so there is no hand-rolled civil calendar. `add`/`diff`/comparisons are
pure lowering over `to_unix`; only `weekday`/`day_of_year` add a runtime entry
point.

**Duration = int64 seconds.** Per the issue, rather than introduce a `timedelta`
type the duration is a plain `int64` second count (matching `DateTime`'s
resolution; `time`'s ns durations are a separate unit). A richer `timedelta` is
a possible future refinement.

**Deferred (their own follow-ups).** The **timezone database** (named zones /
`zoneinfo` / `astimezone` / fixed offsets — *bundle IANA tzdata vs rely on host*,
a design-decision) and offset-aware `isoformat`/RFC-3339; plus `replace(...)` and
separate `date`/`time` types.

**Tests.** Golden `datetime_arith` (fixed UTC timestamps → deterministic: format,
weekday/isoweekday/day_of_year incl. a 2020 leap day = 366, add-a-day, diff,
before/after/equal); sema shape + arity/type tests; seam-kwargs binding.

Relates to [[D-0056]] / #99 (the datetime seam), #338 (strftime/strptime),
[[D-0213]] (seam rows), epic #966, and Discussion #965 (gap #7).

## D-0222 — stdlib http: follow 3xx redirects by default (#987 / sub-epic #984 / epic #966)

**Context.** The `http` client (#104) issued exactly one request/response: a
caller that got a 301/302/307/308 had to read `Location` and re-request by hand,
and could not even resolve a relative `Location` before URL parsing landed
(#970). With `url.join` now available (RFC-3986 resolution), redirect following
is the natural next slice (#965 gap #9). Python `requests` follows redirects by
default (`allow_redirects`, max 30); Go exposes `http.Client.CheckRedirect`.

**Decision.** The client verbs `get`/`post`/`request` **follow 3xx redirects by
default**. The single-shot core (`zap_http_do_once`) is unchanged; a wrapper
(`zap_http_do`) loops:
- Follow `301/302/303/307/308` that carry a `Location`, up to a fixed cap of
  **10** hops; a 3xx without a usable `Location` is returned as-is; exceeding the
  cap raises a catchable `ValueError` ("too many redirects").
- Each `Location` (absolute or relative) is resolved against the current URL with
  `zap_url_join` — the same RFC-3986 §5.2 resolution as `url.join`.
- Method/body across a hop follow the browser/`requests` rules: **303 → GET**
  (body dropped); **301/302** downgrade only a **POST → GET** (body dropped),
  other methods preserved; **307/308** preserve method and body. A downgraded GET
  also suppresses a stale caller `Content-Type`.
- Two additive accessors expose the outcome: `http.final_url(resp) -> str` (the
  URL the final response came from — the last URL dialed, or the original when
  nothing was followed) and `http.redirects(resp) -> list[str]` (the resolved
  targets followed, in order; empty when none).

**Why default-on, fixed cap.** Zap's seam calling convention has no behavior-flag
keywords and `http` has no `Session`/config object, so `requests`-style
`allow_redirects=` / `max_redirects=` cannot ride on the call. Following by
default (the `requests` behavior) is the high-value 90%; a **configurable cap and
an opt-out** are deferred to a follow-up (they need a config surface `http` does
not yet have). No existing golden relied on a 3xx being returned unfollowed.

**GC safety.** The redirect loop performs several network round-trips, each with
netpoller parks (safepoints). Every URL followed is accumulated in malloc'd C
strings — never a GC object held across a park — and the GC `chain` list and
`final_url` are built only after the final response, where no further park
occurs, mirroring the existing "build GC results at the end" rule in the client
core. The method/body decision reads a status captured into a C local before any
later allocation. The `ZapHttpResp` handle gains two precise-GC pointer slots
(`final_url`, `chain`), set to `NULL` on every single-shot response.

**Tests.** Golden `http_redirect` (one-shot local server: `/start` → 302 with a
**relative** `Location: /final`, `/final` → 200; a single `http.get` must resolve
the relative target to the right ephemeral host:port to arrive — deterministic
output: status 200, body, redirect count 1); sema shape/arity/type tests;
seam-kwargs binding for the new accessors (D-0213 rows).

Relates to [[D-0056]] / #104 (the http seam), [[D-0197]] (#960 header
enumeration), #970 / D-0209 (`url.join`), [[D-0213]] (seam rows), sub-epic #984,
epic #966, and Discussion #965 (gap #9).

## D-0223 — stdlib io/fs: native `for line in file` via a prelude LineReader (#1031 / epic #966)

**Context.** #969 (D-0212) shipped a buffered reader (`io.reader`/`readline`/
`readall`/`readn`) and `fs.lines`, but the streaming idiom was an explicit
read-ahead `while` loop. Python's natural form is `for line in open(path):`. The
enabler flagged in Discussion #965 is making a **stdlib (seam) handle participate
in the D-0048 iterator protocol** — the reader handle is an opaque `bytes` value
shared with other handles (`http`/`crypto`), so it cannot itself be made iterable
without a distinct type threaded through the whole compiler.

**Decision.** Add a prelude reference struct **`LineReader { bytes _h }`** with
`__iter__(self) -> LineReader` and comma-ok `__next__(self) -> (str, bool)` whose
body calls `io.readline(self._h)` and reports `("", false)` at EOF — exactly the
way the prelude `Lock`/`Thread` wrap the `sync`/`threading` handles. Two seam
entry points build one:
- `io.lines(reader) -> LineReader` — wrap an existing `io.reader` handle;
- `fs.open_reader(path) -> LineReader` — open `path` read-only and wrap (composes
  the existing `io.open` + `io.reader` runtime entries in the lowering facet).

So `for line in fs.open_reader(path):` and `for line in io.lines(io.reader(fd)):`
stream a file a line at a time. Each line keeps its trailing newline (as
`io.readline` returns it); a blank line reads as `"\n"` and is preserved, since
`io.readline` returns `""` only at true EOF.

**Why a prelude wrapper, not a new core type.** The reader handle sharing the
opaque `bytes` type means the only way `for` can target it specifically is a
distinct type identity. Rather than introduce a new `Ty` variant threaded through
sema → IR → codegen plus a new `for`-loop driver (the invasive "hard part" the
issue flags), the wrapper struct reuses the **entire** existing D-0048 machinery
(`iterable_elem` over a `Named` struct's `__iter__`/`__next__`; the `drive_iteration`
lowering) with **zero** core type-system, lowering, or runtime-C change. The
construction mirrors `url.split` → `UrlParts` (`StructNew` + `FieldSet` in the
lowering facet). The raw `io.reader` / `io.readline` surface is unchanged; the
handle is not itself iterable (iterate it via `io.lines`). A *configurable* or
auto-closing file object is a possible future refinement.

**Prelude injection.** `LineReader` is injected (via `references_prelude`) for any
program that names the `io` module, `open_reader`, or the struct — `fs` already
triggers injection. Over-injection for an `io.read`-only program is harmless (the
unused struct emits no code), matching the existing `UrlParts`/`Stat` rationale.

**Tests.** Golden `for_line_in_file` (multi-line incl. a final unterminated line,
a preserved blank line, both entry points, early `break`, an empty file = zero
iterations, and nested iteration with independent readers — deterministic
output); sema iterability + arity tests; seam-kwargs binding for the new entries
(D-0213 rows).

Relates to [[D-0056]] / #97 (the io/fs seams), [[D-0212]] (#969 buffered reader),
D-0048 (the iterator protocol), [[D-0213]] (seam rows), epic #966, and Discussion
#965 (gap #8). The same wrapper pattern unblocks `fs.walk`/`scandir` (#1032).

## D-0224 — stdlib fs: directory traversal — scandir / walk / copytree (#1032 / epic #966)

**Context.** `fs` had only single-level `fs.listdir` (#968, D-0211) — no recursive
walk, no `scandir` (entries with their type, without a stat-per-entry), no
recursive copy. Build tools, installers and bundlers need all three (#965 gap).

**Decision.** Add three `fs` entries:
- `fs.scandir(path) -> list[DirEntry]` — one directory level; each entry is the
  prelude reference struct `DirEntry { str name; bool is_dir; bool is_file }`.
- `fs.walk(root) -> list[(str, list[str], list[str])]` — os.walk-shaped,
  top-down: `for (dirpath, dirs, files) in fs.walk(root)`.
- `fs.copytree(src, dst)` — recursive directory copy (shutil.copytree), merging
  into an existing `dst` (`dirs_exist_ok=True`), reusing the #968 file-copy +
  `mkdir` primitives.

**walk/scandir are eager lists, not lazy iterators.** `fs.walk` returns a
materialised `list` of os.walk tuples rather than a lazy generator. `for
(dirpath, dirs, files) in fs.walk(root)` then iterates a **list of tuples**,
which already supports tuple-destructuring targets — so no new core iteration
machinery was needed (the #1031 `LineReader` enabler is unrelated here). The cost
is that the whole tree is held in memory; a lazy walk is a possible future
refinement. The runtime builds the handle; the lowering enumerates it with a
count + indexed getters into the `list` (the `http.req_headers` pattern).
`DirEntry` is a **reference** struct so a `list[DirEntry]` holds heap pointers,
built one `StructNew` + `FieldSet` per entry — identical to how a tuple element
is built, so no value-struct-in-list question arises.

**Entries are sorted; symlinks followed for typing.** `scandir`/`walk` return
entries **sorted by name** (Go `filepath.WalkDir` order), a deliberate departure
from CPython's unordered `os.scandir`/`os.walk`, so output is deterministic
across filesystems (and goldens are stable). Entry type comes from `readdir`'s
`d_type` with a `stat` fallback on `DT_UNKNOWN`/`DT_LNK` (so `is_dir` follows a
symlink, like CPython's `DirEntry` default); `copytree` classifies with `stat`
and copies a symlink as its target's content (the #968 file-copy policy). An
unreadable **sub**directory in `walk` is skipped silently (os.walk's default
`onerror`); an unreadable **root** raises, as does a bad `scandir`/`copytree`
path.

**GC.** The handles (`ZapScan`, `ZapWalk`) are precise-GC objects over the
already-built `ZapList`s; the lists are assembled in the runtime C call with no
intervening safepoint (filesystem syscalls are not netpoller parks, and
allocation never collects mid-call), exactly as `zap_os_listdir` builds its
`list[str]`.

**Tests.** Golden `fs_traversal` (mixed directory → sorted `scandir` type flags;
top-down `walk` over a nested tree incl. an empty directory; `copytree` into a
new then an existing/merged dst; deterministic — the temp path is never printed;
cleanup via `rmtree`); sema field-access / tuple-destructuring / arity tests;
seam-kwargs binding (D-0213 rows). Symlink creation has no `fs` surface yet, so
the symlink policy is documented rather than golden-tested.

Relates to [[D-0056]] / #97 (the fs seam), [[D-0211]] (#968 filesystem gaps —
`fs.copy`/`makedirs`/`rmtree`, the `Stat` struct), [[D-0213]] (seam rows), epic
#966, and Discussion #965.

## D-0225 — stdlib datetime: timezone database — bundled IANA, aware `DateTime`, instant-based offsets (#1045 / #974 slice 2 / epic #966)

**Context.** `datetime` was UTC + host-local only (D-0056): no timezone
database, so cross-zone logic was impossible and offset-bearing timestamps could
not be rendered or parsed (#965 gap #7). This is the heavy, correctness-critical
piece deferred from #974's first slice ([[D-0221]]). The naive whole-second
`value struct DateTime` carried no zone.

**Decision — bundle IANA tzdata.** The IANA time-zone database is **bundled into
the toolchain** (a vendored, generated set of transition tables), not read from
the host's `/usr/share/zoneinfo`. Rationale: reproducible, self-contained
binaries that behave identically on Linux, macOS, musl and Windows (which has no
zoneinfo), with no host-tzdata-version skew. Binary size is accepted — LTO drops
the tables of zones a program never names, and a stale-tzdata refresh is a
mechanical regeneration step (below). This is the deliberate opposite of the
host-tzdata option, chosen for determinism over auto-currency.

**Decision — aware `DateTime` (offset + aware flag).** `DateTime` gains two
fields: `int64 offset` (seconds **east of UTC**; seconds, not minutes, so Asia/
Kolkata's historical LMT `+05:53:28` = 21208 and MMT `+05:21:10` = 19270 are
represented exactly) and `bool is_aware`. The civil fields
(`year…second`) are the **wall-clock in that offset**; the UTC instant is
`timegm(civil) − offset`. Naive constructors (`from_timestamp`/`now`/`parse`/
`strptime`) set `offset = 0, is_aware = false` — so existing behaviour is
byte-for-byte unchanged (a naive value formats without a zone suffix and
`%z`/`%Z` stay empty, per the Python naive/aware split and the frozen
`datetime_strftime` golden). The `*_local` constructors now set the host offset
at the instant and `is_aware = true`, which incidentally **fixes** the previously
lossy timestamp→local→timestamp round trip (naive-local `to_timestamp` used to
treat local wall-clock as UTC). All D-0221 arithmetic/comparisons generalise to
operate on the true instant (`timegm(civil) − offset`) and reduce exactly to the
old UTC math when `offset = 0`; `weekday`/`day_of_year` keep using the local
civil fields (Python semantics).

**Decision — offset is a pure function of `(zone, instant)`.** The load-bearing
invariant that avoids the classic pytz footgun. The user reported seeing
`Asia/Kolkata` resolve to `+05:53` instead of `+05:30` for an everyday date: that
`+05:53:28` is the zone's genuine **LMT** (Local Mean Time), the *first* entry in
its history (LMT → HMT `+05:53:20` → MMT `+05:21:10` → IST `+05:30`, with a WWII
`+06:30`). pytz surfaces it for modern dates only because
`datetime(…, tzinfo=pytz.timezone("Asia/Kolkata"))` applies the zone's *first*
offset with **no instant** to look up against (`tz.localize(dt)` is the correct
pytz call; stdlib `zoneinfo` has no such trap). Zap therefore never exposes a
"zone default offset": a zone handle is only a lookup key, and every offset is
materialised by **binary-searching the zone's transition table for the interval
containing the UTC instant**. A 2020 instant resolves to `+05:30`; a 1900 instant
to `+05:53:20` (HMT); a pre-1854 instant to `+05:53:28` (LMT). History is
preserved and still reachable *for the dates where it is real*, while modern
dates are correct by construction.

**Surface (Python `zoneinfo`/`datetime`, Go `time`).**
- `datetime.zone(name) -> TimeZone` — a named-zone handle; raises
  (catchable) if the name is not in the bundle (Python `ZoneInfoNotFoundError`).
- `datetime.fixed_offset(minutes) -> TimeZone` — a constant-offset zone
  (Python `timezone(timedelta(minutes=…))`); whole-minute offsets, stored as
  seconds.
- `datetime.astimezone(dt, tz) -> DateTime` — convert an instant into `tz`'s
  wall clock, attaching its offset (aware result). The one conversion path for
  both named and fixed zones.
- `datetime.isoformat(dt) -> str` — RFC-3339: `…±HH:MM` when aware (`+00:00`
  for a UTC-aware zero offset), bare civil ISO when naive (Python-faithful).
- `datetime.rfc3339(dt) -> str` — alias emphasising the offset-aware render.
- `datetime.rfc3339_parse(s) -> DateTime` — parse `…(Z|±HH:MM)`, producing an
  aware `DateTime` whose civil fields are the string's wall clock and whose
  offset is the parsed zone.
- `strftime`'s `%z`/`%Z` become meaningful once a value is aware (`%z` → the
  numeric offset, `%Z` → `UTC±HH:MM`; both still empty on a naive value, as
  before). Named-zone abbreviations (`IST`, `EST`) are **not** carried on the
  value, so `%Z` renders the numeric-UTC form — documented, not a silent wrong
  abbrev.

**`TimeZone` is a prelude struct.** `value struct TimeZone { str name; int64
offset; bool fixed }` ships in the built-in prelude alongside `DateTime` (gated
by the existing `"datetime"` needle). `fixed_offset` sets `fixed = true` and a
constant `offset`; `zone` sets `name` (validated) and defers the offset to the
instant-based lookup at `astimezone` time.

**Bundled data is generated, pre-expanded, and validated offline.** A committed
generator (`crates/codegen/tools/gen_tzdata.py`) parses TZif files into flat
`(transition_utc, offset_seconds, is_dst)` tables and **pre-expands the POSIX TZ
footer rule to year 2100**, so the runtime C contains *only a binary search* — no
TZif or POSIX-string parser runs at execution time (the parsing that could be
subtly wrong is done once, offline, and checked against the system `zdump`). The
generated `crates/codegen/src/runtime/tzdata_generated.inc.c` is committed and is
the sole build input; regeneration is a documented manual step, keeping the build
reproducible and tzdata-free. For an instant before a zone's first transition the
first (LMT) interval applies; after 2100, the last.

**Deferred.** Attaching a zone to a *naive wall-clock* in a named zone (Python's
`localize`/`fold` disambiguation across DST gaps/overlaps) is **not** built here:
`astimezone` converts an already-unambiguous instant, and offset-aware
parse/format are unambiguous. Named-zone abbreviations on the value, a `tzdata`
auto-refresh, and sub-second offsets are possible future refinements.

**Tests.** Golden `datetime_timezone` (fixed UTC instants + fixed offsets and a
vendored named zone, so output is deterministic against the *bundled* data, not
the host: `astimezone` across a fixed offset and across `Asia/Kolkata` at a
modern instant = `+05:30` and an early-20th-century instant = `+05:53`, aware
`isoformat`/`rfc3339` with `±HH:MM` and `+00:00`, `rfc3339_parse` round-trip,
`%z`/`%Z` on an aware value); sema shape/arity/type tests for the new surface;
seam-kwargs binding (D-0213 rows). The generator is validated against `zdump`
offline (not in CI, which has no network/tzdata guarantee).

Relates to [[D-0056]] / #99 (the datetime seam), [[D-0221]] (#974 slice 1 — the
arithmetic this builds on), #338 (strftime/strptime), [[D-0213]] (seam rows),
epic #966, and Discussion #965 (gap #7).

## D-0226 — stdlib datetime: `replace()` + separate `Date` / `Time` types (#1046 / #974 / epic #966)

**Context.** The last `datetime` gap from #974 (#965 gap #7): no `replace()` (a
copy of a `DateTime` with some fields changed — the everyday "same day at
midnight", "first of the month" operation), and no standalone date / time-of-day
values distinct from a full `DateTime`. Builds on [[D-0221]] (arithmetic) and
[[D-0225]] (the now-aware `DateTime`).

**Decision — `replace(dt, year=, month=, day=, hour=, minute=, second=)`.** A
copy of `dt` with the supplied civil fields overridden; the DateTime is the sole
positional argument and every field is an **optional keyword** (any subset, any
order). The **zone is preserved** — `offset` and `is_aware` ride through
untouched (Python's `replace` keeps `tzinfo`), so replacing the wall-clock fields
of an aware value keeps it aware at the same offset. It is a pure civil-field
substitution with **no range validation** (matching the lenient `parse` family —
`to_timestamp` normalises later via `timegm`), and lowers with no runtime call.

**Bespoke keyword binding — not the seam binder.** `replace`'s all-optional,
any-subset surface produces **interior holes** (`replace(dt, day=1)` omits
`year`/`month`), which the trailing-only seam binder ([[D-0204]]) rejects by
design. So `replace` is deliberately **absent from `seam_sigs`** and binds its
own keywords in the per-method `check`/`lower` (positional DateTime, the rest
keyword fields from a fixed set, rejecting unknown/duplicate/positional-field).
This is the concrete instance of the "interior optional needs a per-parameter
model" follow-up D-0204 flagged; rather than generalise the binder, one bespoke
method is simpler and contained.

**Decision — separate `Date` / `Time` value structs.** The prelude gains `Date {
year, month, day }` and `Time { hour, minute, second }` (naive civil values, no
zone), with:
- `datetime.date(year, month, day) -> Date` / `datetime.time(hour, minute,
  second) -> Time` — constructors (no range validation).
- `datetime.to_date(dt) -> Date` / `datetime.to_time(dt) -> Time` — the civil
  date / time-of-day of a `DateTime` (Python `dt.date()` / `dt.time()`).
- `datetime.combine(date, time) -> DateTime` — a naive `DateTime` (Python
  `datetime.combine`).
- `datetime.date_today() -> Date` — the current **local** calendar date.
- `datetime.isoformat(x)` is **overloaded** on the argument type: a `DateTime`
  renders RFC-3339 (offset suffix when aware, [[D-0225]]), a `Date` renders
  `YYYY-MM-DD` (`zap_date_isoformat`), a `Time` renders `HH:MM:SS`
  (`zap_time_isoformat`); lowering dispatches by the lowered struct id.
  `rfc3339` stays `DateTime`-only.

**Deferred.** Arithmetic / comparison / `weekday` directly on `Date`/`Time` (reuse
`DateTime` via `combine` for now), and `Time`-carried offsets. Field access
(`d.year`, `t.minute`) is free from the structs.

**Tests.** Golden `datetime_dates` (deterministic: `replace` overriding fields on
a naive and an aware value with the zone preserved; `Date`/`Time` construction +
overloaded `isoformat`; `to_date`/`to_time`; `combine` → `to_timestamp`); sema
type/arity tests incl. the interior-hole `replace(dt, day=1)` the seam binder
would reject; seam-kwargs binding for the rowed constructors (`date`/`time`/
`to_date`/`to_time`/`combine`). `date_today()` is host-local, so it is sema-only.

Relates to [[D-0056]] / #99 (the datetime seam), [[D-0221]] (#974 arithmetic),
[[D-0225]] (the aware `DateTime`), [[D-0204]] (the seam binder's trailing-only
limit this method works around), [[D-0213]] (seam rows), epic #966, and
Discussion #965 (gap #7).

## D-0227 — stdlib duration: a reconciled `Duration` type across `datetime` + `time` (#1047 / #974 / epic #966)

**Context.** The same concept — "a duration" — was an untyped `int64` in **two
units**: `time` modelled it as `int64` **nanoseconds** (clocks / sleep / the
`seconds`/`millis`/`micros`/`nanos` unit helpers), while `datetime`'s [[D-0221]]
`add`/`diff` used `int64` **whole seconds**. Nothing stopped a caller passing a
`time` ns duration into `datetime.add` (off by 10⁹) or vice-versa. #974 asked for
*either* a real `timedelta` type *or* a documented reconciled int64 convention;
slice 1 delivered neither.

**Decision — a real `Duration` value type.** A single int64 unit cannot serve
both domains cleanly (`time` needs nanosecond precision for clocks/sleep;
`datetime` is whole-second — a shared ns unit burdens `datetime.add` with
10⁹-scale magnitudes, a shared second unit strips `time` of its precision). So
durations become a **type**, not a convention:

```
@derive(Eq, Ord, Repr)
value struct Duration:
    int64 nanos          # Go time.Duration style — int64 ns, ±292-year range
    def __add__(self, Duration other) -> Duration   # + / -  (Duration op Duration)
    def __sub__(self, Duration other) -> Duration
    def __mul__(self, int64 k) -> Duration            # scalar scaling
```

Arithmetic and comparisons are real operators via the [[D-0047]] dunder protocol
(`+`/`-`/`*`, and `<`/`<=`/`==`/… from `@derive(Eq, Ord)`); `@derive(Repr)` gives
a debug `str`. `Duration` ships in the built-in prelude alongside `DateTime` —
the **first prelude struct to carry methods**, which the prelude parser + sema
handle like any struct. The unit now lives in the type, so the ns↔s mix-up is
impossible by construction.

**`time` moves to it.** `time.seconds(n)` / `millis` / `micros` / `nanos(n)` now
return a `Duration` (was `int64` ns); `time.to_seconds` / `to_millis` /
`to_micros` now take a `Duration` and return `float`. A new
`time.sleep_for(d: Duration)` sleeps a `Duration`. The low-level raw-number forms
stay for convenience — `time.sleep(seconds)` (Python float seconds),
`time.sleep_ns(ns)` (raw int) — and the clock readings `monotonic_ns` / `time_ns`
/ `monotonic` / `time` are unchanged (they are *timestamps*, not durations; a raw
ns delta becomes a `Duration` via `Duration(nanos=…)`).

**`datetime` moves to it.** `datetime.add(dt, delta: Duration) -> DateTime`
(parameter renamed from `seconds`) shifts by `delta.nanos / 1_000_000_000` whole
seconds (DateTime is whole-second; sub-second nanos truncate). `datetime.diff(a,
b) -> Duration` returns `(instant(a) − instant(b)) × 1_000_000_000` ns. Both are
**breaking** changes to the [[D-0221]] int-seconds API — fine pre-1.0, and the
point of the reconciliation.

**No new runtime / codegen.** `Duration` is a single-field value struct, so
construction/field-read and the dunder arithmetic lower as pure IR; the `time`
helpers reuse the existing `zap_time_*_to_ns` / `zap_time_ns_to_*` runtime
entries (wrapping/unwrapping the `nanos` field), and `datetime.add`/`diff` are
pure IR. No `zaprt.c` fragment or `declare_rt` change.

**Deferred.** A human-readable `Duration` formatter (Go-style `1h2m3s`) — `Repr`
(`Duration(nanos=…)`) and `time.to_seconds` cover debug/numeric rendering for
now. Letting the clock deltas return `Duration` directly is a possible follow-up.

**Tests.** Golden `duration` (deterministic: constructors → `nanos`, `+`/`-`/`*`,
comparisons, `to_seconds`; `datetime.add(dt, time.seconds(…))` and
`datetime.diff → Duration`); sema type/arity for the new surface + the dunder
arithmetic; seam-kwargs for the rowed helpers. Existing goldens `datetime_arith`,
`time_basic`, and the four `sleep_ns(time.…)` stress fixtures are updated to the
`Duration` surface.

Relates to [[D-0056]] / #99, [[D-0221]] (#974 arithmetic this reconciles),
[[D-0047]] (the operator-overloading protocol `Duration` uses), [[D-0225]] /
[[D-0226]] (the sibling #974 slices), [[D-0213]] (seam rows), epic #966, and
Discussion #965 (gap #7).

## D-0228 — stdlib datetime/time: deferred refinements — Duration formatting, Date/Time ops, sub-minute offsets (#1055 / #974 / epic #966)

**Context.** The four #974 slices ([[D-0221]]/[[D-0225]]/[[D-0226]]/[[D-0227]])
shipped the full checklist but deferred a handful of bounded refinements that
round out the types. This collects them; the heavier deferrals (naive-wall-clock
`fold` localization, named-zone `%Z` abbreviations, `Time`-carried offsets,
tzdata auto-refresh) remain their own future work (#1055 "Not in scope").

**Decision.**
- **`time.format(d) -> str`** — a human-readable `Duration` in Go
  `time.Duration.String()` style: `"0s"`, `"42ns"`, `"7.5us"`, `"250ms"`,
  `"1.5s"`, `"1m30.5s"`, `"1h1m1s"`, negatives with a leading `-`. ASCII `"us"`
  (not `"µs"`) for golden/terminal portability. One new runtime formatter
  `zap_duration_format`; replaces the debug `Repr` / bare `to_seconds` float for
  display.
- **`time.since(start_ns) -> Duration`** — `monotonic_ns() − start_ns` wrapped in
  a `Duration`, so the "elapsed since a saved reading" pattern is typed and
  composes with the operators. Pure IR (reuses `zap_time_monotonic_ns`).
- **`Date` / `Time` comparisons + field helpers** — `@derive(Eq, Ord)` on the
  prelude `Date` / `Time` structs (field-by-field = chronological for these
  layouts), plus `datetime.date_weekday(d)` / `date_isoweekday(d)` /
  `date_day_of_year(d)`, reusing the existing `zap_datetime_weekday` /
  `day_of_year` runtime over `(y, mo, d, 0, 0, 0)`.
- **Sub-minute UTC offsets in rendering** — `%z` / `%Z` / `isoformat` now emit the
  seconds when an offset is not a whole minute (a historical LMT/MMT): `%z` →
  `+055328`, `isoformat` → `+05:53:28`, `%Z` → `UTC+05:53:28` (matching CPython
  `zoneinfo`). Whole-minute offsets are unchanged.

**Tests.** Golden `datetime_refine` (deterministic: the `format` cases, the
Date/Time operators + helpers, and `Asia/Kolkata` 1900 = `+05:21:10` rendered to
the second vs a whole-minute fixed offset); sema type/arity + the derived
comparisons; seam-kwargs for the new 1-arg helpers. `time.since` is clock-based,
so it is sema-only.

Relates to [[D-0221]]/[[D-0225]]/[[D-0226]]/[[D-0227]] (the #974 slices this
refines), [[D-0047]] (the derived comparisons), [[D-0213]] (seam rows), epic
#966, and Discussion #965 (gap #7).

## D-0229 — http-client: per-request total-deadline `timeout`, and seam interior-optional defaults (#986 / epic #984)

**Context.** The HTTP client (`http.get`/`post`/`request`) had no per-request
timeout: a slow or hung server blocked the call forever ([[D-0056]] client,
[[D-0222]] redirects). `net` already has the machinery — a per-park read timeout
([[D-0056]]/I#485), a whole-operation read deadline (I#567), a bounded connect
(`zap_net_connect_impl` / `connect_ip_deadline`), and a catchable `TimeoutError`
(`zap_io_panic(-2, …)`) — but the client opened its own socket and passed `0/0`
(unbounded) to every dial and read. The open question was the **surface**, which
collides with the seam calling convention: [[D-0204]] binds keywords by declared
signature but **rejects an interior-optional hole**, so a new `timeout` could not
simply become a second trailing optional next to the existing optional `headers`
dict ([[D-0056]] #280) — `http.get(url, timeout=5000)` (headers omitted) would be
rejected. The sibling design issue (#1049, redirect policy) flagged the same
constraint and a possible sub-epic-wide `Session` object; the user's call for
#986 was **per-call `timeout=`** (a deadline is a property of the call, not the
socket — it must stay at the call site even once keep-alive #990 pools a shared
connection), with a `Session` default-timeout an additive later option.

**Decision.**
- **Semantics — a single total deadline, in milliseconds (`int64`).** `timeout`
  bounds the WHOLE call (connect + every read + every redirect hop) by ONE
  absolute monotonic deadline computed once at the start of `zap_http_do` and
  shared across hops (Go `http.Client{Timeout}`, not Python `requests`' per-park
  `(connect, read)` which never bounds total elapsed). `0` / omitted = unbounded
  (the pre-#986 behavior); a **negative** value is a `ValueError` (mirrors
  `net.set_read_timeout`); on expiry a blocked connect/read raises a catchable
  `TimeoutError` (the same `net` error, for a consistent surface). Milliseconds,
  not `requests`' float seconds, to match `net`'s existing timeout units and
  Zap's no-implicit-int→float rule. Separate connect/read knobs can be added
  later additively without breaking this. (Send is bounded by the OS socket
  buffer only — a request to a non-reading peer rarely blocks on write; a true
  send deadline would be a `net`-core change, out of scope here.)
- **Surface — a per-call `timeout` keyword** on `get`/`post`/`request`, lowering
  to new `_ht` runtime entry points (`zap_http_get_ht` / `post_ht` /
  `request_ht`), the `_h` twins plus a trailing `int64` ms deadline. Arities
  widen to `get` 1..=3, `post` 2..=4, `request` 3..=5; the trailing arg is the
  timeout.
- **Enabling mechanism — seam interior-optional defaults.** To let
  `http.get(url, timeout=5000)` bind with `headers` omitted (an interior hole),
  the seam binder ([[D-0204]]) gains per-parameter **defaults**: a new
  `SEAM_METHOD_DEFAULTS` table marks `http` `headers` with `SeamDefault::EmptyDict`,
  and both facets (`bind_seam_args` and its lowering twin `reorder_seam_args`)
  fill such a hole with the synthesized default (`{}`) instead of rejecting it.
  A parameter with no registered default still rejects an interior hole exactly
  as before, so no other module's binding changes. This is a small, reusable
  core extension — the natural home for future interior optionals — kept minimal
  (one default shape, the only one needed today).

**Tests.** Golden `http_client_timeout` (deterministic: in-time GET succeeds; a
stall server that reads but never replies makes a 50 ms `timeout` raise a caught
`TimeoutError`; a negative timeout raises `ValueError` before any dial); sema
arity for the widened `get`/`post`/`request` + `seam_kwargs` binding cases
(`timeout` alone with `headers` defaulted, `headers`+`timeout`, reordered
keywords, an over-arity reject, `bogus=` still rejected); `seam_sigs` unit tests
for the default table. The runtime deadline threading (connect + reads across
redirects) is exercised end-to-end by the golden under both collectors + arm64.

Relates to [[D-0056]] (http client), [[D-0222]] (redirect loop this threads the
deadline through), [[D-0204]]/[[D-0213]] (seam binder + rows this extends),
#1049 (sibling redirect-policy / `Session` design), #1057 (this surface
decision), epic #984, and Discussion #965 (gap #9).

## D-0230 — http-client: keep-alive connection pool + configurable redirect policy via `http.Client` (#990 / #1049 / epic #984)

**Context.** Two sub-epic #984 slices, decided and built together behind one
object. #990: every client call opened and tore down its own TCP/TLS connection
— no keep-alive reuse, a fresh handshake per request. #1049: redirect following
([[D-0222]]) was non-configurable (always on, fixed cap of 10), with no way to
cap, disable, or read a 3xx without following. Both wanted the same home — a
client/`Session` object — which #1049 flagged as a once-for-the-sub-epic
decision. The architecture split from #988 (zaplang-io/requests#2) applies:
transport/protocol lives in core `http`, so the pool and redirect policy are core
(the requests-style body sugar stays in `zaplang-io/requests`).

**Decision — `http.Client`, a method-bearing client with a per-host keep-alive
pool and a redirect policy.**
- **Surface.** `auto c = http.Client(max_redirects=10, follow=true, timeout=0)`
  then `c.get(url[, headers])` / `c.post(url, body[, headers])` /
  `c.request(method, url, body[, headers])` / `c.shutdown()`. `http.Client(...)`
  is the [[D-0202]] seam-ctor sugar over a prelude factory `__http_client`, which
  creates the pool and returns the prelude `HttpClient` struct (methods over the
  internal `http._pool_*` seam primitives, the `json._lex_*` layering). Spelled
  `shutdown()` not `close()` — `close` is a reserved word (channel close). The
  bare module verbs `http.get`/`post`/`request` are unchanged (one-shot, no
  pool); a `Client` is explicit opt-in. Per-call redirect/timeout overrides on
  `Client` methods are a deliberate fast-follow (client-level config for now).
- **Keep-alive (#990).** A `Client` pools idle connections keyed by
  scheme+host+port, reused across requests. A connection is pooled only when the
  response is fully framed AND keep-alive applies (HTTP/1.1 without `Connection:
  close`, or HTTP/1.0 with `Connection: keep-alive`); a pooled connection the peer
  has closed is detected (EOF before any byte) and retried once on a fresh dial.
  Works over `http://` (net) and `https://` (TLS). The pool is NON-GC malloc
  memory addressed by an int64 handle — a stable address never moved by precise
  Immix, safe to hold across parks — freed by `shutdown()`; `pthread_mutex`-guarded
  for list ops only (never across I/O), so a `Client` is safe to share across
  coroutines. A small default max-idle (8).
- **Single-response framing (prerequisite).** Reuse requires reading exactly one
  response, so the pooled path frames the body by `Content-Length` or decodes
  `Transfer-Encoding: chunked` (replacing the one-shot read-to-EOF, which stays
  for the bare verbs' `Connection: close`). The binary-body contract (#988
  verification) carries through.
- **Redirect policy (#1049).** `follow` (requests' `allow_redirects`) and
  `max_redirects` (the cap) are `Client` config: `follow=false` returns the 3xx
  as-is (empty `http.redirects`); exceeding `max_redirects` raises a catchable
  `ValueError` (kept from [[D-0222]], not Go's return-last-response), with a
  negative cap also a `ValueError`. The default-on, cap-10 behavior of D-0222 is
  the `http.Client()` default.

**Tests.** Goldens `http_client_keepalive` (a single-accept raw-net server serving
two requests on one socket — reuse proven by the second GET succeeding),
`http_client_chunked` (a two-chunk body decodes to `"foobar"`),
`http_client_redirect` (`follow=false` returns the 302 unfollowed;
`max_redirects=0` raises a caught `ValueError`); sema arity for the internal
`http._pool_*` primitives; the prelude parses + a full `http.Client` program
sema-checks on the host. The end-to-end pool/framing/TLS runs under both
collectors + arm64 on CI.

Relates to [[D-0056]] (http client), [[D-0222]] (redirect following this makes
configurable), [[D-0229]] (the per-request `timeout` the `Client` carries as a
default), [[D-0202]] (seam-ctor sugar for `http.Client`), [[D-0204]] (seam
binder), #988 / zaplang-io/requests#2 (the core-vs-requests split), epic #984,
and Discussion #965 (gap #9).

## D-0231 — http-client: cookie primitives — `http.headers` + `http.parse_set_cookie`; jar in `requests` (#989 / epic #984)

**Context.** #989 (the last #984 slice) wanted cookies: parse `Set-Cookie`, send
`Cookie`, and a session jar. The jar — persistence + RFC-6265 domain/path/Secure/
expiry matching + automatic `Cookie` injection — is exactly the stateful,
policy-laden ergonomics the #988 split (zaplang-io/requests#2) assigns to
`requests`, not core `http`. Core's job is the protocol primitives. Reading
cookies off a response also exposed a real core gap: the client had only the
single-value `http.header(resp, name)`, no way to see multiple `Set-Cookie`
lines (the server side already had `http.req_headers` enumeration).

**Decision — core ships two primitives; the jar goes to `requests`.**
- **`http.headers(resp) -> list[(str, str)]`** — the client twin of
  `http.req_headers` ([[D-0197]]): enumerate the response header block as
  received, in order, duplicates preserved, so every `Set-Cookie` is visible
  (single-value by-name lookup stays `http.header`). Assembled in lowering via
  `zap_http_resp_header_{count,name,val}` (the `req_headers` pattern). Useful
  beyond cookies.
- **`http.parse_set_cookie(value) -> Cookie`** — parse one `Set-Cookie` value
  into the prelude `Cookie` **value struct** (`name`, `value`, `domain`, `path`,
  `expires`, `max_age`, `secure`, `http_only`, `same_site`). Pure string parsing
  (Python puts `http.cookies` parsing in the stdlib); the first `name=value` pair
  is the cookie, the rest `;`-separated attributes. Absent → empty / `max_age`
  `-1` / false; `expires` is the raw HTTP-date string (the jar parses it with
  `datetime`). Built in lowering (`StructNew` + one `zap_http_cookie_<field>`
  getter per field — the `url.split` / `UrlParts` pattern, D-0209; the two bool
  flags are C `int64` 0/1 normalized to the struct's `bool`).
- **The jar lives in `zaplang-io/requests`** (zaplang-io/requests#3): a cookie jar
  on `requests.Session` that persists across requests and matches by
  domain/path/Secure/expiry, built on these two primitives — no further core
  change (Python's `requests` owns the automatic jar the same way).

**Tests.** Golden `http_cookies` (a server sets two `Set-Cookie` headers + a body;
the client enumerates `http.headers`, parses each cookie, and prints
name/value + Secure/HttpOnly); sema arity + `seam_kwargs` for `headers` /
`parse_set_cookie`; the prelude parses + a program using `http.headers` and all
nine `Cookie` fields sema-checks on the host. The runtime parsing + enumeration
run end-to-end on CI.

Relates to [[D-0197]] (`req_headers`, the enumeration pattern), [[D-0209]]
(`url.split` / `UrlParts`, the struct-build pattern), [[D-0056]] (http client),
#988 / zaplang-io/requests#2 (the core-vs-requests split), zaplang-io/requests#3
(the jar), epic #984, and Discussion #965 (gap #9).

## D-0232 — stdlib `uuid`: a prelude `Uuid` value struct + RFC 4122/9562 generators (#975 / epic #966)

**Context.** Zap had no UUIDs — request IDs, DB primary keys, idempotency and
correlation keys are pervasive in service/web code, and without a module everyone
would re-implement the version/variant bit-twiddling and `8-4-4-4-12` formatting
(badly). `crypto.random_bytes` already provides OS-CSPRNG entropy and crypto's
MD5/SHA-1 contexts already exist. Discussion #965 (gap #8) requested the module;
the open question was the value *shape*.

**Decision — a prelude `Uuid` value struct with Go-style accessor methods.**
- **Shape.** `Uuid` is a `value struct { bytes raw }` shipped in `PRELUDE_SRC`
  (the `KeyInfo`/`Stat` pattern), injected for any program that names the `uuid`
  module or the struct. Being a value struct it **auto-derives structural Eq +
  Hash** ([[D-0139]]), so `==`/`!=` and `dict`/`set` key use work by byte content
  — the natural ergonomics a bare-`str` API would lose. Chosen over `str`-returning
  helpers (which would re-parse on every accessor and give no type safety).
- **Accessors.** `str`/`bytes` are type keywords and so cannot be member names
  (the parser's `.name` position takes an ordinary identifier). The canonical
  `8-4-4-4-12` lowercase form is therefore the **Display protocol** ([[D-0124]]):
  `str(u)` / `print(u)` / f-strings. The rest are methods, matching Go's
  `google/uuid`: `u.hex()` (32 hex, no hyphens), `u.urn()` (`urn:uuid:…`),
  `u.to_bytes()` (the 16 raw bytes), `u.version()` / `u.variant()` (`int64`;
  variant 0=NCS, 1=RFC 4122, 2=Microsoft, 3=future).
- **Generators (all randomness via the OS CSPRNG).** `uuid.uuid4()` (random),
  `uuid.uuid7()` (RFC 9562, 48-bit unix-ms + random — time-ordered, for DB keys),
  `uuid.uuid1()` (RFC 4122 v1; 100-ns Gregorian timestamp, random 14-bit
  clock-seq, and a **random 48-bit node with the multicast/local bit set** per
  §4.5 so no hardware MAC is ever disclosed), `uuid.uuid3(ns, name)` (MD5) /
  `uuid.uuid5(ns, name)` (SHA-1) over a `Uuid` namespace, `uuid.parse(s)`
  (canonical / `urn:uuid:` / braced / bare-32-hex; raises `ValueError`
  otherwise), `uuid.nil()` / `uuid.max()`, and the RFC 4122 Appendix C namespace
  constants `uuid.namespace_dns/url/oid/x500()`.
- **Runtime reuse.** `runtime/uuid.inc.c` is `#include`d after `crypto.inc.c` and
  reuses its static CSPRNG (`zap_crypto_fill_random`) and MD5/SHA-1 hash contexts
  — no second copy of any primitive.
- **Keywords.** `uuid3`/`uuid5` (`ns`, `name`) and `parse` (`s`) are
  keyword-capable ([[D-0204]]/[[D-0213]] `seam_sigs` rows + `seam_kwargs` tests);
  the zero-argument generators/constants take no row.

**Tests.** Golden `uuid_basic` (nil/max/namespace constants exact, the Python
documented NAMESPACE_DNS + `python.org` v3/v5 vectors, parse round-trips across
all surface forms, the version/variant nibbles, uuid4/7/1 shape + a parse→Eq
round-trip, NanoID lengths + a deterministic single-char alphabet); sema
type/arity for every function + the accessors + Eq/Hash key use; `seam_kwargs`
binding for `uuid3`/`uuid5`/`parse`; the prelude parses and a full program
sema-checks and lowers to ZIR on the host. The end-to-end runtime (values,
collectors, arm64) runs on CI.

Relates to [[D-0139]] (value-struct auto Eq/Hash), [[D-0124]] (Display protocol),
[[D-0126]] (`KeyInfo`, the prelude value-struct-from-runtime pattern), [[D-0204]]
/ [[D-0213]] (the seam binder + the one-row-per-arg rule), [[D-0233]] (NanoID),
and Discussion #965 (gap #8).

## D-0233 — stdlib `uuid`: NanoID folded into the `uuid` module, positional (#975 / epic #966)

**Context.** #975 also asked for NanoID (a compact, URL-safe random ID; ai/nanoid
semantics). Two sub-questions: which module it lives in, and how its three call
forms bind.

**Decision — `uuid.nanoid(...)`, positional.**
- **Placement.** NanoID lives *in* the `uuid` module as `uuid.nanoid`, not a
  separate `nanoid` module (maintainer's call: one fewer module for a related
  "give me a short unique id" need).
- **Surface (ai/nanoid semantics).** `uuid.nanoid()` → 21 chars from the default
  URL-safe alphabet (the ai/nanoid `urlAlphabet`); `uuid.nanoid(size)` → `size`
  chars, default alphabet; `uuid.nanoid(alphabet, size)` → custom alphabet +
  size. Uniformity is masked rejection sampling over the OS CSPRNG. A negative
  `size` or an alphabet length outside `1..256` raises `ValueError`; `size == 0`
  yields `""`.
- **Positional (not keyword-capable).** The single-argument form binds `size`
  while the first of the two-argument form binds `alphabet` — a parameter *shift*
  the positional seam keyword binder ([[D-0204]]) cannot express — so `nanoid`
  has **no `seam_sigs` row** and is dispatched by arity + argument type in the
  check/lower facets. This is the deliberate exception to the [[D-0213]]
  one-row-per-arg rule, recorded here.

Relates to [[D-0232]] (the `uuid` module it joins), [[D-0204]] / [[D-0213]] (the
seam binder + the rule this is the exception to), and Discussion #965 (gap #8).

## D-0234 — stdlib `math`: everyday scalar functions — int math, hyperbolics, classify/compose, reductions (#973 / epic #966)

**Context.** `math` shipped the elementary libm set (`sqrt`/`exp`/`log`/trig/
`floor`/`ceil`/… + `pi`/`e`/`tau`/`inf`/`nan`, with the #505 array-mapped
variants) but was missing ~40 everyday functions that show up in ordinary code
and tests, not just scientific work (Discussion #965, gap #6). All are
libm/one-liners; the work was wiring them through the three seam facets
(sema check → ir lowering → codegen `declare_rt` + the `math_random.inc.c`
runtime fragment) and the `seam_sigs` + `seam_kwargs` calling-convention
registry.

**Decision — add the full set, in one PR.**
- **Integer math → `int`.** `gcd(a, b)`, `lcm(a, b)`, `factorial(n)`,
  `comb(n, k)`, `perm(n, k)`, `isqrt(n)`. These take integer arguments and
  return `int`; a `float` argument is a type error (`ZAP4024`). `gcd`/`lcm`
  operate on the *magnitudes* and are non-negative (`gcd(0, 0) == 0`,
  `lcm(·, 0) == 0`), matching Python 3.9+.
- **Angles / hyperbolics / accurate variants / special functions → `float64`.**
  `degrees`/`radians`; `sinh`/`cosh`/`tanh`/`asinh`/`acosh`/`atanh`;
  `expm1`/`log1p`/`exp2`/`cbrt`; and `gamma`/`lgamma`/`erf`/`erfc` (`gamma` is
  libm `tgamma`; `lgamma` returns `ln|Γ|`, matching CPython). Like the existing
  elementary set, a domain error yields `NaN`/`inf` (libm) rather than raising —
  `sinh` etc. stay consistent with `sqrt(-1.0)`. These are scalar-only (no array
  mapping is wired, so an `array` argument is rejected cleanly in lowering).
- **Classify / compare / compose.** `isfinite(x)` and
  `isclose(a, b, rel_tol=1e-9, abs_tol=0.0)` → `bool`;
  `copysign(x, y)`/`nextafter(x, y)`/`remainder(x, y)`/`ldexp(x, i)` → `float64`;
  and the tuple-returning `modf(x)` → `(float, float)` (fractional, integer
  parts) and `frexp(x)` → `(float, int)` (mantissa in `[0.5, 1)`, exponent).
- **List reductions.** `prod`/`sumprod` are **element-typed** — an `int` list
  yields `int`, a `float64` list `float64` (dispatched on the element kind, like
  `bisect`); `fsum`/`dist` take `float64` list(s) and return `float64`. `fsum`
  uses Shewchuk exact summation (CPython `math.fsum`), so e.g. `[0.1]*10` sums to
  exactly `1.0` and `[1e100, 1, -1e100, -1]` to `0.0`. `dist`/`sumprod` raise
  `ValueError` on a length mismatch.

**`floor`/`ceil` stay `float64` (not Python's `int`).** The scalar form and the
#505 array-mapped form keep a single return type, and changing the scalar form
would be a breaking change; `int(math.floor(x))` provides the integer when
wanted. (`trunc` already existed and is unchanged.)

**Overflow / domain policy.** A fixed-width-`int` result that cannot be
represented raises a catchable `ArithmeticError` (`lcm`, `factorial` for `n > 20`,
`comb`/`perm`); a domain violation raises a catchable `ValueError`
(`factorial`/`isqrt`/`comb`/`perm` on a negative argument, `isclose` on a
negative tolerance, `dist`/`sumprod` on a length mismatch). This matches the rest
of the stdlib (`array`, `crypto`, …), which raise catchable errors rather than
aborting. `comb` is computed exactly in `uint64` with gcd-reduction so the
running coefficient never exceeds the final value — no spurious overflow when the
result fits. `prod`/`sumprod` on an `int` list *wrap* on overflow, matching the
`*`/`+` operators on `int`. The integer-math and reduction lowerings route
through `throwing_call` so the raises are catchable in `try`/`except` ([[D-0007]]).

**`isclose` keyword tolerances.** `rel_tol`/`abs_tol` are optional keyword
arguments with defaults, expressed in the seam registry. `rel_tol` sits before
the trailing `abs_tol`, so it is an *interior* optional ([[D-0204]] / #986): the
`SeamDefault` mechanism is generalized from the single `EmptyDict` shape to also
carry a **float literal** (`SeamDefault::Float("1e-9")`), so
`isclose(a, b, abs_tol=0.1)` binds with `rel_tol` filled from its default.

**Positional vs keyword.** Every new function with ≥1 argument has a `seam_sigs`
row ([[D-0213]]) with Python-conventional parameter names, so all are
keyword-capable (`gcd(a=…, b=…)`, `copysign(x=…, y=…)`, `isclose(…, abs_tol=…)`).

**Tests.** Golden `math_scalar_fns` (exact integer results incl. `gcd(0,0)`,
`factorial(0/5/20)`, `comb`/`perm` identities + `k>n`, `isqrt` boundaries; exact
float results for `modf`/`frexp`/`ldexp`/`remainder`/`copysign`/`nextafter`/
`exp2`; `fsum` of sequences that defeat naive summation; `dist`; isclose
semantics incl. `inf`/`nan`/tiny/huge; and the raising paths via `try`/`except`),
with the irrational / round-trip cases asserted through `math.isclose` so the
golden is platform-deterministic; sema type/arity for every function + the
float-argument rejection; `seam_kwargs` binding incl. `isclose`'s interior
default and unknown-keyword rejection; and a ZIR lowering test asserting the
element-typed reductions and tuple decompositions dispatch to the right runtime
symbols. The end-to-end runtime (values, both collectors, arm64) runs on CI.

Relates to [[D-0056]] (the `math` module), [[D-0168]] (#505 array-mapped
variants, kept consistent), [[D-0196]] (`math.fma`), [[D-0204]] / [[D-0213]]
(the seam binder + the one-row-per-arg rule), [[D-0007]] (catchable runtime
faults), [[D-0219]] (the tuple-returning `os.path_split` build pattern), and
Discussion #965 (gap #6).

---

## D-0235 — `dict`/`set` iteration order is unspecified (no insertion-order guarantee) (#1066)

**Status: Locked.**

**Context.** #1064 seeded the `dict`/`set` string-key hash (wyhash) per process,
which — because Zap iterates these in hash-slot order — makes the iteration (and
therefore `print`/`repr`/`str`/f-string) order of a str/bytes-keyed `dict`/`set`
**vary across processes**. #1066 asked whether Zap should adopt Python's
insertion-ordered `dict` so that order (and `repr`) is deterministic regardless
of the seed.

**Decision — no. `dict`/`set` iteration order is explicitly unspecified.** A map,
by definition, guarantees no ordering, and programs should not depend on dict key
order. Zap follows the mainstream: **Go** (`map` iteration is deliberately
randomized, per-range), **Rust** (`HashMap`, randomized seed), and **Java**
(`HashMap`, bucket order). **Python's insertion-ordered `dict` is the outlier**,
and even Python's `set` is unordered. So:

- `for k in d`, `.keys()`/`.values()`/`.items()`, and the `Display`/`repr`
  rendering of a `dict`/`set` iterate in an **unspecified** order.
- For str/bytes keys that order is **seed-dependent across processes** (#1064);
  within a single run it is stable. Integer-keyed order is stable across runs
  (the integer hash is unseeded) but is still "slot order", not insertion order,
  and is equally unspecified.
- **Deterministic output** is obtained by sorting the keys, or by using the
  insertion-ordered **`oset`** (#983) — the opt-in analog of Python's
  `OrderedDict` / Java's `LinkedHashMap` / Rust's `indexmap`. An ordered *dict*
  variant may be added later if a concrete need appears; it is not the default
  `dict`.

**Consequence for tests/docs.** A golden/doctest must never print a multi-entry
str-keyed `dict`/`set` and assert a fixed order (it flakes under the seed);
precedent: `tests/golden/repr_containers.zap` was reduced to a single-entry dict
when #1064 landed. Recorded in [[PYTHON_DIFFERENCES]] (Part B, Statements) and
`CHANGELOG.md`.

Relates to [[D-0056]] (collections; "iteration is hash order"), #1064 (the
seeded wyhash string-key hash that surfaced this), and #983 (`oset`, the ordered
opt-in). The #1064 seed-domain semantics (fork / exec / multiprocessing) are a
separate decision.

## D-0236 — `heap[T]` ergonomics: heapify, heapreplace/heappushpop, nlargest/nsmallest, and where `key=`/max-heap live (#978 / epic #966)

**Status: Locked.**

The [heap parity decision](decisions/stdlib/1873-heap-parity.md) extends
this design to general iterables, tuple ordering, and lazy merge.

**Context.** Zap already ships a generic `Comparable`-bound built-in `heap[T]`
min-heap ([[D-0057]]) with `push`/`pop`/`peek`/`len` and priority-order
iteration, plus a max-heap via `heap[T](cmp="max")`. #978 (basis: Discussion
#965 gap #12) adds the remaining Python-`heapq` / Go-`container/heap` ergonomic
surface. Two questions were explicitly left open in the issue's Notes: the
`pop`/`peek` ordering semantics, and whether `key=`/max-heap are in scope. Both
are resolved here.

**Decision — add the full ergonomic surface in one shape that stays congruent
with both Python and Zap's existing *object* model** (`heap[T]` is a type with
methods, not a `heapq`-style module of free functions over a list):

1. **O(n) heapify is a construction form:** `heap[T](xs)` /
   `heap[T](xs, cmp="max")` builds a heap from an existing `list[T]` in O(n)
   (Floyd), the Zap spelling of `heapq.heapify`. (Zap's heap is its own type, so
   "heapify a list in place" becomes "build a `heap[T]` from a list".) The one
   positional argument is the items list; `cmp` stays the only keyword.
2. **`heapreplace` / `heappushpop` are methods:** `h.replace(x) -> T` pops the
   current root **then** pushes `x` (may return an item smaller than `x`;
   requires a non-empty heap, aborting on empty like `pop`); `h.pushpop(x) -> T`
   pushes `x` **then** pops (returns the higher-priority of `{x} ∪ heap`, is a
   no-op returning `x` when `x` already outranks the root, and is defined on the
   empty heap). The strict `root < x` test matches CPython's `heapq`, so the two
   differ exactly when `x` would become the new root.
3. **`nlargest` / `nsmallest` are free functions under the `heap` namespace:**
   `heap.nlargest(n, iterable[, key])` / `heap.nsmallest(n, iterable[, key])`
   return a `list[T]` (largest-first / smallest-first). This mirrors Python,
   where the top-K helpers live in the `heapq` module rather than on a heap
   object; `heap.` (the type keyword used as a namespace) is the closest Zap
   spelling to `heapq.`. `n` is clamped to `[0, len]` (a negative or oversize
   `n` is not an error, per Python). They never mutate the iterable.

**`key=` and max-heap scope (the issue's open question) — resolved:**

- **Max-heap ordering is the `cmp="min"/"max"` flag on the object** ([[D-0057]],
  already shipped). Python's public `heapq` has no clean max-heap object, so this
  is Zap's congruent answer and it is kept as-is.
- **`key=` is a selector on `nlargest`/`nsmallest` only** — a first-class
  `fn(T) -> K` that maps each element to an orderable key `K`; the elements are
  returned (not the keys), ordered by key. This is exactly Python's
  `heapq.nlargest(n, it, key=…)`. Keyed top-K is **stable**: among equal keys the
  earlier input element wins (an original-index tiebreak that is not flipped by
  the min/max direction).
- **`key=` is deliberately NOT added to the `heap[T]` object.** Ordering stored
  elements by a derived key would require the heap to carry arbitrary (ptr /
  struct) elements ordered through a key — exactly the struct/ptr-element heap
  support [[D-0057]] deferred — so it stays a documented follow-up. The heap
  object's ordering knob remains `cmp=`.

**`pop`/`peek` ordering (the issue's other open question) — confirmed as
[[D-0057]]:** the root is the highest-priority element (the minimum by default,
the maximum under `cmp="max"`); `peek` reads it without removing it, `pop`
removes and returns it, and priority-order iteration (`for x in h`) yields a
non-destructive root-first snapshot. Unchanged; locked.

**Element types.** The orderable element kinds are those `heap[T]` already
admits: integer widths, `bool`, `char`, tier-1 `enum` (by discriminant), `str`
(byte-wise), and `float64` (#800 total order, NaN greatest). `nlargest`/
`nsmallest` **without** a `key=` require such an element; **with** a `key=` the
element type is unconstrained and the key's result type must be orderable. A
struct/tuple/nested-collection element without a key is rejected (the same rule
as `heap[T]` construction).

**Implementation.** New runtime entry points (`zap_heap_from_list`,
`zap_heap_replace_{i64,ptr,f64}`, `zap_heap_pushpop_{i64,ptr,f64}`,
`zap_heap_topk`, `zap_heap_topk_keyed`) reuse the existing binary-heap core (sift
up/down, the `dir`-flipped comparator) — no new ordering model. The `key=`
selector is evaluated **in lowering** (a loop that calls the closure per element
and builds a parallel key list), so the runtime never calls back into Zap; the
keyed top-K orders `(key, element, index)` triples and returns the elements.

**Seam.** `heap.nlargest`/`nsmallest` are seam module functions with the declared
parameter list `(n, iterable, key)` ([[D-0204]]/D-0213 — all three
keyword-capable; `n` and `iterable` are the naturally positional count + sequence
and `key` the trailing optional selector). Recorded in
`crates/syntax/src/seam_sigs.rs` with `crates/sema/tests/seam_kwargs.rs` cases.

Relates to [[D-0057]] (the base `heap[T]`), [[D-0067]] (first-class function
values, used for `key=`), #800 (`float64` heaps), and #983 (`bisect`, the sibling
`Comparable`-list helper). No grammar change — these are functions and methods.

## D-0237 — `process` subprocess ergonomics: `run` options, `check_run`, `run_shell`, and a streaming `Popen` handle (#976 / epic #966)

**Status: Locked.**

**Context.** `process.run(argv: list[str]) -> (int, str, str)` ([[D-0056]])
spawns (posix_spawn / CreateProcess, no fork), captures stdout/stderr into temp
files (so there is no pipe-buffer deadlock), and waits. It had no control over
the environment, working directory, stdin, a timeout, or capture, and no way to
stream a long-running child's output. #976 (basis: Discussion #965 gap #10) adds
the Python-`subprocess` / Go-`os/exec` ergonomics around it. The issue itself
splits the work into a cheaper options slice and a larger streaming slice; both
land here (one PR, maintainer's call).

**Decision — blocking capture gains keyword options, two sibling verbs, and a
streaming handle, keeping the deadlock-free temp-file model for all capture.**

1. **Options on `run`** (keyword-bound via the seam registry, [[D-0204]]):
   `process.run(cmd, env={}, cwd="", timeout=0.0, input="",
   capture_output=True, merge_stderr=False) -> (int, str, str)`.
   - **`env`** *overrides/augments* the inherited environment (empty = inherit
     unchanged); it does **not** fully replace it. This diverges from Python
     (`env=` replaces) because Zap's stdlib has no `None` to distinguish "not
     given" from "empty", and augment is the ergonomic common case the issue
     explicitly names ("env override/augment"). PATH-based executable lookup
     still uses the parent's `PATH` (posix_spawnp semantics), not `env`'s.
   - **`cwd`** sets the child's working directory (empty = inherit) via
     `posix_spawn_file_actions_addchdir_np` (glibc ≥ 2.29 / macOS ≥ 10.15 — both
     CI targets) or `CreateProcess`'s `lpCurrentDirectory`; on a POSIX libc
     without the extension a non-empty `cwd` is a clean runtime error.
   - **`timeout`** is in **seconds** (float; `0` = none). On expiry the child is
     SIGKILLed (POSIX) / `TerminateProcess`d (Windows), reaped, and a
     **`TimeoutError`** is raised. Because capture is to temp files (never
     pipes), a plain `waitpid(WNOHANG)` poll loop bounds the wait with no risk of
     the child blocking on a full pipe.
   - **`input`** (bytes/str) is fed to the child's stdin via a temp file (empty =
     inherit the parent's stdin); the temp-file path keeps the no-deadlock
     guarantee.
   - **`capture_output`** defaults to **`True`** (unlike Python's `False`) to
     preserve the existing `run` behaviour; `False` lets the child inherit the
     parent's stdout/stderr and returns empty strings.
   - **`merge_stderr`** folds the child's stderr into stdout (`2>&1`); the
     returned stderr is then empty.
2. **`process.check_run(cmd, …same options…) -> (int, str, str)`** — Python
   `subprocess.run(check=True)`: identical to `run` but raises **`RuntimeError`**
   (message = command + exit code + a short stderr/stdout tail) when the exit
   code is non-zero. Zap has no dedicated `CalledProcessError`, so `RuntimeError`
   is the chosen type (a typed subprocess-error hierarchy is a possible future
   refinement); it is lowered with `throwing_call` so a `try/except` catches it.
3. **`process.run_shell(cmd: str, …same options…)`** — runs `cmd` through the
   system shell (`/bin/sh -c` / `cmd.exe /C`). A deliberate, explicit opt-in
   (its own verb, not a `shell=True` flag on `run`) so shell-injection surface is
   never reached by accident.
4. **Streaming `process.Popen(argv, env={}, cwd="", merge_stderr=False,
   stdin=True, stdout=True, stderr=True) -> Popen`** (Python `Popen` / Go
   `exec.Cmd`). `process.Popen(...)` is seam ctor sugar ([[D-0202]]) for the
   prelude factory `__process_popen`, which returns a prelude **`Popen` struct**
   (the `http.Client` shape, D-0230). Methods: `write(data) -> int` (writes every
   byte, parking while the pipe is full) / `close_stdin()`,
   `read_stdout([n])` / `read_stderr([n])` / `read_stdout_all()` /
   `read_stderr_all()` (b"" at EOF), `poll() -> int` (the exit status, or the
   **`-256`** still-running sentinel) / `done() -> bool`, `wait() -> int`,
   `returncode() -> int` (raises `RuntimeError` if still running), `pid() -> int`,
   `terminate()` (SIGTERM) / `kill()` (SIGKILL).
   - **Non-blocking pipe I/O on the netpoller.** The child's pipe ends are set
     non-blocking and registered with the netpoller (epoll); a read/write that
     would block **parks the calling coroutine** (`zap_netpoll_wait`) and frees
     the worker thread, exactly like the `net` sockets. Interleaved stdout/stderr
     streaming of output larger than one pipe buffer therefore never deadlocks.
   - **Handle representation.** The `Popen` wraps a **non-GC malloc control
     block** addressed by an `int64` handle (the keep-alive-pool pattern, D-0230),
     *not* a GC object. The block's address is stable, so the C code may hold it —
     and mutate its state (`reaped`/`returncode`, closing a stream on EOF) —
     across a park; a GC object would move under precise-Immix evacuation and
     invalidate the pointer held across the park. Read/write scratch buffers are
     likewise malloc, copied into a GC `bytes` only after the last park. Stream
     fds/netpoller descriptors are released on EOF, `close_stdin`, and `wait`; the
     small control block itself is leaked on drop (like the keep-alive pool
     without `shutdown`) — join each child with `wait`.
   - **`wait` is terminal for the streams:** it reaps and then closes any
     remaining stdin/stdout/stderr fds, so read all output *before* `wait` (the
     `communicate` idiom). `returncode()` after `wait()` stays valid.

**Cross-platform.** `run` / `check_run` / `run_shell` with all options are fully
cross-platform (POSIX posix_spawn + temp files; Windows `CreateProcess` with
`lpEnvironment` / `lpCurrentDirectory` / inherited redirected handles +
`WaitForSingleObject(timeout)` + `TerminateProcess`). The streaming `Popen` is
**POSIX-only in v1**: anonymous-pipe streaming on Windows needs named-pipe +
overlapped-IOCP integration (I#196 basis) — a substantial, separately-landable
piece that CI (Linux-only) cannot exercise — so `process.Popen` raises a clear
"not yet supported on Windows" error there, tracked as a follow-up. The POSIX
streaming path is exercised end-to-end by CI (gc-immix + gc-boehm, x86 + aarch64).

**Seam (positional-vs-kwarg).** `cmd` is the one positional argument (argv list,
or the shell `str`); `env`/`cwd`/`timeout`/`input`/`capture_output`/`merge_stderr`
are all keyword-bound — heterogeneous, mostly omitted, and far clearer by name —
with interior holes filled from `SEAM_METHOD_DEFAULTS` (this added the `Str` and
`Bool` `SeamDefault` shapes). Recorded in `crates/syntax/src/seam_sigs.rs` with
`crates/sema/tests/seam_kwargs.rs` cases. The internal `process._popen_*`
primitives the `Popen` prelude struct drives stay **positional-only** (like
`http._pool_*`), so they carry no seam-signature row.

Relates to [[D-0056]] (`process.run` and the sys/io/fs core), [[D-0204]] (the
seam keyword-binding convention), [[D-0202]] (seam ctor sugar) and D-0230 (the
`http.Client` prelude-struct + stable-handle pattern this reuses). No grammar
change — these are module functions, a prelude struct, and its methods.

## D-0238 — `argparse` `ArgumentParser` object: subparsers, groups, and a typed-getter result; the flat singleton kept as a back-compat shim (#997 / epic #966)

**Status: Locked.**

**Context.** The v1 `argparse` ([[D-0056]], #101) is a **process-global singleton**:
one parser manipulated through flat module functions (`set_prog`/`add_flag`/
`add_option`/`add_int`/`add_positional`/`parse`/`get*`/`format_help`/
`help_requested`/`reset`). That shape blocks everything a non-trivial CLI needs —
git-style subcommands, more than one parser, argument / mutually-exclusive
groups, building a parser in a function and returning it, and reentrancy (tests
had to `reset()` between cases; two argvs could not be parsed concurrently).
#997 (basis: Discussion #965, the former L-4) replaces it with a real parser
**value**. The language already supports this: the seam returns method-bearing
structs ([[D-0230]] `http.Client`, `threading.Thread`, `concurrent.Counter`),
and a self-referential `struct P { list[P] subs }` with a method that creates,
stores and returns a fresh nested instance type-checks and lowers.

**Decision — a pure-Zap `ArgumentParser` prelude struct, a `Namespace` result
with typed getters, Python-shaped `add_argument`, and the flat singleton kept
unchanged as a back-compat shim.**

1. **Construction.** `argparse.ArgumentParser(prog="", description="")` is seam
   ctor sugar: its lowering delegates to the prelude free function
   `__argparse_new` (the `concurrent.Counter` pattern), which builds the prelude
   **`struct ArgumentParser`**. A real value — build as many as you like; two
   never clobber each other.
2. **Pure Zap, no runtime C.** The parser, result, group and subparser types and
   all parsing/formatting logic live in `PRELUDE_SRC`
   (`crates/syntax/src/parser.rs`) as ordinary Zap over `list`/`dict`/`str`/
   `int()` — **no `zaprt.c` / GC / runtime code**. Reclamation is the tracing
   collector's job (the `concurrent` finding). Reentrancy is therefore structural,
   not bolted on. The types are injected (via the `references_prelude` needles)
   for any program that names the `argparse` module or one of the parser types.
3. **Declaring arguments — Python-shaped `add_argument`.** The chosen surface is
   the single `add_argument(name, action="store", type="str", default="",
   required=False, choices=[], help="", metavar="")` method (not Zap-idiomatic
   `add_flag`/`add_str`/… typed methods). It mirrors Python's spelling; because
   Zap is statically typed, Python's *callables* become **string tags**: `action`
   is `"store"` / `"store_true"` / `"store_false"`, and `type` is `"str"` /
   `"int"` / `"float"` (validated — and `int`/`float` conversion-raising — at
   parse time). A `name` starting with `-` is an optional, otherwise a positional
   (Python's rule). **Divergence:** one `name` per argument — short/long aliasing
   (`-v`/`--verbose` as one argument) is deferred.
4. **Result representation — a `Namespace` with typed getters (not dynamic
   attributes).** `parse_args(argv) -> Namespace`. A static language cannot grow
   attributes named at runtime, so a Python `args.verbose` `Namespace` is
   impossible; the result instead exposes `get`/`get_str`/`get_int`/`get_float`/
   `get_flag`/`has`/`help_requested`, keyed by **destination name** (leading
   dashes stripped, `-` → `_`, e.g. `--max-count` → `max_count`). Values are
   stored as strings and converted by the typed getters; every declared argument
   has an entry (its default until supplied), so a getter never faults.
   `argv` is **without** the program name, matching Python's `parse_args(
   sys.argv[1:])` (and unlike the flat `argparse.parse`, which skips `argv[0]`).
5. **Subcommands.** `add_subparsers(dest="command") -> SubParsers`, then
   `add_parser(name) -> ArgumentParser` registers a nested parser on the parent
   and hands it back. At parse time the first positional after the parent's own
   arguments selects the child (stored under `dest`); the child parses the
   remaining argv and merges its results into the same `Namespace`.
6. **Groups.** `add_argument_group(title) -> ArgumentGroup` (a help-sectioning
   wrapper whose members parse as ordinary top-level arguments) and
   `add_mutually_exclusive_group(required=False) -> MutuallyExclusiveGroup`
   (supplying two members raises; `required` makes omitting all of them raise).
7. **Migration — the flat singleton is kept, unchanged, as a shim.** The
   C-backed `argparse.*` functions ([[D-0056]]) are **left exactly as they are**
   (zero risk to existing callers, incl. tooling), documented as legacy /
   superseded by `ArgumentParser`; the new object API is independent. (Reimplementing
   the flat functions as a literal delegation to a hidden default parser would
   depend on module-level mutable state, #661, which is only partially landed —
   not worth the risk for an invisible internal change.)
8. **Errors / help — catchable, no process exit.** A parse error (unknown
   argument, missing required / positional, bad choice, bad typed value,
   mutually-exclusive conflict) raises a **catchable** error; the object API
   **never calls `exit()`**, so a library parser cannot kill its host.
   `-h`/`--help` sets `help_requested()` — **no auto-print, no exit**. Both are
   deliberate **divergences from Python** (which prints usage and `exit(0)`, or
   errors and `exit(2)`), chosen for composability and testability; `print_help()`
   / `format_help()` render the usage + arguments on demand.

**Seam (positional-vs-kwarg).** Only the **constructor** is a seam function:
`ArgumentParser(prog, description)` — both optional, so both are keyword-bound
and carry a `SeamDefault::Str("")` in `SEAM_METHOD_DEFAULTS` (recorded in
`crates/syntax/src/seam_sigs.rs`, with `crates/sema/tests/seam_kwargs.rs` cases).
`prog`/`description` are **recommended kwargs** — each is an optional string and
far clearer named. The object's **methods** (`add_argument`, `parse_args`, the
group/subparser calls) are ordinary prelude-struct methods, so they get
keyword/default binding natively (I#481) and need **no** seam row; `add_argument`'s
many options (`action`/`type`/`default`/`required`/`choices`/`help`/`metavar`)
are all keyword-with-defaults by that mechanism, which is the intended spelling.

Relates to [[D-0056]] (the v1 singleton this supersedes), [[D-0230]] (the
prelude-struct value pattern), [[D-0204]] (the seam keyword-binding convention)
and [[D-0202]] (seam ctor sugar). No grammar change — a prelude struct, its
methods, and one seam constructor.

## D-0239 — stdlib `fs` tempfile: `mkstemp` (fd + path), `gettempdir`, `write_atomic`; `temp_file` deferred (#979 / epic #966)

**Context.** `fs.mkdtemp` ([[D-0056]]) creates a temp *directory*, but there was
no temp *file* primitive. Tools that need a safe scratch file (unique name, no
races) or an atomic file write (no half-written file ever visible) had to
hand-roll it. #979 (Discussion #965 gap #13, epic #966) fills the hole, matching
Python `tempfile` / Go `os.CreateTemp` + `os.TempDir`.

1. **`fs.mkstemp([prefix, suffix, dir]) -> (fd, path)`.** Create a uniquely-named
   temp file and return a **raw int64 fd** (open for read+write) plus its path —
   the fd stays consistent with the existing raw-fd `io` model ([[D-0056]]), so
   `io.write(fd, …)` / `io.close_fd(fd)` drive it. Creation uses `O_EXCL`, so it
   never clobbers an existing name (and a name race loses cleanly, retrying).
   Name generation is the runtime's own portable `O_EXCL` retry loop (pid + an
   atomic per-call counter, **no coarse-time dependence** — the collision class
   behind the #917 nanosecond-name flake), so `prefix`/`suffix` behave
   identically on POSIX and Windows rather than depending on `mkstemps`
   (a BSD/glibc extension not available under the runtime's feature macros).
   Defaults: `prefix="tmp"` (Python's), `suffix=""`, `dir=""` ⇒ `gettempdir()`.
   The runtime returns an opaque handle whose two fields the lowering reads back
   into the `(int64, str)` tuple (the scandir/walk handle pattern, #1032). The
   **caller owns both** the fd (close it) and the file (remove it) — like Python
   `mkstemp` and Go `os.CreateTemp`.

2. **`fs.gettempdir() -> str`.** The platform temp directory: POSIX `$TMPDIR`
   else `/tmp`; Windows `$TMP` / `$TEMP` else the system default. Reuses the
   existing `zap_tempdir()` search order (already powering `mkdtemp`), matching
   Python `tempfile.gettempdir` / Go `os.TempDir`.

3. **`fs.write_atomic(path, data) -> unit`.** Write `data` (a `str`) to a
   freshly-created temp file in the **same directory** as `path`, then `rename`
   it onto `path`. A reader therefore never observes a half-written file, and a
   crash leaves either the complete old file or the complete new one — never a
   truncated one. Siting the temp beside the target keeps the `rename`
   same-filesystem (atomic), not a cross-device copy. On POSIX the bytes are
   `fsync`'d before the rename (durability; atomicity itself is the rename) and
   `rename` atomically replaces an existing target; on Windows `rename` cannot
   replace, so `MoveFileEx(…, MOVEFILE_REPLACE_EXISTING)` does the atomic swap.
   The write-temp-then-rename idiom (Go; Python `os.replace`-based helpers). A
   **`write_bytes_atomic`** (bytes payload) and a Windows durability `fsync`
   equivalent are documented follow-ups; `str` payload matches `fs.write_file`.

4. **`fs.temp_file` (Python `NamedTemporaryFile`) — DEFERRED.** The issue itself
   gates it on the `io` reader/writer shape (#969). #969 shipped only the
   buffered *reader* ([[D-0212]]) and explicitly deferred the *writer /
   file-object* shape; a proper `NamedTemporaryFile` wants a file-like handle
   (`.write`/`.read`/`.name`, `with`-auto-remove via the [[D-0069]]
   context-manager protocol), which belongs with that writer work. `mkstemp`
   already exposes the raw fd + path and `write_atomic` covers safe writes, so
   nothing is blocked. `temp_file` is a follow-up on the io writer/file-object
   PR; building a throwaway thin handle now would diverge from Python and be
   reworked. (The writer-shape work is tracked separately under epic #966.)

**Seam (positional-vs-kwarg).** `mkstemp`'s `prefix`/`suffix`/`dir` are **all
optional trailing str kwargs** and far clearer named (`fs.mkstemp(suffix=".log")`,
`fs.mkstemp(dir="/var/tmp")`) — **recommended kwargs**, not positional. A row is
added to `crates/syntax/src/seam_sigs.rs`, with `prefix`→`SeamDefault::Str("tmp")`
and `suffix`→`SeamDefault::Str("")` in `SEAM_METHOD_DEFAULTS` so a keyword call
that skips an interior parameter (e.g. supplying only `dir=`) fills the hole by
name; `dir` is the trailing optional (resolved to the temp dir at runtime).
`write_atomic(path, data)` — both required — also gets a row ([[D-0213]]: every
≥1-arg seam fn is keyword-capable). `gettempdir` takes no arguments (no row).
Cases in `crates/sema/tests/seam_kwargs.rs`.

Relates to [[D-0056]] (the raw-fd `io`/`fs` model + `mkdtemp`/`zap_tempdir` this
builds on), [[D-0211]] (the #968 `fs` mutation surface, incl. `rename` used by
`write_atomic`), [[D-0212]] (the #969 reader whose writer twin `temp_file`
awaits), [[D-0204]] (the seam keyword-binding convention) and [[D-0213]] (the
keyword-capable-surface rule). No grammar change — stdlib methods only.

## D-0240 — stdlib io: buffered writer / file object — `io.writer(fd)` + a `Writer` struct (#1071 / epic #966)

**Context.** [[D-0212]] (#969) shipped the *read* side of line-oriented I/O — an
opaque buffered `io.reader(fd)` handle with `io.readline`/`readall`/`readn` — and
**explicitly deferred the writer / stream-object shape**. So a program could
stream input but not output: writing still meant the raw, unbuffered
`io.write(fd, data)` with a manual `io.close_fd(fd)`, and there was no object to
hang a context manager off for guaranteed close. That object is also the thing
`fs.temp_file` (Python `NamedTemporaryFile`, deferred from #979) and `sys.stdout`/
`sys.stderr` stream objects (#1035) need to build on. Writer twin of gap #3,
Discussion #965.

**Decision.** Add an 8 KiB-buffered **writer** as the twin of the #969 reader,
surfaced as a **file object** rather than free functions.

- **`io.writer(fd) -> Writer`** — wraps an already-open, writable fd (from
  `io.open(path, "w")`, `fs.mkstemp` (#979), …) in a buffered writer. Like
  `io.reader`, it does not open anything itself.
- **`w.write(data: str) -> int64`** — writes `data`, returning the byte count
  (always `len(data)` once it returns). Buffered; bytes may sit in the writer
  until a `flush`/`close_`. A write at least as large as the buffer is sent
  straight through (after draining, to keep output ordered) to skip a pointless
  copy.
- **`w.flush()`** — drain the buffer to the fd.
- **`w.close_()`** — flush, then `close()` the underlying fd. Idempotent (a second
  `close_` is a no-op). `write`/`flush` after `close_` raise.
- **`with io.writer(fd) as w:`** — auto-flush + auto-close on scope exit via the
  existing [[D-0069]] `__enter__`/`__exit__` protocol, **including on unwind** (the
  partial output is flushed before the exception leaves the `with`). This is the
  piece `fs.temp_file` most needs.

**Handle + thin prelude struct (not a bare handle, not a value struct).** The
mutable writer state (fd + byte buffer + `closed` flag) lives in a **pointer-free
C struct inside a `bytes` value** — exactly the #969 reader / crypto-streaming
([[D-0133]]) pattern, traced and freed by the precise/moving collector with no
finalizer. That handle is then wrapped in a thin **prelude `Writer` struct**
(field 0 = the `bytes` handle), the `LineReader`/`Lock` reference-wrapper pattern,
because the object surface is what this slice is *for*: the reader's
free-function style (`io.readline(r)`) offers neither method syntax nor the
`with` protocol, and the natural free-function names would **collide with the
existing fd-based `io.write(fd, data)`**. The object's `write`/`flush`/`close_`
delegate to internal flat `io._writer_write`/`_writer_flush`/`_writer_close`
entry points over the handle (the `threading._*` / `http._pool_*` precedent) —
internal, positional-only, so they get no `seam_sigs` row; only the public
`io.writer(fd)` constructor gets one ([[D-0213]]).

**Buffered, and `close_` owns the fd — two deliberate divergences.** The writer
is **buffered** (8 KiB), matching the reader, with explicit `flush`; this is
Go's `bufio.Writer` and CPython's buffered file. Unlike the reader — which never
touches the fd's lifetime — **`w.close_()` closes the underlying fd**, matching
CPython's `file.close()` and giving the `with` form and `fs.temp_file` real
resource release. Errors are **catchable**: `write`/`flush`/`close_` after close
raise `ValueError` ("I/O operation on closed writer", CPython's wording); a
syscall failure raises `RuntimeError` via the shared `zap_sys_fail`. The
delegate lowerings use `throwing_call` (invoke), so `try`/`except` catches both.

**`close_`, not `close`.** `close` is a reserved word in Zap (channel close), so
the method is spelled `close_` — the trailing-underscore convention `Event.set_`
uses for Python's reserved `set`. (The `with` form does not depend on the public
name: `__exit__` calls the internal `io._writer_close` directly.)

**Portable.** The runtime uses only `write()`/`close()`, which are portable, so
no `#if !ZAP_PLATFORM_WINDOWS` guard is needed (the #969 reader likewise used
plain `read()`).

**Scope / relationship to `sys.stdout`.** The standard-stream objects
`sys.stdout()`/`sys.stderr()` already shipped ([[D-0217]] / #1035) as a **distinct,
deliberately simpler** surface: an *unbuffered* `bytes` handle wrapping the fd,
written with the free function `sys.write(stream, data)` (so a line printed to
stdout is not silently withheld in a buffer). `io.writer` is the complementary
**buffered file object** for streaming to an fd you opened, with the method and
context-manager surface; the two do not overlap (different runtime symbols,
different result types), and a caller wanting a buffered stdout composes them as
`io.writer(sys.stdout_fd())`. `fs.temp_file` (Python `NamedTemporaryFile`) builds
on this `Writer` later (tracked under #979). This slice is `io.writer` + the
`Writer` object only.

Relates to [[D-0212]] (the #969 reader this twins), [[D-0069]] (the `with`
protocol reused), [[D-0133]] (the opaque pointer-free handle precedent),
[[D-0217]] (the distinct unbuffered `sys.stdout`/`sys.write` streams), [[D-0239]]
(the #979 `fs` tempfile that `fs.temp_file` will join to this writer),
[[D-0056]] / #97 (the `io` seam), [[D-0213]] (the single-argument seam row),
[[D-0204]] (seam kwargs), epic #966, and Discussion #965 (gap #3).

## D-0241 — a `bytes` collection element is a distinct `Elem::Bytes` so read-back counts bytes, not codepoints (#1074)

**Context.** `len()` on a `bytes` value read back from a collection — `rows[0]`
on a `list[bytes]`, `for row in rows`, a `dict`/`set` position — returned the
UTF-8 **codepoint** count instead of the **byte** count. A direct `bytes`
binding was correct; only the collection-read element was wrong. The issue's
payload `bytes([195, 169, 0, 255, 128])` is 5 bytes but 4 codepoints (`0xC3
0xA9` = `é`, then `0x00`, `0xFF`, `0x80`), so a list element reported `4`. This
blocked the Mandelbrot `list[bytes]` benchmark (zap-benchmarks#5): `len(row)`
disagreed with the bytes `io.write` actually emitted.

**Root cause.** The IR element-kind map (`elem_kind`, `crates/ir/src/lower.rs`)
collapsed `Ty::Bytes` into the `Elem::Ptr` arm together with `str`. A `bytes`
element was therefore physically **and** nominally a `str` pointer: on read-back,
`Elem::ty(Elem::Ptr)` returned `Ty::Ptr`, so `len()` took the `str` **codepoint**
arm (`zap_str_len_cp`) rather than the `bytes` **byte** arm (`zap_str_len`), and
indexing/slicing/Display defaulted to `str` semantics. Sema was **not** at fault
— it types the element as `bytes` correctly; this was purely IR lowering losing
the `bytes` identity once the element entered a collection cell.

**Decision.** Introduce a dedicated **`Elem::Bytes`** element kind — the
`Elem::Complex` value-element pattern (#928: a pointer word that retains scalar
identity for read-back). A `bytes` element is a GC `ZapStr` pointer — the **same**
physical word, `_ptr` runtime entry points, GC tracing, and byte-wise key
hashing as a `str` (`Elem::Ptr`) — so storage, pushing, reading, and `dict`/`set`
key behaviour are byte-identical to `str`. The **only** difference is read-back:
`Elem::Bytes::ty()` returns `Ty::Bytes`, so every read-back position (`rows[i]`,
iteration, dict value, set member) recovers the scalar `bytes` and uses byte (not
codepoint) semantics for `len`/indexing/slicing/Display. `Elem::Bytes` is
admitted in **every** position a `str` is — value element, dict key and value,
set member — since it is a `ZapStr` with the same word, suffix, and hashing;
`str` and `bytes` are both byte-wise orderable (`sort`, `heap`, `bisect`) and
byte-wise hashable (dict key / set member).

**Why not route `bytes` through the nested-collection interner** (#625,
`Elem::Nested`)? That interner recovers a nested type on read-back without a new
variant, but `Elem::Nested` is treated as an *unhashable, unorderable aggregate*:
it is rejected as a `dict`/`set` key, rejected by `deque`/`oset` as a
non-primitive element, and rejected by `sort`/`bisect`/`heap` ordering. Routing
`bytes` through it would newly reject `set[bytes]`, `dict[.., bytes]` keys,
`deque[bytes]`, `oset[bytes]`, and `sort`/`bisect` over `list[bytes]` — all of
which currently work, because `bytes` is a `ZapStr` and behaves exactly like a
`str` key/element. The dedicated `Elem::Bytes` preserves every one of those
str-like behaviours while fixing only the read-back type.

**No ABI / codegen change.** Codegen treats every collection element uniformly
as a traced pointer word and never matches on `Elem`, so `Elem::Bytes` shares the
`_ptr` entry points with no new runtime symbol; the distinction is lowering-only.
`Elem` is not serialized into the module. No grammar change.

**Fallout: sema/IR handle types realigned.** Distinguishing `bytes` from `str`
surfaced a latent inconsistency the old `bytes ≡ str ≡ Elem::Ptr` collapse had
hidden: several module functions whose handle/payload sema types as `bytes` were
lowered in the IR as a bare `str` pointer (`Ty::Ptr`). Harmless while the two were
one `Elem`, each is now a real bug — a handle stored in the `list[bytes]` /
`dict[.., bytes]` sema accepts is rejected as a wrong-element-type mismatch, and
`len()` on a `bytes`-typed read counts codepoints. The IR lowering is corrected to
return `Ty::Bytes` (the same pointer word; no runtime change) for every one, so
sema and the IR agree: the `net` socket/listener handle (`listen`/`connect`/
`connect_ip_deadline`/`accept` — the regression `net_connect_deadline_stall`
caught), the `tls` handle (`connect`/`connect_resolved`/`connect_insecure`/
`listen`/`accept`), the `http` response/request handle (`get`/`post`/`request`/
`read_request`/`_pool_do`), the `io.reader` and `json`/`xml` `_lex_new` cursor
handles, the `sync` primitive handles (`mutex`/`waitgroup`/`once`/`rlock`/`event`/
`semaphore`/`condition`), the `sys` standard-stream objects (`stdin`/`stdout`/
`stderr`), and the `process` subprocess reads (`_popen_read`/`_popen_read_all`,
which read binary `bytes`). The data-codec modules (`base64`/`hex`/`crypto`) were
already consistent.

Relates to the `Elem::Complex` pointer-identity value-element precedent this
mirrors (#928), the `Elem::Nested` interner deliberately **not** used (#625), and
the `bytes` value type (#337). Regression goldens: `tests/golden/list_bytes_len`
(indexed / iterated / dict-value / set-member read-back across ASCII, multibyte
UTF-8, an embedded zero byte, and non-UTF-8 bytes) and `list_bytes_len_param`
(the issue's exact function-parameter repro).

## D-0242 — stdlib `fs` tempfile: `fs.temp_file` — a named temporary file (`NamedTemporaryFile`) on the io `Writer` (#1077 / epic #966)

**Context.** [[D-0239]] (#979) shipped the three low-level tempfile primitives
(`fs.mkstemp` → raw `(fd, path)`, `fs.gettempdir`, `fs.write_atomic`) and
explicitly **deferred** the high-level named-temp-file object — Python's
`tempfile.NamedTemporaryFile` — because it wants a file-like handle
(`.write`/`.name`, `with`-auto-cleanup) and no *writer* file-object shape existed
yet. [[D-0240]] (#1071) then shipped exactly that: `io.writer(fd)` returning the
prelude `Writer` (buffered `write`/`flush`/`close_` + the [[D-0069]]
context-manager surface, with an idempotent fd-owning close). #1077 is the
now-unblocked follow-up.

**`fs.temp_file([prefix, suffix, dir, delete]) -> TempFile`.** Create a
uniquely-named temp file (reusing `mkstemp`'s `O_EXCL` no-clobber create) under
the temp dir, wrap its fd in an `io` buffered `Writer`, and return the prelude
**`TempFile`** — the write twin of `LineReader`, a thin reference struct over the
opaque writer handle:

- `name: str` — the on-disk path (a **public field**, like Python's
  `NamedTemporaryFile.name`).
- `write(data: str) -> int64` / `flush()` — delegate to the `Writer` entry points
  (buffered, raise on I/O error).
- `close_()` — flush + close the fd, then, when `delete` is true, unlink the file.
  Spelled `close_` (Zap reserves `close` for channel close), matching
  `Writer.close_`.
- `__enter__` / `__exit__` — `with fs.temp_file() as t:` auto-closes (and, by
  default, auto-deletes) on scope exit, even on unwind.

**`delete=True` by default** (matching Python). Cleanup is **idempotent**: the
`Writer`'s `close_` early-returns once the fd is closed, and the delete goes
through a dedicated runtime helper `zap_fs_unlink_quiet` that treats an
already-gone file (`ENOENT`) as success — so a second `close_`, or the `with`-exit
after an explicit `close_`, is a harmless no-op, not a double-unlink raise. Any
*other* unlink failure (e.g. a permission error) raises a catchable error (the
helper lowers through the throwing-call path). The fd is already closed before the
unlink runs, so the Windows "cannot delete an open file" case does not arise.

**Composed, not re-implemented.** The lowering calls `zap_fs_mkstemp` (the
throwing create gate — a bad `dir`/permission error reaches `try/except`) then
`zap_io_writer_new(fd)`, and builds the `TempFile` (`_h` = writer handle, `name` =
path, `_delete` = flag). No new file-creation or buffering runtime code: only the
one-line `zap_fs_unlink_quiet` helper is added. `io`'s `declare_rt` runs before
`fs`'s, so `zap_io_writer_new` is always declared — no redeclaration.

**Divergences from Python (intentional, v1).**
- **Write-oriented first cut.** `NamedTemporaryFile` defaults to `w+b` (read +
  write); `TempFile` exposes the `Writer` (write-only) surface. To read back,
  either keep the file (`delete=False`) and reopen `name` (`fs.read_file`), or
  stream via `fs.open_reader`. A combined read+write file object can follow once a
  reader+writer handle exists — a documented follow-up, not a blocker.
- **No `mode`/`buffering`/`encoding`/`newline`/`errors` keywords.** Text bytes are
  written as-is (UTF-8), matching `fs.write_file`.
- **No Windows `delete_on_close`/open-sharing nuance** — unlink happens after the
  fd closes.

**Seam (positional-vs-kwarg).** All four parameters are **optional and far
clearer named** (`fs.temp_file(prefix="log-", suffix=".txt")`,
`fs.temp_file(delete=False)`) — **recommended kwargs**, not positional. A row is
added to `crates/syntax/src/seam_sigs.rs` with every parameter carrying a
`SeamDefault` in `SEAM_METHOD_DEFAULTS` (`prefix`→`"tmp"`, `suffix`→`""`,
`dir`→`""`, `delete`→`true`), so a keyword call that supplies only a later
parameter (e.g. `delete=False`) fills the interior holes before it by name. The
internal `fs._unlink_quiet(path)` close helper stays positional (no row). The
`delete` bool is lowered as an `i1` straight into the struct field, so
`fs.temp_file` bypasses the `i64`-coercing generic argument path.

Relates to [[D-0239]] (the `fs` tempfile primitives it builds on), [[D-0240]]
(the `io` `Writer` it wraps), [[D-0223]] (the `LineReader` reference-struct
pattern it mirrors), and [[D-0069]] (the `with` context-manager protocol).
Golden: `tests/golden/fs_temp_file` (write/flush/close_, delete-on-close vs
`delete=False` persistence, the `with` auto-delete form, idempotent close,
prefix/suffix/dir, and the catchable create-error path).

## D-0243 — stdlib `statistics`: descriptive statistics over scalar lists (#980 / epic #966)

> Amended by [#1824](decisions/stdlib/1824-statistics-parity.md) for iterable
> inputs, typed selection results, exceptions, and numeric behavior. The
> original decision is recorded below.

**Context.** Zap had NumPy-style reductions over numeric **arrays** (#505) but no
ergonomic scalar-list `statistics` surface — a quick `mean`/`median`/`stdev` over
a plain `list` meant reaching for the array machinery or hand-coding. #980 (epic
#966, Discussion #965 gap #15) fills that gap, matching Python's `statistics`. A
pre-implementation search confirmed no earlier issue/discussion to fold in.

**Module shape.** `statistics` is the ergonomic **scalar-list** surface, built on
plain `list` iteration + libm (`sqrt`/`exp`/`log` already in the runtime). It does
**not** wrap or duplicate the numeric-array reductions (`math.fsum`/`prod`, the
#505 array ops) — an `array` is not a valid argument. The whole module lives in a
new runtime fragment `runtime/statistics.inc.c` with the usual three-facet front
end (sema types/arity, ir lowering, codegen symbol decls).

**Functions (Python parity).**
- **means** — `mean` (Neumaier compensated sum ÷ n), `fmean` (Shewchuk-exact sum ÷
  n), `geometric_mean` (`exp(mean(log x))`), `harmonic_mean` (`n / Σ(1/x)`).
- **order statistics** — `median` (mean of the two middles for even n),
  `median_low`, `median_high`, `mode` (first value with the maximal count, in
  first-appearance order on a tie), `multimode` (every value tied for the mode, in
  first-appearance order).
- **spread** — `variance`/`stdev` (sample, ÷ n−1, need ≥ 2 points, optional
  `xbar`), `pvariance`/`pstdev` (population, ÷ n, need ≥ 1 point, optional `mu`).
  The sum of squared deviations uses CPython's `_ss` correction (`Σd² − (Σd)²/n`).
- **quantiles** — `quantiles(xs, n=4, method='exclusive')`, both CPython methods
  (`'exclusive'` / `'inclusive'`), returning the n−1 cut points; need ≥ 2 points
  and n ≥ 1.
- **relationships** — `covariance`, `correlation` (Pearson, clamped to `[-1, 1]`),
  `linear_regression(xs, ys, proportional=False) -> (slope, intercept)`; each needs
  ≥ 2 points and equal-length inputs.

**Decision 1 — element-type surface.** Every function accepts a **`list[float64]`
OR a `list[int64]`**; an integer list is read element-wise and promoted to
`double` at the runtime boundary via a per-call `is_float` `i64` flag (0 = read the
word as `int64`, 1 = read it as `f64` bits), so a single C kernel serves both (no
`_i64`/`_f64` split as in `math.prod`, because the result is always float). **All
results are `float`** (`multimode`/`quantiles` → `list[float64]`,
`linear_regression` → `(float64, float64)`) — one static return type.

**Decision 2 — exception.** Empty / invalid input raises **`ValueError`**, the
StatisticsError-equivalent: Python's `StatisticsError` subclasses `ValueError`, so
`except ValueError` catches every case, and Zap's exception model is a flat enum
with no subclassing (no distinct `StatisticsError` type). Messages are prefixed
`statistics.<fn>():`. Every raising kernel is lowered through `throwing_call`
(`invoke`), so the error is catchable (the "raising runtime calls need
throwing_call" rule); `multimode`, which never raises (empty → `[]`), uses a plain
call.

**Divergences from Python (intentional).**
- **Results are always `float`.** Python's `mean`/`median`/`mode`/`median_low`/
  `median_high` can return `int`/`Fraction`/`Decimal`; Zap returns the float value
  (e.g. `mode([5, 5, 5, 1]) -> 5.0`). `mean` uses Neumaier compensated summation,
  not Python's exact-rational arithmetic (`fmean` is Shewchuk-exact).
- **`harmonic_mean` requires strictly positive data** — a non-positive element
  raises (matching `geometric_mean`), where CPython maps a zero to a `0.0` result.
- **No `StatisticsError` subclass** (flat exception model — see Decision 2).
- `linear_regression` returns a `(slope, intercept)` tuple (no named result type);
  `proportional=True` fits through the origin.

**Seam (positional-vs-kwarg).** Rows are added to `crates/syntax/src/seam_sigs.rs`
for every function (D-0213). The list arguments (`xs`/`ys`) are positional; the
tuning parameters are **recommended kwargs**: `quantiles` `n`/`method`,
`variance`/`stdev` `xbar`, `pvariance`/`pstdev` `mu`, `linear_regression`
`proportional`. `quantiles`' `n` is an *interior* optional (it precedes the
trailing `method`), so a new **`SeamDefault::Int("4")`** variant fills it when a
caller supplies only `method=`; `method` defaults to `"exclusive"`. This is the
first use of an integer seam default (the variant synthesizes an `Expr::Int`
lexeme in both the sema binder and the lowering twin, exactly like `Float`).

Relates to [[D-0234]] (the `math` scalar/reduction surface it reuses the ZapList +
Shewchuk-sum patterns from) and [[D-0204]] (the seam calling convention it extends
with `SeamDefault::Int`). seam kwargs: `crates/sema/tests/seam_kwargs.rs`. Golden:
`tests/golden/statistics_module` (every function at known values, both quantile
methods, int-vs-float inputs, mode/multimode ties, even/odd median, and the
empty/single-point/non-positive/length-mismatch/constant-input raises).

## Threading compatibility (I#2037)

The experimental `threading` module uses dedicated pinned coroutines for
`Thread` and shares synchronization primitives with `sync`. Timed waits park
cooperatively. The constructor rules, exception behavior, thread identity, and
typed thread-local storage are recorded in
[threading compatibility](decisions/stdlib/2037-threading-parity.md).
