---
title: C FFI out-param error convention — ffi.checked_out / ffi.out (FFI-5 follow-up)
status: Proposed
issue: 2244
pr:
date: 2026-12-01
domain: runtime
supersedes:
superseded-by:
---

# C FFI out-param error convention — `ffi.checked_out` / `ffi.out`

**Status:** Proposed

FFI-5 follow-up of the C-FFI epic #539 (design `docs/design/c-ffi.md` §8),
building on FFI-5 (#545, `decisions/runtime/545-ffi5-errno-exceptions.md`) and its
`errcheck=`/`strerror=` extensions (#2241,
`decisions/runtime/2241-ffi-checked-extensions.md`). A third opt-in safe-wrapper
form for a C API that reports failure through an **out-parameter** — an `int*`
argument the caller passes by address — rather than through the return value.
Strictly **additive**: the raw `extern "c"` / `-sys` call is unchanged, and the
two shipped wrappers (`ffi.checked` / `ffi.checked_code`) are untouched.

## The key difference from the errno conventions (why this is simple)

FFI-5's correctness crux is that `errno` is thread-local libc state
`zap_exitsyscall` clobbers, so `ffi.checked` must capture it with
`zap_errno_read()` in the instruction gap BETWEEN the raw C `call` and
`exitsyscall`. An out-param has **no such subtlety**: the status is written into
**caller-owned memory** — the address of a Zap local, a stack slot — which
`exitsyscall` never clobbers (it waits out a GC and may hand off the P, but it
touches neither the caller's stack nor its heap objects). So the whole failure
test runs AFTER `exitsyscall`: reload the slot, compare it to `ok`, and on
mismatch raise. There is nothing here that only the call-site lowering can do —
the status is already inspectable in plain Zap. A compiler form is therefore pure
**sugar**, and the only new design surface is *naming which argument is the
out-param*.

## Decision

### 1. Surface — `ffi.checked_out` + the `ffi.out(var)` marker

```zap
status: int32 = 0
data = ffi.checked_out(parse(src, ffi.out(status)), code=status, ok=0)
#   status != 0  ->  OSError "parse: error code <status>"
```

- **`ffi.out(var)`** marks which argument of the wrapped call is the out-param.
  An **`ffi.out` marker was chosen over a positional index** (`code_arg=2`):
  naming the variable is self-documenting and survives an argument reorder,
  whereas a brittle index silently points at the wrong argument after an edit.
  `var` must be a bare local of a fixed-width integer type (the status slot). In
  lowering, `ffi.out(var)` is the address of that slot, handed to C as the
  `int*`; it is valid ONLY as an argument of a `checked_out` wrapped call
  (ZAP5157 anywhere else).
- **`code=var`** (required) names the out-param variable whose status is read
  back and checked. In v1 it must be the SAME variable as the single `ffi.out`
  marker — redundant today, but it keeps the surface forward-compatible with an
  API that writes several out-params (a later version can let `code=` pick the
  status one) and makes the checked variable explicit at the call site.
- **`ok=N`** (an integer literal, default `0`) is the success code; any other
  out-param value is a failure.
- **`errno=true`** (a bool literal, default absent/false) maps the out-param code
  through the errno hierarchy (`ENOENT` → `FileNotFoundError`, else `OSError`,
  message `"<fn>: <strerror(code)>"`) via the shipped `zap_ffi_raise_errno` — the
  out-param code IS the errno here; no thread-local errno is read.
- **`strerror=fn`** renders the `OSError` message with a library's own domain
  text, exactly as `ffi.checked_code`'s hook (#2241): `fn` is a bare `extern "c"`
  `(int) -> cstr` mapper, called on the cold failure path through its own full
  FFI-0 boundary bracket (user-supplied → not assumed leaf), routed through
  `zap_ffi_raise_code_str`. `errno=true` and `strerror=` are mutually exclusive
  (ZAP5159) — two incompatible ways to render the same code.

On success the raw return value flows out unchanged (a `void`-returning
out-param API yields unit). The whole surface, like the rest of the C FFI, stays
**Experimental**; the spellings (`checked_out`/`out`/`code=`/`errno=`) are what
the maintainer may finalize at review.

### 2. Lowering — all post-`exitsyscall`, reusing #545's raise helpers

`FnLower::lower_extern_call_checked_out` emits:

```
call zap_entersyscall()
dest   = call <c>(args..., &status, ...)   ; &status = the ffi.out slot address
call zap_exitsyscall()                      ; may GC / hand off P — but NOT caller memory
; --- mutator ACTIVE again ---
code   = load *status                       ; the status C wrote, in caller memory
is_fail = (code != ok)                       ; a pure integer compare
if is_fail:
    errno=true   -> throwing_call zap_ffi_raise_errno(<fn>, code)
    strerror=fn  -> {enter; m = fn(code); exit}; throwing_call zap_ffi_raise_code_str(<fn>, code, m)
    else         -> throwing_call zap_ffi_raise_code(<fn>, code)
result = dest
```

No `zap_errno_read` is emitted on this path — the out-param is caller memory, not
thread-local errno. The slot captured before the boundary (and handed to C by the
`ffi.out` facet) is the SAME slot reloaded after it. The raise is a
`throwing_call` so an enclosing `with pin` / `try` unwinds. **No new runtime
symbol and no new exception type** — the three #545/#2241 raise helpers are
reused.

### 3. `ffi.out` is not seam-signatured; no grammar change

`ffi.out(...)` and `ffi.checked_out(...)` are ordinary module method-call
expressions, recognized structurally in the `ffi` facet (sema
`crates/sema/src/modules/ffi.rs`, lowering `crates/ir/src/lower/modules/ffi.rs`),
exactly as #545/#2241 wired `ffi.checked*` — so `crates/syntax/src/seam_sigs.rs`
and `GRAMMAR.ebnf` are NOT touched.

### 4. Diagnostics

`ZAP5157` (invalid `ffi.out(...)` marker — used outside a `checked_out`
out-param, a non-bare-local argument, or a non-integer out-param variable),
`ZAP5158` (invalid `ffi.checked_out(...)` surface — first argument not a direct
`extern "c"` call, a missing / duplicated `ffi.out` marker, a `code=` naming a
different variable, a missing `code=`, a non-literal `ok=`, a non-bool `errno=`,
or an unknown keyword), `ZAP5159` (`errno=true` combined with `strerror=`). A
malformed `strerror=` hook reuses `ZAP5155` (#2241): the validation is identical.

The sema `out` facet arm blesses an `ffi.out` marker only when its span was
recorded by an enclosing `checked_out` (an `ffi_out_spans` set populated before
the wrapped call is inferred); an unblessed `ffi.out` is a stray use (ZAP5157),
in a single pass.

## Deferred (real forks, not reflexive narrowing)

- **`errcheck=` on `checked_out`.** #2241's `errcheck=` is a predicate over the
  RETURN value; on an out-param form the return value carries data and the
  failure signal is the out-param code, so an `errcheck=` here would be a
  genuinely DIFFERENT contract (a predicate over the code) — a new semantic, not
  a reuse. Deferred to a design decision rather than guessed. `strerror=`, by
  contrast, composes cleanly (it decodes the same code) and is shipped.
- **Multiple out-params** (an API with more than one `int*` status). v1 is
  exactly one `ffi.out` marker; `code=` already names the checked one, so this is
  a backward-compatible future relaxation.
- **A programmatic `OSError.errno`/`.code` attribute** (Python parity, so a
  library wrapper can read the failing code without parsing the message) and a
  dedicated **`FFIError ⊂ OSError`** subtype stay maintainer-gated STABILITY
  hierarchy surface, as in #545/#2241.

## Validation

- **Host (no LLVM):** sema (`crates/sema/tests/ffi_checked_545.rs`) — the happy
  paths (default/explicit `ok=`, `errno=true`, `strerror=`, a `void` return, the
  raw return type flows), and the ZAP5157/5158/5159 (+ reused ZAP5155) negatives,
  exhaustively. ir (`crates/ir/tests/ffi_checked_545.rs`) — `checked_out` reads
  NO errno, reloads the out-param slot after `exitsyscall`, picks the right raise
  helper per convention (`zap_ffi_raise_code` / `_errno` / `_code_str`), brackets
  a `strerror=` mapper on the cold path, and raises as an `Invoke` inside a `try`.
- **zap-ci, BOTH collectors (gc-immix + gc-boehm):** the merged `ffi_errno`
  golden adds `out_code_fail` (nonzero status → OSError, no errno read),
  `out_code_ok` (status `== ok` → the raw return value 100 flows),
  `out_errno_eacces` / `out_errno_enoent` (`errno=true` maps the code 13/2 →
  OSError / FileNotFoundError) and `out_strerror` (the domain-text message). The
  test-only C shim `zap_ffitest_outparam_call` writes its status argument into the
  caller's `int*` and returns a fixed data value. Deterministic, no heap-byte
  assertions.

The C-FFI surface remains **Experimental**.
