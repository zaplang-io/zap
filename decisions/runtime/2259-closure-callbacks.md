---
title: C FFI capturing-closure callbacks (FFI-6a)
status: Proposed
issue: 2259
pr:
date: 2026-12-04
domain: runtime
supersedes:
superseded-by:
---

# C FFI capturing-closure callbacks (FFI-6a)

**Status:** Proposed

A follow-up of FFI-6 (#546, epic #539; design `docs/design/c-ffi.md` §6
"Callbacks"). FFI-6 ships **non-capturing** `cfn` callbacks: a bare top-level
`def` coerces to a `cfn` through a synthesized C-ABI reverse-boundary trampoline
`<f>$cfn`, with state carried through C's `void* userdata` as an `ffi.root` handle.
A `lambda` / local closure value was rejected (`ZAP5160`) because a C function
pointer is a bare code address while a Zap closure (I#163) is a fat
`{code_ptr, captures…}` heap record C cannot carry. FFI-6a lets a capturing closure
become a `cfn` by carrying its environment across the boundary through a rooted
handle recovered inside a per-coercion-site thunk. The surface stays
**Experimental**.

## Decision

### 1. Surface — a `lambda` / local `fn` value coerces to a matching `cfn`

Sema (`check_cfn_arg`, `crates/sema/src/lib.rs`) is relaxed so a closure VALUE
whose signature matches the `cfn[(A,B)->R]` coerces:

```zap
extern "c":
    def set_cb(cfn[(int64) -> int64] cb) -> cvoid

def main():
    int64 base = 1000
    set_cb(lambda n: n + base)        # `base` is captured and crosses the boundary
```

- A **`lambda`** is untyped on the surface (sema infers `Unknown`; it is typed from
  the expected signature only in lowering), so only its **arity** is checked at the
  coercion site — a wrong arity is `ZAP5161`, like a mismatched bare `def`.
- A **local `fn(...) -> ...` value** (`Ty::Func`) coerces iff its signature matches
  exactly (`fn_sigs_compatible`); a mismatch is `ZAP5161`.
- A **local of any other type** (not a function value) is `ZAP5160`; a **bound
  method** and any non-`Name`/non-`Lambda` expression remain `ZAP5160`.
- A capturing closure never combines with the FFI-6b `ffi.callback(…, on_uncaught=)`
  sentinel in v1 (that stays a bare-`def` feature; a wrapped closure is rejected as
  before). A closure callback keeps the FFI-6 **abort-on-uncaught** default.

`cfn` stays **strictly disjoint** from `Ty::Func` (D-0067): C receives only the
thunk's bare C-ABI address, never a closure record. A matching fn VALUE is now an
admissible SOURCE for the coercion, but no `cfn`↔`Func` conversion exists.

### 2. Mechanism — a per-coercion-site rooted slot + thunk

The maintainer approved the per-site rooted-slot mechanism over the alternatives
(§ Alternatives). Each closure-valued `cfn` argument is a compile-time SITE `K`
(`crates/ir/src/lower/fnvalues.rs`, `emit_closure_cfn_site` /
`make_closure_cfn_thunk`):

- a module-global `int64` slot `__zap_cfn_slot<K>` holding the live closure's
  rooted handle id — an ordinary scalar, **never** a GC root (the closure is kept
  alive by the FFI root table, which the collector marks);
- a synthesized per-site C-ABI thunk `__zap_cfn_site<K>` whose address is handed to
  C.

At the SITE, in the GC-ACTIVE caller:

```
old = load slotK                 ; previous handle (0 on first use)
zap_ffi_unroot(old)              ; release it (a safe no-op when old == 0)
h   = zap_ffi_root(closure)      ; root the closure BEFORE C can call it
store slotK = h
&__zap_cfn_site<K>               ; the bare C-ABI address handed to C
```

The THUNK is the FFI-6 reverse boundary with the static callee replaced by the live
closure the slot names:

```
zap_ffi_cb_enter()               ; register this (possibly C-spawned) thread FIRST
h   = load slotK
clo = zap_ffi_deref(h)           ; the rooted closure record (Ty::Func)
r   = invoke clo(args…) unwind lp ; call the closure (reloads captures)
zap_ffi_cb_leave()               ; mark GC-safe on the way back to C
ret r
lp: landingpad; zap_ffi_cb_abort(); unreachable
```

`zap_ffi_deref` is a plain (non-throwing) call here: the site stores a valid handle
immediately before handing C the address and keeps it valid for the slot's
lifetime, so the deref never hits the stale/released error path (a user-token
`ffi.from_handle` stays a throwing call). The closure call is an invoke so an
uncaught raise lands at `lp` (abort), never unwinding into the C caller's frame.

**No new runtime C symbol and no new IR instruction.** The mechanism reuses the
shipped `zap_ffi_root` / `zap_ffi_deref` / `zap_ffi_unroot` (FFI-4), the
`zap_ffi_cb_enter` / `zap_ffi_cb_leave` / `zap_ffi_cb_abort` reverse boundary
(FFI-6), the `GlobalAddr` module-global slot, and the `CallClosure` closure-call
path (I#163). This is an `ffi`-facet structural intrinsic, not seam-signatured — no
`seam_sigs.rs` change.

### 3. GC soundness (the load-bearing part)

- The closure is **rooted before** the thunk address can reach C, so its captured
  environment survives a collection — the FFI root table is scanned by
  `zap_gc_mark`, exactly as for a `ffi.from_handle` userdata object.
- `zap_ffi_cb_enter` is the thunk's FIRST statement, before any Zap heap access, so
  a callback fired on a thread C spawned (never seen by the collector) is registered
  as a mutator under both collectors before it touches the heap.
- The closure invoke uses the exception edge (invoke + landing pad), never a plain
  call.
- The deref'd closure pointer is a `Ty::Func` SSA temp (a traced root in the thunk)
  and is also in the FFI root table, so a collection during the closure body cannot
  reclaim or lose it.

### 4. Documented limitations (Experimental surface)

1. **One live closure per coercion site.** Re-coercing the same site (registering in
   a loop) releases the prior handle and keeps only the **last**. Register-and-keep-
   **many** users want the non-capturing `def` + `ffi.root(userdata)` pattern (§6),
   or a future bounded-pool / libffi design.
2. **A bounded inert handle leak** — one per site that is never re-coerced, held
   until process exit. Bounded (one per site), never unbounded.

Both are acceptable for the acceptance scope: synchronous and C-spawned-thread
callbacks that complete.

## Alternatives (rejected for v1)

- **Bounded free-list pool + a releasable handle surface** — needs a surface change
  so the user can release the registration (changes the `install(cb)` spelling).
- **Surface-marked userdata param** `cfn[(A, @userdata) -> R]` auto-threading the
  env through C's own userdata channel — sound, reentrant, leak-free, but a `cfn`
  type-surface change.
- **libffi per-instance closures** — the most general, but a new native dependency.

## Validation

CI is the sole gate (local LLVM/Docker down — Docker kernel-panics the host).
Host (no LLVM): the sema coercion — a matching `lambda` / capturing `lambda` /
matching local fn value coerces, a wrong-arity lambda, a mismatched-signature local
fn value, and a non-function local are rejected (`ZAP5160`/`ZAP5161`)
(`crates/sema/tests/ffi_callbacks_546.rs`); the lowering shape — the site roots the
closure (release-prior-then-root) and hands C the per-site thunk address, and the
thunk is `cb_enter → deref → CallClosure(unwind) → cb_leave` with an abort pad, with
a distinct slot + thunk per site (`crates/ir/tests/ffi_callbacks_546.rs`). Runtime
(CI, gc-immix + gc-boehm; ASan lane from FFI-9, #549): the merged golden
`tests/golden/ffi_cb.zap` gains `capture_sync` (a free int across a synchronous
callback), `capture_gc` (a capturing closure whose body forces a collection, then
reads a captured heap object back intact), and `capture_spawn` (a capturing closure
fired on a C-spawned thread that churns and reads a captured int) — deterministic
under both collectors.

## Deferred / related

- Register-and-keep-many (an event-loop registry of distinct closures) — the pool /
  userdata-surface / libffi designs above; out of v1.
- Surfacing an uncaught closure-callback exception to C (the FFI-6b sentinel for a
  closure) — a future extension; v1 keeps the abort default.
