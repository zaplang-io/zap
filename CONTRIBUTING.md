# Contributing to Zap

Thanks for helping build Zap — a statically typed, AOT-compiled (via LLVM)
language with Python-like readability. Zap's bet is that a language can be
optimized for three readers at once: **written by coding agents, read by
humans, executed by machines.** Contributions (human or agent-authored) are
judged against that thesis: is it unambiguous to generate, pleasant to read, and
fast to run?

By participating you agree to the [Code of Conduct](CODE_OF_CONDUCT.md). To
report a security problem, **do not open a public issue** — see
[SECURITY.md](SECURITY.md).

Before a PR is scheduled for the merge queue it must clear the review gate in
[`REVIEWER.md`](REVIEWER.md) — a pre-merge-queue runbook usable by a human **or**
an agent reviewer. This guide is the author-facing half of that same gate: run
your own change through `REVIEWER.md` before you ask for review.

## Licensing of contributions

Zap is dual-licensed under [Apache-2.0](LICENSE-APACHE) **or** [MIT](LICENSE-MIT),
at the user's option. Unless you explicitly state otherwise, any contribution
you intentionally submit for inclusion in Zap, as defined in the Apache-2.0
license, is dual-licensed as above, without any additional terms or conditions.
There is no CLA and no separate sign-off step.

## Where things live

