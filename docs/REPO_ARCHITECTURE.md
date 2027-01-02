# Zap — Repo Architecture & "Where to Find What"

Orientation for a new contributor (human or agent): open this one file and know
which crate or directory owns each stage of the compiler, the runtime, every
stdlib module, the tooling, and the tests — plus where the authoritative specs
and design docs live.

This is a **map, not a spec**. It does not restate language semantics or
grammar; those live in [`SPEC.md`](../SPEC.md) and
[`docs/GRAMMAR.ebnf`](GRAMMAR.ebnf) (see [Specs & process](#specs--process)).
For build/CI/review mechanics see [`CONTRIBUTING.md`](../CONTRIBUTING.md); this
doc complements its process-oriented "Where things live" table with a
code-oriented one.

Zap is a statically typed, Python-readable, AOT-compiled (LLVM) language. The
compiler is a Rust workspace (`crates/`) over a C runtime that ships inside the
codegen crate. All paths are relative to the repo root.

---

## The compiler pipeline

Source flows front-to-back; the front-end crates have **no LLVM dependency** and
build/test on any host. Only `zapc_codegen` needs LLVM.

```
 .zap source
    │
    ▼
 [ lex ]      zapc_syntax::tokenize        crates/syntax/src/lexer.rs
    │                                      (+ trivia.rs for comments/whitespace)
    ▼
 [ parse ]    zapc_syntax::parse           crates/syntax/src/parser.rs → ast.rs
    │         cfg conditional compilation  crates/syntax/src/cfg.rs
    │         generator (yield) analysis   crates/syntax/src/genanalysis.rs
    │         built-in shadowing rename    crates/syntax/src/shadow.rs
    │                                      (run by parser.rs `with_prelude`, #2458)
    ▼
 [ type-check ]  zapc_sema::check          crates/sema/src/lib.rs
    │            type model & operations   crates/sema_types/      (Ty, *Info)
    │            stdlib sema facet          crates/sema/src/modules/
    ▼
 [ monomorphize ] zapc_mono                crates/mono/src/lib.rs  (erases generics)
    │
    ▼
 [ lower AST→ZIR ] zapc_ir::lower_module   crates/ir/src/lower.rs
    │              ZIR data structures      crates/ir_core/        (typed SSA)
    │              stdlib lowering facet    crates/ir/src/lower/modules/
    ▼  ZIR (Module)  ── frozen contract: design/IR.md
 [ codegen (LLVM) ] zapc_codegen           crates/codegen/src/lib.rs (inkwell)
    │               runtime-symbol facet    crates/codegen/src/modules/
    ▼
 [ link + run ]  links against the C runtime (zaprt.c, …) ── contract: design/RUNTIME-ABI.md
    │
    ▼
 native executable
```

**Output order is deterministic and follows the source** (#2673,
decisions/tooling/2673-deterministic-lowering-order.md). The same input gives
byte-identical `zap ir` output on every run: the front end, mono and lowering
emit items, functions, structs and globals in declaration or request order, and
never iterate a `HashMap`/`HashSet` into emitted output (use a `BTreeMap` keyed
by a declaration-ordered id, a `Vec`, or sort first). Guarded by
`crates/ir/tests/ir_determinism_2673.rs` and
`crates/driver/tests/ir_determinism_2673.rs`.

Monomorphization queues direct calls on known generic instances. Lowering can
request more method bodies after it resolves calls, function addresses, and
interface tables. It repeats specialization and lowering until all referenced
bodies are available. Generic method signatures are available during dispatch,
including unselected overloads and their reflection metadata. Specialization
limits bound type growth in the worklists and the number of lowering rounds.

- Front-end entry points: `tokenize` ([lexer.rs:42](../crates/syntax/src/lexer.rs)),
  `parse` ([parser.rs:32](../crates/syntax/src/parser.rs)),
  `check` ([sema/lib.rs:92](../crates/sema/src/lib.rs)),
  `lower_module` ([ir/lower.rs:404](../crates/ir/src/lower.rs)); `mono` runs at
  the top of `lower_module`.
- Contract between the two (#2621): a program sema accepts must lower. User
  errors belong in sema, with a location; a lowering error for a sema-accepted
  program is a compiler gap (epic #2620). `zapc::sema_lower_check` runs both
  stages in process, and the sema → lowering gate (see Tests) holds the corpus
  to it. The three generic lowering backstops (the Phase-1 catch-all, the
  `coerce` representation backstop, the operator-dunder fallback) go through
  `backstop()` in `crates/ir/src/lower.rs`, which panics with
  `sema admitted this` in debug builds.
- One operator → dunder table (#2640): `binary_op_dunder`,
  `reflected_op_dunder`, `inplace_op_dunder` and `OVERLOADABLE_BINOPS` in
  `crates/sema_types/src/lib.rs` are the only map from a binary operator to its
  forward, reflected (`__radd__`) and in-place (`__iadd__`) dunders. Sema,
  monomorphization (`crates/mono`) and lowering (`crates/ir/src/lower.rs`,
  `src/lower/operators.rs`) all call them; a new overloadable operator is added
  there once. Comparison (`__eq__`/`__cmp__`/`__lt__`) and unary dunders are
  still mapped where they are used.
- One capability table for protocol operations (#2641, epic #2645,
  `decisions/lang/2637-capability-table.md`): `crates/sema_types/src/cap.rs`
  maps an operand `Shape` (a flat vocabulary both type models reach) to
  `Cap::Lower(strategy)`, `Cap::Reject { code, template }` or `Cap::Defer` for
  `len` (`len_cap`), `in` / `not in` (`contains_cap`) and subscript load /
  store / `del` (`index_get_cap` / `index_set_cap` / `index_del_cap`, #2642,
  keyed by container `Shape` and `IndexShape`: the container half, then
  `index_operand_cap` on the strategy's `IndexPos`) and slice load / store
  (`slice_get_cap` / `slice_set_cap`, #2643, keyed by container `Shape`,
  `SliceForm` (unit window or stepped) and the `IndexShape` of each written
  bound: the container half, then `slice_bound_cap`; a fixed tuple's kept
  fields come from `static_slice_indices`, and a fixed tuple's index or slice
  bound is folded by `const_tuple_int` / `static_tuple_index` (#2672, #2699),
  all shared by both stages; the byte-like and array `in` probe rule is
  `contains_probe_cap`, keyed by strategy and `ProbeShape`, #2667 / #2700);
  iteration (`iter_cap`, #2644: one `IterStrategy` for statement `for`,
  comprehensions / generator expressions and every builtin that consumes an
  iterable, with `IterStrategy::elem` naming where the element type comes
  from) and collection element support (`elem_cap`, keyed by `ElemShape` and
  `ElemPos` — value, channel, key, heap, tuple field — plus the sema-only
  bound half `elem_bound_cap` for `Hashable` keys and orderable heap
  elements). Sema reads the cell on the source type
  (`cap::sema_shape`, `Checker::cap_shape`; subscripts in
  `Checker::check_subscript`, slices in `Checker::check_slice`, told the
  operation by the statement through `SubscriptOp`; iteration in
  `Checker::iter_cell`; element support in `Checker::check_collection_elements`,
  which also runs on a variadic / `**kw` collector parameter); lowering repeats the
  lookup on its concrete ZIR type (`crates/ir/src/lower/capability.rs`:
  `cap_shape`, `lower_len`, `index_get_strategy` / `index_set_strategy` /
  `index_del_strategy`, `cap_check_index`, `slice_get_strategy` /
  `slice_set_strategy`, `cap_check_slice_bound`, `iter_strategy`;
  `lower_contains` in `src/lower/operators.rs`; `elem_kind` /
  `value_elem_kind` in `src/lower.rs` read the element row) and emits the strategy (`lower_index_get` /
  `lower_index_set` / `store_index` / `lower_aug_index` / `lower_index_del` /
  `lower_slice` / `store_slice` in `src/lower.rs`; `lower_for` and
  `iterate_with` in `src/lower/stmts.rs` for iteration). Nothing is recorded in the `TypeMap`. In debug builds lowering
  asserts its shape agrees with sema's recorded type for the operand whenever
  sema's cell was decided (through `backstop()`), skipping operands the
  compiler synthesized (rooted at a `$` name). The generated grid in
  `crates/sema_types/src/cap/tests.rs` pins every `(row, Shape)` cell;
  `cap/tests_iter_elem.rs` the iteration and element cells. An array store
  whose subscript has an index array or a mask among its parts (#2686) is one
  advanced selection in `src/lower/arrays.rs`: `fancy_select` builds the spec
  that the `zap_array_fancy` read of the same subscript uses, and
  `fancy_assign` / `fancy_read` write and read it
  (`zap_array_fancy_assign_{scalar,array}` in `runtime/array.inc.c`, sharing the
  read's `ZapFancyPlan`), which `array_store_target`'s `ArrayStoreTarget::Fancy`
  hands the plain, `OP=` and chained store paths. The range slice runtime
  (`zap_range_slice`, `zap_range_repr`) lives with `ZapRange` in
  `runtime/bisect.inc.c`, tested against CPython by `tests/zapbisect_test.c`.
- The module linker retains stdlib imports for alias resolution and prelude
  discovery. This also covers a module used only in an f-string replacement
  field, which sema and lowering parse from the literal's contents (#2445).
  The REPL re-emits each item from a grouped import as a complete declaration
  when it compiles a later entry.
- Backend entry points: the `Backend` trait and
  `build_executable` ([codegen/lib.rs](../crates/codegen/src/lib.rs)); `jit.rs`
  provides an in-process JIT (used by the REPL/playground). `compile_object`
  runs the LLVM middle-end `default<O2>` pipeline (`Module::run_passes`) on the
  module before the backend emits the object, so loop/temporary locals are
  register-promoted (#857, D-0152); the `ZAP_LTO` path optimizes its merged
  bitcode module with `opt -O2` instead (D-0149/D-0150), so neither double-opts.
  These entry points fail with `zapc_ir::BuildError`. `Lower` carries the
  structured lowering diagnostics, which the driver renders with
  `format_lower_errors`, the renderer `zap ir` uses. `Backend` carries the text
  of a real LLVM, runtime-compile or link failure, which the driver prints as
  `codegen error:` (#2602). The `ReplJit` compile entry points return the same
  type: the build worker renders lowering diagnostics against the user's
  `build.zap`, and the REPL prints them as `error[ZAPnnnn]: message` (#2608).
- Tooling re-runs the front-end only (lex→parse→type-check, no LLVM) through
  `zapc_analysis` — see [Tooling](#tooling).

---

## Crate map

Workspace members and build gating are in [`Cargo.toml`](../Cargo.toml).
`crates/codegen` is **excluded from `default-members`** because it needs LLVM 18;
`cargo build`/`cargo test` on a bare host skip it (see
[`CONTRIBUTING.md`](../CONTRIBUTING.md) for the dev-container / `make` flow).

| Crate (`name`) | Owns | Start here |
|---|---|---|
| `syntax` (`zapc_syntax`) | Lexer, parser, AST, source spans, comment/trivia model, `cfg` conditional compilation, generator analysis | `src/lexer.rs`, `src/parser.rs`, `src/ast.rs` |
| `sema_types` (`zapc_sema_types`) | Source-level type model: the `Ty` the checker infers, enum/struct/interface `*Info` records, pure type ops (`assignable`/`join`/operator dunders), the capability table (`cap`, #2641) | `src/lib.rs`, `src/cap.rs` |
| `sema` (`zapc_sema`) | The type checker: name resolution, local inference (`auto`), declared-type checks; the sema facet of the stdlib module seam | `src/lib.rs`, `src/modules/` |
| `analysis` (`zapc_analysis`) | Queryable front-end for tooling — runs lex→parse→type-check over one document and exposes it (foundation of the LSP) | `src/lib.rs` |
| `mono` (`zapc_mono`) | Monomorphization: erases user generics into concrete code before lowering | `src/lib.rs` |
| `ir_core` (`zapc_ir_core`) | ZIR data structures — typed SSA `Module`/`Func`/`Block`/`Value` (no LLVM) | `src/lib.rs` |
| `ir` (`zapc_ir`) | AST→ZIR lowering (`lower_module`); the lowering facet of the stdlib module seam | `src/lower.rs`, `src/lower/modules/` |
| `codegen` (`zapc_codegen`) | ZIR→native via LLVM/`inkwell`, the JIT, **and the C runtime** (see below); runtime-symbol facet of the module seam | `src/lib.rs`, `src/modules/`, `src/zaprt.c` |
| `diag` (`zapc_diag`) | Stable `ZAPnnnn` error-code scheme (the machine-parseable diagnostic identity) | `src/lib.rs` |
| `fmt` (`zapc_fmt`) | The canonical formatter — `zap fmt` (D-0037) | `src/lib.rs`, `src/render.rs` |
| `doc` (`zapc_doc`) | `zap doc` model extraction + HTML/JSON/Markdown renderers | `src/lib.rs`, `src/render.rs` |
| `json` (`zapc_json`) | Dependency-free JSON value/parser/serializer (the toolchain ships no `serde`) | `src/lib.rs` |
| `pkg` (`zapc_pkg`) | Package manager & project env: `zap.toml` manifest, lockfile, resolver, registry/index, checksums, `zenv` | `src/lib.rs`, `src/ops.rs` |
| `driver` (`zapc`) | The toolchain glue: CLI dispatch, REPL, LSP, MCP, playground, test harness; ships the `zap` and `zapc` binaries | `src/cli.rs`, `src/bin/` |

**`zap` vs `zapc`:** `zap` ([`src/bin/zap.rs`](../crates/driver/src/bin/zap.rs))
is the user-facing CLI (D-0053); `zapc`
([`src/bin/zapc.rs`](../crates/driver/src/bin/zapc.rs)) is the internal compiler
it drives. Both share the pipeline in the `driver` lib. CLI subcommands
(`run`, `build`, `fmt`, `doc`, `new`, `add`, `test`, `repl`, `lsp`,
`playground`, `version`) are parsed in
[`src/cli.rs`](../crates/driver/src/cli.rs).

---

## Runtime & GC

Coroutine stacks are native mappings with a protected page below the usable
range. Boehm scans the usable portion through the live coroutine registry.
Immix traces the shadow stack. Generated functions check remaining stack space
and use prologue probes for large frames.
See [guarded stacks](../decisions/runtime/1896-guarded-coroutine-stacks.md).

The C runtime lives **inside the codegen crate** at `crates/codegen/src/` and is
compiled and linked by the backend. Its contract with compiled code (value
representation, object layout, calling convention, entry points) is
[`design/RUNTIME-ABI.md`](../design/RUNTIME-ABI.md); the IR it consumes is
[`design/IR.md`](../design/IR.md).

| File | What |
|---|---|
| [`crates/codegen/src/zaprt.c`](../crates/codegen/src/zaprt.c) | The runtime (~12k lines): object/string/collection entry points, the **M:N scheduler & coroutines** (ucontext-based), the **netpoller** (epoll/kqueue drives), **signals/preemption/faults**, CSPRNG, GC thread hooks |
| [`crates/codegen/src/zapgc.inc.c`](../crates/codegen/src/zapgc.inc.c) | The **precise Immix GC** (default collector), incl. `zap_gc_stats` heap accounting |
| `crates/codegen/src/zapcpu.inc.c` + `zap_cpu_features.h` | **`cpu_features`** runtime detection (#943, epic #139, D-0192): malloc-free, compute-once CPU-capability probe (CPUID/XCR0, HWCAP, macOS sysctl, Windows) read by the `@multiversion` resolvers (#944, D-0193) and future `arch.*` intrinsics. The `.h` is the single source of truth for the feature-bit taxonomy, mirrored in Rust by `cpu_features.rs` and locked by an agreement test. Codegen's `@multiversion` cloner + resolver/dispatcher (pointer-once-init) live in `src/lib.rs` and read the `cpu_features.rs` mirror |
| `crates/codegen/src/zapmemchr.inc.c` | **SIMD memchr/memmem** (#945, epic #139, D-0194): the first multiversioned kernel — hand-written scalar/SSE2/AVX2/NEON byte-search clones + pointer-once-init dispatch reading `cpu_features`; `str.find`/`in`/`index` route through it |
| `crates/codegen/src/zap_np_iocp.c` / `.h` | Windows IOCP netpoller (A2) |
| `crates/codegen/src/zap_ctx_win_x64.c` | Windows x64 coroutine context switch (A1) |
| `crates/codegen/src/zap_win_a3.c` | Windows signals/faults via SEH (A3) |

The heap runtime lives in [`runtime/heap.inc.c`](../crates/codegen/src/runtime/heap.inc.c).
It stores typed element words, and tuple ordering calls compiler-emitted
comparators. Top-K ranks source indices so projected keys and elements stay
owned by GC-traced lists. [Merge lowering](../crates/ir/src/lower/heap_merge.rs)
builds an iterator that keeps the next head of each source in a heap.

The `set` table lives in `zaprt.c` (open addressing over tags, member words and
cached hashes). Deleted members become tombstones that count against the load
factor. [Set lowering](../crates/ir/src/lower/sets.rs) builds the set-algebra
methods (#2480) and the `| & - ^` operators with their in-place forms (#2487)
from the runtime's `add` / `contains` / `discard` / `copy` primitives, over a
member snapshot, so every intermediate set stays rooted.

**Two garbage collectors** (feature-gated in codegen): `gc-immix` is the default,
precise, primary collector; `gc-boehm` is the conservative kept-green fallback.
CI tests under **both** — a change must pass under each. The runtime-facing
symbols each stdlib module needs are declared in `crates/codegen/src/modules/`.

---

## Standard library

XML keeps its tokenizer and incremental input cursor in
`crates/codegen/src/runtime/xml.inc.c`. The cursor traces its source and
stores token slices as offsets. `crates/syntax/src/xml_prelude.zap` implements
the tree, namespace resolution, ElementPath, serialization, and file adapters.
The runtime decodes streaming byte inputs before lexical probing and carries
partial encoding markers and scalars across chunks. The prelude handles
namespace event ordering, target dispatch, document I/O, and canonical
serialization over the validated token stream.
See the [XML design](../design/0033-xml.md).

Built-in, compiler-known namespaced modules (`os`, `io`, `time`, `net`, …) are
implemented through a **three-facet module seam** (I#121, D-0056/D-0058). A
module is *parallel-addable*: adding one means creating a `<name>.rs` in each
facet and adding a row to that facet's dispatch table — no edits to a shared
surface.

| Facet | Directory | Role |
|---|---|---|
| Sema | `crates/sema/src/modules/` | Per-method type-checking; dispatch table `MODULES` in `mod.rs` |
| Lowering | `crates/ir/src/lower/modules/` | AST→ZIR lowering of each method (`support.rs` = shared helpers) |
| Codegen | `crates/codegen/src/modules/` | Declares the runtime symbols the lowered calls bind to |

Start at [`crates/sema/src/modules/mod.rs`](../crates/sema/src/modules/mod.rs) —
its header documents the seam and names the twin registries.

The `signal` facets carry the prelude enum through channel lowering. Native
translation is isolated in
[`runtime/signal_platform.inc.c`](../crates/codegen/src/runtime/signal_platform.inc.c).
The dispatch thread on POSIX and the console callback on Windows share the
runtime's subscription table and nonblocking channel delivery.

The `os` and `fs` facets share lowering for metadata and directory traversal.
The `statistics` front end checks types in the sema facet and lowers supported
iterables through the ordinary iteration protocol. Native kernels use list
words and the shared stable sorting helpers. The exact byte-width-independent
arithmetic lives in [the statistics runtime](../crates/codegen/src/runtime/statistics_exact.inc.c).
The epic-finish surface — `Fraction`/`Decimal` reductions (#1827), the weighted
/ grouped / ranked APIs (#1828), `NormalDist` (#1829) and `kde` / `kde_random`
(#1830) — is pure Zap in
[`stats_prelude.zap`](../crates/syntax/src/stats_prelude.zap), gated into the
prelude by a `statistics` needle and bound by the seam; the seam widens numeric
inputs with the runtime `zap_stats_f64_list` helper and dispatches Fraction /
Decimal element types to the exact helpers. The named `LinearRegression`
regression result relies on a value struct destructuring by declared field
order. The C tests exercise native kernels and the merged `tail_numerics`
fixture covers the compiler and exception unwinder end to end.

[The system runtime fragment](../crates/codegen/src/runtime/os_fs.inc.c)
validates length-prefixed strings before passing them to native APIs and
snapshots OS error details into the exception object. The ordinary catch
binding remains a message string and its OS attributes read the traced
exception fields.
It also owns the process-wide I/O policy (epic #1790):
`zap_io_process_init`, called from the `main` prologue's `zap_signal_init`,
ignores SIGPIPE (children get the default back through spawn attributes or a
reset before exec) and registers the exit-time flush of stdout, stderr and
the `io.writer` queue. Plain `print` lowers to the codegen `Print`
instruction followed by a throwing `zap_print_check`, so a stdout write
failure surfaces as an exception at the `print`.
[`pipe_write.inc.c`](../crates/codegen/src/runtime/pipe_write.inc.c) holds the
shared guarded writes and the stdout-before-raw-write ordering helper. File
and owned-reader handles use their own pointer-free type descriptors so the
collector never moves them and their fd-releasing finalizers stay valid.
The same file holds the `io.StringIO` / `io.BytesIO` buffers (UCS-4 /
byte arrays in `malloc`'d memory, freed by a finalizer). In sema, the io and
sys handles are `Ty::IoHandle(kind)` (`zapc_sema_types::IoHandleKind`), the
`NetHandle` / `TlsHandle` pattern: sema-only, `Ty::Bytes` at the IR level. The
stream interfaces (`TextWriter`, …) and the `StdStream` / `StringIO` /
`BytesIO` objects are prelude Zap in `crates/syntax/src/parser.rs`.
`print(file=<object>)` lowers to that object's `write` / `flush` (direct call,
or itable dispatch for an interface value).

`hex` and its `crypto` aliases share type checking and lowering in the two
`modules/hex.rs` facets. [`runtime/hex.inc.c`](../crates/codegen/src/runtime/hex.inc.c)
consumes whole buffers or borrowed byte windows. Binary `.hex()` calls
use the same encoder. The two `fromhex` constructors use a whitespace-aware
decoder in that runtime fragment. Its native tests are in
[`zaphex_test.c`](../crates/codegen/tests/zaphex_test.c), and the compiler-to-runtime
cases run in the [bytes golden](../tests/golden/bytes.zap).

The Base-N seam uses `modules/base64.rs` for argument checking, IR lowering,
and runtime declarations. The portable
[`runtime/base64.inc.c`](../crates/codegen/src/runtime/base64.inc.c) consumes
the shared string/bytes representation and uses the typed input-error
helper from `bytes.inc.c`. C tests exercise the runtime fragment directly.
Compiler-to-runtime cases share the [I/O and data golden](../tests/golden/tail_io_data.zap).

The RSA entries in `crypto` bind through these facets to `zaprt.c`. The
runtime checks ordinary-RSA key identity before EVP initialization and selects
PKCS#1 v1.5 padding explicitly (#642, D-0102). Regression coverage lives in
`tests/golden/crypto_rsa_key_binding.zap` alongside the original known answers.

Shared RSA helpers centralize key-family checks and EVP padding initialization.
The bundled logging surface spans the `logging.rs` seam facets, the keyword
registry in `crates/syntax/src/seam_sigs.rs`, and the native
`crates/codegen/src/runtime/logging.inc.c` fragment. The
`logging_dispatch.inc.c` fragment snapshots routes for callbacks. The ZIR
dispatch worker invokes those callbacks after native logging releases its
mutex. The legacy argument parser resides in `logging_argparse.inc.c`.
The native tests use
`crates/codegen/tests/zaplogging_test.c`.

The object `argparse.ArgumentParser` uses the constructor and constant seam
facets and a Zap prelude implementation in `crates/syntax/src/parser.rs`.
Parsing and completion share option-token matching and positional allocation.
Argument-file expansion and print targets reuse the bundled `fs` and `sys`
facets. The runtime registers `argparse.ArgumentError` under `ValueError`.
[Object parser decisions](../decisions/stdlib/1907-argparse-parity.md)

Verifier configuration failures use the runtime's existing `logging` threshold,
stream, and format with fixed DEBUG text; no cryptographic inputs are logged.

The crypto lowering facet explicitly distinguishes real byte-buffer results
(`digest`, `hmac_sha256_raw`, `random_bytes`: `Ty::Bytes`) from text and opaque
streaming handles, despite their shared pointer ABI (#647). A single
runtime-symbol result table feeds shared call emission for all crypto methods;
unknown entries fail lowering. Count coercion precedes the shared emitter.
`tests/golden/crypto_byte_results.zap` checks binary operations and known answers.

Opaque native handles are sema-only types over the lowering facets' existing
words (#2483): `Ty::NetHandle`, `Ty::TlsHandle` and `Ty::NativeHandle(kind)`
(`zapc_sema_types::NativeHandleKind`: the zlib, gzip, threading and http
handles, `Ty::Bytes` in ZIR; the `http.Pool` and `process.PopenHandle`
addresses, `Ty::I64`). The IR `resolve_ty` maps each source spelling to that
word. Module facets reject `module._name` outside a prelude body through
`Checker::in_internal_fn`.

On Windows, `runtime/process_windows.inc.c` connects subprocess streams and
process handles to the IOCP poller. Each parent pipe end uses overlapped I/O
and each child end is synchronous. Process-handle waits post completion
packets to the same poller, which uses the scheduler's deadline and scope
cancellation machinery.

Streaming hash contexts have nominal reference types in ZIR. The portable
digests (#1933) store their state in a tagged GC-managed atomic allocation.
The scoped OpenSSL digests (#795) use an atomic wrapper around a C-owned
`EVP_MD_CTX` and release it through the same exit paths as a `with` manager.
The hash and CRC32C seams share lowering for bytearray snapshots and bytesview
windows. File hashing uses the platform's binary file mode and a bounded
scratch buffer.

**Current modules** (file is `<name>.rs` in each facet above):

`argparse`, `bisect`, `concurrent`, `crypto`, `datetime`, `fft`, `fs`, `gc`,
`gzip`, `http`, `io`, `json`, `logging`, `math`, `net`, `os`, `process`,
`random`, `runtime`, `signal`, `sync`, `sys`, `threading`, `time`, `tls`,
`yaml`, `zlib`. (`deque` and `oset` were re-skinned from seam modules into
built-in generic collection *types* — `deque[T]` / `oset[T]`, alongside
`list`/`set`/`heap` — in #983/D-0208, so they are no longer module facets;
`bisect` stays a module.) A module function may instead be a prelude
function reached through the seam callee-rewrite (`zapc_syntax::seam`): the
`process` run family (`process.run` → `__process_run`, #2045) is typed by its
prelude signature and drives positional `_run` / `_run_shell` primitives in the
facet. Its prelude lives in `crates/syntax/src/process_prelude.zap` and
`process_popen.zap`; `parser::process_prelude_src` instantiates the bytes / text
and argv / shell variants, and `seam::process_call_variant` routes a call to
one from its literal `text=` / `shell=` arguments (#2054 #2056). Its lowering uses typed runtime calls for unkeyed
scalar and ordered value-struct lists. Keyed and indexed sequence searches
emit the probe loop as ZIR so they can call user methods and closures.

The `collections` mapping types use generic Zap prelude structs. The bare and
module-qualified deque constructors lower to the same typed ring buffer. The
native deque operations live in `crates/codegen/src/runtime/deque.inc.c`;
the deque descriptor traces live reference slots in logical ring order.

The JSON cursor and validator are in `crates/codegen/src/runtime/json.inc.c`.
The cursor traces its source and stores byte offsets. The validator checks
complete and prefix documents and builds typed errors with character positions.
DOM construction, equality, and formatting live in the Zap prelude. Native
arguments are specialized to the DOM in `crates/mono/src/lib.rs`. The JSON
seam selects typed stream adapters and shares the renderer for strings and
streams. The separate `zapc_json` crate serves toolchain internals.

The FFT seam shares parameter binding through `seam_sigs.rs`.
`runtime/fft.inc.c` validates axes and shapes, marshals arrays, and handles
frequency bins and shifts. `zapfft.cpp` links as an optional native object
and passes the contiguous buffers to vendored PocketFFT.
[FFT parity decision](../decisions/stdlib/2141-fft-parity.md).

Decimal arithmetic and representation live in the syntax prelude. The sema and
lowering facets agree on the input forms, and mixed integer operators convert
the integer to a `bigint` coefficient with zero exponent. Keys use value equality
and a scale-independent hash. The existing bigint runtime supplies arithmetic,
so this surface requires no platform-specific decimal library.
[Decimal parity decision](../decisions/stdlib/1849-decimal-parity.md).

Decimal numeric formatting passes the exact decimal digits to the vendored
libmpdec engine. The static runtime enables the engine when the lowered
program references it. The interactive runtime includes it directly.
Both use libmpdec's 64-bit configuration. The 32-bit WASM runtime has a separate
porting item. [WASM target decision](../decisions/runtime/200-wasm-target-subset.md).
[Vendored libmpdec](../third_party/mpdecimal/README.md).

Fraction normalization, arithmetic, and binary64 rounding use the bigint
runtime through prelude methods. The seam binds named constructors and
conversions. Fixed-point formatting passes a coefficient rounded by exact
integer division to the shared Decimal formatter. Collection ordering uses
the element's validated comparison method, and the checker reserves the
raw field constructor for compiler-injected code.
[Fraction compatibility decision](../decisions/stdlib/1838-fractions-parity.md).

The random seam selects its Python-style or NumPy signature before binding
keywords. Its nominal handles carry GC-owned, pointer-free runtime state.
`runtime/random_python.inc.c` implements xoshiro256** and OS-backed draws,
and `runtime/accel/random.inc.c` implements PCG64 array draws.
[Random parity decision](../decisions/stdlib/1814-random-parity.md).

The `threading` wrappers live in the syntax prelude. Their seam facets share
the C mutex, condition, event and semaphore implementations with `sync`.
The wait registry arbitrates timeout, scope cancellation and handoff without
occupying a scheduler worker. The thread registry traces active wrapper objects and
dedicated-thread local bindings. See
[threading compatibility](../decisions/stdlib/2037-threading-parity.md).

The `gzip` and `zlib` seams link system zlib when reached. Native gzip codec
handles own bounded buffers and zlib state. The `gzip_file.zap` prelude holds
the file wrappers, descriptor and borrowed stream dispatch, and text
translation. See the [gzip parity decision](../decisions/stdlib/2091-gzip-parity.md).

The `yaml` module embeds the [libyaml event parser](../third_party/libyaml/README.md)
as C source in the runtime manifest for AOT and JIT. Its adapter in
`crates/codegen/src/runtime/yaml.inc.c` validates and bounds each document,
resolves YAML core scalars, and opens the shared traced token cursor. The
prelude builds and writes the `JsonValue` DOM. See the
[YAML parity decision](../decisions/stdlib/2119-yaml-parity.md).

The bundled `queue` module lives in `crates/driver/stdlib_zap/queue.zap`. The
module linker loads it as Zap code. It uses a typed deque and the sync
condition lock for storage and synchronization.

The `time` facet materializes `ClockInfo` and `StructTime` from native
clock IDs and calendar snapshots. The runtime resolves clock constants using
the target C headers. The `time` and `datetime` facets share a C-locale
formatter and parser in `crates/codegen/src/runtime/time_datetime.inc.c`.
Calendar unit tests cover DST gap and fold behavior under a fixed `TZ`.
See the [time parity decision](../decisions/stdlib/1881-time-parity.md).

Per-surface stability tiering (Stable / Experimental / Internal) is **not** here —
it lives in [`docs/STABILITY.md`](STABILITY.md) (D-0076).

---

## Tooling

All user-facing tools dispatch from the `driver` crate and (for the front-end
tools) run on top of `zapc_analysis` so they never need LLVM.

| Tool | Where | Notes |
|---|---|---|
| `zap fmt` | crate `fmt` (`crates/fmt/`) | Canonical formatter; style spec in [`docs/FORMAT.md`](FORMAT.md) (D-0037). Also a CI gate on `.zap` sources |
| `zap doc` | crate `doc` (`crates/doc/`) | Model extraction + HTML/JSON/Markdown renderers |
| REPL | `crates/driver/src/repl.rs` | Uses the JIT backend |
| LSP | `crates/driver/src/lsp/` | Backed by `zapc_analysis` |
| Playground | `crates/driver/src/playground/` | Sandboxed worker + server; assets in `playground/assets/` |
| MCP server | `crates/driver/src/mcp/` | Agent-facing tools (check/reference/graph/test); see [`zap_mcp.md`](../zap_mcp.md) |
| Package manager / `zenv` | crate `pkg` (`crates/pkg/`) | `zap.toml`, lockfile, resolver, registry/index |
| VS Code extension | `editors/vscode/` | TypeScript client + syntax grammar |

---

## Tests

| Kind | Where | Notes |
|---|---|---|
| Golden end-to-end programs | `tests/golden/` | ~176 programs: `name.zap` + `name.expected` (stdout), optional `name.exit` (non-zero code), `name.stderr` (diagnostics), `name.env` |
| Driver integration suites | `crates/driver/tests/` | `golden.rs`, `gc.rs`, `signals.rs`, `profiling.rs`, `zap_cli.rs`, `lsp.rs`, `repl.rs`, `playground.rs`, `doctest.rs`, `error_codes.rs` |
| Sema → lowering gate | `crates/driver/tests/sema_lower_gate.rs`, `tests/sema_lower/`, `tests/sema_lower_allowlist.txt` | Host-safe (#2621): every corpus program sema accepts must lower; tracked gaps are allowlisted with their issue and the list only shrinks. `tests/sema_lower/<issue>_*.zap` reproduce gaps, `ok_*.zap` guard what works. See decisions/tooling/2621-sema-lower-gate.md |
| Unit tests | next to the code in each crate | `#[cfg(test)]` modules |
| Runtime C tests | `crates/codegen/tests/*_test.c` and `crates/codegen/src/*_test.c` / `.cc` | Standalone runtime fragments and Windows context-switch, IOCP, SEH, and runtime harnesses |

Golden programs are the primary regression net; a new language or stdlib feature
should land with one or more. Two rules bite people:

- **Goldens must be deterministic.** GC and stress goldens must **not** assert
  exact heap-byte counts — assert reclamation / bounded growth instead. Exact
  byte counts vary by run and collector and turn one CI trigger green and the
  other red.
- **`.zap` sources are fmt-gated** (D-0037): the host CI job runs
  `zap fmt --check tests/golden`. The **doctest** runner (`zap test --doc`,
  D-0074) executes ` ```zap ` docstring blocks via the REPL session.

### Merged fixtures (epic #2206, decisions/tooling/2206-golden-fixture-merge.md)

To cut the per-fixture link + process-spawn + LLVM-setup overhead — which the
harness pays once per fixture and which dominates the heavy CI legs — many
same-class **positive** fixtures are concatenated into a single `.zap`/`.expected`
that compiles, links and runs **once**. Each case prints a `== case: <stem> ==`
banner to stdout before its own output, so a golden diff still localizes to the
exact case; cases are in sorted stem order. A merged file is produced one of two
ways: colliding top-level symbols are per-case renamed `c<idx>_<name>` by
lexer-token span (string/comment text untouched), or — where a class renders
symbol names at runtime (`repr`/reflection) or a reference would mis-bind — the
cases are **bin-packed** into files whose top-level names are disjoint, with no
rename. The guard test `merged_fixtures_follow_convention` (in `golden.rs`, host
gate) enforces the banners are unique and sorted and a `*_sensitive` merged file
carries a `.serial` sidecar (conservative lane, decisions/tooling/1305).

Kept **one-per-file** (never merged): negative fixtures (`.exit`/`.stderr` — a
case that aborts would kill its siblings in the shared `main`); `.env` fixtures
(env is process-wide); `.skip_arch` fixtures; CLI classes whose help/usage/error
paths call process-exit (`argparse`, `cli`); fixtures referenced by name outside
the harness (`include_str!` examples, doc references); fixtures that define a
top-level type named like a stdlib generic parameter (`T`/`K`/`V`, blocked on
zaplang-io/zap#2215); and the `tests/race/*` corpus. Every merged file's
concatenated output is verified byte-identical to the sum of its originals.

Build, collector, and CI-gate mechanics (dev container, `make` targets, the two
`push`/`pull_request` triggers, clippy/fmt gates) are in
[`CONTRIBUTING.md`](../CONTRIBUTING.md). A **changed-surface pre-flight** (#2399,
`scripts/ci-preflight.sh`, decisions/tooling/2399-ci-failfast-changed-surface.md)
sits in front of the heavy matrix: it maps a PR's changed files to their
host-safe tests, runs only those first, and gates the LLVM/aarch64/Windows legs
on the result on `push` — a reorder + early gate that reduces no coverage and fails
safe to the full suite on anything it cannot map. In the merge queue (#2564,
decisions/tooling/2564-merge-queue-speedup.md) the pre-flight and `host` are not
re-run; a small `lint` job keeps the fmt / `zap fmt` / no-LLVM clippy checks, and
each `full`/`arm64` collector leg runs as three parallel parts: `unit` (every
non-corpus test) plus two `corpus-k` shards. The end-to-end corpora are split by
`ZAP_GOLDEN_SHARD`/`ZAP_GOLDEN_SHARDS` (sorted index mod N, in
`crates/driver/tests/common/mod.rs`, proven a partition by its unit tests).

---

## Specs & process

Source-of-truth index. Keep these current **with** the code — grammar and spec
changes are gated in review.

| Doc | Role |
|---|---|
| [`SPEC.md`](../SPEC.md) | The language specification — source of truth |
| [`docs/GRAMMAR.ebnf`](GRAMMAR.ebnf) | The grammar; update **whenever syntax changes** |
| [`docs/STABILITY.md`](STABILITY.md) | Versioning & stability policy; the D-0076 Stable/Experimental/Internal tiering and the 1.0 contract (D-0070) |
| [`docs/RELEASING.md`](RELEASING.md) | Release process: `vX.Y.Z` tag convention, how the version bumps, how the changelog rolls (I#207) |
| [`CHANGELOG.md`](../CHANGELOG.md) | Notable changes, Keep a Changelog format (pre-1.0 / editorial 0.x) |
| [`changelog.d/`](../changelog.d/) | Changelog fragments (`<number>.<kind>.md`, one per PR) assembled into `CHANGELOG.md` at release |
| [`design/IR.md`](../design/IR.md) | ZIR — the typed SSA IR (front-end ↔ backend contract) |
| [`design/RUNTIME-ABI.md`](../design/RUNTIME-ABI.md) | Compiled-code ↔ runtime contract |
| [`docs/FORMAT.md`](FORMAT.md) | The canonical `zap fmt` style |
| [`design/NNNN-*.md`](../design/) | Per-feature design docs, from [`design/TEMPLATE.md`](../design/TEMPLATE.md) |
| [`decisions/`](../decisions/) | Going-forward decision log: one ADR file per decision, keyed to its issue/PR number, sharded by domain; the index is a derived view generated on demand by `scripts/gen-decisions-index.sh` (not committed — zaplang-io/zap#1321) |
| [`DECISIONS.md`](../DECISIONS.md) | **Frozen** historical decision log — `D-0001…D-0243`; never deleted, only superseded. New decisions live in [`decisions/`](../decisions/) |
| [`OPEN-QUESTIONS.md`](../OPEN-QUESTIONS.md) | Tracked backlog of unresolved questions |
| [`ROADMAP.md`](../ROADMAP.md) | Phased build plan |
| [`CONTRIBUTING.md`](../CONTRIBUTING.md) | Build, CI gates, tests, and the design-change doc workflow |

**Conventions.** New decisions are recorded as per-file ADRs under `decisions/`,
one file per decision keyed to its issue/PR number (`DECISIONS.md` is frozen as
the historical `D-0001…D-0243` log; mark a superseded entry *Superseded* and
point at its replacement; never delete). A new feature or semantics change goes
through `design/` (from `TEMPLATE.md`) → a `decisions/` ADR → `SPEC.md` →
`GRAMMAR.ebnf`, per the workflow in `CONTRIBUTING.md`.
