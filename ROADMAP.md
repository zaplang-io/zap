# Zap — Roadmap

The ordering principle (learned from Go's compiler structure): **freeze the data
structures at phase boundaries early**, then build phases in parallel. The two
interfaces that must be locked before work fans out are the **typed-IR schema**
(`design/IR.md`, TBD) and the **runtime ABI** (`design/RUNTIME-ABI.md`, TBD).

Scope is cut ruthlessly per milestone. A feature may be *designed* (spec'd)
long before it is *implemented*.

---

## Phase 0 — Foundations (sequential; do first)

1. **SPEC.md v0.1** — examples-driven core (this repo). The contract everyone
   codes against.
2. **Token + AST definitions** — the data structures only. Once checked in,
   lexer/parser/type-checker authors proceed independently.
3. **Repo scaffolding** — Rust workspace, build, and a `tests/` dir of `.zap`
   programs with expected output (golden tests). Every phase is testable
   end-to-end as soon as it exists.

## Phase 1 — Vertical slice (prove the pipeline)

Get `fib.zap` compiling to a native binary with **only**: `int64`, functions,
`if`/`while`, arithmetic (wrapping). **No GC, no collections, no regex yet.**
This de-risks the whole Rust → LLVM → native toolchain. Milestone programs:
fibonacci, a simple loop sum.

Compiler pipeline (mirrors Go): **lex/parse → type-check → typed IR →
(middle-end) → lower/desugar → LLVM SSA → codegen → link.**

## Phase 2 — Core language + runtime

- Fixed coroutine stacks have guard pages under both collectors (#1896).
  Growable stacks and a catchable recursion limit remain outside this contract.

- Boehm GC integration (object layout + GC hooks) — **runtime ABI frozen here.**
- `str` (immutable UTF-8, D-0025), `bytes`, `bool`, `f64`, `char`.
- Python-named Base16, Base32, Base64 and Base85-family codecs (#1923),
  with strict decoding options, typed errors and unpadded Zap helpers.
- Hex parity for binary types and codecs (#1931, #1932). Binary methods
  share the grouped encoder, and `fromhex` constructors accept ASCII
  whitespace between pairs. [Hex parity epic](https://github.com/zaplang-io/zap/issues/1930).
- Digest parity (#1933) adds opaque streaming hash objects, named and file
  digests, portable buffer inputs, and the remaining one-shot SHA-3 and SHAKE
  algorithms. Scope-bound SHA3-256/512 and BLAKE2b/s streaming (#795) use
  OpenSSL with deterministic teardown.
- Exceptions: `raise`, unwinding, `try`/`except`/`finally` + `with` (D-0007,
  D-0027, D-0029).
- `list[T]`, `dict[K,V]`, tuples (runtime library behind the frozen ABI).
- Collections parity (#1753) covers typed mapping operations, Counter
  multisets, live ChainMap layers, and the deque ring buffer.
- Structs + methods (D-0015); compile-time structural interfaces (D-0016);
  tier-1 enums (D-0018).
- Front-end ergonomics: f-strings, comprehensions, `yield` generators, lambdas,
  slicing (D-0026).
- Decorators & annotations (D-0036): `@` syntax, annotations + runtime
  reflection, the built-in decorator set (`@derive`/`@validate`/`@cache`/…),
  `before`/`after`/`wrap`, and `zap expand`; user macros staged. `design/0004`.
- Modules, imports, enforced `_` visibility (D-0028).

RSA signing/verification now enforce the ordinary-RSA, PKCS#1 v1.5 contract
(#642, D-0102). Validated key metadata and P-256/Ed25519 primitives remain
separate work (#643); this correction does not complete asymmetric JWT support.

The RSA implementation shares its key-family/padding policy between sign and
verify, with optional DEBUG diagnostics for verifier configuration failures.

Raw digest, HMAC, and random-buffer results now preserve binary `bytes` typing
through IR lowering (#647). Known-answer and boundary tests cover both native
collectors; this correction does not add an algorithm or change the runtime ABI.

## Phase 3 — Signature features (parallel tracks)

- `argparse` compatibility covers positional and intermixed allocation,
  typed errors, subcommands, help rendering, and argv defaults.
  [ArgumentParser parity](decisions/stdlib/1907-argparse-parity.md)

Once the IR schema and runtime ABI are frozen, these run concurrently:

- **Regex track** — `m//`, `s//`, `=~`/`!~`, `~=`, match objects (PCRE2). `D-0010`.
- **Arrays track** — `array[T]` 1-D first: element-wise ops + scalar broadcast +
  SIMD lowering (done); then N-D static-rank shape + multi-axis indexing (#500,
  `D-0164`, done), element-wise broadcasting (#501, `D-0165`, done), the full
  dtype matrix + NEP-50 promotion (#503/#890, `D-0166`, done), constructors
  zeros/ones/full/arange/linspace (#504, `D-0167`, done), elementwise math
  intrinsics (#505, `D-0168`, done), true division `/` + non-commutative
  scalar-on-left (#506, `D-0169`, done), axis reductions + min/max/mean/prod
  (#507, `D-0170`, done), strided N-D slice views (#502, `D-0171`, done), matrix
  multiply `@`/`dot` (#509, `D-0172`, done; perf auto-dispatch own-vs-BLAS
  designed, #904/`D-0173`), shape ops reshape/transpose/flatten/concatenate/stack
  (#511, `D-0174`, done), and boolean-mask & fancy (integer-array) indexing +
  `where` (#510, `D-0175`, done) — which completes the #499 feature set; region
  stores (#2671, #2682, #2685, done) and advanced-index stores with NumPy
  broadcasting (#2686, done) followed on the capability table (epic #2645).
  `D-0011`.
- **Concurrency track** — coroutines + channels (unbuffered/buffered, `close`,
  `select`), typed sync objects and cancellable waits, structured concurrency,
  blocking queues for Python migration, and the DRF-SC memory model.
  `D-0008`, `D-0031`–`D-0034`. The experimental Python migration surface
  includes `threading` identity and lifecycle, barriers, timers, and typed
  thread-local storage ([#2037](decisions/stdlib/2037-threading-parity.md)).
- **Standard library FFT parity** — selectable axes and lengths, batched
  real and Hermitian transforms, and dtype-preserving frequency shifts
  ([#2141](decisions/stdlib/2141-fft-parity.md)).
- **Standard library gzip parity** — concatenated members, typed gzip errors,
  portable headers, and streaming binary and UTF-8 files
  ([#2091](decisions/stdlib/2091-gzip-parity.md)).
- YAML 1.2 core parsing, safe document and stream APIs, and deterministic
  dumps ([#2119](decisions/stdlib/2119-yaml-parity.md)).
- **Standard library random parity** — independent generators, state snapshots,
  scalar distributions, typed draws, and weighted sampling
  ([#1814](decisions/stdlib/1814-random-parity.md)).
- **Standard library io parity** (epic #1790) — CPython `open()`
  signature and modes, file positioning, broken-pipe errors instead of
  SIGPIPE death, exit-time writer flush, output ordering and reader
  ownership ([#1793](decisions/lang/1793-open-modes-signature.md),
  [#1801](decisions/stdlib/1801-broken-pipe-and-output-order.md)), plus the
  typed stream model and stream interfaces
  ([#1805](decisions/stdlib/1805-typed-io-handles.md),
  [#1811](decisions/stdlib/1811-stream-interfaces.md)) and `StringIO` /
  `BytesIO` ([#1809](decisions/stdlib/1809-stringio-bytesio.md)).
- **Opaque native handles** (#2483) — the zlib, gzip, process, http and
  threading handles are distinct opaque types, and module `_*` internals are
  prelude-only
  ([#2483](decisions/stdlib/2483-opaque-native-handles.md)).
- **Standard library XML parity** (#2106) — strict XML 1.0 parsing, mixed
  content, namespaces, ElementPath, deterministic serialization, and pull
  parsing. Follow-ups add document wrappers, parser targets, canonicalization,
  and extended pull events and encodings. See the [XML decisions](decisions/stdlib/2530-2534-xml-document-and-stream-apis.md).
- **`process` runtime correctness** (epic #2058, PR 1: #2045 #2046 #2047
  #2048 #2049 #2051 #2052) — typed run family returning `CompletedProcess`,
  `-N` signal status, children with clean descriptors and signals, pipe
  capture to end-of-file, parked and cancellable child waits, and inherited
  `Popen` streams by default
  ([#2058](decisions/stdlib/2058-process-runtime-correctness.md)).
- **Call binding and `close`** (#2524, #2525; found under epic #2058) — sema
  reports a missing required argument or a duplicate keyword at the call, and
  `close` is no longer reserved, so types define Python's `close()`
  ([#2525](decisions/lang/2525-close-is-not-reserved.md)). `range` is not
  reserved either, so it works as a method, field or keyword-argument name
  ([#2525](decisions/lang/2525-range-is-not-reserved.md)).
- **`process` API surface** (epic #2058, PR 2: #2050 #2053 #2054 #2055 #2056
  #2057) — bytes-or-text results, `CalledProcessError` / `TimeoutExpired`,
  a replacing `env`, `PIPE` / `STDOUT` / `DEVNULL` and descriptor streams,
  pipelines and process groups, `Popen.communicate` / `wait(timeout)` /
  `send_signal` / `with` / line reads, the `call` / `check_output` /
  `getoutput` helpers and the bundled `shlex` module
  ([#2058](decisions/stdlib/2058-process-api-surface.md)).
- **Windows subprocess streaming** (#2535) — overlapped named pipes and
  cancellable child-handle waits back `Popen` and captured runs on IOCP.
  [Windows process runtime decision](decisions/stdlib/2535-windows-process-streams.md)
- **Standard library JSON parity** (#1795) — strict encoding, positioned
  decode errors, formatting, native values, DOM operations, and stream and
  prefix APIs. See the [JSON contract](design/0010-json.md#2-dynamic-dom--jsonvalue).
- **Standard library bisect parity** — bounded searches, key projections,
  ordered tuple and enum elements, and direct searches over indexable
  sequences ([#1867](decisions/stdlib/1867-bisect-parity.md)).
- **Standard library Fraction parity** — exact constructors, ordering and
  reductions, hashable values, correctly rounded float conversion, and typed
  arithmetic errors ([#1838](decisions/stdlib/1838-fractions-parity.md)).
- **Standard library statistics parity** — typed iterable inputs, original
  element types for selections, more accurate reductions, a catchable
  `StatisticsError`, `Fraction` / `Decimal` input, weighted means, grouped
  median, ranked correlation, a named regression result, `NormalDist`, and
  kernel density estimation
  ([#1824](decisions/stdlib/1824-statistics-parity.md)).
- **Standard library Decimal parity** — exact integer interoperability,
  immutable keys, bounded alignment, formatting, mathematical methods and special values
  ([#1849](decisions/stdlib/1849-decimal-parity.md)).
- **Standard library time parity** — performance and CPU clocks, native clock
  IDs and resolution, checked duration constructors, and the C-locale
  `StructTime` calendar surface ([#1881](decisions/stdlib/1881-time-parity.md)).
- **Generics track** — user-defined generics via monomorphization, building on
  the already-generic built-in containers. Generic struct and enum method bodies
  are specialized on demand. [`D-0017`, #2471](decisions/lang/2471-lazy-generic-owner-methods.md).
- **Capability/bounds track** — unify collection-element typing onto the existing
  structural-interface bounds: adjectival capabilities `Equatable`/`Hashable`/
  `Comparable` (with `Hashable`/`Comparable` refining `Equatable`), conditional
  auto-derivation for value aggregates, and interface refinement `interface X: Y`
  as the one new primitive. `D-0139` (RFC #801, epic #812).
- **Later language features** — data-carrying enums + `match`, default/keyword
  args, `set` type, decorators/annotations (see `OPEN-QUESTIONS.md`).

- Logging has typed emitters, named loggers, handler routing, and root
  configuration, with typed callbacks for custom filters, formatters, and
  handlers. [#1897](decisions/stdlib/1897-logging-parity.md)

## Phase 4 — Interop

- **Python runtime interop** — embed CPython, marshal Zap ↔ Python, GIL
  handling, Python-exception ↔ Zap-exception translation. `D-0012`.
- **Package manager** — Cargo/Go-modules-style manifest + lockfile (D-0035).

## Phase 5 — Hardening & tooling

- Signal parity (#2083) defines portable signal values, process dispositions,
  typed notifications, and POSIX timers. See the
  [signal decision](decisions/stdlib/2083-signal-parity.md).

- Precise GC (Immix-style) replacing Boehm. GC north star — concurrent +
  generational "Immix++" with FFI pinning — is `D-0127` /
  [`docs/design/gc-immixpp.md`](docs/design/gc-immixpp.md) (epic #714; Phase-2
  concurrent evacuation deferred to #713).
- OS parity (#1776) tracks the error, environment, and directory API updates
  alongside follow-up issues for metadata snapshots, descriptor operations,
  platform queries and process control.
- Heap parity (#1873) covers typed priority queues, ordered tuples,
  stable selection over iterables, lazy sorted merge, and collection operations.
  See the [heap parity decision](decisions/stdlib/1873-heap-parity.md).
- N-D array completeness + optimized SIMD kernels.
- Formatter, LSP, package tooling.
- C FFI (`extern "C"`) — generalizes interop to all languages, incl. Go via
  `c-shared`. Epic #539 (`D-0012`, design
  [`docs/design/c-ffi.md`](docs/design/c-ffi.md)) — **complete**: the full stack
  landed Experimental, from the FFI-0 scheduler P-handoff (#540) and the FFI-1
  `extern`/`link` surface syntax (#541) through the type/ABI mapping (#542),
  codegen + GC boundary (#543), memory/lifetimes (#544), error translation (#545),
  callbacks (#546), build & linking (#547), per-library allocator hooks (#548), the
  `zap bindgen` header generator (#550), and the experimental arena-backed C
  allocator (FFI-11 / #551). The conservatively-scanned C arena and the global
  `malloc` redirect remain tracked #539 follow-ups.
- Arena / region allocation — scope-bound, non-moving, escape-checked (FFI
  accelerant, #553). Design is `D-0158` /
  [`docs/design/arena.md`](docs/design/arena.md); leaf-only v1 lands on today's
  Immix as the first consumer of the #714 region-tag model.

---

## Parallelization map

| Track | Depends on | Can start once |
|---|---|---|
| Runtime (GC, collections) | runtime ABI | ABI frozen (Phase 2) |
| Regex | runtime (str) + PCRE2 bind | str exists |
| Arrays | codegen + SIMD primitive | vertical slice + `vec` |
| Concurrency | runtime + scheduler | GC + runtime ABI |
| Python interop | C-API embedding + marshal | collections + exceptions |
| Tooling | AST + spec | AST frozen (Phase 0) |
