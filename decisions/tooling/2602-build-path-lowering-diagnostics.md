---
title: The build path renders lowering diagnostics like `zap ir`; `codegen error:` is for backend failures only
status: Accepted
issue: 2602
pr:
date: 2026-12-24
domain: tooling
supersedes:
superseded-by:
---

# The build path renders lowering diagnostics like `zap ir`; `codegen error:` is for backend failures only

**Status:** Accepted

## Decision

`zap build`, `zap run` and `zap test` print a lowering (IR) diagnostic exactly as
`zap ir` and sema print diagnostics: `file:line:col: error[ZAPnnnn]: message`,
then the source line and a caret when the error has a span, and
`file: error[ZAPnnnn]: message` when it has none. Each diagnostic prints on its
own. A comptime `@derive` failure prints in its `ZAP7003` consumer form with
its backtrace, as under `zap ir`.

The `codegen error:` label is now used only for real backend failures: LLVM
translation or verification, writing the object or bitcode, compiling the C
runtime, a `link:` pkg-config probe, and the link step.

Mechanically, `zapc_codegen::build_executable` returns `zapc_ir::BuildError`:

- `Lower(Vec<LowerError>)` holds the structured lowering diagnostics. The driver
  renders them through `format_lower_errors`, the function `zap ir` also uses.
- `Backend(String)` holds everything else. The driver prints it as
  `file: codegen error: <text>`, or as `codegen error: <text>` in a `zap test`
  file result.

The JIT paths follow the same rule (#2608, #2610). `ReplJit::run_entry`,
`compile_entry` and `compile_entry_with_types` return `BuildError` too.

- **Executable `build.zap` worker.** The worker compiles a temporary harness
  that starts with the user's script byte-for-byte, and deletes it before
  reporting. Every diagnostic that points into the harness, from the front end
  or from lowering, is relabelled to the user's `build.zap` and rendered
  against it: `build.zap:L:C: error[ZAPnnnn]: ...` with the source line and
  caret. A span that reaches into the generated entry renders without a
  location. A backend failure keeps the worker's
  `compiling the build script failed:` line.
- **REPL.** An entry has no source file of its own; it runs as a generated
  module. So lowering diagnostics print in the REPL's existing location-free
  form, `error[ZAPnnnn]: message`, one per error, as its type errors already
  do. A derive failure keeps its `ZAP7003` "cannot derive" header. A backend
  failure prints as `codegen error: <text>`.

## Rationale

Before this change, the codegen crate flattened lowering errors into one string
(`located_lower_message`, joined with `"; "`), and the driver added
`codegen error:` in front. The result:

- The `ZAPnnnn` code was lost. `docs/STABILITY.md` §3.4 says the code is what
  tools and agents key off, and that every diagnostic carries one.
- The diagnostic was labelled a compiler failure when it was an error in the
  user's program.
- There was no source line or caret, and several errors ran together on one line.
- Golden `.stderr` sidecars, which run through `zap build`, could not pin a
  lowering code. That failed PR #2583 in the merge queue.

Options considered and rejected:

- **Render inside codegen.** Codegen has no `@derive` renderer, which lives in
  the driver with `zapc_comptime`, and no shared `SourceMap`. It would make a
  second renderer that could drift from `zap ir`'s.
- **Lower once in the driver before codegen.** Every build would lower twice, or
  the backend API would need to change to accept pre-lowered ZIR. That is a
  larger change for the same result.
- **Keep the `String` channel and tag lowering errors with a sentinel prefix.**
  Fragile, and it still loses the structured span and derive payload.

`BuildError` is defined in the host-buildable `zapc_ir`, not in the LLVM-only
`zapc_codegen`, so its conversions are tested on every host. With
`From<String>`, the many `?`-propagated backend `String` errors become `Backend`
with no further code change. With `From<BuildError> for String`, the REPL JIT's
`String` channel keeps its old text: the messages joined with `"; "`, with no
location, since the REPL has no source file to render against.

## Consequences

- Golden and conformance `.stderr` sidecars can pin a lowering diagnostic's code
  and location, for example `:4:5: error[ZAP6001]: ...`. A sidecar that matched
  the old `<file>:L:C: <message>` text with no code must include the
  `error[ZAPnnnn]: ` part. The two #2584 goldens were updated for this.
- `codegen error:` in output now always means a backend or toolchain problem, and
  never an error in the program.
- No caller flattens lowering diagnostics any more. `From<BuildError> for
  String` is left only for `ReplJit::run_main`, the JIT smoke-test entry.

Related: [tooling/1268-merge-queue-failure-reporting](1268-merge-queue-failure-reporting.md).
