#!/bin/sh
# Changed-surface CI pre-flight (issue #2399, decisions/tooling/2399-ci-failfast-changed-surface.md).
#
# Failures cluster in the code a PR changes, rarely in unrelated code. So before
# the expensive merge-queue matrix (full gc-immix+gc-boehm / arm64 / ffi-asan /
# the four Windows jobs) spins up, run the tests for the CHANGED SURFACE first,
# cheaply, on the always-on no-LLVM `host` runner, and gate the matrix on it. A
# typo then burns ~1-2 min of host time instead of the whole LLVM/aarch64/Windows
# matrix.
#
# This is purely a REORDER + an early gate. It never reduces coverage: the `host`
# job still runs the FULL no-LLVM suite, and the gated matrix still runs every
# test it runs today, AFTER this pre-flight passes.
#
# FAIL SAFE is the governing invariant: anything we do not recognise, any mapping
# we are unsure of, any diff we cannot compute -> we FALL BACK to running the full
# host-safe suite. A bug in this script can only ever run MORE than necessary; it
# can never silently skip a test or wedge the pipeline.
#
# Host-safe: POSIX sh, no LLVM, no network. `zap ir`/`zap fmt` lower/format only
# (no codegen), so they run on a bare host; the compiler's codegen crate and the
# runtime C are LLVM/Windows-only and are left to the gated matrix (recorded, not
# failed).
#
# Usage:
#   scripts/ci-preflight.sh plan   < changed-files.txt   # pure: classify, print the plan
#   scripts/ci-preflight.sh run                          # resolve the diff (GITHUB_* env), plan, execute
#
# Unit tests for the classifier live in scripts/tests/ci-preflight.test.sh.
#
# `plan` reads one changed path per line on stdin and writes four lines to stdout:
#   FALLBACK=<0|1>            # 1 => run the full host-safe suite (never skip)
#   CARGO_PKGS=<pkg ...>      # default-member crates to `cargo test -p` (space-sep)
#   ZAP_FILES=<file ...>      # changed .zap fixtures to `zap fmt --check` + `zap ir`
#   MATRIX_ONLY=<file ...>    # changed paths only the gated matrix can test (informational)
# It is PURE (stdin -> stdout, no side effects) so it is unit-testable offline.
#
# `run` reads the event + base SHAs from the environment (mirroring the `changes`
# job in ci.yml), computes `git diff --name-only <base> HEAD`, feeds that to
# `plan`, and executes it. On ANY failure to resolve the diff it falls back to the
# full suite.

set -u

# ---------------------------------------------------------------------------
# crate directory -> cargo package name, for the workspace's DEFAULT members
# (the no-LLVM crates `cargo test` builds on a bare host). `crates/codegen` is
# deliberately absent: it needs LLVM, so a change there is MATRIX_ONLY. Keep this
# list in step with `default-members` in the root Cargo.toml.
# ---------------------------------------------------------------------------
crate_pkg() {
  # $1 = crate directory name (the segment after `crates/`)
  case "$1" in
    diag)        echo zapc_diag ;;
    json)        echo zapc_json ;;
    syntax)      echo zapc_syntax ;;
    sema_types)  echo zapc_sema_types ;;
    sema)        echo zapc_sema ;;
    analysis)    echo zapc_analysis ;;
    ir_core)     echo zapc_ir_core ;;
    mono)        echo zapc_mono ;;
    comptime)    echo zapc_comptime ;;
    ir)          echo zapc_ir ;;
    fmt)         echo zapc_fmt ;;
    doc)         echo zapc_doc ;;
    pkg)         echo zapc_pkg ;;
    bindgen)     echo zapc_bindgen ;;
    driver)      echo zapc ;;        # the driver crate's package is `zapc`
    *)           echo "" ;;          # codegen or any unknown crate -> no host pkg
  esac
}

# Append $2 to the space-separated list in variable named $1, de-duplicating.
append_unique() {
  _var="$1"; _val="$2"
  eval "_cur=\${$_var}"
  for _e in $_cur; do
    [ "$_e" = "$_val" ] && return 0
  done
  if [ -z "$_cur" ]; then eval "$_var=\$_val"; else eval "$_var=\"\$_cur \$_val\""; fi
}

