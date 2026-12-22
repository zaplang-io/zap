# Reviewing a Zap PR — the pre-merge-queue gate

This is the runbook a reviewer works through before a pull request is scheduled
for the merge queue. It is written to be usable **by a human or by an agent**:
every gate says *what* to check and *how*, and each item is tagged with who
enforces it. Authors: this is the same gate [`CONTRIBUTING.md`](CONTRIBUTING.md)
points you at — run your own change through it before asking for review.

The job is not to re-run CI by eye. It is to catch the things CI on the PR
**cannot** catch yet, and to confirm the things it does.

> **Read this first — the merge-queue landmine.** The **fast PR gate**
> (`pull_request`) runs only the LLVM-free `host` job and the Node extension. The
> **full matrix** — LLVM 18 + codegen under both collectors, aarch64 Linux, the
> Windows UCRT64 jobs, and the ASan FFI-goldens lane — runs **only on the
> `merge_group` candidate and on `push` to `main`**, *not* on the PR. So an entire
> class of defects (all of **Gate 2**) is **green on the PR and only goes red in
> the queue.** The matrix must be green on the rebased head before the PR is
> scheduled, and a reviewer must read the Gate 2 patterns by hand because the PR
> checks will not flag them.

## How to use this

Go in order. A gate that fails stops the review — send the PR back rather than
continuing. Each item is tagged:

| Tag | Meaning |
|---|---|
| 🟢 **CI** | Mechanically enforced by a check on the **PR**; a red check blocks. You confirm it ran, you don't re-run it. |
| 🟡 **CI — queue only** | Mechanically enforced, but **only on the full matrix** (`merge_group` / push to `main`), so it is **not** verified by the PR checks. Must be green before scheduling. |
| 👁 **Judgment** | Not mechanically checked — the reviewer must verify it by reading the diff. |

