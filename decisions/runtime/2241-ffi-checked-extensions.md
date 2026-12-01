---
title: C FFI ffi.checked extensions — errcheck predicate & strerror hook (FFI-5 follow-up)
status: Proposed
issue: 2241
pr:
date: 2026-12-01
domain: runtime
supersedes:
superseded-by:
---

# C FFI `ffi.checked` extensions — `errcheck=` predicate & `strerror=` hook

**Status:** Proposed

FFI-5 follow-up of the C-FFI epic #539 (design `docs/design/c-ffi.md` §8),
building on FFI-5 (#545, `decisions/runtime/545-ffi5-errno-exceptions.md`). Two
opt-in extensions of the shipped `ffi.checked` / `ffi.checked_code` structural
intrinsics. Strictly **additive**: the raw `extern "c"` / `-sys` call is
unchanged, and an unextended `ffi.checked(...)` / `ffi.checked_code(...)` lowers
byte-identically to #545.

## The invariant these must not break

FFI-5's correctness crux is that `errno` is captured by `zap_errno_read()` in the
instruction gap BETWEEN the raw C `call` and `zap_exitsyscall` (exitsyscall waits
out a GC and may hand off the P / context-swap the scheduler, clobbering
thread-local errno). **Both extensions act only in the post-`exitsyscall`
region** and therefore cannot disturb the gap capture:

- `errcheck=` replaces only the failure TEST (the sentinel compare), which already
  ran after `exitsyscall`. The predicate is a Zap call on the ACTIVE mutator (a P
  is held again), on the raw return value; the errno it will use for the message
  was already captured in the gap above it.
- `strerror=` acts only on the already-failed path, after `exitsyscall`, decoding
  the returned code into the message.

A host ZIR golden (`crates/ir/tests/ffi_checked_545.rs`) pins both orderings: the
`zap_errno_read` stays between the C call and `exitsyscall`, and the predicate /
strerror calls are emitted after `exitsyscall`.

## Decision

### 1. `errcheck=` — a user failure predicate (`ffi.checked`)

`ffi.checked(call, errcheck=pred)` where `pred` is a **bare reference to a
top-level `def`** taking one parameter that accepts the wrapped call's return type
and returning `bool`. A bare top-level name captures nothing, so the predicate is
non-capturing by construction — mirroring the ZAP5149 "argument must be a DIRECT
call" discipline, and keeping the call-site statically analyzable (the lowering
emits a direct call to the named function). A lambda, a local variable, a method,
or an `extern "c"` function is rejected (ZAP5153).

`errcheck=` supplies the complete failure test and so is **mutually exclusive**
with `fails=` / `fails_negative=` (ZAP5154). The errno convention is otherwise
unchanged: the gap errno capture, and the `zap_ffi_raise_errno` OSError-family
raise (`ENOENT` → `FileNotFoundError`, else `OSError`), are exactly #545's.

