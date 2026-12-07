---
title: Executable build.zap — compute-only package build scripts (FFI-7a-2)
status: Proposed
issue: 2324
pr:
date: 2026-12-04
domain: tooling
supersedes:
superseded-by:
---

# Executable build.zap — compute-only package build scripts (FFI-7a-2)

**Status:** Proposed

The third step of the FFI-7a epic (#2264; design `docs/design/c-ffi.md` §10, RFC
Discussion #2321), building on the build-time sandbox (#2323) and the declarative
probe vocabulary (#2322). It lets a package run an **executable build script** —
the Cargo `build.rs` / `cc`-crate / cgo analogue — to *compute* its native link
inputs, while keeping the dependency-executes-arbitrary-code risk contained: the
script is **compute-only** and runs **confined**.

## Decision

### 1. Contract — `import buildkit` + `def build(buildkit.BuildCtx ctx)`

A package declares `build = "<script>.zap"` in its manifest. The script defines
one entry:

```
import buildkit
def build(buildkit.BuildCtx ctx):
    ctx.link_system("z")
    r = ctx.probe_pkg_config("zlib")
```

`buildkit` is a **bundled pure-Zap stdlib module** (D-0081 tier-1b, as `serde`),
resolved by `import buildkit` with no `zap add`. It is named `buildkit`, not
`build`, so the entry keeps the natural name `build` — a module and a value
cannot share a name (ZAP3015). The parameter is type-first (`buildkit.BuildCtx
ctx`), as all Zap parameters are.

`BuildCtx`'s mutating methods are pure **declarations** — `link_system`,
`link_archive`, `compile_source`, `add_cflag`, `generated_source(rel, content)` —
plus `probe_pkg_config(name) -> ProbeResult{found, cflags, libs}`. The script
never spawns the toolchain and never performs ambient I/O; it only declares link
inputs and may probe pkg-config.

### 2. Mechanism — a confined worker + a tagged-line protocol, no runtime IPC

Running the script in-process under the JIT (not an AOT `cc` build) is what lets
the one confined step execute Zap with **no toolchain inside the sandbox** (the
#2323 sandbox denies `execve` outright). The hidden `zap build-worker` verb:

1. wraps the script in a harness (`def build(ctx)` called with a `BuildCtx` built
   from the target + paths), module-links + type-checks it into one merged module
   (`import buildkit` resolving to the bundled source), and **JIT-compiles** the
   entry — all UNCONFINED, since this is the trusted compiler's own work and JIT
   compilation touches the host (CPU features, executable pages, and `cc` for the
   runtime at engine init);
2. then applies the #2323 sandbox (read: package tree + probe dir + declared
   dependency sources; write: one output dir) and **calls** the compiled entry.

Each `BuildCtx` method prints one `@@ZAPBUILD@@ <TAG> <payload>` line on fd 1 that
the orchestrator parses back out-of-sandbox — no runtime intrinsics, no live IPC.
A script error (a bug, or a sandbox-denied op) is caught **in Zap** by the harness
(`try/except`) and reported as `@@ZAPBUILD@@ ERROR <msg>`, so it never unwinds out
of the JIT and becomes a clean build failure.

`probe_pkg_config` is served by a **filesystem channel + fixpoint**: the
orchestrator runs `pkg-config` itself (out-of-sandbox, reusing the #2322 validated
probe), drops `<probe_dir>/<name>.{cflags,libs}`, and re-runs the worker until the
probe set stops growing (cap 8). A script that only *declares* probes settles in
one pass; a script that *branches* on a probe result converges as results appear.

### 3. Composition — merge into the existing link path

The orchestrator validates the parsed directives into a `LinkInputs` (cflags
bounded to `-I`/`-D`; vendored `source`/`static` paths resolved inside the package
tree; generated C inside the output dir; pkg-config names bounded to bare module
names) and the backend **merges** it with the static `link:` block's directives
(#2322) right before the shared probe/compile/link steps. A build-script input is
thus indistinguishable from — and as validated as — a static `link:` directive.

### 4. First-party only; dependencies fail-closed (gated on #2325)

Only the **root package's** build script runs. A materialized dependency that
declares `build` **fails the build**, citing the #2325 trust model — running a
dependency's script unvetted is exactly the risk the epic defers. This is
fail-closed: refuse rather than silently skip (which would mis-link) or run
(which would be unvetted). Lifting this is the #2325 trust-model step.

### 5. Platform

Linux-only, inheriting the #2323 sandbox: on a host that cannot confine the
worker, the build script does not run (the worker refuses). A macOS backend is
deferred with the sandbox's.

## Consequences

- A package can discover system libraries and generate/compile C at build time in
  Zap, closing the `build.rs`/cgo gap, without letting a dependency run arbitrary
  code: first-party only, compute-only, confined.
- `crate::sandbox` (#2323) gains its first real caller; `LinkInputs` and
  `run_pkg_config_probe` (#2322) become public so the orchestrator reuses the one
  validated link/probe path.
- A separate core gap surfaced and is filed as #2333: the in-process JIT aborts on
  a Zap exception that crosses back to C for a *module-linked* program (AOT and the
  single-module REPL JIT are unaffected). The harness catches in-language, so
  #2324 is unaffected, but the JIT gap should be fixed on its own.
- The C FFI surface stays **Experimental**. The #2325 trust model remains the gate
  for dependency build scripts.