# ---------------------------------------------------------------------------
# plan: classify changed paths (read on stdin) into the four output buckets.
# ---------------------------------------------------------------------------
plan() {
  FALLBACK=0
  CARGO_PKGS=""
  ZAP_FILES=""
  MATRIX_ONLY=""
  any_input=0

  # `|| [ -n "$f" ]` so a final line without a trailing newline is still read.
  while IFS= read -r f || [ -n "$f" ]; do
    [ -z "$f" ] && continue
    any_input=1
    case "$f" in
      # --- Documentation / non-code: no host test needed. Mirrors the doc set in
      # the `changes` job (so a docs-only path contributes no work). GRAMMAR.ebnf
      # is the one load-bearing exception (handled below, before docs/*).
      docs/GRAMMAR.ebnf)
        # A grammar edit drives the parser + the grammar-coverage corpus.
        append_unique CARGO_PKGS zapc_syntax
        append_unique CARGO_PKGS zapc
        ;;
      *.md|docs/*|design/*|LICENSE*|.github/ISSUE_TEMPLATE/*)
        ;;

      # --- The sema->lowering gate corpus (#2621): its probes are EXPECTED to fail
      # lowering (allowlisted), so they are never `zap ir`-ed here. A probe or
      # allowlist change runs the driver package, whose `sema_lower_gate` test
      # checks them in process (and `zap fmt --check` runs in the host job).
      tests/sema_lower/*|tests/sema_lower_allowlist.txt)
        append_unique CARGO_PKGS zapc
        ;;

      # --- Changed .zap fixtures in the single-file corpora: fmt-check + lower
      # (zap ir). Negative/diagnostic fixtures (a `.stderr` sibling) are expected
      # to fail lowering, so they are fmt-checked only — `run` skips `zap ir` on
      # them. Execution stays in the gated matrix (needs LLVM).
      tests/golden/*.zap|tests/diff/*.zap|tests/conformance/*.zap|tests/gc-stress/*.zap|tests/race/*.zap)
        append_unique ZAP_FILES "$f"
        ;;
      # A changed golden SIDECAR (.expected/.exit/.stderr/.env/.serial/...) only
      # affects EXECUTION, which the matrix verifies. Pull in its sibling .zap for
      # a cheap fmt/lower check if present; the sidecar's own semantics are
      # matrix-only.
      tests/golden/*|tests/diff/*|tests/conformance/*|tests/gc-stress/*|tests/race/*)
        append_unique MATRIX_ONLY "$f"
        ;;
      # Multi-file zap projects (zenv-resolved): fmt-check the .zap, defer the
      # build/run (and any non-.zap member) to the matrix. `zap ir` on a single
      # project member can mis-resolve siblings, so it is NOT lowered here.
      tests/golden_projects/*.zap)
        append_unique MATRIX_ONLY "$f"
        ;;
      tests/golden_projects/*)
        append_unique MATRIX_ONLY "$f"
        ;;

      # --- Crate sources: narrow to the owning default-member package. codegen
      # (and its runtime C/C++: zaprt.c, *.inc.c, *_test.c, zap_*.c) has no host
      # package, so it is matrix-only.
      crates/codegen/*)
        append_unique MATRIX_ONLY "$f"
        ;;
      crates/*/*)
        _dir=$(printf '%s\n' "$f" | cut -d/ -f2)
        _pkg=$(crate_pkg "$_dir")
        if [ -n "$_pkg" ]; then
          append_unique CARGO_PKGS "$_pkg"
        else
          # Unknown crate -> we cannot be sure what tests it. Fail safe.
          FALLBACK=1
        fi
        ;;

      # --- Anything else is an unrecognised surface (workspace manifests,
      # rust-toolchain, CI/workflow/scripts, .devcontainer, repo root files, ...).
      # We cannot prove a narrow mapping, so FAIL SAFE to the full suite.
      *)
        FALLBACK=1
        ;;
    esac
  done

  # An empty changed set (or one that is purely matrix-only / docs) leaves
  # FALLBACK=0 with empty CARGO_PKGS/ZAP_FILES: nothing is host-testable, the
  # matrix covers it, and the pre-flight passes. We only force a full fallback
  # when input existed but a path was genuinely unrecognised (handled above).
  [ "$any_input" = "0" ] && : # no-op; keep structure explicit

  echo "FALLBACK=$FALLBACK"
  echo "CARGO_PKGS=$CARGO_PKGS"
  echo "ZAP_FILES=$ZAP_FILES"
  echo "MATRIX_ONLY=$MATRIX_ONLY"
}

# ---------------------------------------------------------------------------
# resolve_changed_files: print the changed-file list for this CI event, or exit
# non-zero if the diff cannot be computed (caller then falls back to full).
# Mirrors the `changes` job's event/base logic in ci.yml.
# ---------------------------------------------------------------------------
resolve_changed_files() {
  _event="${GITHUB_EVENT_NAME:-${EVENT_NAME:-}}"
  _zero="0000000000000000000000000000000000000000"
  case "$_event" in
    pull_request)
      _base="${PR_BASE_SHA:-}"
      [ -n "$_base" ] && git cat-file -e "${_base}^{commit}" 2>/dev/null \
        && { git diff --name-only "$_base" HEAD; return 0; }
      return 1 ;;
    merge_group)
      _base="${MERGE_BASE_SHA:-}"
      [ -n "$_base" ] && git cat-file -e "${_base}^{commit}" 2>/dev/null \
        && { git diff --name-only "$_base" HEAD; return 0; }
      return 1 ;;
    push)
      _before="${PUSH_BEFORE:-}"
      if [ -z "$_before" ] || [ "$_before" = "$_zero" ]; then
        return 1
      elif git cat-file -e "${_before}^{commit}" 2>/dev/null; then
        git diff --name-only "$_before" HEAD; return 0
      elif git rev-parse HEAD~1 >/dev/null 2>&1; then
        git diff --name-only HEAD~1 HEAD; return 0
      fi
      return 1 ;;
    *)
      return 1 ;;
  esac
}

