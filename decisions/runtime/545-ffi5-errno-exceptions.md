---
title: C FFI errors to typed exceptions (FFI-5)
status: Proposed
issue: 545
pr:
date: 2026-12-01
domain: runtime
supersedes:
superseded-by:
---

# C FFI errors to typed exceptions (FFI-5)

**Status:** Proposed

FFI-5 of the C-FFI epic #539 (design `docs/design/c-ffi.md` §8 "Error handling",
§7 "Blocking calls & the scheduler", §11 "Safety"). It adds the **opt-in
safe-wrapper layer** that translates a C failure signal — `errno`, a NULL return,
or a returned error code — into a Zap typed exception. Builds on FFI-3 (#543, the
`zap_entersyscall; call <c>; zap_exitsyscall` boundary lowering) and FFI-4 (#544,
the `ffi.*` namespace). It is strictly **additive**: the raw `extern "c"` /
`-sys` call is unchanged and still returns the raw code unwrapped; the safe layer
is reached only where a caller writes `ffi.checked(...)` / `ffi.checked_code(...)`.

## The correctness crux

`errno` is thread-local libc state the C call sets. `zap_exitsyscall` (the FFI-0
boundary exit) **clobbers it**: it waits out an in-flight GC via
`zap_leave_blocking` (whose collector runs libc), and in its no-P rung it
context-swaps into the scheduler to run other coroutines. So the safe wrapper
MUST read `errno` in the instruction gap **between** the raw C `call` and
`zap_exitsyscall`. Reading it after `exitsyscall` is a bug. (os_fs's
`zap_sys_fail_errno` faces the trivial version of this — it reads `errno`
textually adjacent to a raw syscall with no bracket in between; FFI-5 is the
generated-boundary analogue of the same discipline.)

## Decision

### 1. errno capture — `zap_errno_read()` in the gap, checked path only

The checked lowering (`FnLower::lower_extern_call_checked`) emits:

```
call zap_entersyscall()
dest      = call <c>(args...)       ; the raw C call (a plain Call, never Invoke)
saved_err = call zap_errno_read()   ; i32 TLS read, in the gap, BEFORE exitsyscall
call zap_exitsyscall()              ; may GC / hand off the P / clobber TLS errno
; --- mutator ACTIVE again ---
is_fail = <sentinel test on dest>   ; pure int/pointer compare — calls no libc
if is_fail: throwing_call zap_ffi_raise_errno(<fn-name>, saved_err)  ; raises+unwinds
result = dest
```

The capture is **structural**: once `errno` is a captured SSA value, `exitsyscall`
cannot touch it. The raw C call returns on the same M (handoff happens only inside
`exitsyscall`), and `zap_errno_read` calls no libc that sets `errno`, so the
captured value is exactly what the C call set. `zap_errno_read` and
`zap_exitsyscall` are opaque external calls, so LLVM may not sink the errno load
past `exitsyscall`. The raise is a `throwing_call` (an `Invoke` inside a `try` /
`with pin`) so the boundary and any enclosing cleanup unwind correctly; it runs
AFTER `exitsyscall`, on an ACTIVE mutator, because allocating the message needs a
live P.

**This is NOT a change to the shipped FFI-3 boundary.** The raw unchecked
`lower_extern_call` keeps its exact three-instruction sequence (byte-identical
ZIR; the existing FFI-3 goldens are unchanged), and the `zap_entersyscall` /
`zap_exitsyscall` C runtime is untouched. The errno read + raise are emitted only
on the opt-in checked path. The alternative — capturing `errno` into a
per-coroutine `ffi.errno` slot on *every* extern call (CFFI style) — WAS rejected
because it would edit the shipped bare lowering and tax every raw call.

### 2. Surface — compiler-recognized `ffi.checked` / `ffi.checked_code`

Both wrap a SINGLE direct `extern "c"` call (the compiler must own the whole call
to inject the gap capture; a plain runtime helper would receive the result only
after `exitsyscall` had clobbered `errno`). They mirror the FFI-4
`ffi.on_finalize` intrinsic style, keeping the raw `-sys` call genuinely raw and
opt-in.

- `ffi.checked(<call> [, fails=N | fails_negative=true])` — errno convention.
  Default failure sentinel: a signed-int return fails on `-1`, a pointer
  (`cptr`/`cstr`) return on NULL; `fails=N`/`fails_negative=true` override it for
  an integer return. On failure, capture `errno` and raise the OSError family. On
  success, return the raw value — `errno` is never consulted.
- `ffi.checked_code(<call>, ok=N)` — returned-error-code convention. The integer
  return IS the code; raise when it is not `ok` (default `0`). No `errno` read, so
  this path keeps the bare bracket plus a post-`exitsyscall` compare.

Deferred (tracked in #2241 under epic #539): out-param errno / out-param code, an
arbitrary `errcheck`-style predicate, and auto-`strerror` for non-errno domains
(`gai_strerror`, `sqlite3_errstr`) — a library concern over `checked_code`.

The exact spelling (`checked`/`checked_code`, `fails=`/`fails_negative=`/`ok=`) is
**Experimental** surface the maintainer may finalize at review.

### 3. Exception mapping — reuse the shipped hierarchy

- errno convention → `ENOENT` → `FileNotFoundError`, every other errno →
  `OSError`; message `"<fn>: <strerror(errno)>"`. This is os_fs's
  `zap_sys_fail_errno` mapping, reused (replicated over the public
  `zap_panic_typed`, as os_fs's static helper is included later in the TU). No new
  type.
- returned-error-code convention → `OSError`, message `"<fn>: error code <rc>"`.
  **v1 deliberately does not mint a new `FFIError` type:** a new exception subtype
  is STABILITY-governed hierarchy surface, kept minimal while the C FFI surface is
  Experimental. `FFIError ⊂ OSError` is a strictly backward-compatible future add
  (`except OSError`/`except Exception` already catch these), minted only if a
  distinct `except FFIError` selector is demonstrated-needed — tracked in #2241.

### 4. Diagnostics

`ZAP5149` (checked argument is not a direct `extern "c"` call), `ZAP5150` (invalid
`ffi.checked` sentinel — `void`/float return, integer sentinel on a pointer
return, non-literal `fails=`, unknown kwarg), `ZAP5151` (invalid `ffi.checked_code`
— non-integer return, non-literal `ok=`, unknown kwarg), `ZAP5152` (`fails=` and
`fails_negative=` both given).

## Validation

- **Host (no LLVM):** sema `ffi_checked_545` (result typing + ZAP5149–5152) and ir
  `ffi_checked_545` (the ZIR gap: `zap_errno_read` sits between the C call and
  `exitsyscall`; `checked_code` reads no errno; the raw unchecked lowering is
  unchanged; the raise is an `Invoke` inside a `try`).
- **zap-ci, BOTH collectors (gc-immix + gc-boehm):** the `ffi_errno` golden
  exercises each convention end to end (ENOENT→FileNotFoundError,
  EACCES→OSError, NULL→FileNotFoundError, returned-code→OSError, the success path
  raises nothing). The no-clobber invariant's runtime half is the immix
  `gc.rs::immix_ffi_errno_capture_survives_clobber` self-test
  (`runtime._ffi_errno_capture_selftest`): a captured errno survives a
  deterministic post-capture clobber that models what `exitsyscall` can inflict.
  Goldens are deterministic with no heap-byte assertions.

The C-FFI surface remains **Experimental**.
