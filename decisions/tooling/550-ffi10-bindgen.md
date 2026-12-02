---
title: C header → binding generator — `zap bindgen` (FFI-10)
status: Proposed
issue: 550
pr:
date: 2026-12-02
domain: tooling
supersedes:
superseded-by:
---

# C header → binding generator — `zap bindgen` (FFI-10)

**Status:** Proposed

FFI-10 of the C-FFI epic #539 (design `docs/design/c-ffi.md` §15 item 11,
"(stretch) header→binding generator — `bindgen`-style tooling"). It adds a `zap
bindgen <header>` subcommand that emits a raw, **unsafe** `-sys` binding module
from a C header, using only the FFI surface FFI-1..FFI-7 already shipped. The
surface stays **Experimental**. This was explicitly a thin-spec stretch, so v1
is a **feasibility MVP over a curated C subset**, not a real-world-robust
`bindgen`; breadth is deferred to tracked #539 follow-ups (FFI-10a..e).

## Decision

### 1. `zap bindgen` is a text-to-text generator over the shipped FFI surface

The generator reads a C header and prints a `.zap` module. Every construct it
emits already shipped: `extern "c":` + `def` (FFI-1), `@repr(c) struct` + the C
type vocabulary `cptr`/`cstr`/`cvoid`/`c_*` (FFI-2), module-level `const`
(D-0112), and a `link:` block (FFI-7). It therefore needs **no** new language
feature and **no** reflection: the design note's "leans on richer reflection +
field/param decorators (the D-0036 remainder)" is an *authoring accelerant* and
names a *comptime-macro* alternative route — neither is a dependency of a
standalone text emitter, and `@repr(c)`, the one piece it emits, shipped with
FFI-2. The output is canonicalized through the shipped `zap fmt`
(`zapc_fmt::format_source`), so it is formatter-stable by construction and
passes the `zap fmt --check` gate.

### 2. The parser engine is `clang` as a subprocess, not libclang (decision A)

The maintainer ruled decision (A): parse the header by driving the
already-required `clang` as a subprocess —
`clang -x c -Xclang -ast-dump=json -fsyntax-only` for declarations and
`clang -x c -dM -E` for integer object-like `#define`s — and read the JSON with
the **in-house `zapc_json` codec** (the toolchain ships no external
dependencies; this is what "the in-tree JSON codec" means, and it keeps the
**zero-new-dependency** promise — no `serde_json`, no `clang-sys`, no
`libclang`). `clang` is a *generate-time* requirement only: it is never needed
to build the `zap` compiler, nor to build a project that merely *uses* a
generated binding (that binding is committed source). libclang (robust but a new
native-link dependency) was considered and **not** taken.

### 3. Output scope — the curated v1 subset (decision B)

Emitted, by inverting the §4 type table:

- **functions** → `extern "c": def NAME(params) -> ret`;
- **complete structs** → `@repr(c) struct`;
- **enums** → a set of module-level `const c_int MEMBER = <value>` (FFI-2 has no
  enum type; tier-1 enums are bare scalar ints, #2190 — so an int-const set is
  the faithful mapping; implicit values are the running counter);
- **integer object-like `#define`s** → `const c_int NAME = <value>`;
- a **`link:` block** populated from `--link system:NAME` / `static:NAME` /
  `source:PATH`.