Lowering: after `exitsyscall`, `is_fail = call pred(dest)` (the raw return value,
coerced to the predicate's parameter type) replaces the sentinel compare; it is a
`throwing_call` so it unwinds an enclosing `try` / `with pin`.

A Zap `def` (not a `cfn`) was chosen so the failure test is written in Zap; a C
predicate would add nothing and would itself be a boundary call. v1 keeps the
existing return-type gate (ZAP5150): the wrapped call must return an integer or a
pointer, so `errcheck=` applies to those returns.

### 2. `strerror=` — a non-errno domain message hook (`ffi.checked_code`)

`ffi.checked_code(call, ok=N, strerror=fn)` where `fn` is a **bare reference to a
declared `extern "c"` function** with signature `(int) -> cstr` (ZAP5155 on a
Zap function, a wrong arity, a non-integer argument, or a non-`cstr` return). On
the cold failure path, after the wrapped call's `exitsyscall`, the lowering calls
`fn(code)` **through the full FFI-0 boundary bracket** (`entersyscall; call fn;
exitsyscall`), exactly like any other extern call, and passes the resulting C
string to a new runtime helper `zap_ffi_raise_code_str(op, rc, dom)`, which
formats `"<fn>: <dom>"` (falling back to `"<fn>: error code <rc>"` on a NULL
mapping). Still raises **`OSError`** — no new type.

**Why bracketed, not a leaf.** The mapper is USER-SUPPLIED; sema cannot verify it
is actually non-blocking / leaf / GC-safe, so treating it as a leaf would be an
unsound shortcut. Bracketing it is always sound. The cost is irrelevant here (we
are already raising — a cold path), and `checked_code` holds no errno to preserve,
so the extra `exitsyscall` is harmless. (These library `strerror` mappers —
`gai_strerror` / `sqlite3_errstr` / `curl_easy_strerror` / `zError` — are in fact
pure table lookups, but the lowering does not rely on that.)

**Compiler kwarg vs library-level.** A clean library-level wrapper would need the
failing code programmatically, but #545 keeps the code only in the OSError
*message string*; exposing it would require an `OSError.code`/`.errno` attribute,
which is STABILITY-governed hierarchy surface. The compiler kwarg is
self-contained, produces the right message directly, and touches no hierarchy, so
it was preferred for v1. (A programmatic `OSError.errno` for Python parity remains
a worthwhile separate follow-up for the maintainer's hierarchy sign-off.)

### 3. Diagnostics

`ZAP5153` (invalid `errcheck=` predicate), `ZAP5154` (`errcheck=` combined with a
built-in sentinel), `ZAP5155` (invalid `strerror=` hook).

### 4. Structural, not seam-signatured

Both kwargs are recognized structurally in the `ffi` facet (sema
`crates/sema/src/modules/ffi.rs`, lowering `crates/ir/src/lower/modules/ffi.rs`),
exactly as #545 wired `ffi.checked` — so `crates/syntax/src/seam_sigs.rs` is NOT
touched.

## Deferred (tracked, not built here)

- **Out-param errno / error code** (tracked as #2244). A status reported through
  an `int*` argument rather than the return value. Deferred to a narrow sub-issue
  (`ffi.checked_out(…, code=ffi.out(var), ok=0)` sketch therein): genuinely
  out-param-only APIs are rare (common ones also return the code →
  `ffi.checked_code` covers them), an out-param lives in caller-owned memory that
  `exitsyscall` never clobbers (so no gap subtlety forces compiler involvement —
  it is already inspectable in plain Zap), and naming the out-param argument is a
  further design surface not justified by current demand.
- **`FFIError ⊂ OSError`.** No `except FFIError` selector need surfaced:
  `errcheck=` still raises the errno family and `strerror=` only improves the
  `OSError` message. Reuse `OSError`; minting a subtype stays maintainer-gated.

## Validation

- **Host (no LLVM):** sema (`crates/sema/tests/ffi_checked_545.rs`) — `errcheck=`
  / `strerror=` type-check, result type = the raw return, and ZAP5153/5154/5155
  negatives. ir (`crates/ir/tests/ffi_checked_545.rs`) — the errno read STILL sits
  between the C call and `exitsyscall`; the predicate / strerror calls are emitted
  after `exitsyscall`; the strerror raise routes through `zap_ffi_raise_code_str`
  (not the bare helper); the raise is a `throwing_call`.
- **zap-ci, BOTH collectors (gc-immix + gc-boehm):** the merged `ffi_errno`
  golden adds `errcheck_fail` (predicate fires on return==7, EACCES → OSError via
  the gap-captured errno), `errcheck_success` (a return of `-1`, the default
  sentinel, does NOT raise because the predicate reports success — proving the
  predicate fully replaces the built-in sentinel), and `strerror_fail` (the raised
  OSError message carries the mapper's domain text). Deterministic, no heap-byte
  assertions.

The C-FFI surface remains **Experimental**.

## Spelling is Experimental

`errcheck=` / `strerror=`, and the rule that each names a bare top-level `def` /
`extern "c"` function, are Experimental surface the maintainer may finalize at
review.
