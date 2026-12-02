---
title: C FFI build & linking — `link:` activation + `-sys` convention (FFI-7)
status: Proposed
issue: 547
pr:
date: 2026-12-02
domain: tooling
supersedes:
superseded-by:
---

# C FFI build & linking — `link:` activation + `-sys` convention (FFI-7)

**Status:** Proposed

FFI-7 of the C-FFI epic #539 (design `docs/design/c-ffi.md` §10 "Build &
linking", §3 "Surface syntax", §11 "Safety", §13 "Security"). It activates the
`link:` block that FFI-1 (#541) shipped as inert syntax, so a program — or an
imported `<lib>-sys` package — can link a system library, link a vendored
archive, and compile+link vendored C into the final binary. It also fixes the
`-sys` + safe two-layer package convention. The surface stays **Experimental**.

## Decision

### 1. `link:` directives become real link inputs at build time

The three FFI-1 directives gain meaning:

- `system "<name>"` → `-l<name>` on the link line.
- `static "<name>"` → statically link a **vendored** archive, resolved under the
  declaring package's own source directory as `lib<name>.a` (or, when the value
  ends in `.a`, as that literal relative path); passed to the driver as a direct
  archive-path argument (portable across GNU ld and the macOS linker).
- `source "<path>"` → compile the vendored C file with the **same toolchain that
  compiles the `zaprt` runtime** and link the resulting object.

Link directives are a **build concern, not a runtime/codegen one**: they emit no
IR. Lowering (`crates/ir/src/lower.rs`) still drops the `link:` block through its
existing catch-all; nothing is threaded through ZIR.

The activation lives in two places that already own the relevant context:

- **Resolution — `crates/driver/src/modlink` (`rewrite::link_block`).** modlink is
  the one place that knows the declaring module's file path, so it resolves a
  `source`/`static` relative path to an absolute path anchored at that file's
  directory, validates it, and rewrites the directive's value in place. `system`
  names pass through after validation. Because modlink merges the whole import
  graph into one `Module`, every imported `<lib>-sys` package's `link:` block is
  carried into the single module the back end sees.
- **Emission — `crates/codegen` (`program_link_directives` + `build_executable`).**
  `build_executable` already holds the merged `AstModule` and already scans it to
  gate the stdlib's own C backends (CPython, PCRE2, zlib, OpenSSL, BLAS, FFT).
  `program_link_directives` scans the same module for `Item::Link` and buckets the
  (now absolute, validated) directives; `build_executable` then compiles each
  `source` to a cached native object and pushes the objects, the archive paths,
  and the `-l<name>` flags onto the existing link `Command` — the same mechanism
  the FFT/SIMD-sort objects and the backend `-l` gates use. No second C toolchain
  (the compiler is `ZAP_CC` / `ZAP_LTO_CC`, as for `zaprt`); a `source` object is
  a standalone native object, never merged into the program's LTO bitcode.

### 2. Security: path containment + name validation (not arbitrary code)

A dependency's `link:` block can reach the builder's C compiler and linker, so
two guardrails (design §13) are enforced at resolution:

- A `source`/`static` path must be **relative and stay within the declaring
  package's own source directory** — no absolute path, no `..` escape (ZAP5166).
  Vendored C/archives therefore live under the package's `src/` tree.
- A `system`/`static` **library name** must be a bare library token (no
  whitespace, path separator, or shell metacharacter), so a directive can never
  splice an extra linker argument (ZAP5165). (There is no shell on the path —
  each value is a single `Command` argv entry — so this is defence in depth.)

**No build-time code execution ships in v1.** An executable `build.zap` package
build script (the Cargo `build.rs` / cgo analogue the design names) is the
larger, more powerful surface, but it is **arbitrary code run on the builder's
machine for every dependency**. It is deferred to a tracked follow-up (**FFI-7a**)
that is explicitly gated on the §13 build-time **sandbox**, which does not exist
in the tree today. v1's declarative `link:` block (compile vendored C, locate a
system lib) is sufficient for the `-sys` packages and carries only the
unavoidable "a dependency's own C compiles" surface.

