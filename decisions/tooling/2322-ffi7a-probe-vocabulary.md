---
title: C FFI declarative probe vocabulary — pkg-config probes + target guards (FFI-7a-0)
status: Proposed
issue: 2322
pr:
date: 2026-12-04
domain: tooling
supersedes:
superseded-by:
---

# C FFI declarative probe vocabulary — pkg-config probes + target guards (FFI-7a-0)

**Status:** Proposed

The first step of the FFI-7a epic (#2264; design `docs/design/c-ffi.md` §10, RFC
Discussion #2321), extending the FFI-7 (#547) declarative `link:` block. It adds a
small, fixed vocabulary of **compiler-executed** build-time probes and a one-line
**target guard** on a directive — the common `build.rs`/`cc`-crate cases
(system-library discovery + per-target flags/sources) — with **no code execution
by the dependency**, so it needs no build-time sandbox. The executable `build.zap`
(the rest of the epic) remains gated on that sandbox. The surface stays
**Experimental**.

## Decision

### 1. Two compiler-run pkg-config probe directives

- `pkg_config "<mod>"` — at build time the compiler runs `pkg-config --cflags
  --libs <mod>`, feeds the validated `--cflags` (`-I`/`-D`) to every vendored-C
  (`source`) compile and the validated `--libs` (`-L`/`-l`) onto the link line.
- `cflags_from_pkg_config "<mod>"` — the validated `--cflags` only (for a package
  that links the library another way but needs its headers to compile a shim).

The **package never runs code**: the *compiler* runs a fixed probe (today only
`pkg-config`) and validates every emitted token to the bounded `-I`/`-D`/`-L`/`-l`
set (`classify_link_flag`). A token outside that set — `-Wl,…`, `-Xlinker`,
`-framework`, `-pthread`, a bare path, an `@response` file, the bare flag with no
payload — is a hard build error, never passed through, so a malicious or
unexpected `.pc` file can neither splice an arbitrary linker/compiler argument nor
run code. Only the joined forms (`-I/path`, not `-I /path`) are accepted; a split
or exotic flag is a safe failure (rejected), not a passthrough.

### 2. One-line target guard on any directive

A directive may be preceded by `when target.os == .<os>:` or
`when target.arch == .<arch>:`; it is active only when the host target satisfies
the guard. This reuses the D-0079 conditional-compilation predicate surface
(`CfgPredicate`, `Target::satisfies`), restricted to `target.os`/`target.arch` —
a `target.has(...)` feature guard is rejected on a link directive (`ZAP2024`). An
unknown os/arch value reuses the cfg-predicate diagnostic (`ZAP2016`). Guard
selection is evaluated against the host, consistent with codegen's host-triple-only
model.

## Where it lives (no new plumbing)

- **Parse** (`crates/syntax/src/parser.rs::parse_link_block`): the optional `when`
  guard (via the existing `parse_cfg_predicate`) + the two new directive keywords.
  AST: `LinkItem` gains `cond: Option<CfgPredicate>`; `LinkKind` gains `PkgConfig`
  / `CflagsFromPkgConfig`.
- **Module linker** (`crates/driver/src/modlink/rewrite.rs`): a probe module name
  is validated as a bare token (`ZAP5165`), exactly like a `system` name, with no
  subprocess — the probe does not run during analysis (`zap ir`, sema).
- **Codegen** (`crates/codegen/src/lib.rs`): `program_link_directives` now takes a
  `Target`, drops a directive whose guard the target does not satisfy, and buckets
  the probe names. `build_executable` runs `run_pkg_config_probe` (build-only),
  threads the validated `--cflags` into `compile_vendored_c` (cache-key-extended)
  and pushes the validated `--libs` onto the link command beside `system`/`static`.
- **fmt** (`crates/fmt/src/lib.rs::emit_link`): re-emits the guard + probe forms
  byte-for-byte, reusing `cfg_predicate_str`.

## Consequences

- `pkg-config` becomes a build-time tool dependency for a package that uses a
  probe (like `clang` for `zap bindgen`); a missing or failing `pkg-config`, or an
  unresolvable module, is a build error naming the module.
- The supply-chain blast radius is unchanged from FFI-7 ("the dependency's C
  compiles"): a probe adds no code execution by the dependency.
- The REPL/JIT still does not honor `link:` (unchanged FFI-7 follow-up).

## Alternatives considered

- **Thread the probe through the AST→ZIR→codegen like a signature** — rejected;
  link is a build concern that emits no IR, and `build_executable` already holds
  the merged `AstModule`.
- **String target values (`== "linux"`)** — rejected for the established dot-name
  cfg surface (`== .linux`), so the language has one `when target.*` spelling.
- **Run the probe in the module linker with a coded diagnostic** — rejected: it
  would spawn `pkg-config` during non-build analysis (`zap ir`, sema). The probe
  runs only on the build path; name validation (the cheap, pure part) stays in the
  module linker.

## Testing

- Host (no LLVM): `classify_link_flag` accepts only the four bounded forms and
  rejects passthrough/framework/path/response/bare-flag tokens; `when`-guard
  selection by target (both directions); probe-name validation (`ZAP5165`); parser
  + fmt round-trip of the new forms.
- End-to-end (LLVM-18 CI, both collectors): `tests/golden_projects/ffi_link_pkgconfig`
  probes `zlib` and calls `zlibVersion()` through a vendored shim (proves the probe
  wired both compile and link); `ffi_link_pkgconfig_missing` fails the build on an
  unresolvable module.