Type mapping (`c_int`/`c_long`/`c_size`/`c_char` are the only shipped platform
aliases): `const char*`→`cstr`, `char*`→`cptr[c_char]`, `void*`→`cptr[cvoid]`,
`T*`→`cptr[<map T>]`, a named record/opaque pointer→`cptr[Name]` (sema resolves
an undeclared pointee permissively — the forward-declared-handle case), a
by-value complete struct→its name (FFI-2 by-value ABI #2225), a by-value enum→
`c_int`, a function-pointer slot→`cptr[cvoid]` (pointer-width; `cfn` is FFI-10a).

**The LP64 model.** C platform-width types with no shipped `c_*` alias
(`unsigned`, `short`, `long long`, `signed char`, …) map to fixed-width Zap ints
under **LP64** (`unsigned int`→`uint32`, `unsigned long`→`uint64`, `short`→
`int16`, …). This is the same soundness envelope FFI-2 already commits to
(`c_long`→`int64`, `c_size`→`usize` "on the supported LP64 targets"); the FFI
goldens run only on LP64 triples (x86-64 Linux, arm64 macOS). The generated file
header states the model.

### 4. Soundness — never emit an unsound binding

An unsupported construct is **never guessed at**: it becomes a skip-with-`#
NOTE:` comment so nothing is dropped silently. A function is dropped if it is
variadic or any parameter/return is unmappable. A struct is dropped **whole** if
**any** value field is unmappable (a bitfield, an anonymous member, a by-value
array, an unmappable scalar) — a struct missing a field would have the wrong C
layout, i.e. latent memory corruption. Pointer fields whose pointee is
unmappable are kept as `cptr[cvoid]` (pointer-width, so the layout stays
correct). Deferred (tracked, not silent): function pointers → `cfn` (FFI-10a);
unions / anonymous nested aggregates / bitfields beyond I#173 (FFI-10b);
function-like + non-integer macros (FFI-10c); varargs (FFI-10d); real
system-header robustness — transitive includes, `#if` forests (FFI-10e, the
place libclang (A-i) would earn its keep if breadth is later prioritized).

### 5. Packaging + CLI (decision C)

`zap bindgen` is an in-tree driver subcommand (a new `crates/bindgen` /
`zapc_bindgen` crate + a thin `cmd_bindgen` wrapper), mirroring `zap fmt`/`zap
doc`. It emits the **raw unsafe `-sys` layer only** — no auto-generated safe
wrapper (ownership/lifetime decisions need human judgment, §5/§11); the output
carries a header comment pointing at the wrapper convention. Declarations are
emitted in a stable order (constants, then structs, then the extern block) for
diff-stable regeneration. Flags: `--link KIND:VALUE` (repeatable), `--only
GLOB,...` (a name allowlist; v1 uses shell-style globs — `*`/`?` — rather than
the regex the design sketched, to keep the no-external-dependency rule; recorded
here as the one spec deviation), `--module NAME`, `--clang PATH`, `--out FILE`,
and `-- <clang args>` (forwarded verbatim, e.g. `-I<dir>`/`-D<name>`).

### 6. Diagnostics

Three *tool* conditions (reported by the subcommand, not source-compile
diagnostics), registered in `zapc_diag`: **ZAP5170** (header not found/
unreadable), **ZAP5171** (`clang` could not be launched), **ZAP5172** (clang
failed to parse the header; its diagnostics are surfaced). An unsupported
*construct* is never one of these — it is a skip-with-`# NOTE:` comment.

## Validation (decision F)

Host-hermetic (no LLVM, no clang on the test machine): the parse→emit transform
is tested from a **committed clang-18 AST JSON fixture** (`crates/bindgen/tests/
fixtures/demo.ast.json`) against a **byte-for-byte golden** (`demo_sys.zap.
expected`), plus fmt-idempotence, `--only` filtering, and — in the driver —
that the generated module **type-checks clean** against the front end and that
`zap bindgen`'s errors carry their codes. A gated (`#[ignore]`) live-clang test
regenerates the fixture and detects schema drift. One LLVM-18 CI golden
(`crates/driver/tests/bindgen_e2e_550.rs`, `#[cfg(feature = "codegen")]`) does
the compile-and-call half live: it runs `zap bindgen` on a fixture header, then
compiles and **calls** the generated binding (a bound function, a by-value
`@repr(c)` struct, a bound `const`) through the FFI boundary, under whichever
collector the CI job builds. No zap-ci box.

## Consequences

- A `-sys` author gets a compilable starting point from a header in one command,
  instead of hand-transcribing signatures (a correctness win: the mapping is
  mechanical and the output type-checks).
- `zap bindgen` depends on `clang` at generate time; this is documented and is a
  requirement the C-FFI toolchain already imposes.
- v1 binds a curated subset; real-world system headers are explicitly out of
  scope (FFI-10e). An unsupported construct degrades to a visible `# NOTE:`, not
  a wrong binding.
- The C FFI surface stays **Experimental**.
