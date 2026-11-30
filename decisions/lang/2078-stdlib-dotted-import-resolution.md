---
title: Stdlib dotted-import resolution and stdlib import aliases
status: Accepted
issue: 2078
pr:
date: 2026-11-30
domain: lang
supersedes:
superseded-by:
---

# Stdlib dotted-import resolution and stdlib import aliases

**Status:** Accepted — fixes the three #2078 defects in the module linker's
stdlib-import handling: a dotted path under a stdlib module was accepted
unchecked, a local module tree under a stdlib name was silently ignored, and an
alias on a stdlib import was dropped. **Closes #2078.**

## Context

Zap's stdlib modules are compiler-known "seam" modules (D-0058/D-0081): member
access resolves by the **literal module name** (`math.sqrt`), and `import <name>`
is accepted but optional (I#70/I#121). The module linker
(`crates/driver/src/modlink.rs`) resolves each `import` path through tiers: an
`arch.*` intrinsics gate, then stdlib (tier 1), then dependency packages, then a
local file. Three defects lived in the stdlib tier:

1. **Dotted stdlib paths accepted unchecked.** Tier 1 tested only the *first*
   path segment (`zapc_sema::is_builtin_module(first)`) and returned with no
   diagnostic. So `import math.nonsense`, `import math.sqrt` (a function, not a
   module), `import os.path`, `import collections.abc`,
   `import xml.etree.ElementTree`, `import concurrent.futures`, and
   `import arch.bogus` all compiled silently and provided nothing — the error, if
   any, surfaced far later at first use, or never.
2. **A local module under a stdlib name was ignored.** With a file
   `math/helper.zap`, `import math.helper` hit tier 1, was accepted, and loaded
   nothing — yet `import pkg.helper` (a non-stdlib directory) worked.
3. **A stdlib import alias was dropped.** The merge step discarded every non-arch
   `Import::Module`, alias and all, so `import datetime as dt` then `dt.now()`
   failed with "unknown name 'dt'", though SPEC §13 shows that exact aliasing
   example. The `arch.*` family was the sole stdlib import whose alias survived
   (it is dispatched through a receiver-name map built from the surviving import).

## Decision

### 1. A dotted stdlib path is a located compile error (ZAP3010)

Tier 1 now distinguishes a **bare** `import <stdlib>` (still a no-op accept, the
literal name resolves members on its own) from a **dotted** path under a stdlib
name. A stdlib module has no importable submodules — the one exception is the
architecture-intrinsics family `arch.x86_64` / `arch.aarch64`, handled by the
tier-0 gate above tier 1 — so any other dotted path (`math.nonsense`, `os.path`,
`arch.bogus`, …) is a **ZAP3010** reported at the import's own span. The message
tells the programmer to use the flat module name and qualify members.

### 2. The stdlib name takes precedence over a local file (D-0081), with a clear message

When a local file matching the dotted path exists (`math/helper.zap` for
`import math.helper`), the same ZAP3010 fires, but the message says the built-in
stdlib name takes precedence over the local file (naming the file path) and asks
the programmer to rename the local module tree so its leading segment is not a
stdlib name. A non-stdlib dotted local module (`import pkg.helper`) is unaffected
and resolves as before.

### 3. A stdlib import alias binds the alias; the canonical name stays usable

An alias on a stdlib import is now honored: `import datetime as dt` binds `dt`,
`import (math as m, os as o)` binds `m` and `o`, and member access on the alias
(`dt.now()`, `m.sqrt(4.0)`, `m.pi`, `o.getpid()`) dispatches to the canonical
module — calls and constants alike, with full argument checking. An alias that is
itself another stdlib name wins for that name: `import math as os` makes `os`
resolve to `math` (CPython `import x as y` semantics).

**The alias ADDS a binding; it does not hide the original.** In Python,
`import datetime as dt` removes `datetime` from scope. In Zap a stdlib module
resolves by its literal name with *no import at all* (I#70/I#121) — a property
#2078 explicitly preserves — so making an alias hide the original would require
import-gating stdlib member access, contradicting that preserved behavior.
Therefore `import math as m` leaves both `m.sqrt(...)` and `math.sqrt(...)`
usable. This is a deliberate, documented divergence from CPython
(docs/PYTHON_DIFFERENCES.md); SPEC §13's aliasing example now holds for stdlib
modules as written.

The fallback the issue permits — rejecting stdlib aliases with a diagnostic — is
**not** taken: aliases are made to work, which matches SPEC §13 and the existing
arch-alias mechanism.

## Rationale / implementation

- **Mirror the arch mechanism rather than invent one.** Alias dispatch already
  exists for `arch.*`: the linker lets an `arch.*` import survive the merge, and
  sema/lowering build a receiver-name → canonical-name map from it
  (`collect_arch_imports`). This change generalizes exactly that shape to stdlib
  aliases:
  - **Linker (`modlink.rs merge`)** keeps an *aliased* stdlib `Import::Module`
    surviving (alongside the arch exception); a *bare* stdlib import and every
    non-stdlib Zap import are still consumed. A user-module alias is rewritten
    away by the linker as before and never survives as a stdlib alias.
  - **Sema (`check_module`)** builds `module_aliases: alias → canonical name`
    from the surviving aliased stdlib imports (arch excluded — it has its own
    map) and consults it at the two stdlib dispatch sites (calls and constants)
    before falling back to the literal receiver name.
  - **Lowering (`lower.rs`)** builds and consults the same map, so the alias
    resolves identically through codegen. The `zapc_ir` crate does not depend on
    the checker, so lowering cannot call `is_builtin_module`; it relies on the
    invariant that only arch and aliased-stdlib imports survive the merge, so a
    surviving non-arch aliased `Import::Module` is by construction a stdlib alias
    (and a non-module name simply dispatches to `None` and falls through).
- **No new error code, no new AST/ZIR surface.** The dotted-path rejection reuses
  ZAP3010 (the linker's existing "cannot find module" code), and the alias map is
  internal state. Nothing here is catchable only by the LLVM build — the fix is
  reproducible host-side through `zapc ir` (module linking, sema, lowering).

## Consequences

- Each #2078 repro now behaves as the issue's **Expected** section specifies, in
  single, comma, and grouped import forms.
- Unchanged and pinned by tests: bare `import <stdlib>` (any form) stays a no-op
  accept; import-free `math.sqrt(...)` still resolves; `import arch.x86_64` /
  `import arch.aarch64` keep their aliases and off-target gating (ZAP3019).
- **#2029** (the `os.path` spelling) and **#2072** (`import concurrent.futures`):
  both are now a located ZAP3010 at the import rather than a silent accept. That
  is the correct diagnosis of today's surface (neither `os.path` nor
  `concurrent.futures` is a real submodule) and does not pre-empt whatever those
  issues decide to *add*; this change only stops the silent acceptance.

## Tests

- `crates/driver/src/modlink/tests.rs` — `dotted_stdlib_submodule_is_a_located_error_single`,
  `dotted_stdlib_submodule_is_a_located_error_comma_and_grouped`,
  `dotted_stdlib_submodule_names_local_precedence`,
  `bare_stdlib_import_still_accepted_all_forms`,
  `aliased_stdlib_import_survives_merge_single`,
  `aliased_stdlib_import_survives_merge_comma_and_grouped`,
  `local_module_alias_does_not_leak_as_stdlib_alias`.
- `crates/sema/src/lib.rs` (tests) — `stdlib_import_alias_binds_single`,
  `stdlib_import_alias_binds_comma_and_grouped`,
  `stdlib_alias_shadowing_another_stdlib_name_resolves_to_the_target`,
  `stdlib_canonical_name_stays_usable_import_free`.

<!-- Related: #2029 (os.path spelling), #2072 (import concurrent.futures),
D-0058/D-0081 (seam modules), I#70/I#121 (literal-name stdlib resolution),
D-0199 (arch intrinsics alias dispatch). -->
