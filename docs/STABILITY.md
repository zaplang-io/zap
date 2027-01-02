# Zap — Versioning & Stability Policy (the 1.0 contract)

**Status:** Locked (policy). See `DECISIONS.md` D-0070, issue #205, epic #158
(`design/0016-platform-1.0.md`, Area D2). The 1.0 Stable set (§4.4) and the
platform matrix (§7.3) are **ratified** by the #206 spec-freeze audit
(D-0076, `design/0029-spec-freeze.md`).
**Last updated:** 2026-10-28

This document defines what the word **"stable"** means for Zap: the versioning
scheme, what a version bump promises for each surface, how features move between
stability tiers, and the rules for deprecating and breaking things. It is the
contract the phrase **"public 1.0"** refers to.

It is deliberately concrete and enforceable, not aspirational. Where a rule says
*must* / *only* / *never*, it is a gate on the release process (#207) and on
every pull request that touches a public surface.

> **Scope of the promise.** The compatibility *promises* in this document
> (§3–§6) take effect at the **1.0.0** release. Before 1.0 we are in the 0.x
> regime of §2, which makes **no** compatibility promise. This document can be
> amended by the normal design-doc + `DECISIONS.md` process; amendments that
> weaken a promise already in effect are themselves a breaking change (§6).

---

## 1. The scheme — SemVer 2.0.0 over a single toolchain version

Zap is distributed as **one artifact**, the `zap` toolchain (compiler, runtime,
bundled standard library, CLI, and package tooling). It carries **one version**
— the `[workspace.package] version` in `Cargo.toml` — and that version is
[Semantic Versioning 2.0.0](https://semver.org): `MAJOR.MINOR.PATCH`, with
optional pre-release (`-alpha.N`, `-beta.N`, `-rc.N`) and build metadata.

A single version covers several distinct **surfaces**. The meaning of each
component is defined per surface, and **the release's bump is the maximum over
all surfaces** of the change it contains (a breaking change to any one stable
surface forces a MAJOR; a pure addition anywhere forces at least a MINOR).

| Surface | What it is |
|---|---|
| **Language** | Syntax and semantics of `.zap` source (`SPEC.md`, `docs/GRAMMAR.ebnf`, the `D-00xx` decisions). |
| **Standard library** | The documented API of built-ins and bundled `std` modules (`SPEC.md` §18). |
| **CLI** | The `zap` subcommands, their flags, exit codes, and the schema of any `--json` output (`SPEC.md` §17). |
| **Package format** | `zap.toml`, `zap.lock`, the module-cache and checksum-DB layout, the resolver's observable behavior (D-0052). |
| **Runtime / ABI** | The C runtime (`zaprt`), generated-code layout, the eventual C FFI surface. **See §1.5 — not a public surface in the whole-program model.** |

### 1.1 MAJOR — `X.0.0`

Incremented for a **backward-incompatible change to any *stable* surface**:

- **Language:** a program that compiled and ran under the previous MAJOR no
  longer compiles, or compiles but behaves differently in a way the spec does
  not already license (see the bug-fix carve-out, §3.2).
- **Standard library:** a stable API is removed, or its signature or documented
  contract changes incompatibly.
- **CLI:** a stable subcommand/flag is removed or changes meaning; a stabilized
  `--json` schema changes incompatibly; exit-code meaning changes.
- **Package format:** a change a current tool cannot read or resolve the same
  way (see §1.4 for the additive rule that keeps most format changes MINOR).

Post-1.0, a MAJOR bump is **rare and governed by §6** (breaking-change process).
Removing a platform from the support matrix (§7) is a MAJOR change.

### 1.2 MINOR — `X.Y.0`

Incremented for a **backward-compatible addition**. Every program valid under
`X.(Y-1)` must still compile and behave the same under `X.Y`:

- new syntax that does not change the meaning of any previously valid program;
- new standard-library modules, types, functions, or additional optional
  parameters that do not alter existing call sites;
- new CLI subcommands, new flags, new fields appended to a `--json` schema;
- **graduating an Experimental surface to Stable** (§4);
- **deprecating** a stable surface (the surface keeps working — §5);
- additive package-format changes (§1.4);
- performance improvements, new target platforms (§7), MSRV bumps (§7.4).

### 1.3 PATCH — `X.Y.Z`

Incremented for **bug fixes with no surface change**: no new syntax, API, flag,
or format field, and no *intended* behavior change to a **conforming** program.
Fixing a miscompilation, a crash, or a spec-conformance bug is a PATCH even
though it changes the behavior of the *non-conforming* program that depended on
the bug — see the bug-fix carve-out in §3.2.

### 1.4 The package-format additive rule

`zap.toml` and `zap.lock` are a cross-tool, cross-version contract. Within a
MAJOR:

- New keys/fields are **additive and ignorable**: an older `1.x` tool must not
  error on a key it does not recognize that a newer `1.y` tool wrote (it may
  warn). This keeps format evolution at MINOR.
- A change that makes an older `1.x` tool **misresolve or refuse** a project
  written by a newer `1.y` tool is breaking → MAJOR.
- `zap.lock` is tool-generated; its exact serialization may change at MINOR as
  long as any `1.x` tool can consume any `1.x` lockfile. Lockfile **semantics**
  (what a pinned resolution means) are stable within a MAJOR.

### 1.5 Runtime / ABI is *not* a public surface

Zap compiles **whole-program, ahead-of-time** (D-0021): every Zap unit in a
program is compiled together by one toolchain version. There is **no** dynamic
linking of separately-compiled Zap code and therefore **no stable binary ABI
between Zap units or between compiler versions**. Concretely, at 1.0 and within
every MAJOR, Zap makes **no promise** about:

- the `zaprt` C runtime ABI, struct layouts, calling conventions, or the GC
  type-descriptor format;
- generated-code layout, symbol names, or object-file compatibility between two
  compiler versions. (Since #2454 every program function except `main` is
  emitted module-private — internal linkage — so no Zap function is reachable
  from C *by name*; a C caller reaches Zap only through a `cfn` function
  pointer, c-ffi.md §6. A Zap function may therefore share a name with any C
  symbol (`def read`, `def open`, …) without capturing or interposing it.);
- the on-disk/in-memory representation of any value (tagging, padding, pointer
  vs inline — e.g. D-0051/D-0067 value structs, D-0046 enum representation).

A binary produced by the compiler is **self-contained** for its target; two
compiler versions are not expected to produce link-compatible artifacts. The
**C FFI** surface (D-0012) is the one runtime-adjacent surface that becomes
public *as it ships* — landing as **Experimental** (§4), governed by this policy
from then on. Its first user-facing slice, the `extern`/`link` **surface syntax**
(FFI-1 / #541, epic #539), has landed as Experimental (SPEC §13.1); the type/ABI
mapping (FFI-2 / #542), the codegen boundary + GC contract (FFI-3 / #543), and the
memory/lifetime surface — the `ffi.*` module (`ffi.root`/`ffi.to_cstr`/
`ffi.from_cstr`/`ffi.on_finalize`) and the `with leaf(n)` region (FFI-4 / #544) —
follow, each Experimental as it ships, as does the error-translation surface —
`ffi.checked`/`ffi.checked_code` turning a C failure signal (errno / NULL /
returned code) into a typed exception (FFI-5 / #545) — the numeric-`array`
`(ptr, len)` borrow that lets `with pin(...)` hand a contiguous `array[T]`'s
element buffer to C (#2237, epic #539), and the **callbacks C→Zap** surface — the
`cfn[(A,B)->R]` C function-pointer type, its coercion from a bare `def`/`extern`
name, from a `lambda`, and from a local `fn` value (a capturing closure is carried
across the boundary through a rooted handle recovered in a per-site thunk, with two
Experimental limits — one live closure per coercion site, and a bounded one-per-site
handle leak; FFI-6a / #2259), `ffi.from_handle` userdata recovery, and the
`ffi.callback(f, on_uncaught=<sentinel>)` error-return sentinel that makes an
uncaught callback exception return a chosen value to C instead of aborting (FFI-6 /
#546, FFI-6b / #2260; SPEC §13.6), and the **build & linking** surface — the now-active `link:` directives (`system`/
`static`/`source`) that link a system library, a vendored archive, or a compiled
vendored C file, with the `<lib>-sys` (unsafe) + `<lib>` (safe) two-layer package
convention (FFI-7 / #547; SPEC §13.7) — extended by the **declarative probe
vocabulary** (`pkg_config`/`cflags_from_pkg_config` compiler-run pkg-config probes
with bounded `-I`/`-D`/`-L`/`-l` flag validation, and the one-line
`when target.os/arch == .<v>:` target guard on a directive; FFI-7a-0 / #2322), and
further by the **executable `build.zap`** — a `build = "<script>.zap"` manifest key
whose `def build(buildkit.BuildCtx ctx):` script *computes* the same link inputs
(via the bundled `buildkit` module), run **compute-only** and **confined** in the
#2323 build-time sandbox, folded into the one validated probe/compile/link path;
first-party only, with a dependency's `build` refused until the #2325 trust model
(FFI-7a-2 / #2324; Linux-only, inheriting the sandbox) —
and the **per-library allocator-hook**
surface — `ffi.allocator()` and the `Allocator` accounting handle that routes a C
library's own malloc/free/realloc hooks to an accounted, system-`malloc`-backed
passthrough with a soft byte limit (FFI-8 / #548; SPEC §13.8), and the
**header→binding generator** — the `zap bindgen <header>` tooling subcommand that
emits a raw, unsafe `-sys` module (`extern "c":` + `@repr(c)` + `const` enum/
`#define` values + a `link:` block) from a C header over a curated subset,
canonicalized through `zap fmt` (FFI-10 / #550; SPEC §13.10). `zap bindgen` drives
`clang` as a subprocess to parse the header, so `clang` is a **generate-time**
requirement — it is not needed to build the compiler or to use a generated
binding, and the generated `-sys` layer is itself unsafe (wrap it per §11). The
generator's breadth follow-ups shipped (FFI-10a..e, #2273-#2277): C function
pointers map to `cfn` (including as an `@repr(c)` field — a `cfn` is a legal,
pointer-width C-ABI field), all-bitfield structs to `@repr(c) value struct` and
anonymous nested aggregates to synthesized `@repr(c)` records, string/float
object-like `#define`s to `const str`/`const float64`, and a bound root's
transitive record/enum/typedef dependencies are pulled from included headers
(with `--allowlist-file` for large surfaces); unions (by value) and variadic
functions are, by design, not bound (each noted, never silently dropped). The
last slice, the **experimental arena-backed C allocator** — `a.c_allocator()` on a
`with arena(...)` handle, routing a trusted leaf library's allocations into the
scope-bound, non-moving, bulk-freed arena (the one sound form of routing C memory
through the GC under the precise collector; FFI-11 / #551; SPEC §13.9) — lands
Experimental too, and is the most guarded part of the surface (opt-in,
trusted-leaf, under an eligibility rule and a leaf/opaque "no sole Zap reference in
arena memory" contract; its conservatively-scanned form ships as an explicit opt-in,
`ZAP_FFI_ARENA_SCAN=1`, FFI-11a / #2281 — also Experimental and trusted-leaf, and a
precise-collector-model change paid only when armed — and only its
global-`malloc`-redirect form (FFI-11b / #2282) is not built: it was evaluated and is
**not planned** (c-ffi.md §16 / Appendix A — marginal gain over the shipped forms,
and viable only under a not-planned musl link mode)), completing the C FFI epic (#539). Everything else under
"Runtime / ABI" remains **Internal** (§4) and may change in any release.

---

## 2. The 0.x regime (where we are now)

The current version is `0.0.1`; `SPEC.md` is a "0.2 draft, living document".
Under SemVer, **`0.x` makes no compatibility promise** — any release may change
anything. Zap adopts that fully but imposes a light internal discipline so the
history stays legible:

- Version is `0.MINOR.PATCH`. A **`0.MINOR` bump may contain breaking changes to
  any surface**, including the language. A **`0.x.PATCH` bump is bug-fixes
  only** (same no-surface-change rule as §1.3).
- Every change that would be MINOR-or-higher post-1.0 still gets a `CHANGELOG`
  entry, and every locked language/stdlib decision still gets a `DECISIONS.md`
  entry. We minimize gratuitous churn, but we **do not** promise stability yet
  and **do not** run the deprecation window (§5) during 0.x — a surface can be
  removed in the next `0.MINOR` with only a `CHANGELOG` note.
- **Two version numbers, one authority.** The `SPEC.md` `Version:` header (e.g.
  `0.2`) is an **editorial revision of the spec document** and moves
  independently of the toolchain version in `Cargo.toml`, which is the
  **authoritative release version** for everything in this policy. At the 1.0
  release the two are reconciled: `SPEC.md` is stamped `1.0` and tracks the
  language MAJOR thereafter.
- **Pre-releases** on the road to 1.0 use SemVer pre-release tags:
  `1.0.0-alpha.N` → `1.0.0-beta.N` → `1.0.0-rc.N` → `1.0.0`. A pre-release makes
  no stability promise; it exists to let the stable set (§4, #206) be exercised
  before it is frozen.

---

## 3. The 1.0 promise — what it covers

Once `1.0.0` ships, Zap adopts a **Go-1-style compatibility promise**:

> **A program that compiles and runs correctly under `1.0`, using only Stable
> surfaces, will continue to compile and run with the same behavior under every
> `1.x` release.**

This holds for the **entire life of the `1.x` series** (§7.1) and covers, for
the surfaces classified **Stable** by the 1.0 audit (§4, #206):

1. **Language** — the syntax and semantics in `SPEC.md` marked Stable: a valid
   Stable program keeps compiling and keeps its specified behavior.
2. **Standard library** — the documented Stable API: names, signatures, and
   documented contracts are preserved; only additions (§1.2) are made.
3. **CLI** — Stable subcommands, their flags, exit codes, and any `--json`
   schema explicitly stabilized for agent/tool consumers.
4. **Package format** — `zap.toml` / `zap.lock` per §1.4; a `1.x` toolchain
   resolves and builds any `1.y≤x` project.

### 3.1 What it explicitly does **not** cover

The promise is bounded. None of the following is covered, and relying on it is
not supported — it may change in **any** release, including a PATCH:

- **Experimental and Internal surfaces** (§4). Everything not on the Stable list
  produced by #206 is outside the promise, whether or not it happens to be
  reachable.
- **`@cache` built-in** (I#666, D-0115 — **Experimental**). Now that epic #661
  landed module-level persistent state, `@cache` ships as the memoization
  decorator: ordinary, `zap expand`-visible, type-checked Zap over a
  `@shareable` module-level dict (no hidden store), keyed by the argument tuple,
  unbounded for the process lifetime in v1 (a documented memory cost). It
  supersedes the D-0109 `@cache` deferral. An un-memoizable signature (a
  non-hashable, variadic, zero-parameter, generic, or no-return function, or a
  method, or `@cache` arguments) is a stable `ZAP5056` error. Experimental:
  surface (e.g. a future `maxsize`/LRU option) may still change pre-1.0.
- **Unsigned integer types** (#552, D-0019 amendment) — **Experimental**.
  `uint8`/`uint16`/`uint32`/`uint64` (short `uN` spellings) and pointer-width
  `usize` are first-class scalar types, reintroduced for the C FFI epic (#539)
  and array dtypes. Overflow wraps; there is no implicit signed↔unsigned
  conversion (a mixed operation is the stable `ZAP4015` error); implicit widening
  is allowed only up the fixed-width unsigned tower; `usize` converts only
  explicitly. `size_t` is not a Zap type — only the C mapping target of `usize`
  at the FFI boundary (`@repr(c)`, #542), so **adding unsigned type keywords
  reserves `uint8`/`uint16`/`uint32`/`uint64`/`u8`/`u16`/`u32`/`u64`/`usize`**
  (they were previously ordinary identifiers; pre-1.0 this needs no deprecation
  window, §2). Conversion to/from the arbitrary-precision `bigint` preserves the
  value across the full unsigned range (#2283): `bigint(u)` zero-extends, and
  `uintN(bigint)` is range-checked — a negative bigint or one `>= 2^64` raises a
  catchable `OverflowError`, while a value already in `[0, 2^64)` narrows modulo
  `2^width`. Expected to graduate to Stable with the numeric tower; the exact
  conversion/overflow surface may still change pre-1.0.
- **C FFI `extern`/`link` surface syntax** (#541, decisions/lang/541-extern-link-syntax.md,
  epic #539) — **Experimental**. The `extern "c":` foreign-function block and the
  `link:` linkage block (SPEC §13.1). FFI-1 is surface syntax only: the blocks
  parse and are carried in the AST but have no semantic effect yet — the type/ABI
  mapping and `@repr(c)` (FFI-2 / #542) and the codegen boundary + GC contract
  (FFI-3 / #543) land on top. Only the `"c"` ABI is accepted. Recognizing the
  block introducers **reserves `extern`/`link` and the directive words
  `system`/`static`/`source` contextually** — they stay ordinary identifiers
  outside a block slot, so this is strictly widening and needs no deprecation
  window (§2). Expected to graduate with the rest of the FFI surface; the exact
  spelling may still change pre-1.0.
- **Borrowed-bytes `strview` / `bytesview`** (#1082,
  `decisions/lang/1082-borrowed-bytes-strview.md`) — **Experimental**. A non-owning
  view over an existing `str`'s or `bytes`'s storage for read-only consumers
  (`dict.get`/`in`, hash, `==`, `startswith`/`endswith`/`contains`, `len`,
  `to_str`/`to_bytes`; and, with the owning type's rules, `v[i]`, iteration,
  `int in bytesview`, and `str(v)` / `bytes(v)`, #2668, #2676–#2678), created with `s.view()` / `s.view(lo, hi)` (codepoint
  bounds) or `b.view()` / `b.view(lo, hi)` (byte bounds, I#337) and sub-viewed with
  `v.view(...)` or `v[lo:hi]`. A stepped slice `v[a:b:k]` is an owned copy
  (#2670); otherwise it allocates nothing and copies nothing, and is affine: a view may
  not be a struct field, module global, collection element, or function return type
  (`ZAP5135`). **Adding the types reserves the keywords `strview` and `bytesview`**
  (previously ordinary identifiers; pre-1.0 this needs no deprecation window, §2).
  The surface may still change pre-1.0: the planned additions
  (`int()`/`float()`/`print()` taking a view directly; `find`/`index`/`count`/`is*`;
  and the implicit borrow at the call boundary of #1082's RFC) may reshape it.
  `str[a:b]` / `bytes[a:b]` slice semantics are unchanged.
- **Built-in decorator not in the v1 set** — `@inject` (I#472, D-0109).
  **`@inject` is declined for core**: dependency injection is a framework
  concern, provided by reflection-driven `Depends(...)` adapters (D-0089/D-0092),
  not a core decorator — there is no planned core `@inject`. The name stays
  reserved and is rejected with `ZAP5055`, a redirect to `Depends(...)`.
- **`@request_source` request-source injection** (#959, D-0198) — **Experimental**.
  Extends the reflection-driven handler adapter (D-0092): a top-level function
  marked `@request_source` is a request-derived parameter resolver, and a handler
  parameter whose default calls one (e.g. `str id = Path()`) is injected by the
  adapter — coerced from the named request source — rather than being a seam
  pass-through, composing with `Depends(...)`. The core recognizes only the
  `@request_source` annotation (not the resolver names), so the source vocabulary
  stays framework-defined. Additive over the Experimental reflection/adapter
  surface, so no stability promise; the resolver-call protocol
  (`Resolver(request, "name", marker-args…)`) and the handler-only scope may
  still change pre-1.0.
- **Module-level persistent state** (epic #661, D-0112) — **Experimental**. The
  module-level `const` form (#658 Phase 1) and the **mutable** form (#662 Phase
  2 — `T NAME = expr`, reassignable and mutable, a permanent GC root when
  reference-typed) are implemented, and the **precise-Immix static roots and
  write barrier** for pointer globals (#663) have landed: every pointer slot is
  walked and relocated through by the precise collector's static root table, and
  a reassignment of a mutable pointer global fires a `zap_gc_write_barrier` hook
  on the slot (a linkable runtime no-op today — the stop-the-world collector
  re-scans every root each cycle — reserved for a future generational/incremental
  mode). The **concurrency-safety surface** (#664, D-0113) is now implemented
  too: the **`@shareable`** marker and the static **sharing lint** (`ZAP5125`,
  below). The runtime data-race detector (`--race`, #665, D-0114) now has its
  CLI surface, design decision, and a live happens-before engine (slices 1–4,
  #677/#678/#679/#684) that reports racing shared-global **and shared heap-object**
  accesses (a `struct` field or `list` element), with channel / `WaitGroup` /
  `Once` edges and `MAXPROCS>1` validation; the main thread's own accesses and
  dict/set-element coverage remain tracked follow-ups.
  A module-level tuple-destructuring declaration is rejected
  (`ZAP3018`). The surface is expected to graduate to Stable, but is Experimental
  until then (§4).
- **`@shareable` marker + sharing lint** (#664, D-0113) — **Experimental**. The
  no-argument `@shareable` marker on a `struct` is a *trusted, unverified*
  assertion that the type is safe under concurrent shared access; it is
  reflectable via `reflect_has(T, "shareable")`, and the built-in `Atomic` /
  `Mutex` / `WaitGroup` / `Once` / `Counter` / `Queue` / `AtomicArray` /
  `ConcurrentMap` / `ConcurrentSet` / `ConcurrentStack` types carry
  it implicitly under one uniform rule. The sharing lint raises the non-fatal **`ZAP5125`**
  warning at a read/write of a mutable module global whose type is not
  `@shareable` (a `const` global never warns), suppressible per-site with
  `# noqa` / `# noqa: ZAP5125`. It is advisory — the program stays legal — and
  does not change what compiles. The marker name, the warning code, and the
  suppression and `--warnings-as-errors` mechanisms are expected to graduate to
  Stable; they are Experimental until the #206 audit.
- **`@scoped` affine resource marker** (#876, D-0159) — **Experimental**. The
  no-argument `@scoped` marker on a `struct` makes it a with-bound affine
  resource: each value must be consumed exactly once (by a `with` head or a move
  into another `@scoped` struct's field) and is torn down deterministically at
  scope exit, enforced statically. A `@scoped` struct must define both
  `__enter__` and `__exit__` (**`ZAP5127`**); a detached construction / `return` /
  store of a fresh `@scoped` value is rejected (**`ZAP5128`**); a `with`-bound
  value escaping its scope is rejected (**`ZAP5129`**). Scopedness is contagious
  through ownership and an owner's teardown auto-runs owned `@scoped` fields'
  `__exit__` in reverse declaration order. The marker name, the three codes, and
  the static rules are expected to graduate to Stable; they are Experimental until
  the #206 audit, and the affine checker's exact accepted/rejected boundary may
  tighten as composite consumers (#873) land.
- **`@dynamic` marker + `Any`-overuse lint** (#1729, `decisions/lang/1724-any-type.md`)
  — **Experimental**. `Any` is the dynamic-boundary escape hatch, not a
  general-purpose type (epic #1724): generics are the advertised default. The
  default-on **`ZAP5141`** lint raises a non-fatal warning wherever `Any` appears
  in a declaration's type surface a type parameter `[T]` would usually have
  served — a **function parameter** type, a **function return** type, or a
  **struct field** — whether the `Any` is bare or nested as a container element
  (`list[Any]`, `dict[str, Any]`). Local and module-global variable annotations
  and the boxing expressions (`Any(x)`, `x as Any`) are **not** linted. The
  no-argument **`@dynamic`** marker opts a genuine dynamic boundary (decoding
  data of unknown shape, serde, FFI, the reflection APIs) out: on a `fn` it
  silences the whole signature, on a single parameter just that parameter, on a
  struct field just that field, and on a `struct` all its fields. The warning is
  suppressible per-site with `# noqa` / `# noqa: ZAP5141`, and promotable to a
  fatal error with `--warnings-as-errors` (off by default). It is advisory — the
  program stays legal — and does not change what compiles. This mirrors the
  `@shareable` / `@scoped` contagion-lint escape markers exactly. The marker
  name, the warning code, the linted positions, and the suppression /
  `--warnings-as-errors` mechanisms are expected to graduate to Stable; they are
  Experimental until the #206 audit.
- **Runtime data-race detector `--race`** (#665, D-0114) — **Experimental**. The
  `--race` flag (alias `-race`) on `run`/`build`/`ir`/`test` enables a test-time
  runtime data-race detector for the light concurrency model (epic #661); it is
  off by default and, like the sharing lint, is a diagnostic that never changes
  what the language accepts. The design is settled (a Zap-native happens-before
  detector, scoped to the ZAP5125 shared-global set) and the engine is now
  **live** (slices 1–4, #677/#678/#679/#684): a vector-clock happens-before engine
  reports a racing shared-global **or shared heap-object** access with a source
  location and exits non-zero, while `Atomic`/`Mutex`/channel/`WaitGroup`/`Once`-
  and `concurrent`-collection-synchronized programs are clean. Happens-before
  edges live: spawn, `Mutex` lock/unlock, channel send/receive (rendezvous +
  buffered), `WaitGroup` `done`→`wait`, and `Once` `once_end`→waiter; the engine
  is validated under `ZAP_MAXPROCS>1`. Heap coverage (slice 4) spans `struct`
  fields and `list` elements, with shadow state keyed on the object's stable
  header identity so it survives precise-Immix evacuation. Remaining follow-ups:
  the **main/native thread's** own accesses are untracked (a main-vs-coroutine
  race is missed; races between spawned coroutines are caught), **dict/set
  element** and **interface/boxed-payload** heap coverage, and full multi-frame
  stack traces await the I#475 unwinder. The
  flag name and its non-legality-changing, off-by-default semantics are expected
  to graduate to Stable; they are Experimental until then. The detector's report
  format is diagnostic output (below) and is not itself a covered surface — its
  exact wording, the coroutine names, the byte-span locations, and the non-zero
  exit code (66) may change.
- **`sys` CPU-feature introspection** (`sys.cpu_has(name)` / `sys.cpu_source()` /
  `sys.cpu_sve_vl()`, #943, D-0192) — **Experimental**. A read-only query over the
  `cpu_features` detector, keyed by stable documented feature **names** (`"avx2"`,
  `"neon"`, `"sve"`, …; case-insensitive, aliases accepted); an unknown or
  arch-foreign name is false, never an error. It is diagnostics/observability only
  — the internal feature-bit taxonomy and the dispatch mechanism (#944) are NOT a
  public surface (§1.5). The *names* are intended to graduate to Stable (stability
  is on the names, not the bit indices); the methods are Experimental until the
  #139 facility's programmer-facing surface (`arch.cpu.has`) is finalized, and the
  flat `sys.cpu_*` spelling may be superseded by a nested `sys.cpu.*` facade. The
  rest of `sys` (§4's Stable list) is unaffected.
- **`@multiversion` function decorator** (#944, epic #139, D-0193) —
  **Experimental**. `@multiversion("avx2", "default")` on a free function
  compiles one clone per CPU-feature tier + a runtime resolver/dispatcher reading
  `cpu_features`, dispatching to the best clone the host supports; a `"default"`
  tier is mandatory (**ZAP5133**). The tier NAMES are the stable `cpu_features`
  names (above); the clone/resolver/dispatch mechanism, the `$mv$` symbol
  scheme, and whether dispatch uses a pointer or an `ifunc` are all internal and
  NOT a covered surface (§1.5) — an observable program behaves identically
  whichever clone runs. The decorator name and its mandatory-`default` rule are
  expected to graduate to Stable; the standalone `@target_feature` building block
  and its unsafe-to-call-directly rule now ship (#963, D-0200, below).
- **`@target_feature` + `unsafe:` + `arch.cpu_has`** (#963, epic #139, D-0200) —
  **Experimental**. `@target_feature("avx2")` on a free function compiles its body
  with that CPU feature enabled; it is **unsafe to call directly** (a SIGILL risk)
  and a direct call is rejected (**ZAP5134**) unless it is inside an `unsafe:`
  block (a new compound statement / hard keyword — an ordinary block that permits
  such a call; it does NOT widen memory safety and has no runtime effect). The
  feature name is a stable `cpu_features` taxonomy name (not `"default"`).
  `arch.cpu_has(name) -> bool` is the portable Zap-level CPU-feature query over
  the #943 detector (same runtime semantics as `sys.cpu_has`), compiling on every
  target, with a compile-time-validated string-literal name. For automatic *safe*
  dispatch prefer `@multiversion` (its clones are never called unguarded). The
  feature NAMES and the `@target_feature`/`unsafe:`/`cpu.has` surface are expected
  to graduate to Stable; the clone/stamp/LTO mechanics stay internal (§1.5). The
  `.feature` dotted-enum spelling and the over-reading SSE4.2 string ops that also
  use `unsafe:` are later additions.
- **`arch.x86_64` / `arch.aarch64` intrinsics modules** (#962, epic #139,
  D-0199) — **Experimental**. The curated Tier-2 escape hatch: `import
  arch.x86_64 as x86` / `import arch.aarch64 as a` exposes `crc32c_u8/u16/u32`
  (→ uint32) / `crc32c_u64` (→ uint64), `popcount_u32/u64` (→ uint32), and
  `prefetch(buf: bytes|str[, locality])`, each lowering to the matching hardware
  instruction. Off the default surface (an explicit `arch.*` import); all three
  are memory-safe (no `unsafe` gate). Importing the wrong arch for the build is a
  compile error (**ZAP3019**) — no silent fallback (D-0079) — so an `arch.*`
  import is normally written inside a `when target.arch` cfg arm. `crc32c_*` is
  CRC32C / Castagnoli (NOT the ISO/zlib CRC32 of `zlib.crc32`/gzip). The op set
  is expected to grow (the over-reading SSE4.2 string compares and non-temporal
  stores are deferred and need an `unsafe` construct); the exact lowering shim is
  internal and not a covered surface (§1.5). A pre-SSE4.2 x86 (or non-CRC
  aarch64) CPU traps on `crc32c_*` — the honest hardware contract.
- **`hash.crc32c(data: bytes|str) -> uint32`** (#962, epic #139, D-0199) —
  **Experimental**. The portable friendly CRC32C (Castagnoli) checksum wrapper
  (iSCSI convention: reflected, init/final-XOR 0xFFFFFFFF), bit-identical to
  folding the hardware `arch.*.crc32c_*` intrinsic. Compiles and runs on every
  target with no `arch.*` import. `crc32c`, never a bare `crc32`; it is NOT the
  ISO/zlib CRC32. The name is expected to graduate to Stable.
- **Floating-point determinism policy** (`--fp=strict|default|fast` + `math.fma`,
  #946, D-0196) — **Experimental**. The `--fp` flag selects whether codegen may
  change FP rounding structure for speed: `default` contracts (`a*b+c` may fuse to
  an FMA) but never reassociates reductions; `strict` is bit-exact; `fast` adds
  reduction reassociation (warned, width-dependent). `math.fma(x, y, z)` is the
  explicit single-rounding fused multiply-add, bit-identical across targets. The
  three level names, the speed-by-default rule, and `math.fma`'s name + semantics
  are intended to graduate to Stable; the exact fast-math flags, the pinned
  reduction grouping (defined by the policy, implemented in the array kernels),
  and the deferred `@strict_fp` region marker are Experimental until then. Integer
  and float `min`/`max` reassociation is always sound and is not governed by this
  flag.
- **Bug-for-bug behavior.** We reserve the right to fix bugs; see §3.2.
- **Timing, performance, and resource use** — GC algorithm and pauses (Boehm vs
  precise Immix, D-0009), scheduler fairness and ordering of coroutines,
  allocation behavior, compile times, binary size.
- **Unspecified ordering** — iteration order of `dict`/`set` and any collection
  whose order the spec does not pin; map randomization.
- **Value representation and memory layout** — see §1.5.
- **Diagnostics** — the text, formatting, and wording of error/warning messages,
  stack-trace rendering, and `--help` prose. (A `--json` diagnostic schema is
  covered **only** once explicitly stabilized.) **Exception:** the stable
  `ZAPnnnn` **error codes** — their numbers and documented *meaning*, not the
  message prose — are a covered surface once marked Stable; see **§3.4**.
- **Diagnostic/introspection command output** — `zap ir`, `zap expand`, and the
  format of runtime dumps (`SIGQUIT`/`runtime.coroutine_dump()`, D-0058).
- **The runtime/ABI** (§1.5) and anything under `design/IR.md`,
  `design/RUNTIME-ABI.md`, and the `zaprt` internals.
- **Security fixes** — see §3.3.
- **Platform additions** — gaining support for a new platform is non-breaking
  (§7); only *dropping* one is breaking.

### 3.2 The bug-fix carve-out

A conforming program is one whose behavior is determined by `SPEC.md` and the
Stable surfaces. If a program's behavior depends on an **unspecified** detail,
or on a **defect** (a miscompilation, a crash, a divergence from the spec), then
fixing that defect is **not** a breaking change even though the program's
observable behavior changes. Such fixes ship at PATCH or MINOR. When a fix is
expected to affect real code in practice, it is called out in the `CHANGELOG`.

This is the standard escape valve (as in Go and Rust); without it, no bug in a
1.x release could ever be fixed.

### 3.3 The security / soundness carve-out

A fix for a security vulnerability or a type-/memory-safety unsoundness may, if
there is no compatible alternative, change the behavior of a Stable surface in a
**MINOR or PATCH** release. Such a change:

- is scoped **as narrowly as possible** to the vulnerable behavior;
- is documented prominently in the `CHANGELOG` and `SECURITY.md`, with the
  rationale and any migration;
- requires a `DECISIONS.md` entry and maintainer sign-off.

This carve-out is **not** a general backdoor around §6; it exists only for
security and soundness.

### 3.4 Error codes (I#157/F1)

Every diagnostic the toolchain emits carries a stable **error code** of the form
`ZAPnnnn` (`ZAP` + four digits; the leading digit groups by category/phase —
`1` lex, `2` parse, `3` name, `4` type, `5` semantic, `6` back end). The code,
**not** the human-readable message, is the machine-parseable, compatibility-
governed identifier that tools and coding agents key off. `zap explain <ZAPnnnn>`
prints a code's category, title, and meaning.

Every command that compiles a program prints a diagnostic the same way. A
back-end (`ZAP6xxx`) or `@derive` diagnostic looks the same under `zap build`,
`zap run` and `zap test` as under `zap ir`: code, `file:line:col`, source line
and caret (I#2602). Text labelled `codegen error:` is not a diagnostic about the
program. It reports a toolchain failure (LLVM, runtime compile, link) and has no
code.

For a code marked **Stable** (see §4), within a MAJOR:

- A code's **documented meaning** — its category and the condition it identifies,
  as recorded in the code registry / `zap explain` — is **stable**. The same
  condition keeps reporting the same code.
- **Adding** a new code is a backward-compatible **MINOR** change (§1.2).
- **Renumbering, removing, or repurposing** a Stable code (making it identify a
  different condition) is **breaking → MAJOR**, after deprecation (§5).
- The **message text** attached to a code is **not** stable and may change in any
  release, PATCH included. Consumers must key off the code, never the prose.
- **Broadening** a code — making it cover more cases while its documented meaning
  still holds — is a MINOR change. **Narrowing** it — so a condition that
  previously produced the code now produces a different one — is breaking for the
  old code (it is a repurposing from that condition's point of view).
- A code's recommended **severity** may be relaxed (error → warning) at a MINOR;
  **tightening** it (warning → error) can turn a program that compiled into one
  that does not, so it is governed as a language change (MAJOR, or the §3.2
  bug-fix carve-out when the program was non-conforming).
- The `--json` / `zap mcp` diagnostic `code` field is part of that diagnostic
  schema, and per §3.1 the schema is covered only once explicitly stabilized.

**Tiering.** Pre-1.0 (§2) makes no promise and codes may be **renumbered freely**
until the stable set is frozen. The **#206 spec-freeze audit** (D-0076) ratifies
the Stable set: **every non-meta code** — the lex/parse/name/type/semantic/
back-end categories — is **Stable**, and the rules above bind it. The **meta
band** (`ZAP0001` ICE, `ZAP0002` feature-not-yet-implemented) is **excluded**:
an ICE is Internal and "not-yet-implemented" is transient, so neither carries a
meaning promise. See §4.4.

---

## 4. Stability tiers and graduation

Every public surface sits in exactly one tier. The tier is recorded where the
surface is documented (`SPEC.md`, the decision log, the reference) and is the
contract for that surface.

- **Stable** — covered by the §3 promise. Changed only additively (§1.2) or via
  the §6 process.
- **Experimental** — shipped but **not** promised. May change or be removed in
  any release (with a `CHANGELOG` note). Intended for surfaces we want real-world
  use of before committing. A use of an Experimental surface is **opt-in and
  signposted** (see §4.1).
- **Internal** — not a public surface at all; no documentation contract and no
  promise. The runtime/ABI (§1.5), ZIR, codegen, and diagnostic command output
  live here.

The pre-1.0 `os.getenv(key)` return type is `Optional[str]`. Callers can
supply a string fallback to retain a `str` result. Existing directory creation
policies are documented with the [OS parity changes](PYTHON_DIFFERENCES.md#os-environment-and-filesystem-1776).

### 4.1 Signposting experimental surfaces

Pre-1.0 (§2) **everything is effectively Experimental** regardless of label.

At and after 1.0, an Experimental surface must be *unmistakable* at the point of
use. The mechanism itself is implemented under the tooling track (not this
policy), with this **required behavior**: using an Experimental language feature
or `std` API is gated behind a **documented opt-in** — the design target is a
per-project `[experimental]` allow-list in `zap.toml` plus a compiler flag, and
the toolchain **warns** on any use of an Experimental surface that is not
explicitly opted into. Until that gate ships, Experimental surfaces are marked
as such in the reference and enumerated by the #206 audit, and carry **no**
promise whether or not they are reachable. "I could reach it, so it must be
stable" is never a valid assumption.

### 4.2 Graduation: Experimental → Stable

- Happens in a **MINOR** release (it is a backward-compatible addition of a
  promise, §1.2).
- Requires a **`DECISIONS.md` entry** recording the final surface and the intent
  to freeze it, and the surface must be fully documented in `SPEC.md` / the
  reference.
- From that release on, the surface is covered by §3 and may only change per §5
  and §6.

### 4.3 Demotion and removal of Experimental

- An Experimental surface may be changed or removed in any release with a
  `CHANGELOG` note; post-1.0 it does **not** get the §5 deprecation window
  (which protects **Stable** surfaces only).
- A Stable surface is **never** silently demoted to Experimental; removing its
  promise is a breaking change (§6) and happens only at a MAJOR, after
  deprecation (§5).

### 4.4 The ratified 1.0 Stable set (#206)

The `sys` process and stream accessors support read-only attribute syntax.
`sys.exit` terminates after flushing output. Stack overflow is a fatal runtime
condition and the byte limit depends on the executing stack. See
[system behavior](PYTHON_DIFFERENCES.md#process-arguments-sysargv-1893).

This is the **authoritative** Stable/Experimental/Internal classification for
1.0, ratified by the spec-freeze audit (#206, epic Area D1) and recorded in
**D-0076** (`design/0029-spec-freeze.md`, which carries the per-surface
justification and the surveyed implementation evidence). It supersedes the
provisional seed that previously sat here. Post-freeze, surfaces graduate
Experimental→Stable additively at a MINOR (§4.2); the Stable set only grows
within 1.x (§1.2).

Tier key: **S** Stable (covered by the §3 promise), **E** Experimental (shipped,
not promised), **I** Internal (no contract). `SPEC.md` Appendix B carries the
matching per-section tier; this table is the cross-surface source of truth.

**Language (`SPEC.md` §1–§16).**

| Surface | Tier |
|---|---|
| Lexical structure/literals; declarations + `const`; scalars + conversions | **S** |
| `str`/`bytes` + interpolation (**behaviour change**, #2679: an integer byte probe `x in b` outside 0..=255 raises `ValueError` instead of returning `False`, on `bytes`, `bytearray` and `bytesview`; every bytes-like probe is a subsequence search, #2700); codepoint indexing/slicing/iteration + comparison + methods (`upper`/`lower`/`strip`/`split`/`join`/`find`/`index`/`replace`/`startswith`/`endswith`/`contains`/`encode`) + `ord`/`chr`/`char`/`str`/`int` (#284; additive to the Stable `str` type, ASCII-only case folding in v1); **plus the thin method set (#971, D-0210): whitespace/`maxsplit` `split` + `rsplit`, `splitlines`, `count`, `rfind`/`rindex`, `removeprefix`/`removesuffix`, char-set `strip`/`lstrip`/`rstrip`, `ljust`/`rjust`/`center`/`zfill`, `title`/`capitalize`/`casefold`/`swapcase`, `isdigit`/`isalpha`/`isalnum`/`isspace`/`islower`/`isupper` (ASCII classification/case only; the position- and character-oriented methods are **codepoint**-based not byte-based (epic #1638): `rfind`/`rindex` return codepoint indices like `find`/`index` (#1630), `count("")` is `len(s)+1` (#1634), `expandtabs` counts columns in codepoints (#1635), char-set `strip`/`lstrip`/`rstrip` trim whole codepoints — always valid UTF-8 (#1636) — and `ljust`/`rjust`/`center` repeat a one-codepoint `fill`, raising a catchable `TypeError` on a fill that is not exactly one codepoint (#1648) — superseding D-0210's byte-based forms); plus `translate`/`format_map`/`expandtabs` (#1034, D-0214): char-map translate over a `dict[str,str]` (keyed by whole codepoint, #1637 superseding D-0214's byte-keyed form), `{name}`-field `format_map` (missing field → KeyError; `:`/`!` specs are a v1 follow-up), and tab expansion; plus `partition`/`rpartition` (#1029, D-0218): first/last-separator split to a `(str, str, str)` tuple; plus `__hash__() -> int64` (#1064): the user-callable str/bytes hash, the same seeded wyhash the dict/set key path uses — equal strings hash equal within a run but NOT across processes (seeded per process; `ZAPHASHSEED` pins a fixed seed), so persist a named digest, not a `__hash__()`; plus the bulk **byte-table** translation `bytes.maketrans(frm, to) -> bytes` + `b.translate(table[, delete]) -> bytes` (#1099, `decisions/stdlib/1099-bytes-translate-maketrans.md`): a 256-byte table applied in one native pass, with an optional delete set (deletion wins over remapping, CPython parity); length faults raise a catchable `ValueError`. This is a `bytes`-only method, distinct from `str.translate`'s `dict[str,str]` code-point map** | **S** |
| f-string codegen + the format mini-language (`{expr}`, `{expr:spec}`, D-0026) + the `str`/`int`/`float`/`bool`/`format` conversion builtins (#285/#282; additive; `!r`/`!a` conversions still not accepted) | **S** |
| Display protocol — one renderer behind `print`/`str`/f-strings/REPL/doctests (#274, D-0124): a struct renders the default `TypeName(field=value, …)` when it defines no `__str__`/`__repr__`/`@derive(Repr)`, a tier-1 enum `EnumName.VARIANT`, a tier-3 data-carrying enum `EnumName.Variant(field=value, …)` / `EnumName.Variant` (#706), a tuple `(v0, v1, …)`, and `list`/`dict`/`set` their Python forms (`[…]`/`{…: …}`/`{…}`; empty `[]`/`{}`/`set()`), all recursing through fields/elements; overrides win. Follows Python's `str`/`repr` quoting — a nested string shows quoted (`'a'`), `bytes` as `b'…'`; a top-level bare string stays unquoted, but a top-level `bytes` renders its `b'…'` repr at every position (#2178, decisions/lang/2178-bytes-repr.md) — `print(b"ab")`/`str(b"ab")`/`repr(b"ab")` all give `b'ab'`, matching CPython; an explicit decode is the 2-arg `str(bytes, encoding)` form (#1459). **Behaviour change:** `@derive(Repr)` now renders a `str` field quoted (`tag='a'`, was `tag=a`) and recurses through all field types (was int/bool/str only). A `char` renders Python-style (`'a'`) in every position and an `int32` as a decimal, since #709 made `char` a distinct IR type (D-0125); `bool` elements render `True`/`False`. An **interface value** renders as its concrete type would, by dynamic dispatch through the interface's itable renderer slot (#707) — so a struct behind an interface renders its fields (tier-1/tier-3 enum, tuple, container) exactly as a concrete value. **Not-yet** (#274 follow-up): no recursive cycle guard (latent — a cycle is not yet constructible, #707); no object-identity form | **S** |
| `list`/`dict`/tuples + value/reference semantics; tuples are hashable, so a tuple of hashable elements is a valid dict key / set element with structural hash/eq (#680, D-0122); the typed empty collection constructors (`set[T]()`/…) accept composite element types, and `Optional[T]` (hashable `T`) is a valid dict key / set element — `None` and a present value both hashable (#703, #704, D-0123); **list mutation methods: `append`/`sort` plus `extend`/`insert`/`remove`/`count`/`clear` (#977, D-0220; `remove`/`count` compare by value); plus `pop([i])`/`index(value[, start[, stop]])`/`reverse()`/`copy()` (#1095, decisions/stdlib/1095-list-pop-and-methods.md — `pop` O(1) at the end, negative indices, empty/out-of-range → catchable `IndexError`; `index` first match or `ValueError`; `copy` shallow; positional-only, matching CPython), which completes CPython's `list` method set bar slicing (syntax, D-0030)** | **S** |
| Structs + methods + `value struct`; interfaces; enums tier-1 **and** tier-3 sum types (D-0046). Structural interface conformance (D-0016) covers **any type with the method set** — a struct OR either enum tier conforms and is usable as an interface value (#731); a tier-3 enum boxes its tagged-struct pointer, a tier-1 enum boxes its scalar tag into a heap cell, dispatching through the itable. Methods are callable directly on a tier-1 enum value too (#731). **Not-yet** (pre-existing interface follow-ups, structs and enums alike): a concrete value in an interface-typed *collection element*, and *refined-supertype* method dispatch on an interface value | **S** |
| Operators + overloading + `@derive(Eq, Ord, Hash, Repr)` (in-place `__iadd__`-family **not-yet**) | **S** |
| Control flow (incl. `do`/`while`, `match`); iteration protocol (D-0048), including the explicit built-ins `iter(x)` / `next(it[, default])` (#1382, decisions/lang/1382-iterator-protocol.md): `iter` returns a precise **reified iterator** over any built-in iterable container (`list`/`set`/`heap`/`deque`/`oset`/`tuple[T]`/`dict` keys/`str`→`char`/`bytes`/`range`) or a protocol iterator (idempotent on one), so `next(iter(xs))` is the exact element type; `next(it)` raises a catchable `StopIteration` at exhaustion and `next(it, default)` returns `default`. Plus `map(func, *lists)` / `filter(pred, list)` (#1390), materialized `list` adapters (`map` → `list[R]`, `filter` → `list[T]`) composing with `for`/`list()`/`sum()`. **Not-yet** (documented follow-ups): strictly-lazy `map`/`filter`, `filter(None, xs)`, and `iter()` over an abstract `Iterator[T]`-typed value | **S** |
| Functions/lambdas/generators; default/keyword/variadic args; comprehensions/slicing; generic type arguments inferred from lambda bodies and the unit type `None` (`-> None`, `T = None` from a no-result callable, #2071) | **S** |
| First-class function values + closures (D-0067) | **S** |
| Exceptions, incl. explicit cause chaining `raise ... from` (D-0103) and bare `raise` re-raise in a handler (#657, D-0116; out-of-handler cases rejected at compile time with ZAP6002); exceptions as first-class values (#2070: exception-typed variables/fields/params/elements, `except E as e` binds the object, `raise e` keeps its type; identity-hashed dict keys / set members #2462; `repr` names the dynamic class #2463); `with` / context managers (D-0069); modules/imports/visibility (D-0028/D-0081, `design/0034-modules.md`) | **S** |
| Regex (D-0010); decorators & annotations core (D-0036) + `@derive(Json)`; built-in decorators `@default`/`@validate`/`@range` (D-0101), `@deprecated` use-site warning (D-0109) and `@shareable` marker (D-0113, **E**); behavioral `before`/`after`/`wrap` (D-0108) | **S** |
| Generics incl. bounds (D-0064); a generic struct instance is never stored or passed as another instance or another representation (located ZAP4001/ZAP4021, #2467), and a bare generic constructor takes its type arguments from its annotation. The type checker carries a generic struct/enum instance's type arguments (#2476, decisions/lang/2476-generic-instance-type-arguments.md): `Box[int64]` and `Box[str]` are distinct (invariant; an argument-less `Box` or an `Unknown` argument is a wildcard), field reads / method results / method arguments / explicit `Box[int64](...)` constructor fields are typed through the arguments, and a struct field store `recv.f = v` is type-checked. Interface method calls (through an interface value, a bounded type parameter, a field or a call result) type-check their arguments against the interface signature (#2479). A generic interface used as a value type (`Sink[int64]`) is dispatched through its own per-instantiation table, so a method typed by the interface's type parameter is called with the real types (#2484, decisions/lang/2484-generic-interface-value-instances.md); sema checks conformance with a generic struct instance's arguments and a generic supertype's arguments substituted, and infers type parameters from an `Iface[E]` parameter (#2495, decisions/lang/2495-generic-interface-conformance.md). Generic struct and enum method bodies specialize on demand (#2471, #2581), and generator methods on concrete instances return iterators (#2582) | **S** |
| `tuple[A, B, ...]` (two or more type arguments) is the fixed tuple `(A, B, ...)`; `tuple[T]` and Python's `tuple[T, ...]` are the variadic tuple (#2477, decisions/lang/2477-multi-argument-tuple-type.md); `zap fmt` prints the canonical `(A, B)` / `tuple[T]` | **S** |
| A fixed-tuple index `t[k]` and slice bound `t[lo:hi:step]` take any folded integer constant — literals (a negative index counts from the end), `True` / `False`, `+ - * // % **` over constants and `len(t)` of a fixed tuple (#2672, #2699, decisions/lang/2667-array-in-tuple-constants.md); **additive**: every form accepted before is unchanged | **S** |
| Coroutines/channels/`select`/`scope:`/`spawn detached` (D-0031/0044/0045); sync primitives + `Atomic[T]` (D-0032/0066); `Optional[T]` (D-0065; a bare value lifts to `Some` only when coercible to `T`, #2468; a field read, field store or method call on an unwrapped `Optional` is a located ZAP4102, and a bare `None` for a scalar, named-constant enum or `value struct` is a located ZAP4101, #2606, decisions/lang/2606-none-non-nullable-sema.md) | **S** |
| `set[T]` — literals `{1, 2, 3}`, comprehensions `{x for x in xs}`, `.add`/`in`/`len`/iteration, and the `set[T]()` / `set(iterable)` constructors (#608/#609, graduated per D16/D17); Python's mutation and set-algebra methods `remove` (KeyError) / `discard` / `pop` (KeyError when empty) / `clear` / `copy` / `union` / `intersection` / `difference` / `symmetric_difference` / `update` / `intersection_update` / `difference_update` / `symmetric_difference_update` / `issubset` / `issuperset` / `isdisjoint`, any-iterable operands, positional-only arguments (#2480, decisions/lang/2480-set-mutation-and-algebra-methods.md); the operators `\|` `&` `-` `^` and the in-place `\|=` `&=` `-=` `^=` (both operands sets of the same element type, #2487, decisions/lang/2487-set-operators.md); a display `{None, 1}` in a `set[Optional[T]]` context (#2486) | **S** |
| Collection element invariance: an existing collection is never used as one of a representation-changing element type (`Optional`, float, interface), a located ZAP4001; displays, comprehensions and `*spread` convert per element; `list.extend` takes any iterable and converts each element (#2493, decisions/lang/2493-collection-element-invariance.md) | **S** |
| `char` vs `str` comparison by value (#2541, decisions/lang/2541-char-str-value-comparison.md): a `char` compares as the one-codepoint `str` it renders to in `==`/`!=`, ordering, chains, `in`/`not in` (substring; by value in every container of the other text type), `Optional` operands, element-wise `list`/`deque` comparison and `match` literal arms; a `char` against a number compares its codepoint. Containers of `char` and of `str` (`set`/`dict`/`oset` equality, set subset ordering, fixed tuples across layouts, nested and `Optional` containers) compare the same way (#2559). **Behaviour change:** `ch == "/"` was a constant `False`. A `match` literal that can never equal the scrutinee is ZAP4099 | **S** |
| A program's own names shadow built-ins (#2458, #2457, decisions/lang/2458-program-names-shadow-builtins.md): a top-level function, module variable, struct, enum, interface or alias named like a built-in (`len`, `open`, `close`, `range`, ...), a runtime seam (`zap_*`) or a prelude function (`new_counter`) shadows it in the program's code, and a local or parameter shadows a built-in in its scope; the prelude and stdlib keep the real built-ins. **Behaviour change:** these definitions used to be ignored at call sites. Calling a non-callable local is ZAP4100 | **S** |
| `dict` merge `\|` / `\|=` (PEP 584, #2494, decisions/lang/2494-dict-merge-operators.md); `dict[Optional[K], V]` displays with `None` / bare keys and bare-key probes (#2496, decisions/lang/2496-dict-optional-keys.md); `dict.update` / `pop` (KeyError without a default) / `popitem` (KeyError when empty; which entry is unspecified) / `setdefault` / `clear` (#2505, decisions/lang/2505-dict-mutation-methods.md); compile-time element checks: an unhashable key / set element (#2516), an unorderable heap element (#2517) and an unsigned collection element (#2518) are a located ZAP4024; a function value as a key or set / oset element (bare or inside a structural key) and an interface `oset` element (#2600, #2612, #2613, #2635) likewise; `dict.get` / `setdefault` / `pop` defaults and `list` / `deque` probes follow the element-store rule (#2601, #2614, #2615, decisions/lang/2600-collection-element-kinds.md) | **S** |
| Iteration builtins over any iterable — `min` / `max` / `any` / `all` / `enumerate` / `zip` / `map` / `filter` / `str.join`, `filter(None, xs)`, standalone `enumerate` / `zip` values (#2492, decisions/lang/2492-builtins-take-any-iterable.md); ordering `key=` as a `lambda` / one-argument builtin / `str` method / `None` (#2491, decisions/lang/2491-key-functions.md); located orderability check for `sort` / `sorted` / `min` / `max` (#2490, decisions/lang/2490-sort-orderability-check.md) | **S** |
| Numeric arrays / SIMD + dtype promotion (D-0011), including region stores (#2671, #2682, #2685) and advanced-index stores through index arrays and masks, alone or mixed with other axes, with NumPy broadcasting (#2686, #2689, #2690, #2691; **behaviour change:** a lone `a[ix] = v` now broadcasts, reads an overlapping value first and checks every index before writing), and `x in a` as NumPy's `(a == x).any()` (#2667); C-style bitfields (D-0068); Python interop; `@derive(Yaml)`/`@derive(Csv)` | **E** |
| `when target.*` compile-time conditional compilation (D-0079, I#139 Phase 1) | **E** |
| Compile-time reflection + user-extensible `@derive` — `reflect.type_info(T)` + the reflection records, `comptime for` / `comptime <expr>` / the comptime variant-match arm, `reflect.field`/`set_field`/`construct`/`construct_variant`, `@derivable(Trait)`/`@derive(Trait)`, the pure/sandboxed comptime subset with the `not available at comptime` backstop, the `ZAP70xx` diagnostics + instantiation backtrace, and the compile-time cost model (epic #1248, `docs/COMPTIME.md`; the machinery the prelude `@derive(Json)` and bundled `serde` are built on) | **E** |
| Module-level persistent state — `const` (immutable, #658 Phase 1) and mutable (`T NAME = expr`, reassignable/mutable, GC root; #662 Phase 2) bindings at module scope, eager import-topological init, precise-Immix static roots + write barrier for pointer globals (#663) (D-0112, epic #661). The runtime `--race` detector is live for module globals (happens-before engine; spawn + `Mutex` + channel + `WaitGroup` + `Once` edges, `MAXPROCS>1`-validated; #677/#678/#679) | **E** |
| Concurrency-safety surface — the `@shareable` struct marker (reflectable) and the static sharing lint `ZAP5125` (a warning on shared mutable non-`@shareable` module globals), with `# noqa` per-site suppression and the `--warnings-as-errors` policy knob (D-0113, #664) | **E** |
| Value/memory layout, enum/closure representation (§1.5) | **I** |

**Standard library (per module; `crates/sema/src/modules/`, D-0056).**

The `xml` module remains Experimental, including strict parsing, ElementPath,
pull parsing, document wrappers, parser targets, and canonicalization.
[XML decision](../decisions/stdlib/2530-2534-xml-document-and-stream-apis.md)


| Surface | Tier |
|---|---|
| Built-ins (`print`/`len`/`range`/`assert` — a `range` value slices into a `range` and renders as `range(start, stop[, step])`, as in CPython (#2662, #2692) — scalar/container ctors, `heap[T]` (+ #978 ergonomics, D-0236: O(n) heapify `heap[T](xs)`, `h.replace`/`h.pushpop` = heapreplace/heappushpop, and the `heap.nlargest`/`heap.nsmallest(n, it[, key])` top-K helpers with an optional `fn(T) -> K` `key=`; max-heap stays the `cmp="max"` flag; [#1873 heap parity](../decisions/stdlib/1873-heap-parity.md) adds tuple ordering, priority snapshots, membership and mutation, top-K over iterables, and lazy `heap.merge`), `deque[T]`/`oset[T]` #983 (`oset` of any hashable element — struct, tuple, `Optional`, float — #2506), `set[T]()`/`set(iterable)` #609, `ord`/`chr`/`char`/`str`/`int` #284, `float`/`bool`/`format` #285, `bytes` type + `bytes(x)` #337, `bytes`/`bytearray(str, encoding, errors)` + `str.encode(encoding, errors) -> bytes` and `UnicodeEncodeError` ⊂ `ValueError` #2519 (**behaviour change:** `str.encode()` returned `list[int]`; [decision](../decisions/lang/2519-str-encode-bytes.md)), `str(bytes, encoding, errors)` with the same codec names, `LookupError` for an unknown codec or handler and `UnicodeDecodeError` for a strict failure #2523 (**behaviour change:** both were `ValueError`; [decision](../decisions/lang/2523-str-decode-cpython-errors.md)), `hash_combine(acc, h) -> int64` #1064 — folds a field hash for a hand-written `__hash__`, the same mixing `@derive(Hash)` uses; scalar/str/bytes `.__hash__() -> int64` #1064) | **S** |
| `io`, `fs`, `os`, `sys`, `process`, `math` (elementary libm set + the everyday scalar additions #973, D-0234: integer math `gcd`/`lcm`/`factorial`/`comb`/`perm`/`isqrt` → `int`; `degrees`/`radians`, the hyperbolics `sinh`/`cosh`/`tanh`/`asinh`/`acosh`/`atanh`, accurate variants `expm1`/`log1p`/`exp2`/`cbrt`, and special functions `gamma`/`lgamma`/`erf`/`erfc`; classify/compose `isfinite`, `isclose(a, b, rel_tol=1e-9, abs_tol=0.0)`, `copysign`/`nextafter`/`remainder`/`ldexp`, tuple-returning `modf`/`frexp`; and the list reductions `prod`/`sumprod` (element-typed) / `fsum` (Shewchuk-exact) / `dist`), `random`, `time`, `datetime` (incl. `strftime` / 2-arg `format` custom formatting, #286; `strptime` parsing + SigV4/epoch/iso8601/rfc822 round-trips, #338; plus date arithmetic / comparisons / field helpers — `add`/`diff`/`before`/`after`/`equal`/`weekday`/`isoweekday`/`day_of_year` (#974, D-0221; whole-second instant math); plus the **bundled IANA timezone database** (#1045, D-0225): a zone-aware `DateTime` (an `offset` + `is_aware` field), `datetime.zone(name)` / `fixed_offset(minutes)` → the prelude `TimeZone` value struct, `astimezone(dt, tz)` (offsets looked up by instant, so a named zone is correct per-date and never surfaces its LMT for a modern instant), offset-aware `isoformat` / `rfc3339` + `rfc3339_parse`, and meaningful `%z` / `%Z` once a value is aware); plus **`datetime.replace(dt, year=…, …)`** (a copy with some civil fields changed, the zone preserved) and the **separate `Date` / `Time` value structs** (#1046, D-0226): `datetime.date(y, mo, d)` / `time(h, mi, s)`, `to_date` / `to_time` / `combine` / `date_today`, with `isoformat` overloaded across `DateTime` / `Date` / `Time`; plus the reconciled **`Duration` type** (#1047, D-0227): a prelude `value struct Duration { int64 nanos }` (Go-style, with `+`/`-`/`*`/comparison operators) shared by `time` and `datetime` — `time.seconds`/`millis`/`micros`/`nanos` return it, `time.to_seconds`/… and `time.sleep_for` take it, `datetime.add(dt, delta)` takes it and `datetime.diff` returns it, so the ns↔s unit mismatch is gone; plus **cancellable, scheduler-aware sleep (#1357 + #1360, decisions/runtime/1357-cancellable-coroutine-sleep.md, decisions/runtime/1360-coroutine-sleep-fd-less-timer-park.md): every coroutine `time.sleep`/`sleep_ns`/`sleep_for` parks on the fd-less scheduler timer (freeing the worker M so siblings run during the wait — #1357 for sleeps with an owning `scope:`, generalized to every coroutine sleep including `spawn detached` ones in #1360, consuming no file descriptor), and with an owning `scope:` raises `Cancelled`/`ScopeTimeout` on cancellation; only a native-thread (`main`) sleep keeps the blocking nanosecond-exact path, the cooperative path is millisecond-class, and the surface is unchanged**; plus **a one-shot timer channel `time.after(d) -> channel[int64]` (#1395, decisions/runtime/1395-one-shot-timer-channel-after.md): a buffered (cap-1) channel that receives one value — the monotonic-ns instant it fired — after the `Duration` `d`, then blocks (Go `time.After` shape), for the `select` timeout idiom (`case fired = <-time.after(time.seconds(5)):`); its detached firing coroutine reuses the #1360 fd-less scheduler timer, so it frees its M and consumes no file descriptor (many concurrent timers cannot exhaust them) and a never-received timer neither leaks nor delays program exit; Linux (epoll) and Windows (IOCP) both park on the shared deadline min-heap (#1410; other platforms keep a blocking fallback), and the Windows/IOCP timer backend is resolved (#1422)**; plus **a stoppable periodic ticker `time.ticker(d) -> Ticker` (#1409, decisions/runtime/1409-periodic-ticker.md): a prelude `Ticker` handle (a receive channel `tk.chan` delivering the monotonic-ns instant of each tick, plus `tk.stop()`) that fires on a fixed schedule (`next = start + n*d`, no drift) and drops a tick when the consumer is behind (cap-1, non-blocking send — Go `Ticker` semantics); its detached firing loop `select`s the fd-less `time.after` timer against a `done` channel, so `stop()` is prompt and idempotent and a never-stopped ticker is terminated at program exit rather than joined; fd-less (many concurrent tickers exhaust no descriptors), Linux (epoll) and Windows (IOCP), `d <= 0` yields a ticker that never fires**; plus the #974 refinements (#1055, D-0228): `time.format(d)` (Go-style human `Duration` strings) + `time.since(start_ns)`, `Date`/`Time` comparison operators + `datetime.date_weekday`/`date_isoweekday`/`date_day_of_year`, and sub-minute UTC offsets rendered to the second in `%z`/`%Z`/`isoformat`; plus **named-zone retention + civil-time resolution across DST (#1149, decisions/stdlib/1149-named-zone-retention.md): a `DateTime` from a named zone keeps its zone identity (an internal `zone_id` handle), so `replace(dt, …)` and pure-Python wall-clock `add(dt, duration)` (advance the naive wall clock, re-resolve the offset; days and sub-day units alike) re-resolve the offset at the new wall time (local noon Mar 9 `-05:00` → Mar 10 `-04:00`); `datetime.resolve(tz, y, mo, d, h, mi, s, fold=0)` localizes a wall clock classifying gap/overlap with `fold` selection, and `datetime.is_imaginary(dt)` / `is_ambiguous(dt)` / `resolve_imaginary(dt)` give the dateutil gap/fold surface — all from the bundled IANA data, fixed-offset/naive values unchanged)**; plus **`datetime.zone_abbreviation(dt) -> Optional[str]` (#1345, decisions/stdlib/1345-zone-abbreviation.md): the IANA abbreviation of a named-zone value at its instant (e.g. `EDT`/`EST`, `CET`/`CEST`), determined by the instant so it is the same via `resolve(…, fold=)` or via UTC conversion, faithful to the bundled tz database and matching CPython `zoneinfo.tzname()` (numeric forms `-04`/`+0530` and `LMT` included); a naive, fixed-offset, or unknown-zone value returns `None`; additive, so `%Z` still renders the numeric offset unchanged**; plus **subsecond precision on the core `DateTime` (#1148, decisions/stdlib/1148-subsecond-datetime.md): an `int64 nanosecond` field (nanoseconds-of-second), `datetime.replace(dt, microsecond=…)` / `replace(dt, nanosecond=…)`, and `add` / `diff` / comparisons that carry and observe the sub-second fraction (`add` no longer truncates the `Duration` to whole seconds, with correct carry/borrow at second→day→year boundaries), plus fractional ISO/RFC-3339 render + parse (`isoformat`/`rfc3339` emit 6 digits for whole microseconds exactly like CPython, 9 when finer, omitted when zero; `parse`/`rfc3339_parse` accept a variable-length 1–9-digit fraction) — whole-second values byte-for-byte unchanged) and `datetime.local_zone() -> TimeZone` (#1171, decisions/stdlib/1171-system-local-zone.md): the host system zone as a reusable **named** handle (resolved from `TZ` / `/etc/localtime` / `/etc/timezone`), so the same handle re-resolves correctly across DST in `astimezone` / `resolve`, raising when the host zone is not a bundled IANA key; named-zone lookup also rejects an embedded-NUL / overlong name (#1172)**; plus the **CPython-parity sweep (epic #1740): memory-safe formatters on any field (#1741); a directly constructed naive `DateTime` carries no hidden zone (#1742); range validation raising catchable `ValueError`/`OverflowError`(new, ⊂`ArithmeticError`)/`KeyError` from `date`/`time`/`datetime`/`replace`/`resolve`/`fixed_offset`/arithmetic/`zone` (#1746, decisions/stdlib/1746-datetime-range-validation.md, supersedes D-0226's no-validation); sub-second precision in `now`/float `from_timestamp`/`to_timestamp_float`/`Time` (#1745); strict `strptime` (%f/%j/%z/%y/%U/%W/%w/%G/%V/%u, raising, defaults 1900-01-01) and strict `parse`/`rfc3339_parse` (`fromisoformat`-equivalent: basic/week-date/offset forms, raising) + `parse_date`/`parse_time` (#1743/#1744, decisions/stdlib/1743-datetime-strict-parsing.md, supersedes the lenient v1 contract); full `strftime` directive set + `%Z` zone abbreviation + `__str__` on `DateTime`/`Date`/`Time` + `isoformat(sep=,timespec=)` (#1749, decisions/stdlib/1749-datetime-strftime-str.md, revisits the numeric `%Z` of D-0225/#1345); `Duration` `timedelta` parity — `time.duration(...)` combined constructor, `d.days()`/`seconds()`/`microseconds()`/`total_seconds()`, `-d`/`2*d`/`d%d2`, Python `str(d)`, `OverflowError` on range (#1750, decisions/stdlib/1750-duration-timedelta-parity.md); naive constructors `datetime.datetime(...)`/flexible `time(...)`, `today`/`utcnow`/`utcfromtimestamp`/`date_from_timestamp`, calendar `to_ordinal`/`from_ordinal`/`isocalendar`/`from_isocalendar`, `weekday`/`isoweekday`/`day_of_year`/`replace` on `Date`/`Time`, and `minyear`/`maxyear`/`min`/`max`/`resolution` constants (#1751, decisions/stdlib/1751-datetime-constructors-calendar.md); timezone surface `utc()`/named `fixed_offset(minutes, name=)`/`tzname`/`to_local`/`now_in`/`from_timestamp_in` (#1752, decisions/stdlib/1752-datetime-timezone-surface.md); naive/aware mixing raises `TypeError` in ordering/subtraction (`equal` returns `False`) and `replace` preserves the fold/overlap side (#1748, decisions/stdlib/1748-datetime-naive-aware.md, supersedes the naive-as-UTC mixing of D-0225); instant-based `DateTime` `==`/hash/ordering (#1747, decisions/stdlib/1747-datetime-operators-equality.md, supersedes field-by-field equality of D-0221/D-0225) — the `+`/`-` operators on `Date`/`DateTime` are withheld (`datetime.add`/`diff` are the arithmetic surface), a forward `__add__`/`__sub__` on these structs colliding with the reflected-operator fall-through. Operator-overloading-by-operand-type / reflected-operator dispatch and `abs`/`divmod`/`sum`/`min`/`max`/`sorted` struct dispatch (blocking the forward `dt`/`date` `+`/`-` operators, `Duration` `/`//`/float-`*`/`divmod`, `dt`/`date` `- Duration`, and `sorted`/`min`/`max` over these types) are the core gap zaplang-io/zap#2270**; **os/fs filesystem gaps (#968, D-0211): `fs.stat` → the prelude `Stat` value struct / `fs.mtime`, `fs.rename`/`move`/`copy`/`makedirs`/`rmtree`, `fs.read_bytes`/`write_bytes`/`append`, `os.environ`, and the path helpers `os.path_abspath`/`realpath`/`relpath`/`normpath`/`isabs`/`expanduser`/`sep`; path matching `fs.glob`/`fs.fnmatch` (#1033, D-0216); tuple-returning `os.path_split`/`path_splitext` (#1030, D-0219); directory traversal `fs.scandir` → `list[DirEntry]` / `fs.walk` → `list[(dirpath, dirs, files)]` (os.walk-shaped, top-down) / `fs.copytree` (#1032, D-0224; entries returned sorted); **tempfile (#979, D-0239): `fs.mkstemp([prefix, suffix, dir])` → `(fd, path)` (a uniquely-named temp file via an `O_EXCL` no-clobber create, returning a raw read+write fd + its path; `prefix` defaults `"tmp"`, `suffix` `""`, empty `dir` ⇒ the platform temp dir), `fs.gettempdir()` (the platform temp dir — `$TMPDIR` else `/tmp`; Windows `$TMP`/`$TEMP`), and `fs.write_atomic(path, data)` (write-temp-then-rename: atomic overwrite with no half-written file ever visible, a same-dir temp so the rename is atomic not cross-device); plus the higher-level `fs.temp_file([prefix, suffix, dir, delete])` → the prelude `TempFile` (`NamedTemporaryFile`-shaped: `write`/`flush`/`close_` over an `io` buffered `Writer`, a public on-disk `name`, `with` auto-close, and delete-on-close by default — idempotently) built on `mkstemp` + the #1071 writer (#1077, D-0242; write-oriented v1 — reopen `name` or use `fs.open_reader` to read back)**; **tempfile + shutil extras + text-I/O safety (epic #2011 PR3; #2033/#2034/#2035): `fs.mkdtemp([prefix, suffix, dir])` → an absolute temp-dir path and `fs.temp_dir([prefix, suffix, dir])` → the prelude `TemporaryDirectory` context manager (idempotent `cleanup()`, removes the tree on `with`-exit without following a symlink out; `with fs.temp_dir() as d:` binds `d` to the path string); `fs.mkstemp` now returns an absolute, close-on-exec path with OS-random names and `fs.gettempdir` follows the CPython candidate order with a usability check; `fs.which(cmd, mode=os.F_OK|os.X_OK, path="")` → `?str` and `fs.disk_usage(path)` → the prelude `DiskUsage{total,used,free}` value struct; `fs.read_file`/`fs.lines` validate UTF-8 (raising `ValueError` on invalid input) and `fs.write_file`/`write_bytes`/`append` return the byte count; io-model-dependent reads (universal newlines, readable temp files) are deferred to follow-ups. **Archive formats (epic #2442; #2439/#2440/#2432): the bundled pure-Zap `tarfile` (ustar read/write, GNU long names, `:gz`), `zipfile` (STORE/DEFLATE, CRC-32, Unix-mode round-trip; zip64 + mtime deferred) and `shutil` (`make_archive`/`unpack_archive`/`get_archive_formats`/`get_unpack_formats` over `zip`/`tar`/`gztar`), all with traversal/symlink-escape-checked extraction; `bztar`/`xztar` deferred (#2441, needs bzip2/lzma)**; **line-oriented input (#969, D-0212): the `input([prompt])` builtin, the buffered reader `io.reader(fd)` + `io.readline`/`readall`/`readn`, and `fs.lines` (`input()` raises `EOFError` at EOF — #1036, D-0215); `sys.stdin`/`stdout`/`stderr` stream objects + `sys.write` (#1035, D-0217); **terminal detection + hidden input (#1685/#1684, decisions/stdlib/1685-isatty-terminal-detection.md, decisions/stdlib/1684-getpass-hidden-input.md): `io.isatty(fd) -> bool` (infallible; a PTY/console is `true`, a pipe/redirected file/invalid fd `false`, `os.isatty` parity) and `sys.getpass([prompt]) -> str` (no-echo line input, prompt to stderr, default `"Password: "`; a non-terminal stdin raises `OSError` before reading rather than echoing, EOF raises `EOFError`, and the terminal state is always restored)**; native `for line in file` via the prelude `LineReader` iterator — `io.lines(reader)` / `fs.open_reader(path)`, lines keeping their trailing newline (#1031, D-0223); the buffered **writer / file object** `io.writer(fd)` → the prelude `Writer` (`write` → bytes written, `flush`, `close_` = flush + close the fd, and `with io.writer(fd) as w:` auto-close incl. on unwind) — the write twin of the #969 reader (#1071, D-0240)**; **io parity (epic #1790): `open(file, mode, buffering, encoding, errors, newline, closefd)` with CPython mode validation, `x` exclusive creation and an int `file` (#1793, decisions/lang/1793-open-modes-signature.md); `File.truncate`/`seekable`/`readable`/`writable`, `io.SEEK_*`, `io.DEFAULT_BUFFER_SIZE`, raw `io.seek`/`tell`/`truncate` (#1792); SIGPIPE ignored so every write path raises `BrokenPipeError`, children reset to the default disposition, exit-time flush with status 120 on failure, and stdout/stderr program order (#1801/#1803, decisions/stdlib/1801-broken-pipe-and-output-order.md); `io.writer` exit flush, fd-releasing `close_`, eager fd check and `closed()` (#1800, decisions/stdlib/1800-writer-safety.md); `LineReader` `close_`/`closed`/`with` with `fs.open_reader` owning and releasing its fd (#1807, decisions/stdlib/1807-line-reader-ownership.md); typed `io.Reader`/`io.FileHandle`/… handles, `sys.stdin()` as a `LineReader` and `sys.stdout()`/`sys.stderr()` as `StdStream` objects, prelude-only `io._*`/`sys._*` (#1805, decisions/stdlib/1805-typed-io-handles.md); `TextWriter`/`TextReader`/`BinaryWriter`/`BinaryReader` interfaces and `print(file=<any TextWriter>)` (#1811, decisions/stdlib/1811-stream-interfaces.md); `io.StringIO`/`io.BytesIO` (#1809, decisions/stdlib/1809-stringio-bytesio.md)**; **process subprocess ergonomics (#976, D-0237): `process.run(argv, env={}, cwd="", timeout=0.0, input="", capture_output=True, merge_stderr=False)` keyword options (env override/augment, working dir, SIGKILL-on-`timeout` → `TimeoutError`, stdin feed, capture toggle, `2>&1` merge), `process.check_run(…)` (raises `RuntimeError` on a non-zero exit), and the explicit `process.run_shell(cmd, …)` (system shell) — all on the deadlock-free temp-file capture model, cross-platform; plus the streaming `process.Popen(argv, env={}, cwd="", merge_stderr=False, stdin=True, stdout=True, stderr=True)` handle (`write`/`close_stdin`/`read_stdout`/`read_stderr`/`read_stdout_all`/`read_stderr_all`/`poll`/`done`/`wait`/`returncode`/`pid`/`terminate`/`kill`) whose pipe reads/writes park on the netpoller (the original POSIX implementation was extended to Windows in #2535)**; **process CPython `subprocess` surface (epic #2058; decisions/stdlib/2058-process-runtime-correctness.md, decisions/stdlib/2058-process-api-surface.md): `CompletedProcess[T]` (`bytes`, or `str` via a literal `text=` / `encoding=` / `errors=`), opt-in capture, `process.PIPE`/`STDOUT`/`DEVNULL`/descriptor streams, a replacing `env` whose `PATH` resolves the program, `SubprocessError` ⊂ `RuntimeError` / `CalledProcessError` / `TimeoutExpired` (also ⊂ `TimeoutError`), `executable`/`pass_fds`/`start_new_session`/`process_group`, `Popen` stream objects with `communicate`/`wait(timeout)`/`send_signal`/`with`/line reads, `call`/`check_call`/`check_output`/`getoutput`/`getstatusoutput`, and the bundled `shlex` (`quote`/`split`/`join`) — supersedes the D-0237 capture-by-default, augmenting-`env` and bool-stream spellings above. Windows #2535 adds overlapped named pipes for capture and a cancellable process-handle wait on IOCP. Windows `kill` / `terminate` use native exit code 1**; **`os` Python-parity (epic #1776): permissions/ownership/links/timestamps `chmod`/`access`/`chown`/`umask`/`symlink`/`readlink`/`link`/`utime`/`truncate` (#1780); a one-syscall `Stat` snapshot with integer-nanosecond fields + `lstat`/`fstat` + a richer `DirEntry` (`path`/`is_symlink`/`stat()`/`inode()`) (#1781); file-descriptor ops `open`/`read`/`write`/`close`/`lseek`/`pipe`/`dup`/`dup2`/`fsync`/`ftruncate`/`isatty`/`pread`/`pwrite` with Zap-stable `O_*`/`SEEK_*` codes (#1782); process identity/signalling/wait `getppid`/`getuid`/`geteuid`/`getgid`/`getegid`/`getpgid`/`getgroups`/`getlogin`/`setsid`/`setuid`/`setgid`/`kill`/`waitpid`/`_exit`/`abort` + `WNOHANG` (#1783); constants `sep`/`name`/`extsep`/`pathsep`/`linesep`/`curdir`/`pardir`/`devnull`/`defpath`/`F_OK`…`X_OK` and system queries `cpu_count`/`process_cpu_count`/`urandom`/`uname`/`get_terminal_size` (#1784); and `system`/`posix_spawn`/`execv`/`execvp`/`execve`, with `fork`/`popen`/`spawn*`/`execl*`/`execvpe` deliberately omitted behind replacement hints (#1789). POSIX-first: the credential/session/signal/`pread`/`pwrite` calls raise `OSError` on Windows. Divergences (`cpu_count` 0-not-`None`, empty-`env`-inherits, raw signal ints, `_exit`/`abort` no flush) are catalogued in [PYTHON_DIFFERENCES.md](PYTHON_DIFFERENCES.md#os-environment-and-filesystem-1776)** | **S** |
| `collections` extras (`bisect` — bounded search and insertion over supported sequences with `key=`, #1867); `sync`; `json` (exact numbers #1806, decisions/lang/1806-json-exact-numbers.md: the DOM integer carrier is arbitrary-precision `JsonValue.Int(bigint)` so no integer literal ever silently widens to float, and `json.loads(s, parse_float="decimal")` reads a fraction into an exact `JsonValue.Decimal(Decimal)` variant; default `parse_float="float"` and `json.loads(s)` unchanged — **behaviour change:** a `match` on `JsonValue.Int(i)` now binds `i` as `bigint`, and a large integer re-serializes exactly instead of in exponent form); `logging` — [root configuration, named loggers, record formats, and handlers](../decisions/stdlib/1897-logging-parity.md); `argparse` — the flat singleton compatibility API and the reentrant `ArgumentParser` object. The object parser exposes typed namespace getters, aliases, optional and intermixed argv, subcommands, argument files, configurable help, and catchable `argparse.ArgumentError`. Help and version actions return namespace flags. [ArgumentParser contract](../decisions/stdlib/1907-argparse-parity.md); **`statistics`** — scalar descriptive statistics over typed iterables (D-0243, #1824). Arithmetic results are `float64` or lists or tuples of floats. The selection functions retain the element type. Invalid statistical input raises `statistics.StatisticsError` (a `ValueError`), and finite variance overflow raises `OverflowError`. The `data=` keyword and existing positional forms are stable. `Fraction` / `Decimal` data keep their type through the arithmetic and selection reductions (#1827); `median_grouped`, weighted `fmean` / `harmonic_mean`, ranked `correlation`, and a named `linear_regression` result (`.slope` / `.intercept`, still unpackable) are added (#1828); `NormalDist` (#1829) and `kde` / `kde_random` (#1830) complete the epic. See the [statistics decision](../decisions/stdlib/1824-statistics-parity.md). | **S** |
| JSON parity (#1795) — [positioned decode errors](PYTHON_DIFFERENCES.md#json-decoding-errors-1804), [strict serialization](../decisions/stdlib/1802-json-strict-serialization.md), [format options](../decisions/stdlib/1808-json-formatting.md), [native values](../decisions/stdlib/1810-json-native-values.md), [DOM operations](../decisions/stdlib/1812-json-dom-operations.md), and [stream and prefix APIs](../decisions/stdlib/1813-json-streams.md). Compact UTF-8 remains the default. | **S** |
| `decimal` — immutable base-10 `Decimal` over `bigint` (#981, #1849). `decimal.Decimal(value=…)` accepts text, every integer width, `bigint`, an existing Decimal or no value (zero). `decimal.from_float(f)` and `Decimal.from_float(f)` explicitly convert a float through its shortest decimal string, or convert an integer exactly. Arithmetic and comparisons accept integer operands on either side. `+ - *` preserve exactness, `//` truncates and `%` follows the dividend, `/` uses per-call precision (28 by default), and `quantize(exp=…, rounding=…)` sets the scale. Both signs of zero are false and have equal hashes. Supports quiet and signaling NaN, infinities, and signed zero. `int(d)` and `round(d)` return `bigint`, while `to_int()` checks the `int64` range. Elementary math and fused multiply-add accept per-call precision and rounding. See the [full method surface and limits](../decisions/stdlib/1849-decimal-parity.md) | **S** |
| `fractions` — immutable exact `Fraction` over `bigint` (#982, #1838). The module constructor accepts exact integers (including every unsigned width and bool), strings, finite Decimal, Fraction, or no input (zero). The explicit `from_float(f=…)` and `from_decimal(dec=…)` functions also have type-qualified spellings. Exact arithmetic includes integral powers, floor division, modulus, and divmod. Fractions support exact collection ordering, typed sums, dictionary keys and set elements. Conversions include truncation, floor, ceiling, half-even rounding, and correctly rounded binary64. Fixed-point and percentage formats round the exact ratio. A zero denominator or divisor raises `ZeroDivisionError` (#1845), replacing the former `ValueError`. See the [Fraction API and limits](../decisions/stdlib/1838-fractions-parity.md). | **S** |
| `collections` (#972, [#1753](../decisions/stdlib/1753-collections-parity.md)) provides `Counter`, factory-backed `defaultdict`, insertion-ordered `OrderedDict`, live layered `ChainMap`, and a qualified alias for `deque`. The mappings support typed iteration and item mutation. Counter provides signed tallies and multiset operators. OrderedDict provides amortized constant-time ordering changes. Deque stores list-compatible elements and supports bounded construction, negative indices and mutation at either end. | **S** |
| Time parity (#1881) adds performance and CPU clocks, native clock IDs and metadata, `StructTime`, local timezone snapshots, and C-locale parsing and formatting. Sleep and unit constructors raise typed errors when a length or duration is invalid. Clock IDs and local timezone conversion use target C-library behavior. See the [time parity decision](../decisions/stdlib/1881-time-parity.md). | **S** |
| `signal`/`gc`/`runtime` — the **API** (the [signal APIs](../decisions/stdlib/2083-signal-parity.md), `gc.collect/stats`, `runtime.coroutine_dump`; **automatic-collection control** #2082, decisions/stdlib/2082-gc-collection-control.md: `gc.disable()`/`enable()`/`isenabled()` toggle a process-wide flag that suppresses *automatic* collection (an explicit `gc.collect()` still collects on both backends; the hard memory limit still aborts), and `gc.get_count() -> int64` is the bytes-since-last-collection analogue of Python's per-generation counts — the byte `threshold`/`set_threshold` surface is intentionally omitted pending the #721 pacer, since a byte trigger does not map to the Boehm backend) | **S** |
| `signal`/`gc`/`runtime` — the dump/stats **output format** | **I** |
| `hex` — grouped encoding and strict decoding, plus binary `.hex()` and `fromhex` constructors (#1931, #1932) | **E** |
| `crypto`, `base64`, `net`, `http`, `tls`, `zlib` | **E** |
| `yaml` — YAML 1.2 core values, safe document and stream APIs, positioned errors, and deterministic formatting. See the [YAML parity decision](../decisions/stdlib/2119-yaml-parity.md). | **E** |
| `gzip` — deterministic compression headers, concatenated members, typed framing errors, and binary and UTF-8 streaming file handles. See the [gzip parity decision](../decisions/stdlib/2091-gzip-parity.md). | **E** |
| `sync` opaque objects and guards, cancellable timed waits, `RWMutex`, and the bundled Python-shaped `queue` API. See [the synchronization decisions](../decisions/stdlib/2060-sync-parity.md). | **E** |
| `threading` — dedicated OS threads for Python migration, with cooperative timed synchronization, thread identity, barriers, timers, bounded semaphores and typed thread-local storage. See the [threading compatibility decisions](../decisions/stdlib/2037-threading-parity.md). | **E** |
| `concurrent` — lock-free `Counter` + MPSC `Queue[T]` (D-0078; `Queue[T]` is built by `new_queue[T]()` or the equivalent module-qualified `concurrent.Queue[T]()`, D-0202); the multicore `Queue[T]` hang/UAF under gc-boehm (I#710, a #223 follow-up) is fixed (D-0128), pending the Graviton re-run that clears #223 | **E** |
| `concurrent` futures — `concurrent.futures` parity (epic #2068, decisions/stdlib/2072-concurrent-futures.md): `import concurrent.futures` / `concurrent.futures.X` (the Python spelling) or the flat `concurrent.X`. `ThreadPoolExecutor(max_workers=None, thread_name_prefix="", initializer=None)` (detached worker coroutines, at most `max_workers` running, FIFO), `submit(fn) -> Future[T]` (a closure; `T = None` for a task without a result), `map(fn, iterable, *, timeout=None, chunksize=1)` (lazy, input order), `shutdown(wait=True, *, cancel_futures=False)`, `with`; `Future[T]` with `result`/`exception(timeout=None)`, `cancel`/`cancelled`/`running`/`done`, `add_done_callback`, `set_running_or_notify_cancel`/`set_result`/`set_exception` and direct construction `concurrent.Future[T]()`; `wait(fs, timeout=None, return_when=ALL_COMPLETED)` → `(done, not_done)` lists and `as_completed(fs, timeout=None)`; `CancelledError`/`InvalidStateError` (⊂ `Exception`), `BrokenExecutor` (⊂ `RuntimeError`) ⊃ `BrokenThreadPool`, `TimeoutError` reused. `ProcessPoolExecutor` is a located diagnostic | **E** |
| `AtomicArray[T]` — fixed-capacity array of seq_cst CAS-able slots (`load`/`store`/`compare_and_swap`/`len`), reference slots traced + forwarded by the moving collector (#844, D-0146); v1 elements are a reference type or `int64`; node-liveness on aarch64-Linux tracked by #223/#650 | **E** |
| `ConcurrentMap[K, V]` — lock-free, resizable split-ordered hash map on `AtomicArray` (#184, D-0147): `put`/`get`/`delete`/`contains`/`get_or`/`length`, `new_concurrent_map[K, V]()`; lazy lock-free resize; v1 defers physical reclamation of shadowed/tombstoned nodes and caps bucket count, `length()` approximate, no snapshot iteration; aarch64-Linux node-liveness tracked by #223/#650 | **E** |
| `ConcurrentSet[K]` (membership wrapper over `ConcurrentMap`: `add`/`contains`/`remove`/`length`, `new_concurrent_set[K]()`) and the lock-free Treiber `ConcurrentStack[T]` (`push`/comma-ok `pop`, `new_concurrent_stack[T]()`) (#184, D-0148); same lean-on-GC model; set inherits the map's v1 limits, stack has none; aarch64-Linux node-liveness tracked by #223/#650 | **E** |
| `url` — `encoding/url` percent-encode/decode + AWS SigV4 query canonicalization (#335): `quote`/`quote_path`/`unquote`/`unquote_plus`, `encode_query`/`canonical_query`; **plus URL parse/build (#970, D-0209): `split` → the prelude `UrlParts` value struct / `build`, `parse_query` → `dict[str,list[str]]` / `parse_query_first` → `dict[str,str]`, `join` (RFC-3986 reference resolution), `encode_query_multi`** | **E** |
| `uuid` — RFC 4122 / RFC 9562 UUIDs + NanoID (#975, D-0232/D-0233): the prelude `Uuid` value struct (`str(u)` canonical via Display, `hex`/`urn`/`to_bytes`/`version`/`variant`; auto-derived Eq/Hash → dict/set keys); `uuid4`/`uuid7`/`uuid1`, `uuid3`/`uuid5` over the `namespace_dns`/`url`/`oid`/`x500` constants, `parse`, `nil`/`max`; `uuid.nanoid([alphabet,] size)` (ai/nanoid). Entropy from the OS CSPRNG (`crypto`) | **E** |

The experimental RSA surface is specifically ordinary RSA with PKCS#1 v1.5
padding (D-0102, #642). Foreign-family and RSA-PSS-only keys raise `ValueError`
on signing and return `false` on verification. This enforces the existing
algorithm contract without changing its stability tier or adding a key-size
policy.

RSA verifier configuration failures have optional DEBUG diagnostics through
`logging`; ordinary mismatches remain quiet. The fixed diagnostics exclude key,
message, and signature contents, and do not change the boolean return contract.

The experimental `crypto.digest`, `crypto.hmac_sha256_raw`, and
`crypto.random_bytes` APIs preserve binary `bytes` typing through lowering
(#647). This corrects operations on inferred locals without changing their
stability tier, pointer ABI, text-returning counterparts, or opaque hash handles.

The experimental `base64` surface includes Python-named bytes codecs for
Base16, Base32, Base64 and Base85-family encodings (#1923). The short Zap
decoders still accept completely unpadded input. They raise `ValueError` for
short explicit padding, misplaced padding and trailing data. JSON-derived
bytes fields keep the padded standard Base64 wire format.

The experimental hash objects (#1933) provide digest methods, independent
copies, and read-only metadata. The digest inputs are text or byte buffers,
including bytearray and bytesview. Named and file hashing support the six
portable streaming algorithms advertised by the crypto algorithm sets.
[Digest parity decision](../decisions/stdlib/1933-hash-parity.md).

The experimental SHA3-256/512 and BLAKE2b/s streaming objects (#795) use the
same digest operations and metadata. Their constructors and copies open in
a `with` statement, where OpenSSL state belongs to the opening coroutine and
is released when the block exits.
[Scoped digest decision](../decisions/stdlib/795-scoped-digests.md).

The experimental `fft` module follows the
[FFT parity decision](../decisions/stdlib/2141-fft-parity.md). Its typed
arrays, shape defaults, and catchable runtime errors are specified in
[SPEC §15](../SPEC.md#15-numeric-arrays-d-0011).

[Random parity decision](../decisions/stdlib/1814-random-parity.md) records the
stable scalar API, independent instances, and typed NumPy handle. Seed
reproducibility applies within the same Zap version. Opaque state snapshots
are in-process values.

The experimental asymmetric-key surface (#643, D-0126) adds `crypto.key_info`
(returning the built-in `KeyInfo` value struct `kind`/`bits`/`curve`/
`is_private`), validated public-key import from JWK components
(`rsa_public_key_pem`, `p256_public_key_pem`, `ed25519_public_key_pem`), ES256
(`p256_sha256_sign`/`verify`) and pure Ed25519 (`ed25519_sign`/`verify`). ES256
signatures are the **JOSE fixed-width 64-byte `r||s`** form only; DER is never
exposed. Signing requires a private key of the exact family (a public key or
wrong family/curve raises `ValueError`); verification is a plain boolean that
returns `false` on any family/curve/length mismatch or tamper, never a panic;
encrypted keys are rejected deterministically without prompting. The surface is
**Experimental** like the rest of `crypto`; the JWK JSON/base64url layer lives in
the non-core JWT library.

Private-key PEM builders (#778, D-0136) complete the symmetry with the public
builders: `crypto.rsa_private_key_pem(n, e, d, p, q, dp, dq, qi)`,
`crypto.p256_private_key_pem(d)`, and `crypto.ed25519_private_key_pem(d)` emit an
unencrypted PKCS#8 `BEGIN PRIVATE KEY` PEM from private JWK components, with
OpenSSL doing all ASN.1 and validation (RSA via `RSA_check_key`; P-256 derives
`d·G` and runs `EC_KEY_check_key`; Ed25519 from the 32-byte seed). Malformed or
inconsistent components raise a catchable `ValueError`. **Experimental** like the
rest of `crypto`.

`crypto.constant_time_eq(a, b) -> bool` (#729, D-0131) compares two `str`/`bytes`
sequences in time **independent of their byte contents**, backed by OpenSSL
`CRYPTO_memcmp`. For equal-length inputs the timing does not reveal how many
leading bytes matched; a length difference returns `false` and the length is
observable, but no branch is taken on byte contents. It does not hide the input
lengths, and the guarantee covers the comparison itself, not surrounding
marshalling. **Experimental** like the rest of `crypto`; intended for HMAC/MAC
verification in the non-core JWT library.

The experimental key-derivation and token surface (#762–#765, D-0132) adds
`crypto.pbkdf2_hmac(hash_name, password, salt, iterations, dklen=0)` (OpenSSL
`PKCS5_PBKDF2_HMAC`; `dklen == 0` ⇒ native digest length) and
`crypto.hkdf(hash_name, ikm, length, salt="", info="")` (RFC 5869, OpenSSL HKDF;
empty salt ⇒ HashLen zeros, `length` ≤ `255*HashLen`), both returning binary
`bytes` over the SHA family (`sha1`/`sha224`/`sha256`/`sha384`/`sha512`);
`crypto.token_urlsafe(nbytes)` returns an unpadded base64url string from the OS
CSPRNG; and `crypto.sha384`/`crypto.sha224` complete the self-contained SHA-2
hash core (one-shot and streaming, truncated SHA-512/SHA-256). `password`/`salt`/
`ikm`/`info` accept `str` or `bytes`; an unknown hash name, non-positive
`iterations`, negative `dklen`, out-of-range `length`, or negative `nbytes` raise
catchable `ValueError`. **Experimental** like the rest of `crypto`.

`crypto.scrypt(password, salt, n, r, p, dklen=64)` (#775, D-0134; OpenSSL
`EVP_PBE_scrypt`, matching Python `hashlib.scrypt`) adds the memory-hard password
KDF, returning binary `bytes`. `n` must be a power of two greater than 1 and
`r`/`p`/`dklen` positive; a bad parameter or derivation failure raises a catchable
`ValueError`. Its gap-review siblings are decided (D-0134): **Argon2** deferred
(not in OpenSSL's stable API across target versions), symmetric **AEAD** (#772)
accepted for a later cut, and **X.509/TLS** (#773) + **public-key encryption / raw
ECDH** (#774) kept out of `crypto`. **Experimental** like the rest of `crypto`.

`crypto` AEAD symmetric encryption (#772, D-0135) adds
`aes256gcm_encrypt`/`decrypt` and `chacha20poly1305_encrypt`/`decrypt`
(`(key, nonce, data, aad="") -> bytes`, OpenSSL `EVP_aes_256_gcm` /
`EVP_chacha20_poly1305`, mirroring Python's `cryptography`
`AESGCM`/`ChaCha20Poly1305`): 32-byte key, 12-byte nonce, 16-byte tag appended
(`ciphertext || tag`). Decrypt authenticates before returning — a bad length or
any tamper (ciphertext/tag/AAD/nonce/key) raises a catchable `ValueError`, never
unauthenticated plaintext. Nonce uniqueness per `(key, nonce)` is the caller's
responsibility (`crypto.random_bytes(12)`). **Experimental** like the rest of
`crypto`.

The experimental `crypto` follow-up families (#766–#771, D-0133) add: streaming
HMAC (`hmac_new`/`hmac_update`/`hmac_hexdigest`/`hmac_digest`, over the
self-contained HMAC core, non-destructive finalize); `crypto.randbelow(n) -> int`
(unbiased `[0, n)`) and `crypto.choice(seq: list[T]) -> T` (element-generic
uniform pick; empty list raises a catchable `ValueError`); the OpenSSL-backed
`sha3_256`/`sha3_512`/`blake2b`/`blake2s` one-shot hashes. The same four
algorithms have scope-bound streaming constructors (#795). The other
families include RSA-PSS `rsa_pss_sha256`/`384`/`512_sign`/`_verify` and PKCS#1 v1.5
`rsa_sha384`/`512_sign`/`_verify`; the JOSE ECDSA curves P-384 (ES384, 96-byte
`r||s`) and P-521 (ES512, 132-byte) with `p384_public_key_pem`/`p521_public_key_pem`
import; and the `crypto.hex`/`unhex`/`b64url_encode`/`b64url_decode` encoders
(thin aliases over the `hex`/`base64` modules). Key-family/curve binding and
`str`/`bytes` interchange match the existing RSA/EC entries; unknown hash names
and bad arguments raise catchable `ValueError`. **Experimental** like the rest of
`crypto`.

The `http` client verbs `get`/`post`/`request` gained an **optional trailing
`dict[str, str]` of request headers** (#280) and already expose response
`status`/`header`/`body` accessors, and the server-side `http.respond` gained
the matching **optional trailing `dict[str, str]` of response headers** (#279);
the server request handle additionally gained **`http.req_headers(req) ->
list[(str, str)]`** (#960, D-0197), enumerating the raw received header block as
ordered `(name, value)` pairs (duplicates preserved) alongside the unchanged
case-insensitive by-name `http.req_header`. The client verbs now **follow 3xx
redirects by default** (#987, D-0222): up to a fixed hop cap, resolving each
`Location` against the current URL (RFC-3986, as `url.join`), with the
browser/`requests` method rules (303 → GET; 301/302 downgrade only POST → GET;
307/308 preserve method and body) and a catchable `ValueError` when the cap is
exceeded. A redirect that leaves the request's origin (a change of scheme, host
or port) **drops the sensitive `Authorization` / `Proxy-Authorization` /
`Cookie` headers for the rest of the chain** (#1976, matching
requests/urllib3), so caller credentials never reach a host they were not
addressed to; a same-origin redirect keeps them. Two additive accessors,
**`http.final_url(resp) -> str`** and
**`http.redirects(resp) -> list[str]`** (the targets followed, in order), expose
the outcome. A configurable cap / opt-out is a deferred follow-up. The client
verbs also take an **optional `timeout` keyword** (#986, D-0229): a per-request
**total deadline in milliseconds** bounding the whole call (connect + reads +
redirects), raising a catchable `TimeoutError` on expiry (`0`/omitted =
unbounded, a negative value is a `ValueError`); `headers` may be omitted while
`timeout` is supplied (an interior-optional seam default, D-0204). A reusable
**`http.Client`** (#990/#1049, D-0230) adds keep-alive connection pooling and a
configurable redirect policy: `auto c = http.Client(max_redirects=…, follow=…,
timeout=…)` then `c.get`/`c.post`/`c.request` reuse pooled connections per host
(over `http://` and `https://`) and follow redirects per `follow` (requests'
`allow_redirects`) / `max_redirects` (exceeding it raises `ValueError`;
`follow=false` returns the 3xx unfollowed); `c.shutdown()` drains the pool
(`shutdown`, since `close` is a reserved word — note that as of #1782 a
member/attribute name after `.` accepts any keyword, so `os.close(fd)` and a
`.close()` method now parse; this is an additive parser change and `shutdown`
stays the `http.Client` spelling for back-compat). #2002 extends the client:
`put`/`patch`/`delete`/`head`/`options` verbs (top-level and on `http.Client`);
a body-optional `http.request(method, url)`; `with http.Client() as c:` as a
context manager (auto-`shutdown` on scope exit, even on unwind); per-request
`c.get(url, timeout=…, max_redirects=…)` overrides (a negative value inherits
the client policy; `max_redirects=0` returns the 3xx unfollowed for that one
request); and TLS configuration shared with the `tls` module —
`http.Client(tls_context=ctx)` dials https over a `tls` client context (custom CA
via `tls.load_verify_locations`, a client certificate via `tls.load_cert_chain`,
or an empty trust store via `tls.SSLContext`), with `http.Client(verify=False)`
the loud opt-out that disables peer verification. HTTP proxy / CONNECT support, a
local source address and a low-level connection API are a tracked follow-up. The
bare `http.get`/`post`/`request` verbs are unchanged (one-shot, unpooled; a
custom TLS context is a `Client` property). `http.body_bytes(resp)` /
`http.req_body_bytes(req)` return bodies as `bytes` with a byte-accurate `len()`
beside the `str` accessors (#2001). Since #2483 the response, request and
streaming-writer handles are the opaque types `http.Response`, `http.Request`
and `http.ResponseWriter` (not `bytes`), and a connection argument is a
`net.Socket` or `tls.Conn`. Cookie **primitives**
(#989, D-0231) add **`http.headers(resp) -> list[(str, str)]`** (enumerate every
response header in order, duplicates preserved — the client twin of
`http.req_headers`, so multiple `Set-Cookie` lines are visible) and
**`http.parse_set_cookie(value) -> Cookie`** (parse one `Set-Cookie` into the
prelude `Cookie` value struct — whose `max_age` is `Optional[int64]`, `None` for
an absent/malformed `Max-Age` and `Some(n)` for a parsed value incl. `0`/`-1`,
so a caller can apply RFC 6265 §5.2.2 deletion precedence, #1524); the stateful
cookie *jar* lives in `zaplang-io/requests`, built on these. Because `http` is **Experimental**, all of
these are additive surface changes requiring no stability promise.

**CLI (`SPEC.md` §17, `crates/driver/src/cli.rs`).**

| Surface | Tier |
|---|---|
| `run`, `build`, `test`, `fmt`, `new`, `init`, `add`, `remove`, `zenv`, `explain`, `doc`, `version`, `help` — the verbs + flags + exit codes | **S** |
| `mcp`, `lsp`, `repl`, `playground` — the verb exists; its protocol/semantics | **S** / **E** |
| `ir`, `expand`, `inspect` — the verb; its output format | **S** / **I** |
| `run`/`build` `--portable` — the self-contained static link profile (#287, D-0082) | **E** (new; flag name stable, the exact link recipe + CPython-drop trade-off may be refined) |
| Every `--json` schema (`test --json`, `mcp`, `doc --format json`) | **E** (until explicitly stabilized, §3.1) |
| `playground-worker` (hidden internal subprocess) | **I** |

**Package format (D-0052, D-0027).**

| Surface | Tier |
|---|---|
| `zap.toml`, `zap.lock`, MVS resolver, `git`/`path` sources, checksum DB | **S** (per §1.4) |
| Registry index + `registry` source + `Source::Registry` (read path, D-0027) | **E** (read path; I#236) |
| `zap publish` / `zap login` / `zap search` / `zap info` (write + discovery, D-0027/D-0083, I#237) | **E** (new; additive CLI verbs per D-0076; hosted write API gated on the org move) |
| `ZAPnnnn` registry/publish diagnostics `ZAP6100`–`ZAP6109` | **E** (meaning per §3.4) |

**Diagnostics (`ZAPnnnn`, D-0071, §3.4) and `zap fmt` (D-0037).**

| Surface | Tier |
|---|---|
| The `ZAPnnnn` scheme + `zap explain`; the documented **meaning** of every non-meta code (lex/parse/name/type/semantic/back-end) | **S** |
| Meta band `ZAP0001` (ICE), `ZAP0002` (feature-not-yet-implemented) | **E/I** (excluded from the Stable set) |
| Message **text** of any code | never stable (§3.4) |
| `zap fmt` / `--check` + its parse-preserving & idempotence contract + exit codes | **S** |
| The **exact byte-for-byte canonical rendering** | **not promised** (Go/`gofmt` stance — may be refined within 1.x; a reformat is never a semantic change) |

**Internal (never promised, §1.5):** ZIR (`design/IR.md`), `zaprt`/ABI
(`design/RUNTIME-ABI.md`), GC algorithm, scheduler internals, codegen output.
The eventual **C FFI** (D-0012, deferred) and the **WASM** target (post-1.0)
ship **Experimental** when they land and are governed from then on.

---

## 5. Deprecation policy (Stable surfaces)

A Stable surface is **never removed without warning**. The lifecycle is:

1. **Deprecate** in a **MINOR** release. The surface keeps working and keeps its
   behavior. The deprecation is recorded in the `CHANGELOG` and — for a
   language/stdlib surface — in `DECISIONS.md`, with the replacement and a
   migration note. The toolchain emits a **deprecation warning** at the point of
   use: the **`@deprecated` built-in** (I#472, D-0109) marks a function or method
   so every call site raises the non-fatal `ZAP5124` warning, with an optional
   message (`@deprecated("use X")`).
2. **Keep** the deprecated surface functional for the **remainder of the current
   MAJOR**. Because removing a Stable surface is breaking (§1.1), it can only be
   removed in the **next MAJOR**. Therefore:
   - **Minimum window:** a surface deprecated at any point in `1.x` remains
     available (deprecated, warning) through the end of `1.x`.
   - **Removal** happens at the MAJOR boundary (`2.0.0`) at the earliest.
3. **Remove** in the MAJOR, listed in that release's migration guide (§6).

Deprecation does not by itself change behavior — it is a signal, not a break.

---

## 6. Breaking-change process (MAJOR)

A MAJOR release is the only place a Stable surface may break or be removed.
Reaching for a MAJOR is a deliberate, documented act:

- **Justification.** Each break requires a **design doc** (`design/TEMPLATE.md`)
  and a **`DECISIONS.md` entry** stating what breaks, why the compatible path
  was insufficient, and the migration.
- **Deprecate first.** Anything removed at `X.0.0` must have been **deprecated**
  (§5) in the preceding MAJOR's series wherever that was feasible; a break with
  no prior deprecation requires explicit maintainer sign-off and a `CHANGELOG`
  rationale.
- **Migration guide.** Every MAJOR ships a migration guide enumerating every
  break and the mechanical fix.
- **Automated migration (goal).** The project *aims* to provide a `zap fix`-style
  migrator that rewrites source across a MAJOR boundary where mechanically
  possible. This is a goal, not a guarantee, for the first MAJOR transitions.
- **Language-version pin (editions alternative — see §8).** A project may pin
  `language = "<major>.<minor>"` in `zap.toml`; the toolchain guarantees it
  accepts that language level within the same MAJOR and uses the pin to reject
  newer syntax and to stage opt-in migrations.

The §3.2 bug-fix and §3.3 security/soundness carve-outs are the **only** ways a
Stable surface's observable behavior changes outside a MAJOR.

---

## 7. Support and compatibility windows

### 7.1 Compatibility window

The §3 promise holds for the **entire `1.x` series** — there is no sunset within
a MAJOR (the Go model). A program targeting `1.0` is expected to build on the
last `1.x` release.

### 7.2 Patch/support window

- Only the **latest MINOR of the current MAJOR** receives routine bug-fix
  (PATCH) releases — releases roll forward.
- When a new MAJOR ships, the **previous MAJOR** continues to receive
  **security and critical-correctness** fixes for a **migration window of at
  least 12 months** from the MAJOR's release, so projects have time to migrate.
- These durations are the policy; the mechanics (branches, backports, release
  cadence) are owned by the release-engineering track (E1 / #207).

### 7.3 Platform support matrix

"**Stable**" for a platform means the §3 promise is **continuously CI-verified**
on it. A platform whose CI is not currently green is **not** under the promise,
however complete its implementation is — "supported" never means "promised".
The three tiers:

- **tier-1** — CI-gated; the §3 promise holds. **Stable.**
- **tier-2** — supported/best-effort; CI pending or partial; **not** under the
  §3 promise. Graduates to tier-1 (Stable) at a MINOR once CI gates it.
- **experimental** — known issues (linked); not under the promise.

The ratified 1.0 matrix (#206, D-0076; `design/0016-platform-1.0.md`):

| Platform | Tier | Basis |
|---|---|---|
| **Linux x86-64** | **tier-1 (Stable)** | Primary dev/CI target. |
| **Windows x86-64** | **tier-1 (Stable)** | A-track #195–199; CI-gated. |
| **macOS x86-64** | **tier-2 (Supported — not yet CI-gated)** | Implemented (PR#259) but parked pending a macOS CI runner; **not** under the §3 promise until the runner lands and PR#259 merges, then graduates at a MINOR. |
| **macOS arm64** | **experimental** | Known issue #260 (JIT exception-unwinding gap; AOT fine, JIT/REPL affected). |
| **aarch64-Linux** | **experimental** | Known issue #223 (multicore GC). Three faults are now fixed: the scheduler/allocator lock-ordering deadlock (D-0117), and the gc-boehm high-core-count hang + queue-node use-after-free, root-caused to the fairness monitor preempting a worker during stop-the-world and fixed by gating the preempt signal on `g_boehm_in_stw` (#710, D-0128; reproduces on x86_64 too, so not arch-specific). Box-level confirmation at scale on the high-core Graviton host (#650) is still pending. Stays experimental until that re-run passes. |
| **WASM** | **post-1.0** | Fast-follow (epic #158); not a 1.0 target. |

The WASM runtime subset tracks portability of the native Decimal engine to
`wasm32-wasi`. [WASM target decision](../decisions/runtime/200-wasm-target-subset.md).

- **Adding** a platform/architecture, or **graduating** a tier-2 platform to
  tier-1, is a backward-compatible **MINOR** change.
- **Dropping** a platform/architecture from the supported matrix is **breaking**
  → MAJOR (it can make a previously-buildable project unbuildable).

### 7.4 Build-time dependencies (MSRV, LLVM)

The versions needed to **build the compiler from source** (the Rust MSRV,
currently `rust-version = 1.74`; the LLVM version, currently 18) are **not** a
Zap-program surface — they do not affect whether a `.zap` program compiles or how
it behaves. Therefore:

- Raising the MSRV or the required LLVM major is a **MINOR** change, announced in
  the `CHANGELOG`. It is never a Zap-language break.
- The supported build-dependency versions are stated in `README.md` /
  `CONTRIBUTING.md` and tracked by CI.

---

## 8. Editions — rejected for 1.0

**Decision: Zap does not adopt a Rust-style edition mechanism for 1.0.**

Rust needs editions because crates compiled under different editions must link
together in one binary, so the edition is a per-crate property the compiler
threads through. Zap compiles **whole-program, ahead-of-time** (D-0021): there is
no cross-edition linking problem to solve, and a full edition system would add
real complexity (per-unit language modes, cross-edition interop rules) for
little gain in Zap's model.

Instead Zap follows the **Go model**: one language that evolves
backward-compatibly within a MAJOR (§3), with breaking changes batched into the
next MAJOR (§6). The lightweight **`language = "<major>.<minor>"` pin** in
`zap.toml` (§6) covers the one case editions are really wanted for — letting an
older project keep its language level and opt into migrations on its own
schedule — without the machinery of true editions.

This decision is revisited only if a concrete need appears post-1.0 that the
language pin cannot meet; any reconsideration goes through the design-doc +
`DECISIONS.md` process.

---

## 9. Enforcement

This policy is a set of gates, not guidance:

- **Every PR that changes a public surface** must (a) add a `CHANGELOG` entry and
  (b) state the change class — PATCH / MINOR / MAJOR — by the §1 rules. A PR that
  changes a **Stable** surface incompatibly is **blocked** unless it is a
  sanctioned §3.3 security/soundness fix with sign-off, or lands on a MAJOR
  branch under §6.
- **A `DECISIONS.md` entry is required** for: graduating Experimental → Stable
  (§4.2), deprecating a Stable surface (§5), and any MAJOR break (§6).
- **The release process (#207)** verifies that the version bump equals the
  maximum change class since the last release, and that pre-release tags (§2)
  are used for anything not yet frozen.
- **The #206 spec-freeze audit** is the source of truth for the Stable set at
  1.0; this document defines the tiers and the rules that govern them (§4).
