---
title: C FFI codegen boundary + GC contract (FFI-3)
status: Proposed
issue: 543
pr:
date: 2026-12-01
domain: runtime
supersedes:
superseded-by:
---

# C FFI codegen boundary + GC contract (FFI-3)

**Status:** Proposed

FFI-3 of the C-FFI epic #539 (design `docs/design/c-ffi.md` §2 "The GC contract",
§5 "memory ownership", §7 "blocking calls"). It makes an `extern "c"` function
**callable** and ships the GC-safety-critical core: the C-call boundary, the `pin`
primitive, and the rooted-handle API. Builds on FFI-0 (#540, the
`zap_entersyscall`/`zap_exitsyscall` P-handoff bracket), FFI-1 (#541, `extern`/
`link` surface) and FFI-2 (#542, the FFI type vocabulary + `@repr(c)`). It reuses
the moving-collector's existing mark-in-place carve-out (#120) and finalizers
(#92); the same source is therefore correct under precise-moving Immix and under
Boehm.

## Decision

### 1. The C-call boundary — route every `extern "c"` call through the FFI-0 bracket

An `extern "c"` function is bound callable under its **bare C name** (never
module-mangled; FFI-1 established extern names are global). A call to one lowers to
a **direct** C `call` wrapped in the FFI-0 GC-safe boundary bracket:

```
zap_entersyscall()        # GC-safe (BLOCKED) + P handoff-eligible; flushes the
<result> = c_fn(args…)     #   shadow stack so the last Zap frame is the root set
zap_exitsyscall()         # reacquire a P; rendezvous at a safepoint
```

`zap_enter_blocking` (which `entersyscall` layers on) flushes the shadow head and
marks the thread BLOCKED, so the collector's root set is the last Zap frame and C
frames are opaque (§2.2 **Rule 3**). Marking the M's P `_Psyscall` lets the monitor
hand it off, so a blocking C call does not stall the scheduler (§7). Under Boehm the
bracket is a no-op (signal-STW suspends the blocked thread directly), so the
lowering is correct under both collectors.

- **Why route *all* extern calls through the bracket in v1** (not a second,
  lighter GC-safe-only bracket): the real correctness axis is *bracketed (BLOCKED)*
  vs *unbracketed (ACTIVE)*, not two bracket flavours. Bracketed lets a collection
  run concurrently (objects may move → escaping pointers must be pinned, Rule 1)
  and enables handoff; unbracketed makes STW wait out the whole call (nothing moves,
  no pin needed) but a long/blocking call stalls all GC and the scheduler — the
  FFI-0 problem. "All bracketed" is the only safe default; it covers blocking
  libraries (§17 "all of them by default in v1"). A `@leaf`/`@nonblocking`
  opt-*out* (emit the raw `call` with no bracket, legal only for a guaranteed-short,
  non-allocating leaf call, where no-pin is then also sound) is a benchmarked
  **follow-up**.
- The raw C call is a plain `Call`, **not** a `throwing_call`: a C function cannot
  raise a Zap exception, so there is no unwind edge and `exitsyscall` is reached on
  the straight-line path. (A `with pin` / `try` lexically enclosing the call still
  turns any *other* raising Zap call in that region into an `Invoke` that unwinds
  through the pin/`__exit__` cleanup — the existing machinery. A future **raising**
  marshalling helper at the boundary, FFI-5, MUST be a `throwing_call`.)
- Arguments are evaluated and coerced to the declared C parameter types **before**
  entering the bracket, because after `entersyscall` the thread is BLOCKED and a
  concurrent collection may move any non-pinned object.
- **Signature vocabulary** is validated (`ZAP5145`): only scalars (fixed-width
  ints, `usize`, floats, `bool`, `char`, the `c_*` aliases), `cptr`/`cstr`/`cvoid`,
  and `@repr(c)` **by pointer** may cross. A Zap GC value or a `@repr(c)` struct
  **by value** is rejected (by-value aggregate C-ABI passing is the follow-up
  #2225). Codegen declares one external LLVM function per `extern` signature.

### 2. The `pin` primitive (§2.2 Rule 1, §5 "Zap → C short")

`with pin(buf) as p:` excludes a Zap heap buffer from the moving collector for the
block so its address can be handed to C; `p.ptr` (a `cptr[cvoid]`) and `p.len`
(`int64`) address its bytes. `Pin` is a prelude handle struct; the with-head is a
lowering intrinsic (a near-clone of the shipped `with arena(...)`, #553/D-0158):

- enter = `zap_ffi_pin(buf)` — records the payload in the **FFI pin table**;
- `p.ptr`/`p.len` = `zap_ffi_buf_ptr`/`zap_ffi_buf_len` over the `{int64 len; char
  data[]}` layout (`bytes`/`str`; `bytearray`/`array` marshalling is FFI-4);
- exit = `zap_ffi_unpin(buf)` on a `Cleanup::PinRelease`, which runs on **every**
  exit path — normal fall-through, exception unwind (landing pad), and structured
  early-exit — so an exception thrown inside the region unpins correctly with no
  bespoke unwind code. A non-pinnable operand is rejected (`ZAP5146`).

Pinning itself is "mark in place before evacuation" (#120): a GC root-fn
(`zap_ffi_mark_all`) registered in the collector's **pin-pass-first** phase marks
every pinned payload in place, so the evacuator never relocates it (Rule 1) and it
stays live. Nested/overlapping pins of one buffer are refcounted.

### 3. The rooted-handle API (§2.2 Rule 2, §5 "Zap → C retained" / "C owns")

A Zap pointer C retains across a safepoint is registered with `zap_ffi_root(obj)
-> id` and released with `zap_ffi_unroot(id)`. The SAME pin-pass root-fn marks each
rooted payload in place, which is both **keep-alive** (Rule 2) and **pin** (Rule 1)
— exactly what a C-held raw pointer needs (unlike the move-aware, append-only
`zap_groots`, which would relocate the object out from under C). Finalizer-based
release of a C resource (the §5 `Conn`→`PQfinish` pattern) reuses the shipped
ticket-#92 `zap_gc_register_finalizer`. The ergonomic Zap handle/auto-finalizer
surface is **FFI-4 (#544)**; FFI-3 ships the runtime primitives, proven by the
immix `gc.rs` self-tests.

**Backend split.** The pin/root tables are fixed-capacity static arrays. Under
precise Immix the root-fn pins their payloads in place each cycle; under Boehm
(non-moving, conservative) the static arrays are data the collector already scans,
so nothing moves and nothing is prematurely freed, and the root-fn is never called.
Table overflow (> 1024 live pins/handles in v1) raises `MemoryError`; a dynamic
table is FFI-4.

## Scope / what this does NOT do

- No general `source`/`system`/`static` link driver — that is FFI-7 (#549). The
  runnable end-to-end proof uses test-only C shims compiled into the runtime
  (`zap_ffitest_*`), exercised by the `tests/golden/ffi_boundary` golden (both
  collectors) and the immix `gc.rs` handle/finalizer self-tests.
- No `str`→`cstr` / slice marshalling, no handle/wrapper ergonomics, no `cfn`
  callbacks — FFI-4 (#544) / FFI-6 (#546).
- No by-value `@repr(c)` aggregate passing — follow-up #2225.

## Validation

Host `cargo test` covers the front end (extern-callable binding, `with pin`
lowering shape incl. unwind unpin, the ZAP5145/5146 diagnostics). The GC-safety
core — the boundary bracket, a pinned buffer surviving evacuation, a rooted handle
surviving GC, finalizer-once, exception-across-pin unpin, blocking-call handoff —
is LLVM codegen + C runtime and runs on the zap-ci LLVM-18 box under **both**
collectors and under ASan (the ASan CI lane was added later in FFI-9, #549; local
Docker/LLVM down; CI/zap-ci is the sole gate for
those). No golden asserts exact heap-byte counts.
