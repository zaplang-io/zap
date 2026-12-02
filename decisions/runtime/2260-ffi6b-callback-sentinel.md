---
title: C FFI callback error-return sentinel (FFI-6b)
status: Proposed
issue: 2260
pr:
date: 2026-12-02
domain: runtime
supersedes:
superseded-by:
---

# C FFI callback error-return sentinel (FFI-6b)

**Status:** Proposed

A follow-up of FFI-6 (#546, epic #539; design `docs/design/c-ffi.md` §6
"Callbacks"). FFI-6 v1 **aborts** the process when an uncaught Zap exception
reaches a C callback boundary (`zap_ffi_cb_abort`): safe — the exception cannot
unwind across the C caller's frame — but blunt, the C library never observes the
failure. FFI-6b lets the author declare, per coercion, a value the synthesized
trampoline returns to C on an uncaught exception instead of aborting, so the C
library's own error path runs and the program continues. The surface stays
**Experimental**.

## Decision

### 1. Surface — a coercion-site wrapper `ffi.callback(f, on_uncaught=<lit>)`

The sentinel is declared where the callback crosses INTO C — the `cfn` coercion
site — mirroring FFI-5's call-site `ffi.checked(call, fails=<lit>)`:

```zap
extern "c":
    def install(cfn[(c_int) -> c_int] cb) -> cvoid

install(ffi.callback(on_event, on_uncaught=-1))   # raise → return -1 to C, no abort
```

`ffi.callback` is a structural `ffi.*` form (no `seam_sigs.rs` change) recognized
ONLY where a `cfn` is expected: it unwraps to the inner bare callback name plus the
sentinel. It is **not** an attribute on the `cfn` type (the same type is reused
across externs with different error conventions) nor a decorator on the `def` (one
`def` may be installed into two APIs with different conventions); the coercion site
is the one place that knows both the callback and the target's return type.

A bare name (no wrapper) keeps the FFI-6 abort default, unchanged. `ffi.callback`
means precisely "swallow the uncaught exception and return a sentinel instead of
aborting".

### 2. Sentinel typing — matched to the `cfn` return, compile-time literal

Validated at the coercion site against the target `cfn`'s return type (`ZAP5169`):

- **integer return** → `on_uncaught=<integer literal>` (required; any value —
  `-1` is conventional, not mandated);
- **pointer return** (`cptr`/`cstr`) → `on_uncaught=0` (NULL; required; only `0`);
- **`void`/`cvoid` return** → `on_uncaught` **omitted** (there is nothing to
  return; `ffi.callback(f)` alone requests the swallow);
- any **other** return (float, bool, struct) has no sentinel form — `ZAP5169`
  advises catching the exception inside the callback.

The sentinel must be a compile-time literal (the trampoline bakes it in as a
constant). A sentinel on an `extern "c"` callback is rejected (`ZAP5169`): raw C
has no Zap trampoline and cannot raise a Zap exception.

### 3. Semantics — catch at the existing landing pad, swallow, return

The synthesized trampoline gains a sentinel variant, memoized per `(def, sentinel)`
(the wrapper name encodes the sentinel, so a `def` used both bare and with a
sentinel gets distinct trampolines and the bare one stays byte-identical to
FFI-6). The landing pad changes from `zap_ffi_cb_abort(); unreachable` to the
coroutine-uncaught pattern already in the tree (`crates/codegen/src/lib.rs`
≈8052–8067):

```
lp:
  landingpad                 ; begin_catch — consume the in-flight unwind (unchanged)
  zap_eh_end_catch()         ; balance __cxa_begin_catch (the caught exception is dropped)
  zap_ffi_cb_leave()         ; reverse boundary OUT — mark GC-safe (REUSED, critical)
  ret <const sentinel>       ; IConst / NullConst, or no value for a void callback
```

- **Swallow silently in v1.** The caught exception object is dropped (GC-collected);
  it is **not** stashed for later retrieval and **not** logged. The sentinel IS the
  signal — the C library's error path takes over. Surfacing the swallowed exception
  (a per-thread "last callback error" slot + a retrieval API, or a debug-env log) is
  a deliberate future option, recorded here so the silent drop is a documented
  choice, not an oversight.
- **`zap_ffi_cb_leave` runs on the exception edge** — the one subtlety. We return to
  C normally, so the thread must be marked GC-safe first, exactly as on the normal
  return edge. This is a REUSE of the shipped helper.
- **GC re-entry is untouched.** `zap_ffi_cb_enter`, the foreign-thread registration,
  and the thread-exit destructor are unchanged; FFI-6b is purely the landing-pad
  tail. No new runtime C symbol (`zap_eh_end_catch` / `zap_ffi_cb_leave` both
  shipped); `zap_ffi_cb_abort` remains for the default (no-sentinel) callback.

### 4. Diagnostics

Fresh code `ZAP5169` (invalid callback error sentinel — type-incompatible,
non-literal, missing, surplus, or on an extern callback). (`ZAP5167`/`5168` were
taken by FFI-8 #2266; `5169` is the next free code.)

## Validation

CI is the sole gate (local LLVM/Docker down). Host (no LLVM): the sentinel sema
check across int/pointer/void returns + the `ZAP5169` negatives
(`crates/sema/tests/ffi_callback_sentinel_2260.rs`); the sentinel trampoline
lowering shape — a distinct per-`(def, sentinel)` trampoline whose landing pad does
`zap_eh_end_catch → zap_ffi_cb_leave → ret <sentinel>` and NOT `zap_ffi_cb_abort`,
while a bare-name coercion keeps the abort pad
(`crates/ir/tests/ffi_callback_sentinel_2260.rs`). Runtime (CI, gc-immix +
gc-boehm; ASan lane from FFI-9, #549): the merged golden `tests/golden/ffi_cb_sentinel.zap` — a callback
that raises returns the `-1` sentinel to a C shim (synchronous and on a C-spawned
thread), the program continues past it and allocates/churns cleanly, and a
non-raising wrapped callback returns its normal value.

## Deferred / related

- **FFI-6a** (#2259) — capturing-closure callbacks — is deferred separately; its
  closure trampoline will reuse this sentinel-aware landing-pad tail for free.
- Surfacing the swallowed exception (stash / log / retrieve) is a possible future
  extension (see §3); v1 drops it silently.
