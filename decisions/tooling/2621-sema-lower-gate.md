---
title: A program sema accepts must lower; a corpus gate with a shrink-only allowlist and debug backstop assertions enforce it
status: Accepted
issue: 2621
pr:
date: 2026-12-24
domain: tooling
supersedes:
superseded-by:
---

# A program sema accepts must lower; a corpus gate with a shrink-only allowlist and debug backstop assertions enforce it

**Status:** Accepted

## Decision

**Invariant.** If sema reports no error for a program, AST→ZIR lowering must
succeed on it. A lowering error for a sema-accepted program is a compiler bug in
one of two kinds (epic #2620): valid Zap that lowering does not implement (fix it
in lowering), or invalid Zap that sema let through (reject it in sema with a
located diagnostic; the lowering check stays as an internal backstop).

Two mechanisms enforce it:

1. **Corpus gate.** `crates/driver/tests/sema_lower_gate.rs` runs the front end
   and then lowering in process (`zapc::sema_lower_check`, the `zap ir`
   pipeline without printing; no LLVM, no subprocess) over every
   `tests/golden/*.zap`, `tests/conformance/*.zap`, `tests/diff/*.zap`, every
   `tests/golden_projects/*/main.zap` (with its `ZAP_ZENV` sidecar), and every
   `tests/sema_lower/*.zap`. It runs on the `host (no LLVM)` leg as part of
   plain `cargo test`.

   A sema-accepted file that fails lowering (an error, or a panic) fails the gate
   unless `tests/sema_lower_allowlist.txt` lists it as
   `<file> | <message substring> | #<issue>`. The gate also fails when an entry
   no longer reproduces (the fix PR must delete it), when an allowlisted file has
   a lowering error no entry covers, when a `tests/sema_lower` probe stops being
   sema-valid, and when the entry count differs from `ALLOWLIST_CEILING` in the
   gate. **The allowlist only shrinks**: a fix PR deletes its lines and lowers
   the ceiling; raising it is a maintainer decision for a newly filed gap.

2. **Backstop assertions.** The three generic lowering backstops that only fire
   for a sema-admitted gap panic with `sema admitted this` in debug builds:

   - the Phase-1 catch-all at the end of `FnLower::expr` (`crates/ir/src/lower.rs`),
   - the representation backstop recorded by `coerce` (#2467) and reported per
     statement (`crates/ir/src/lower/stmts.rs`),
   - the `does not define '__x__'` operator-dunder fallback
     (`crates/ir/src/lower/pyinterop.rs`).

   Release builds return the ordinary lowering error, unchanged. The REPL
   `Session` (REPL, doctests, playground) turns the assertions off, so an entry
   that reaches a gap reports and the session continues. `ZAP_BACKSTOP_ASSERT=0`
   turns them off for a debug build of the CLI, and
   `zapc_ir::without_backstop_assertions` does so in a test that pins a
   still-tracked gap; such a test names the sub-issue that removes it.

`tests/sema_lower/<issue>_<name>.zap` probes reproduce a tracked gap (each is
allowlisted against `<issue>`); `tests/sema_lower/ok_<name>.zap` probes are
positive guards next to a gap that must keep lowering.

## Rationale

The "passes sema, fails in lowering" class kept being found by hand (#2569,
#2589, #2598–#2618). Lowering has about 1000 unlocated `err(...)` sites against
27 located ones, so each such bug reaches the user as an unlocated `ZAP6001`.

- *Only fix the bugs.* Rejected: nothing stops the next one, and existing tests
  even pinned some type-2 cases as expected lowering errors.
- *A subprocess `zap ir` per file.* Rejected: about 700 extra process starts and
  prelude loads per run; in process is the same pipeline and cheaper.
- *Panic at every unlocated `err(...)`.* Rejected for now: hundreds of specific
  sites, many reachable from tests that lower without sema. The three generic
  backstops cover the most-used paths; the per-site work is the unlocated-error
  ratchet (#2621 item 4).
- *Allowlist without a ceiling.* Rejected: adding a line is the easy way to land
  a regression. The ceiling makes growth an explicit, reviewed change.
- *Run the gate in every `full`/`arm64` leg too.* Lowering is the same with and
  without codegen, so the host leg (every PR) is enough; it keeps action minutes
  down.

## Consequences

- Every sub-issue of epic #2620 is an allowlisted regression test today; its fix
  PR deletes the allowlist lines and lowers `ALLOWLIST_CEILING`.
- A PR that introduces a new sema ↔ lowering gap in the corpus fails `host`.
- A debug-build compiler panics with a backtrace at the three backstops, which
  makes such gaps easy to report; users of release builds see no change.
- The gate costs a few minutes of CPU on the host leg (debug build).
- Follow-ups under #2621: a template-grid generator feeding the gate (item 3) and
  a ratchet on unlocated lowering errors (item 4). A shared capability table
  consulted by sema and lowering is the long-term fix; it needs its own design
  discussion.

Related: [tooling/2602-build-path-lowering-diagnostics](2602-build-path-lowering-diagnostics.md).