| Path | What |
|---|---|
| [`docs/REPO_ARCHITECTURE.md`](docs/REPO_ARCHITECTURE.md) | "Where to find what" in the code: pipeline, crate map, runtime/GC, stdlib seam, tooling, tests |
| [`SPEC.md`](SPEC.md) | The language specification — the source of truth |
| [`DECISIONS.md`](DECISIONS.md) | Decision log (ADR): `D-NNNN` entries, never deleted, only superseded |
| [`OPEN-QUESTIONS.md`](OPEN-QUESTIONS.md) | Tracked backlog of unresolved questions |
| [`ROADMAP.md`](ROADMAP.md) | Phased build plan |
| [`docs/GRAMMAR.ebnf`](docs/GRAMMAR.ebnf) | The grammar |
| [`design/`](design/) | Per-feature design docs (`NNNN-name.md`, from [`TEMPLATE.md`](design/TEMPLATE.md)); `IR.md` and `RUNTIME-ABI.md` are the phase-boundary contracts |
| `crates/` | The compiler workspace (`syntax`, `sema`, `ir`, `codegen`, `driver`, …) and the runtime |
| `tests/golden/` | Golden end-to-end programs: `name.zap` + `name.expected` (+ optional `.exit`/`.stderr`/`.env`) |
| `tests/conformance/` | Spec-conformance goldens (I#376): each case cites the `SPEC.md` claim it pins; `CLAIMS.md` is the claim index |
| `crates/driver/tests/grammar_coverage.rs` | Grammar-production coverage gate (#469 / D-0201): every `docs/GRAMMAR.ebnf` production needs a compiling host example or a tracked gap |
| [`docs/DIVERGENCE_CHECKLIST.md`](docs/DIVERGENCE_CHECKLIST.md) | Python-divergence checklist, required for every language PR / `D-00xx` |
| [`docs/OFFICIAL_PACKAGE_GUIDELINES.md`](docs/OFFICIAL_PACKAGE_GUIDELINES.md) | Best practices for official non-core packages (security, limits, testing, docs, release) |

## Getting set up

You need the pinned Rust toolchain (`rust-toolchain.toml` selects it
automatically via `rustup`). The front-end crates build and test on any host:

```bash
cargo build
cargo test
```

**Codegen needs LLVM 18**, which is not conveniently available on every host
(notably Intel macOS), so the full workspace builds and tests inside the dev
container defined in `.devcontainer/Dockerfile`, wrapped by the `Makefile`:

```bash
make docker-build   # build the LLVM 18 dev image (once)
make check          # quickest loop: host type-check of the LLVM-free crates
make fmt-check      # host-job formatting gates: cargo fmt + the .zap golden gate
make lint           # fmt-check + the LLVM-free clippy run (warnings are errors)
make docker-check   # type-check the whole workspace incl. codegen (no link)
make docker-test    # the final gate: full suite under BOTH collectors
make docker-run FILE=tests/golden/fib.zap   # compile + run a program
```

The README's "Build performance" section explains the memory caps, per-worktree
target volumes, and shared compiler cache; tune with `ZAP_DOCKER_MEMORY`,
`ZAP_DOCKER_CPUS`, and `ZAP_BUILD_JOBS` if your machine is small.

Iterate with `make check` / `make docker-check`; run the heavy `make docker-test`
only as the last step before you push.

## The CI gates

CI is split into two gates plus a fail-fast pre-flight, aggregated by the single
**`CI gate`** status check (so a PR is mergeable only when that is green):

- **Fast PR gate** — runs on `pull_request` (and `push` to `main`): the `host`
  job (front-end crates, no LLVM — build + test + `cargo fmt` + clippy + `zap fmt`)
  and the Node extension (`.github/workflows/ci.yml`). Quick feedback on every push.
- **Changed-surface pre-flight** (#2399) — a cheap no-LLVM job that maps the files
  your PR changes to their host-safe tests (`cargo test -p` for a touched crate,
  `zap fmt --check` + `zap ir` for changed `.zap` fixtures) and runs only those,
  first. It runs on `pull_request` and on `push` to `main`, where it gates the full
  matrix. It reduces no coverage and fails safe to the full suite on anything it
  cannot map (`scripts/ci-preflight.sh`; classifier tested by
  `scripts/tests/ci-preflight.test.sh`).
- **Full matrix** — runs on the `merge_group` candidate and on `push` to `main`,
  **not** on `pull_request`: LLVM 18 + codegen under **both** collectors, aarch64
  Linux, the Windows UCRT64 jobs, and the ASan FFI-goldens lane. The merge queue
  therefore tests your PR rebased on `main` plus the PRs ahead of it.
- **In the merge queue** (#2564, decisions/tooling/2564-merge-queue-speedup.md)
  `host` and the pre-flight do not run again (your PR already passed both). A small
  `lint` job (`cargo fmt --check`, `zap fmt --check`, no-LLVM clippy) runs instead,
  and the heavy legs start immediately. Each `full`/`arm64` collector leg is split
  into a `unit` part (clippy + every non-corpus test) and two `corpus-k` parts that
  each run half of the golden / project / race / conformance / diff corpora. To
  reproduce one half locally, set `ZAP_GOLDEN_SHARDS=2 ZAP_GOLDEN_SHARD=<0|1>`;
  `ZAP_GOLDEN_SHARD=none` skips the corpora. With neither set, everything runs.

Two fast host-only process checks also run on every PR:
[`process-checks.yml`](.github/workflows/process-checks.yml) (per-file ADR
frontmatter + `changelog.d/` fragment names) and the non-blocking
[`pr-size.yml`](.github/workflows/pr-size.yml) size advisory. Run the buildable
parts locally first:

```bash
# 1. Formatting + the LLVM-free clippy run (the host-job style gates, as one
#    target). `make docker-test` also runs `fmt-check` as a prerequisite, so an
#    unformatted golden or a rustfmt miss fails locally before you push.
make lint               # = cargo fmt --all -- --check
                        #   + cargo run -q --bin zap -- fmt --check tests/golden   (D-0037)
                        #   + cargo clippy --all-targets -- -D warnings
                        # fix formatting with: cargo fmt --all
                        #                      cargo run --bin zap -- fmt tests/golden

# 2. Clippy under BOTH collectors (these link LLVM, so run in the container)
cargo clippy --workspace --features zapc/gc-immix --all-targets -- -D warnings     # full: default collector
cargo clippy --workspace --features zapc/gc-boehm --all-targets -- -D warnings     # full: fallback collector

# 3. Tests — the full suite under BOTH garbage collectors (runs `fmt-check` first)
make docker-test        # = cargo test --workspace --features zapc/gc-immix
                        #   + cargo test --workspace --features zapc/gc-boehm
```

Notes that have bitten people:

- **Both collectors.** The precise Immix GC is the default and primary; the
  conservative Boehm GC is the kept-green fallback. A change that passes under
  one and fails under the other is not done.
- **Clippy needs LLVM too.** The two `--features zapc/gc-*` clippy configs link
  against LLVM, so on a host without it run them inside `make docker-shell`.
- **`cargo fmt` is a gate, not a nicety.** "Format check" is the most common
  reason a PR goes red. Run `cargo fmt --all` before every push.
- **`.zap` sources have a fmt gate too** (D-0037). The host job runs
  `zap fmt --check tests/golden tests/diff tests/conformance`; a new or edited
  `*.zap` must be canonically formatted. `make fmt-check` (and therefore
  `make docker-test`) now runs this locally, so it fails before you push instead
  of reddening CI after. Fix with
  `cargo run --bin zap -- fmt tests/golden tests/diff tests/conformance` (or
  `zap fmt <file>`). The style is specified in `docs/FORMAT.md`.
- **Change detection skips unaffected heavy jobs.** A `changes` job classifies
  the diff: a pure docs change (every path a `*.md`, `docs/*`, or `design/*`
  path) skips the Rust matrix and the Node job, so `CI gate` goes green on the
  process checks alone — `cargo fmt` does **not** run on a docs-only PR. The one
  exception is `docs/GRAMMAR.ebnf`, which is load-bearing and *does* trigger the
  Rust jobs. Any other non-doc path runs the full set. Because the full matrix is
  `merge_group`/`push`-only, a `push`-to-`main` run exercises more than the PR
  run did; a green PR is necessary but not sufficient — the merge-queue matrix is
  the real gate (see [`REVIEWER.md`](REVIEWER.md)).

## Tests

- **Golden programs** (`tests/golden/`) are the primary regression net. A new
  language or stdlib feature should land with one or more `*.zap` programs and
  their `*.expected` stdout (`*.exit` for a non-zero exit code, `*.stderr` for
  expected diagnostics).
- **Goldens must be deterministic.** In particular, GC and stress goldens must
  *not* assert exact heap-byte counts — assert reclamation (e.g. "under a bound",
  "stays bounded") instead. Exact byte counts differ between runs and collectors
  and turn one CI trigger green and the other red.
- **Conformance cases** (`tests/conformance/`) pin `SPEC.md`'s normative
  behavior — including the places Zap **deliberately** diverges from Python
  (strict-`bool` `and`/`or`, per-call defaults, wrapping int64), which the
  CPython differential harness (`tests/diff/`, I#375) cannot assert. Every
  language-feature PR and every `D-00xx` decision must add edge-case conformance
  cases and walk the [Python-divergence
  checklist](docs/DIVERGENCE_CHECKLIST.md) (epic #374 / I#376). A case cites the
  `SPEC.md` claim it pins; `tests/conformance/CLAIMS.md` is the claim index that
  makes coverage measurable. See `tests/conformance/README.md`.
- **Grammar coverage** (`crates/driver/tests/grammar_coverage.rs`, #469 /
  D-0201). Adding a production to `docs/GRAMMAR.ebnf` — or changing one's name —
  requires a matching coverage entry: either a minimal `Compiles` example that
  passes the whole host front end (parse + `when` resolution + sema + AST->ZIR
  lowering), or, if the construct is specified but not yet implemented, a
  `TrackedGap` entry with a reason. The gate fails CI when a reachable
  production has neither, so the grammar can never silently outrun the parser,
  sema, or lowering. This is the production-indexed complement to the
  claim-indexed conformance suite above. The same file also carries a
  **negative/boundary corpus** (`REJECTS`): malformed source, constructs the
  grammar deliberately omits (`async`/`global`/`yield from`/`…`), and
  grammar-ahead-of-impl forms still unimplemented each stay rejected by the
  front end, with the `ZAP####`/message pinned where stable — so a form that
  starts being *accepted* (silent impl-ahead-of-grammar drift, or a tracked gap
  that got implemented) is caught too. Add a reject case when a PR changes what
  the front end turns away.
- **Sema-ok ⇒ lowering-ok gate** (`crates/driver/tests/sema_lower_gate.rs`,
  #2621, epic #2620, decisions/tooling/2621-sema-lower-gate.md). Every golden,
  conformance, diff and golden-project program, plus the boundary probes in
  `tests/sema_lower/`, runs through sema and then lowering in process on the
  host leg. A program sema accepts must lower. When one does not, the gate
  prints the file and the lowering message: fix sema (a located diagnostic) or
  lowering, or, for a gap that has a filed issue, add
  `<file> | <message substring> | #<issue>` to
  `tests/sema_lower_allowlist.txt`. The allowlist **only shrinks**: the PR that
  fixes a gap must delete its lines (the gate fails on a stale entry) and lower
  `ALLOWLIST_CEILING` in the gate; raising the ceiling needs a maintainer's OK.
  Probes are named `<issue>_<name>.zap` (a tracked gap; turn it into a sema test
  once sema rejects it) or `ok_<name>.zap` (a guard that must keep lowering), and
  are `zap fmt`-canonical. Run it alone with
  `cargo test -p zapc --test sema_lower_gate` (`ZAP_GATE_FILTER=<substring>`
  narrows it).
- **Debug builds panic at the lowering backstops.** The Phase-1 catch-all, the
  representation backstop (`ZAP4001` "different representations") and the
  `does not define '__x__'` operator fallback panic with `sema admitted this` in
  a debug build (release builds and the REPL report the error as before). If
  your change trips one, sema let through something lowering cannot handle:
  file it under epic #2620. A test that must pin such a tracked gap wraps the
  lowering in `zapc_ir::without_backstop_assertions` and names the sub-issue;
  `ZAP_BACKSTOP_ASSERT=0` turns the panic off for a debug `zap` binary.
- Unit tests live next to the code in each crate; the `driver` crate also has
  integration suites (`golden.rs`, `conformance.rs`, `diff_cpython.rs`, `gc.rs`,
  `signals.rs`, `profiling.rs`, `zap_cli.rs`, `sema_lower_gate.rs`).

## Making a design change: the doc workflow

Zap deliberately avoids re-litigating settled questions. Anything that changes
the language surface, the IR schema, or the runtime ABI goes through docs
*before or alongside* the code:

1. **Open an issue** describing the problem (see the issue templates).
2. **Small, local change** (a bug fix, an internal refactor): no doc needed.
3. **New feature or semantics change:** write a proposal in `design/` from
   [`design/TEMPLATE.md`](design/TEMPLATE.md) — Abstract, Background, Proposal
   (with concrete `.zap` examples), Rationale (alternatives rejected),
   Compatibility, Implementation, Open issues. Wrap text near 80 columns and
   start each sentence on a new line so review comments and diffs stay precise.
4. **Record the decision** as a new per-file ADR under
   [`decisions/`](decisions/) — one file per decision, keyed to the governing
   issue/PR number (see [`decisions/README.md`](decisions/README.md)), with a
   **Status**, the decision, and the **Rationale**. New decisions no longer go in
   [`DECISIONS.md`](DECISIONS.md), which is frozen as the historical
   `D-0001…D-0243` log; never delete an entry, and mark a superseded one
   *Superseded* pointing at its replacement.
5. **Update the spec** ([`SPEC.md`](SPEC.md)) — it is the source of truth, so it
   must match what the compiler does. Walk the [Python-divergence
   checklist](docs/DIVERGENCE_CHECKLIST.md) and pin the new/changed semantics
   (and any intentional divergence) with conformance cases in
   `tests/conformance/`, flipping their `CLAIMS.md` rows to `covered`.
6. **Update the grammar** ([`docs/GRAMMAR.ebnf`](docs/GRAMMAR.ebnf)) **whenever
   syntax changes.** Parser changes without an EBNF change will be sent back.
7. Park genuinely unresolved questions in
   [`OPEN-QUESTIONS.md`](OPEN-QUESTIONS.md) rather than guessing silently.

Changes to the phase-boundary contracts (`design/IR.md`, `design/RUNTIME-ABI.md`)
need extra care: they are what lets front-end, middle-end, and runtime work
proceed in parallel.

**Changelog.** Any change to a public surface (language, stdlib, CLI, package
format) also adds a **changelog fragment** under
[`changelog.d/`](changelog.d/) — `changelog.d/<number>.<kind>.md`, see
[`changelog.d/README.md`](changelog.d/README.md) — instead of editing the
`[Unreleased]` tail of [`CHANGELOG.md`](CHANGELOG.md) directly (distinct fragment
files never conflict). The PR states its change class (PATCH/MINOR/MAJOR) per
[`docs/STABILITY.md`](docs/STABILITY.md). How a release is cut, and how the
fragments are assembled and the version bumps, is
[`docs/RELEASING.md`](docs/RELEASING.md).

## Where documentation lives

Not all writing belongs in the repository. We split documentation by whether it
is *normative and lasting* or *point-in-time*.

**Stays in the repo (changed via pull requests).** Normative, spec-level,
tooling-read, and version-coupled docs live in git and evolve with the code:
[`SPEC.md`](SPEC.md), [`DECISIONS.md`](DECISIONS.md) and the per-file ADRs under
[`decisions/`](decisions/), [`docs/GRAMMAR.ebnf`](docs/GRAMMAR.ebnf),
[`docs/STABILITY.md`](docs/STABILITY.md), `tests/conformance/CLAIMS.md`,
[`CHANGELOG.md`](CHANGELOG.md) and its [`changelog.d/`](changelog.d/) fragments,
[`README.md`](README.md), [`ROADMAP.md`](ROADMAP.md),
[`docs/REPO_ARCHITECTURE.md`](docs/REPO_ARCHITECTURE.md), and the contributor
guides. As a rule of thumb, anything CI or the tests read stays here — for
example `CLAIMS.md` is cross-checked by the conformance harness, so it cannot
live anywhere else.

**Goes to [GitHub Discussions](https://github.com/zaplang-io/zap/discussions)
(not the repo).** Point-in-time, non-normative material belongs in Discussions:
proposals and RFC-style design debates, snapshot analyses and comparisons, and
triage write-ups. Pick a category:

- **Ideas** — proposals and RFCs.
- **General** — analyses and triage write-ups.
- **Q&A** — answerable design questions.
- **Announcements** — releases.
- **Show and tell** — demos.

**When a Discussion settles a decision**, record the outcome as a per-file ADR
under [`decisions/`](decisions/) (keyed to the issue/PR number — see
[`decisions/README.md`](decisions/README.md)) and link back to the Discussion so
the rationale and debate stay discoverable.

This policy applies to *new* documentation going forward; existing in-repo docs
are not being migrated.

## Conventions

- **Issue and PR references.** Zap's issues and PRs share one number space on
  GitHub, so write issues as **`I#n`** and pull requests as **`PR#n`** in docs,
  commit messages, and discussion (e.g. `I#209`, `PR#194`). Commit subjects
  follow `type(scope): I#n short summary`, e.g.
  `feat(with): I#185 context-manager protocol + general with statement`.
  Types in use: `feat`, `fix`, `refactor`, `docs`.
- **Terminology: "coroutine", never "goroutine".** Zap's concurrency primitive is
  a *coroutine* (`spawn`, scheduler, netpoller, structured concurrency).
  "Goroutine" appears **only** when explicitly referring to Go (e.g. "Go
  goroutine semantics"). This applies to code, comments, docs, diagnostics, and
  test names.
- **Declarations are type-first** (`int64 count = 0`, `auto name = expr`) — never
  name-first (`count: int64 = 0`). This is a locked decision (D-0003).
- **Python-readable surface, explicit semantics.** Prefer one obvious way to
  spell something; ambiguity costs both human readers and code-generating
  agents. Public function signatures are explicit; inference is local.
- **Match the surrounding code**: naming, comment density, and idiom. Comments
  explain *why* (a ticket, a decision, a non-obvious invariant), not *what*.
- **Runtime/C changes** (`zaprt.c`): keep the section banner style, and mind the
  GC contract — see `design/RUNTIME-ABI.md` and the precise-GC notes before
  holding raw pointers across allocation or park points.
- **Dependencies.** Zap keeps its dependency surface small (system libraries such
  as libgc, PCRE2, zlib, OpenSSL are linked deliberately and recorded in
  `DECISIONS.md`). Don't add a crate or system dependency without discussing it
  in an issue first.

## The golden rule: core defects are filed, never worked around

Zap is **language-first.** When non-core library work — or any downstream code —
runs into a defect or a missing capability in the **core language or the standard
library**, the rule is non-negotiable:

1. **File it** as an issue in
   [`zaplang-io/zap`](https://github.com/zaplang-io/zap/issues) with a minimal
   `.zap` repro — and stop at reporting it.
2. **Never work around it.** Do not build the library around the defect, do not
   add a shim that hides it, and do not silently degrade the feature to dodge it.
   A core bug a workaround papers over is a core bug that ships.
3. **Do not fix it unasked.** Opening a core fix — or continuing an existing one
   — is the maintainer's call: the maintainer decides who fixes a core defect and
   when. Keep the dependent work blocked or draft and report the dependency;
   continue only independent work that does not bypass the defect.

Non-core modules track their **own** issues in their own repositories; only
language and stdlib gaps are filed in `zaplang-io/zap`.

## Scope discipline

One issue, one PR — only the maintainer bundles several small issues into a
single PR. Keep the change to the issue it closes:

- If you spot a **sibling** problem while fixing one (the same bug class in a
  neighbouring function, say), **file it** — do not fix it inline. The only
  exception is when the sibling is the *same* one-line change you are already
  making and leaving it half-done would be the surprise.
- When a fix is narrowly focused on one or two spots, first **scan for the same
  pattern elsewhere** and report what you find before narrowing in.
- No scope creep: a focused diff reviews faster and keeps `git bisect` clean.

## Non-core packages mirror the Python equivalent

An official non-core package's surface should match the equivalent popular Python
library as closely as it can — same function names, argument order, and
behaviour — so the Python-readable promise holds for libraries too. Where a
faithful mirror is impossible or undesirable, **do not improvise**: report it, let
the maintainer take the design decision, and record it as a per-file ADR in the
owning repo's `decisions/`. See
[`docs/OFFICIAL_PACKAGE_GUIDELINES.md`](docs/OFFICIAL_PACKAGE_GUIDELINES.md).

## Attribution

Commits, PR **descriptions**, and issue **descriptions** carry only the human
author's name — **never** an agent-attribution line (`Co-Authored-By: …`,
"Generated with …", "Authored by …", and the like). Agent involvement is
acknowledged only in PR and issue **comments** (e.g. "Claude input on the
GC-rooting review", "Reviewed by …"). Using a coding agent is welcome and
expected; the authored artifact is still yours.

## Workflow: branches and pull requests

1. Branch from a **fresh `origin/main`**. Descriptive branch names with the issue
   number work well: `feature/with-statement-185`, `fix/gc-immix-spawn-188`. If
   you work with several checkouts, use `git worktree add` — the Makefile gives
   each worktree its own cargo target volume so concurrent builds don't
   contaminate each other.
2. **Keep PRs small; one issue per PR.** A focused PR reviews faster, and because
   every commit that lands on `main` is one CI-passed change, `git bisect` always
   lands on a buildable commit. Split a large feature into a **stack of dependent
   PRs** rather than one mega-PR. Put `Closes #n` in the PR description (GitHub's
   keyword syntax; elsewhere still write `I#n`). A non-blocking advisory may label
   an oversized PR (`size:L` / `size:XL`) and suggest splitting it — it never
   blocks merge.
3. **Squash-merge, linear history.** PRs are **squash-merged** and `main` keeps a
   **linear history** (no merge commits): one CI-passed commit per PR. The **PR
   title becomes the squash commit subject**, so write it as the Conventional-
   Commits line from [Conventions](#conventions) — `type(scope): I#n summary`
   (e.g. `feat(with): I#185 context-manager protocol`). The PR description body
   becomes the commit body.
4. Run the [CI gates](#the-ci-gates) locally, then push. The **fast PR gate**
   (format, clippy, host tests, `zap fmt`, and the Node extension) runs on your
   pull request for quick feedback. The **full matrix** (LLVM × both collectors ×
   x86/arm64 + Windows) runs on the **merge-queue candidate** and after merge, not
   on every PR push. Once the merge queue is enabled you no longer hand-rebase to
   re-run it — the queue tests your PR rebased on `main` plus the PRs ahead of it.
   Keep your branch reasonably current, but don't rebase just to re-trigger CI.
5. Don't force-push over review history without saying so.
6. **The maintainer merges** — never the contributor or an agent, and never via
   auto-merge. After human sign-off the maintainer schedules the PR into the
   queue. Because the full matrix runs only on the merge-queue candidate, keep
   your branch current with `origin/main` so the candidate is tested on current
   `main`; the queue then re-tests it rebased on `main` plus the PRs ahead of it.
   Sequence dependent same-repo codegen/gap PRs **one at a time** — a rebase of
   one re-runs the whole matrix on the others, burning action minutes.

Using a coding agent is welcome — Zap is built for it. Hold agent output to the
same bar: it must pass the same gates, follow these conventions, and you are
responsible for what you submit.

## Reporting bugs and proposing features

Use the issue templates. For a compiler bug, the most valuable thing is a
minimal `.zap` program, the command you ran (`zap run`, `zap build`, …), the
output you expected, and the output you got. Include `zap version` and your
platform.