# zap invocation (mirrors the host job: build once, reuse the binary).
ZAP=""
ensure_zap() {
  [ -n "$ZAP" ] && return 0
  echo "== building the zap binary (no LLVM) =="
  cargo build -q --bin zap || return 1
  if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    ZAP="$CARGO_TARGET_DIR/debug/zap"
  else
    ZAP="target/debug/zap"
  fi
  [ -x "$ZAP" ] || ZAP="cargo run -q --bin zap --"
  return 0
}

run_full() {
  echo "== PRE-FLIGHT: full host-safe suite (fail-safe fallback) =="
  echo "== cargo test (all default members) =="
  cargo test || return 1
  echo "== zap fmt --check (all corpora) =="
  cargo run -q --bin zap -- fmt --check tests/golden tests/diff tests/conformance tests/sema_lower || return 1
  return 0
}

# ---------------------------------------------------------------------------
# run: resolve the diff, plan, execute (or fall back).
# ---------------------------------------------------------------------------
run() {
  files="$(resolve_changed_files)" || {
    echo "Could not resolve the changed-file set for this event; running the full suite."
    run_full
    return $?
  }

  echo "== changed files =="
  printf '%s\n' "$files"
  echo

  plan_out="$(printf '%s\n' "$files" | plan)"
  echo "== pre-flight plan =="
  printf '%s\n' "$plan_out"
  echo

  # shellcheck disable=SC1090
  fallback=$(printf '%s\n' "$plan_out" | sed -n 's/^FALLBACK=//p')
  pkgs=$(printf '%s\n' "$plan_out" | sed -n 's/^CARGO_PKGS=//p')
  zapfiles=$(printf '%s\n' "$plan_out" | sed -n 's/^ZAP_FILES=//p')
  matrixonly=$(printf '%s\n' "$plan_out" | sed -n 's/^MATRIX_ONLY=//p')

  # Drop any DELETED fixture from the changed-.zap list. A deletion still shows in
  # `git diff --name-only` (so `plan`, a pure path classifier, keeps it), but the
  # file is gone and `zap fmt --check` / `zap ir` error on a missing path. Its
  # removal is verified by the gated matrix. Filtered here (execution time, where
  # the filesystem is available) so `plan` stays offline/path-only (its unit tests
  # feed fixture paths that need not exist on disk).
  if [ -n "$zapfiles" ]; then
    _present=""
    for _z in $zapfiles; do
      [ -f "$_z" ] && _present="$_present $_z"
    done
    zapfiles=${_present# }
  fi

  if [ "$fallback" = "1" ]; then
    run_full
    return $?
  fi

  did_work=0

  if [ -n "$pkgs" ]; then
    did_work=1
    _pflags=""
    for p in $pkgs; do _pflags="$_pflags -p $p"; done
    echo "== targeted unit tests: cargo test$_pflags =="
    # shellcheck disable=SC2086
    cargo test $_pflags || return 1
  fi

  if [ -n "$zapfiles" ]; then
    did_work=1
    ensure_zap || { echo "zap build failed; falling back to full suite."; run_full; return $?; }
    echo "== zap fmt --check (changed fixtures) =="
    # shellcheck disable=SC2086
    $ZAP fmt --check $zapfiles || return 1
    echo "== zap ir (lower changed fixtures; skip diagnostic/negative fixtures) =="
    for z in $zapfiles; do
      # A `.stderr` sibling marks a diagnostic/negative fixture: lowering is
      # EXPECTED to fail, so do not lower it here (the matrix asserts its
      # diagnostics). All others must lower cleanly.
      stem=${z%.zap}
      if [ -f "${stem}.stderr" ]; then
        echo "   skip (negative fixture): $z"
        continue
      fi
      echo "   zap ir $z"
      # shellcheck disable=SC2086
      $ZAP ir "$z" >/dev/null || { echo "::error::zap ir failed to lower $z"; return 1; }
    done
  fi

  if [ -n "$matrixonly" ]; then
    echo "== matrix-only changes (covered by the gated full/arm64/Windows legs, not host-testable) =="
    # shellcheck disable=SC2086 # intentional word-split: one path per line
    printf '   %s\n' $matrixonly
  fi

  if [ "$did_work" = "0" ]; then
    echo "No host-testable changed surface; pre-flight is a no-op (the gated matrix covers these changes)."
  fi

  echo "== PRE-FLIGHT PASSED =="
  return 0
}

cmd="${1:-}"
case "$cmd" in
  plan)     plan ;;
  run)      run ;;
  *)
    echo "usage: $0 {plan|run}" >&2
    echo "  plan   classify changed paths from stdin -> plan on stdout (pure)" >&2
    echo "  run    resolve the diff from GITHUB_* env, plan, and execute" >&2
    exit 2 ;;
esac