### 3. `-sys` + safe two-layer convention (no package-manager change)

Each C-backed `#333` package is two layers (design §10/§11):

- `<lib>-sys` — the raw, **unsafe** layer: an `extern "c":` block, a `link:`
  block, and vendored C under its own `src/` tree.
- `<lib>` — the idiomatic **safe** wrapper that depends on `<lib>-sys`, upholds the
  §2.2 pin/root rules, and exposes only safe Zap types.

This rides entirely on the **existing** package manager (`crates/pkg`): a
`path`/`git`/`registry` dependency already materializes a package's *whole* tree
(the archive and `copy_tree` are file-type-agnostic), so vendored C arrives in
the module cache for free, and `import <lib>_sys` resolves through the normal
dependency flow. **`crates/pkg` is unchanged by FFI-7.**

### 4. Scope and deferrals

One PR: `system` + `static` + `source` activation, the `-sys` convention + docs
+ a worked example, host + golden tests. Deferred, each a tracked follow-up with
no dependency on this PR:

- **FFI-7a** — executable `build.zap` (gated on the §13 sandbox; see §2).
- **#287 musl / fully-static link mode** — a separate portability track. FFI-7's
  vendored-C compile and archive-link path are the substrate #287 reuses, but
  #287 is **not** a prerequisite and is not pulled in.
- **System forced-static** (`-Wl,-Bstatic`, GNU-ld-only) — v1 `static` links a
  vendored archive only.
- **Per-directive C compile flags / `pkg-config` discovery** — `ZAP_CC_EXTRA`
  remains the escape hatch.
- **REPL (`zap repl`) support** — the REPL's runtime dylib is built once per
  session with no module context, so honoring `link:` there is a session-
  lifecycle feature. `link:` is honored by the AOT path (`zap build` / `zap run`),
  not yet by `zap repl`.

## Rationale

FFI-7 extends an existing, fully-built C-link path rather than inventing one: the
toolchain already compiles and links C (the `zaprt` runtime), and
`build_executable` already assembles link inputs gated by what the program
reaches. Mapping the three directives onto that mechanism (a `-l`, a positional
archive path, a compiled object) is additive and reuses the FFT/SIMD-sort/backend
precedents. Keeping link directives out of ZIR matches their nature — they affect
the link line, not the generated code. Resolving paths in modlink (the only place
with per-module file context) keeps the back end provenance-free and lets the
containment guardrail run before any compiler is invoked. Declarative-first
defers the one genuinely hazardous capability (arbitrary build-time code) until
its sandbox exists, while still shipping the full useful convention.

## Diagnostics

- **ZAP5163** — `link source` file not found.
- **ZAP5164** — `link static` archive not found.
- **ZAP5165** — invalid `link` library name.
- **ZAP5166** — `link` path escapes its package.

## Testing

- **Host (no LLVM):** the lexical guardrails (`is_valid_lib_name`,
  `is_contained_relative`), the modlink resolution (`source`/`static` → absolute,
  `system` pass-through) and every rejection code, and the scanner's bucketing.
- **End-to-end (LLVM-18 CI, both collectors):** `tests/golden_projects/ffi_link_*`
  — a positive `source` fixture (vendored C compiled + the `-I<package-dir>`
  sibling-header include + the FFI-3 call + the result), and negative fixtures for
  each of ZAP5163/5164/5165/5166. (A committed `static` archive cannot be portable
  across the CI arch matrix, so the `static` link is covered by the modlink
  resolution test + the not-found golden; the archive-path push is the same
  mechanism as the `source` object.)

## Consequences

The C FFI surface stays **Experimental**; the exact `link:` block spelling is the
maintainer's to finalize at review. The `-sys` layer is unsafe by construction.
See `docs/design/c-ffi.md` §10/§13 and `docs/STABILITY.md` §1.5.
