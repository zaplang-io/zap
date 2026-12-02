---
title: C FFI callbacks C→Zap (FFI-6)
status: Proposed
issue: 546
pr:
date: 2026-12-02
domain: runtime
supersedes:
superseded-by:
---

# C FFI callbacks C→Zap (FFI-6)

**Status:** Proposed

FFI-6 of the C-FFI epic #539 (design `docs/design/c-ffi.md` §6 "Callbacks", §7
"Blocking calls & the scheduler", §11 "Safety"). It lets a non-capturing Zap
function be handed to a C library as a callback (`cfn`), carries a Zap object
through C's conventional `void*` userdata as a rooted handle, and makes the
callback body re-enter the GC world safely — including when C invokes it on a
thread the runtime spawned nothing of. Builds on FFI-3 (#543, the
`zap_entersyscall; call <c>; zap_exitsyscall` boundary) and FFI-4 (#544, the
`ffi.root` generation-tagged handle table). The surface is **Experimental**.

## The correctness crux

A C callback is the FFI-3 Zap→C boundary **run in reverse**. Three facts from the
shipped runtime decide the design:

1. A Zap fn value (I#163) is a GC-managed fat closure record `{code_ptr,
   captures…}`; a C function pointer is a bare code address. They are physically
   and semantically different, so a `cfn` must lower to a bare `Ty::CPtr`
   (GC-transparent), never a `Ty::Func`.
2. The user's Zap `def` cannot be handed to C directly: it assumes it runs on a
   thread the collector already knows, polling safepoints with a live shadow
   stack, and a Zap exception must not unwind into a C frame. So the address given
   to C is a **synthesized C-ABI reverse-boundary trampoline**, not the `def`.
3. Under precise Immix the reverse-boundary primitive already exists: the **main
   thread** is a `cur_m == NULL` registered mutator whose flushed shadow head the
   collector reads — exactly the shape a C-spawned callback thread needs.
   `zap_mutator_register` is idempotent; `zap_enter_blocking`/`zap_leave_blocking`
   toggle GC-safety. The only genuinely new runtime is the Boehm-side registration
   of a foreign thread and its teardown at thread exit.

## Decision

### 1. `cfn` type — a distinct FFI type, strictly disjoint from a fn value

`cfn[(A, B) -> R]` is a new sema type `Ty::CFn(FnSig)`, modeled beside
`cptr`/`cstr`/`cvoid` and lowering to the single raw `Ty::CPtr` (excluded from
`is_ptr`). It is **strictly disjoint** from the I#163 fn value `Ty::Func`:
`assignable` rejects every `cfn`↔`Func` pairing in both directions (a guard placed
BEFORE the permissive `Ty::Func` wildcard, which would otherwise leak one through),
and a `cfn` is assignable only to a structurally identical `cfn`. A `cfn` never
participates in the closure-record model. The spelling is the `fn`-less arrow form
`(A, B) -> R` (the parser accepts it in a bracketed type position; `zap fmt`
renders a `cfn`'s inner signature without the `fn` prefix, so `cfn[(A,B)->R]` is
canonical while a standalone `fn(...)` value annotation keeps its `fn`).

### 2. Coercion — a bare top-level `def` or an `extern` name only

The only values coercible to a `cfn` are a **bare reference to a top-level `def`**
(non-capturing by construction — the same discipline FFI-5's `errcheck=` enforces)
and an **`extern "c"` function's own address**. A `lambda`, a local closure
variable, a bound method, or any other expression is rejected (ZAP5160). A bare
`def`/`extern` whose signature does not match the `cfn` target — different arity,
parameter type, or return — is rejected (ZAP5161), since the trampoline is emitted
to a fixed C ABI. The `cfn`'s own callback signature must itself be C-ABI (ZAP5161).

Lowering: for a Zap `def`, a synthesized `<f>$cfn` C-ABI trampoline (memoized once
per `def`) whose ADDRESS is handed to C; for an `extern` name, the raw symbol
address (no trampoline — it is already a C function). **This does not touch the
I#163 fn-value model** — the trampoline is a new generated-function kind beside the
`$fnval` wrapper, and a `cfn` is never widened to a `Func`.

### 3. Userdata — a rooted handle id token, recovered with `ffi.from_handle`

A Zap object C holds across a callback is handed over as its FFI-4 rooted handle
**id** (`h._id`, an `int64` — generation-tagged, so the object may be collected
only via `release`). The token crosses C's `void*` userdata as an `int64`
(ABI-compatible with `void*` on LP64). Inside the callback,
`ffi.from_handle(token) -> T` recovers it via the read-only `zap_ffi_deref`, which
**validates the generation tag** and raises a catchable `ValueError` on a stale,
released, or reused-slot id — so a stale token never reads the slot's new occupant
(the "type-confused read" the generation tag exists to prevent). The result is
typed by the binding (`Box b = ffi.from_handle(tok)`); the FFI layer is unsafe
(§11), so the static `T` is the programmer's assertion.

### 4. Reverse-boundary GC re-entry — the trampoline brackets its body

`<f>$cfn` wraps the user call:

```
zap_ffi_cb_enter()           ; register this (possibly C-spawned) thread as a GC
                             ; mutator + become ACTIVE, BEFORE any Zap heap access