The CI topology these tags refer to is in
[`CONTRIBUTING.md` → The CI gates](CONTRIBUTING.md#the-ci-gates):

- **Fast PR gate** (`pull_request`): `host` (no LLVM — build, test, `cargo fmt`,
  LLVM-free clippy, `zap fmt`) + the Node extension, plus the host-only
  `process-checks` (ADR frontmatter + `changelog.d/` names) and the non-blocking
  `pr-size` advisory.
- **Full matrix** (`merge_group` + push to `main`): `full` (both collectors),
  `arm64`, `ffi-asan`, and the four required `windows-*` jobs. Aggregated, with
  the fast jobs, by the single **`CI gate`** status check. In the queue `host` and
  the pre-flight are not re-run; `lint` (fmt, `zap fmt`, no-LLVM clippy) replaces
  them, and each `full`/`arm64` collector runs as `unit` + two `corpus-k` shards
  (#2564).

A pure-docs PR (every path a `*.md` / `docs/*` / `design/*`, except the
load-bearing `docs/GRAMMAR.ebnf`) skips the Rust matrix entirely — Gates 2 and 3
are then vacuously satisfied, but Gates 0, 4, and 5 still apply.

---

## Gate 0 — Scope & intent  👁

Triage before you read code.

- **Linked, testable issue.** The PR body has `Closes #N` for **each** issue it
  resolves and for the **epic** if one tracks it. The issue is concrete enough to
  test (a bug has a minimal `.zap` repro; a feature has concrete syntax). 👁
- **One issue → one PR.** Only the **maintainer** bundles several small issues.
  A contributor PR that closes several unrelated issues is sent back to split. 👁
- **GOLDEN RULE — core defects are filed, never worked around.** 👁 If the work
  exposed a defect or gap in the **core language or stdlib**, it must be **filed
  in `zaplang-io/zap`** and left at that. Reject the PR if it instead:
  - builds the library *around* the defect, adds a shim that hides it, or
    degrades the feature to dodge it; or
  - contains an **unassigned** core fix. Opening or continuing a core fix is the
    maintainer's decision; a contributor PR does not smuggle one in. Dependent
    work stays blocked/draft with the dependency reported.
- **No scope creep.** 👁 Sibling problems spotted in passing are **filed, not
  fixed inline** — unless the fix is the *same* one-line change already being
  made. A fix narrowly aimed at one or two spots should come with a note that the
  author scanned for the same pattern elsewhere.
- **Language-first.** 👁 A language/stdlib concern is never deprioritised to make
  a downstream library work.
- **Non-core parity.** 👁 A non-core package's surface mirrors the equivalent
  popular Python library (names, argument order, behaviour); any deliberate
  divergence is recorded as a per-file ADR, not improvised. Non-core module bugs
  live in that module's **own** repo; language gaps in `zaplang-io/zap`.

---

## Gate 1 — Automated, green before human review

Don't start reading until the machine-checkable floor is green. Everything here
is enforced on the PR **when the diff touches Rust** (a docs-only PR skips these).

- **`cargo build` + `cargo test`** (front-end crates on the `host` job). 🟢
- **`cargo fmt --all -- --check`** — the single most common red check. 🟢
- **LLVM-free `cargo clippy --all-targets -- -D warnings`**, no new warnings. 🟢
  The **both-collector** clippy runs (`--features zapc/gc-immix` and `gc-boehm`)
  link LLVM and run in `full`, so they are 🟡 **queue only**.
- **`zap fmt --check`** on every new/edited `.zap` fixture (`tests/golden`,
  `tests/diff`, `tests/conformance`; D-0037). 🟢
- **stdlib kwargs seam.** 👁 A new/changed stdlib function with keyword arguments
  updates `crates/syntax/src/seam_sigs.rs` **and** adds matching cases to
  `crates/sema/tests/seam_kwargs.rs`. If the author chose to keep the arguments
  **positional**, that decision is stated explicitly in the PR. The seam tests
  themselves run on `host` (🟢), but *whether the signature should exist at all*
  is judgment.
- **No committed `decisions/INDEX.md`.** 🟢 The index is a derived, gitignored
  view; `process-checks` validates the ADR *sources* instead. A committed
  `INDEX.md` is dropped.

---

## Gate 2 — Build landmines  🟡 queue only + 👁

**This is the gate that justifies the whole runbook.** Every item here passes the
fast PR gate and fails **only** on the full matrix (`full` / `arm64` /
`windows-*` / `ffi-asan`). The matrix must be green on the rebased head before
scheduling — **and** a reviewer should read for these patterns, because by the
time the queue goes red the author has moved on.

- **New pointer-defining ZIR `Inst`** → added to `inst_dest()`. Miss it and the
  result value is not GC-rooted → a moving-collector crash seen only on the LLVM
  jobs.
- **Lowering-emitted runtime fn** → declared in codegen `declare_rt`. Otherwise
  "call to unknown function" on `full`/`arm64`.
- **A runtime call that can raise** → emitted with `throwing_call` (an `invoke`),
  not a plain call, so the landing pad is planted.
- **Hand-lowered `bool`** passed to an `i64`-declared runtime fn → widened with
  `coerce(v, I1, I64)`. The seam path widens automatically; hand-written lowering
  does not, and an `i1` where `i64` is declared is an invalid LLVM module caught
  only in the queue.
- **New `pub` type in `zapc_ir_core`** that codegen names → re-exported in the
  `pub use` list in `ir/lib.rs`.
- **New `ast::Expr` variant** → an arm added in every feature-gated exhaustive
  match (REPL, modlink, codegen). Grep the sibling variant across those crates.
- **New `#include "*.inc.c"`** → added to **both** runtime tree writers
  (`lib.rs` **and** `jit.rs`), plus `include_str!` and `build.rs`. Missing the
  `jit.rs` site fails only the full/arm64 build.
- **`.inc.c` fragment hygiene.** Each fragment self-balances its `#if/#endif`;
  never a literal `*/` inside comment prose; explicit C headers where needed
  (`<limits.h>`, `<errno.h>`, and `_POSIX_C_SOURCE`/`_DEFAULT_SOURCE` before
  `<time.h>` under `-std=c11` on glibc). Broken C here passes host/fast CI and
  fails only the merge-queue full build.
- **`zap ir` proves lowering only.** A test that only runs `zap ir` has **not**
  proven codegen or runtime behaviour. Construct-widening and the like need a
  **readback golden** that actually runs.
- **GC-stubbing C harness** (standalone `cc` with ASan that stubs GC alloc and
  never frees) sets `__asan_default_options` → `detect_leaks=0`. Passes macOS,
  fails Linux CI (LeakSanitizer) without it.
- **GC / stress goldens assert no exact heap-byte counts** — assert reclamation
  ("stays bounded"), never an exact byte total; exact counts are
  non-deterministic across triggers and collectors.
- **No test asserts dict/set iteration or `repr` order** — iteration order is
  unspecified and seed-dependent (there is no insertion order). Sort, or use an
  ordered type, before asserting.

---

## Gate 3 — Correctness & tests  👁 (+ 🟡 the goldens run only on the matrix)

The golden/conformance/differential suites **execute** under `full`/`arm64`
(🟡 queue only); their *presence and quality* is the reviewer's call (👁).

- **Bug fix adds a reproducing test first.** 👁 The diff shows a test that would
  have failed before the fix.
- **Tests are exhaustive, not minimal — intent documentation.** 👁 They are the
  walled garden that stops a later PR breaking an assumption. Expect:
  empty / boundary / negative / overflow / **malformed-hostile** input; each type
  variant the code path can see (`bytes`, `bool`, `char`, `struct`, `tuple`,
  `Optional`); and the option axes (`reverse=`, `default=`, multibyte strings).
- **Parity work carries CPython-differential assertions.** 👁 Behaviour claimed
  to match Python has cases under `tests/diff/` naming the Python version;
  deliberate divergences are pinned in `tests/conformance/` (with their
  `CLAIMS.md` rows flipped to `covered`) and walk
  [`docs/DIVERGENCE_CHECKLIST.md`](docs/DIVERGENCE_CHECKLIST.md).
- **MEMORY SAFETY is blocking for anything parsing untrusted bytes** (codecs,
  parsers, FFI). 👁 + 🟡 (the `ffi-asan` lane). Check buffer sizing, off-by-one,
  out-of-bounds on **truncated** input, C-int / 4 GiB length truncation, and
  integer overflow. **An OOB read/write on hostile input blocks the PR**, full
  stop — ASan on the matrix must be clean.
- **Errors raise the correct *catchable* subclass.** 👁 A recoverable fault
  raises the specific subclass (`ValueError`, `KeyError`, …), **not** bare
  `Exception`, and a fault is catchable, **not** a `SIGSEGV`/`SIGABRT`.
- **Every compiles-but-breaks footgun gets a decision.** 👁 For a pattern that
  compiles but misbehaves, the PR explicitly chose compile-error **vs** warning
  **vs** documented-and-allowed — it did not leave it silent.

---

## Gate 4 — Docs & house rules

- **`DECISIONS.md` and `CHANGELOG.md` are FROZEN.** 👁 A new decision is a
  **per-file ADR** at `decisions/<domain>/<number>-<slug>.md` (domain =
  `lang`/`stdlib`/`runtime`/`tooling`, number = governing issue else PR). A
  public-surface change adds a `changelog.d/<number>.<kind>.md` fragment. Neither
  `DECISIONS.md` nor `CHANGELOG.md` is edited directly. `process-checks` validates
  **ADR frontmatter** and **fragment filenames** 🟢 — but *whether the decision
  and fragment should exist* is judgment 👁.
- **Normative docs kept current where touched.** 👁 `SPEC.md`,
  `docs/GRAMMAR.ebnf`, `README.md`, `ROADMAP.md`, `docs/REPO_ARCHITECTURE.md`,
  `docs/STABILITY.md`. A grammar change without an EBNF change is sent back; the
  `grammar_coverage` gate (a driver test, 🟡 queue) also fails if a production
  has neither an example nor a tracked gap.
- **RFCs / proposals / snapshot analyses → GitHub Discussions**, not the repo
  (record the *outcome* as an ADR and link back). 👁
- **NO agent attribution** on commits, PR descriptions, or issue descriptions.
  👁 Agent credit appears **only** in PR/issue **comments** ("Claude/Codex input
  on …", "Reviewed by …").
- **Issue/PR locality.** 👁 Non-core module issues are filed in their own repo;
  language/stdlib gaps in `zaplang-io/zap`.

---

## Gate 5 — Merge-queue readiness

The final check before the maintainer schedules it.

- **Rebased on newest `origin/main`.** 👁 The branch is current, so the queue
  candidate is tested on current `main` (the queue re-tests it rebased on `main`
  plus the PRs ahead of it).
- **Registry collisions resolved additively.** 👁 Shared registries
  (`CONST_MODULES`, `SEAM_METHOD_DEFAULTS`, and any remaining hand-allocated
  number) are merged additively, not by renumbering someone else's entry. (The
  per-file ADR + `changelog.d` move exists precisely to kill the old `D-####` /
  `[Unreleased]` collisions — new work should not reintroduce them.)
- **The WHOLE matrix is green on the rebased head.** 🟡 host (no-LLVM Linux) +
  `full` under **both** collectors + **both** `arm64` legs + the Windows UCRT64
  jobs + the ASan/UBSan FFI goldens. This is the only place Gate 2 is caught, so
  it is non-negotiable before scheduling.
- **Dependent same-repo PRs are sequenced one at a time.** 👁 A rebase of one
  re-runs the full matrix on the others; batching them wastes action minutes.
- **Human sign-off**, and **the maintainer merges.** 👁 Never the contributor,
  never an agent, never auto-merge.

---

## Quick reference

| Gate | What | Enforcement |
|---|---|---|
| 0 | Scope, linked issue, golden rule, no scope creep, parity | 👁 |
| 1 | build/test, `cargo fmt`, clippy, `zap fmt`, seam, no `INDEX.md` | 🟢 (both-collector clippy 🟡) |
| 2 | GC-rooting, `declare_rt`, `throwing_call`, i1→i64, re-exports, match arms, `.inc.c` dual write + hygiene, readback goldens, ASan GC stub, no exact GC bytes, no dict/set order | **🟡 queue only + 👁** |
| 3 | repro-first, exhaustive tests, CPython diff, **memory safety (blocking)**, catchable subclasses, footgun decision | 👁 (+ 🟡 goldens) |
| 4 | per-file ADR + `changelog.d` (not `DECISIONS.md`/`CHANGELOG.md`), normative docs, Discussions, no agent attribution | 🟢 frontmatter/names + 👁 |
| 5 | rebased, additive registries, **whole matrix green**, sequenced, maintainer merges | 🟡 matrix + 👁 |
