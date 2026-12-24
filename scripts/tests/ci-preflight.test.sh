#!/bin/sh
# Offline unit tests for scripts/ci-preflight.sh's `plan` classifier (issue #2399).
#
# These are the walled garden around the changed-surface mapping: the classifier
# is the one piece of logic whose bug could reorder or (worse) mis-scope CI, so
# every mapping rule and every fail-safe is pinned here. Pure + host-safe: no
# cargo, no git, no LLVM, no network — it only pipes sample changed-file lists
# into `ci-preflight.sh plan` and asserts the printed plan.
#
# Run:  sh scripts/tests/ci-preflight.test.sh
set -u

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
PREFLIGHT="$here/../ci-preflight.sh"

fails=0
total=0

# check <name> <stdin-input> <FIELD> <expected>
# Feeds <stdin-input> (which may contain \n) to `ci-preflight.sh plan` and asserts
# the value of the named plan field. A trailing newline is appended so the input
# always matches what `git diff --name-only | ...` produces in CI.
check() {
  _name="$1"; _input="$2"; _field="$3"; _want="$4"
  total=$((total + 1))
  _got=$(printf '%s\n' "$_input" | sh "$PREFLIGHT" plan | sed -n "s/^${_field}=//p")
  if [ "$_got" = "$_want" ]; then
    echo "ok   - $_name"
  else
    echo "FAIL - $_name"
    echo "       field=$_field  want=[$_want]  got=[$_got]"
    fails=$((fails + 1))
  fi
}

# --- Crate narrowing -------------------------------------------------------
check "sema source -> no fallback"            "crates/sema/src/check.rs"  FALLBACK   0
check "sema source -> CARGO_PKGS=zapc_sema"   "crates/sema/src/check.rs"  CARGO_PKGS zapc_sema
check "sema source -> no zap files"           "crates/sema/src/check.rs"  ZAP_FILES  ""
check "driver source -> package zapc"         "crates/driver/src/cli.rs"  CARGO_PKGS zapc
check "ir_core source -> zapc_ir_core"        "crates/ir_core/src/a.rs"   CARGO_PKGS zapc_ir_core
check "sema_types source -> zapc_sema_types"  "crates/sema_types/src/b.rs" CARGO_PKGS zapc_sema_types
check "two crates narrowed + de-duped" \
  "$(printf 'crates/ir/src/a.rs\ncrates/sema/src/b.rs\ncrates/ir/src/c.rs')" \
  CARGO_PKGS "zapc_ir zapc_sema"

# --- Changed .zap fixtures -------------------------------------------------
check "golden fixture -> ZAP_FILES"           "tests/golden/hello.zap"    ZAP_FILES  "tests/golden/hello.zap"
check "golden fixture -> no cargo pkgs"       "tests/golden/hello.zap"    CARGO_PKGS ""
check "golden fixture -> no fallback"         "tests/golden/hello.zap"    FALLBACK   0
check "diff fixture -> ZAP_FILES"             "tests/diff/mod.zap"        ZAP_FILES  "tests/diff/mod.zap"
check "conformance fixture -> ZAP_FILES"      "tests/conformance/x.zap"   ZAP_FILES  "tests/conformance/x.zap"

# --- Matrix-only (not host-testable), must NOT fail or fall back -----------
check "golden .expected sidecar -> MATRIX_ONLY" "tests/golden/hello.expected" MATRIX_ONLY "tests/golden/hello.expected"
check "golden .expected sidecar -> no fallback" "tests/golden/hello.expected" FALLBACK    0
check "sema_lower probe -> package zapc"         "tests/sema_lower/2622_len2.zap" CARGO_PKGS zapc
check "sema_lower probe -> never zap ir'd"       "tests/sema_lower/2622_len2.zap" ZAP_FILES  ""
check "sema_lower probe -> no fallback"          "tests/sema_lower/2622_len2.zap" FALLBACK   0
check "sema_lower allowlist -> package zapc"     "tests/sema_lower_allowlist.txt" CARGO_PKGS zapc
check "sema_lower allowlist -> no fallback"      "tests/sema_lower_allowlist.txt" FALLBACK   0
check "golden_projects .zap -> MATRIX_ONLY"     "tests/golden_projects/p/main.zap" MATRIX_ONLY "tests/golden_projects/p/main.zap"
check "codegen source -> MATRIX_ONLY"           "crates/codegen/src/lib.rs"   MATRIX_ONLY "crates/codegen/src/lib.rs"
check "codegen source -> no fallback"           "crates/codegen/src/lib.rs"   FALLBACK    0
check "codegen source -> no cargo pkg"          "crates/codegen/src/lib.rs"   CARGO_PKGS  ""
check "runtime .inc.c -> MATRIX_ONLY"           "crates/codegen/src/zapgc.inc.c" MATRIX_ONLY "crates/codegen/src/zapgc.inc.c"

# --- Docs / non-code -------------------------------------------------------
check "markdown doc -> no fallback"           "README.md"                 FALLBACK   0
check "markdown doc -> no cargo"              "README.md"                 CARGO_PKGS ""
check "docs path -> no fallback"              "docs/STABILITY.md"         FALLBACK   0
check "design doc -> no fallback"             "design/0017-windows.md"    FALLBACK   0

# --- Load-bearing grammar --------------------------------------------------
check "GRAMMAR.ebnf -> syntax+driver"         "docs/GRAMMAR.ebnf"         CARGO_PKGS "zapc_syntax zapc"

# --- Fail-safe to the full suite ------------------------------------------
check "Cargo.toml -> fallback"                "Cargo.toml"                FALLBACK   1
check "Cargo.lock -> fallback"                "Cargo.lock"                FALLBACK   1
check "rust-toolchain.toml -> fallback"       "rust-toolchain.toml"       FALLBACK   1
check "workflow change -> fallback"           ".github/workflows/ci.yml"  FALLBACK   1
check "scripts change -> fallback"            "scripts/ci-preflight.sh"   FALLBACK   1
check "devcontainer change -> fallback"       ".devcontainer/Dockerfile"  FALLBACK   1
check "unknown crate -> fallback"             "crates/somethingnew/src/x.rs" FALLBACK 1
check "mixed set, one unknown -> fallback" \
  "$(printf 'crates/sema/src/a.rs\nCargo.toml')" FALLBACK 1

# --- Degenerate inputs -----------------------------------------------------
check "empty input -> no fallback"            ""                          FALLBACK   0
check "empty input -> no cargo"               ""                          CARGO_PKGS ""

echo
echo "ci-preflight classifier tests: $((total - fails))/$total passed"
[ "$fails" -eq 0 ] || { echo "FAILED: $fails"; exit 1; }
echo "ALL PASS"