r = invoke f(args…) unwind lp
zap_ffi_cb_leave()           ; flush roots, mark GC-safe, return to C
ret r
lp: landingpad; zap_ffi_cb_abort(); unreachable
```

- `zap_ffi_cb_enter`: under Immix, if the thread is not a registered mutator
  (`zap_mutator_registered()` is false — a thread C spawned itself) it
  `zap_mutator_register()`s it (idempotent) and arms a pthread-TSD destructor;
  then `zap_leave_blocking()` makes it ACTIVE (on the synchronous same-M path this
  flips back the state `zap_entersyscall` left BLOCKED). Under Boehm it
  `GC_register_my_thread`s a never-seen thread so the signal-based STW scans its
  stack and `GC_malloc` is legal; a `GC_DUPLICATE` (a real M) is left untouched.
- `zap_ffi_cb_leave`: `zap_enter_blocking()` (Immix) marks the thread GC-safe on
  the way back to C; it does **not** unregister (a repeat callback reuses the
  registration).
- The pthread-TSD destructor unregisters a foreign thread at thread exit
  (`zap_mutator_unregister` / `GC_unregister_my_thread`), only for threads the
  callback path registered — never a real M.

This changes the shipped collector thread model only by **adding** a path for
threads it has never seen; existing threads (worker Ms, main, dedicated, netpoller,
daemon) are untouched.

**v1 simplifications (explicit limitations, also in §6 / STABILITY):**
(i) **no forced P reacquire** — a callback runs as a bare registered mutator
(allocation uses the per-thread bump buffer, not a scheduler P), exactly like the
main thread; (ii) an **uncaught Zap exception aborts** (`zap_ffi_cb_abort`) — it
cannot unwind across the C frame. A C-error-return sentinel is the follow-up #FFI-6b.

### 5. Diagnostics

Fresh codes `ZAP5160` (invalid `cfn` coercion — not a bare top-level def / extern
name), `ZAP5161` (malformed `cfn` type, non-C-ABI callback signature, or a
coerced `def` whose signature mismatches the target), `ZAP5162` (invalid
`ffi.from_handle` use). (`ZAP5157`–`ZAP5159` were taken by #2244; `5160` is the
next free code.)

## Validation

CI is the sole gate (local LLVM/Docker down). Host (no LLVM): the sema type +
coercion + diagnostics (`crates/sema/tests/ffi_callbacks_546.rs`), the `cfn`/`Func`
disjointness (`zapc_sema_types` unit test), the `$cfn` trampoline + `from_handle`
lowering shape (`crates/ir/tests/ffi_callbacks_546.rs`), and the fmt canonical form
(`zapc_fmt`). Runtime (CI, gc-immix + gc-boehm; ASan lane from FFI-9, #549): the merged golden
`tests/golden/ffi_cb.zap` exercises a synchronous callback, the userdata
round-trip, a **C-spawned-thread** callback (raw `pthread_create`), a C-spawned
callback that allocates and forces collections while holding fresh roots (then a
post-join collection on main — a clean finish proves the thread-exit destructor
unregistered the foreign thread), and a stale-handle catchable error.

## Deferred (tracked follow-ups under #539)

- **FFI-6a** — capturing-closure trampolines (a per-closure C-ABI thunk recovering
  the env). §6 scopes this to "Later".
- **FFI-6b** — mapping an uncaught callback exception to a C error-return sentinel
  (needs per-binding "which return value is the error" metadata).
