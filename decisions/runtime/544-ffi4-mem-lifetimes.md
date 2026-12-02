---
title: C FFI memory & lifetimes (FFI-4)
status: Proposed
issue: 544
pr:
date: 2026-12-01
domain: runtime
supersedes:
superseded-by:
---

# C FFI memory & lifetimes (FFI-4)

**Status:** Proposed

FFI-4 of the C-FFI epic #539 (design `docs/design/c-ffi.md` §5 "Memory ownership &
lifetimes"). It builds the user-facing memory/lifetime surface on top of the
GC-safety-critical runtime FFI-3 (#543) already shipped: the FFI-3 pin table, the
releasable root table, the mark-in-place carve-out (#120), and the #92 finalizer.
The same source is correct under precise-moving Immix and under Boehm.

## Decision

### A. Scope — one PR, four capabilities

FFI-4 ships as ONE PR (not carved into sub-issues): a releasable rooted+pinned
**handle**, a **finalizer**-backed C-resource release, an **atomic-leaf** buffer,
and **cstr marshalling**. They share one runtime-helper block, one ADR, and one
golden harness, so splitting would quadruple CI for non-independent work. The
runtime GC core already existed (FFI-3), so the whole is **L**, not XL.

### B. Releasable rooted handle — dynamic, generation-tagged root table

FFI-3 already shipped a **releasable** FFI root table (`zap_ffi_root(obj) -> id` /
`zap_ffi_unroot(id)`), distinct from the append-only `zap_groots`. FFI-4 makes it
**fit for retained handles**:

- **Dynamically grown.** The fixed 1024-slot array becomes a `realloc`-grown table
  (retained handles can be numerous and long-lived — a connection pool, per-resource
  back-references). Growth happens under `zap_ffi_mu` on an active mutator outside
  any safepoint; the STW pin-pass root-fn takes the same lock, so a grow can never
  race a scan. The pin table stays fixed + refcounted (pins are short-lived,
  block-scoped).
- **Generation-tagged ids.** A slot stores `{obj, gen}`; an id packs `(index+1,
  gen)`. `unroot` clears a slot only when the id's generation still matches, then
  bumps the generation — so that id can never match again. This closes the
  reused-slot UAF: a STALE id (whose slot was released and handed to a later
  `root`) or a DOUBLE release is a safe no-op that never frees the slot's current
  occupant. (`gen` is 32-bit; wrap needs 2^32 releases of one slot — noted, not
  guarded.) Correct under (STW) collection by the lock-ordering + the tag; there is
  no truly concurrent collect today.

**Surface.** `ffi.root(obj) -> Handle` roots+pins `obj` and wraps the id in the
prelude `Handle` struct; `h.release()` is explicit and idempotent (it unroots and
zeroes its id). A `Handle` also arms an **auto-unroot finalizer** (via the #92
mechanism, id carried as client-data so nothing reads the Zap struct from C), so a
dropped handle leaks nothing; after an explicit `release()` the later auto-unroot
of the old id is a no-op (the generation moved on). `ffi.unroot(id)` is the
low-level escape hatch.

### C. Finalizer-backed C-resource release

The runtime reuses the shipped #92 `zap_gc_register_finalizer` **exactly** (no new
mechanism): `zap_ffi_on_finalize(obj, free_fn, raw)` registers a monomorphized
trampoline that calls `free_fn(raw)` — the named zero-GC-allocation `extern "c"`
free function applied to the wrapped `cptr` — **exactly once**, post-sweep in
ordinary mutator context (where a plain C free is safe, as `Py_DECREF` is for the
ZapPy wrapper), backend-uniform (Boehm forwards to `GC_register_finalizer`).

The **accepted v1 user-facing spelling** is the `ffi.on_finalize(obj, fn, raw)`
builtin (merged in #2236, Experimental). A `@c_free(fn)` decorator was considered
as an alternative but is **not in v1** — it is a possible future ergonomic sugar
over the same runtime register, not a replacement. The builtin is a thin front
over the runtime register (a sema + lowering intercept that takes the free fn's
address via `Inst::FuncAddr`), so such sugar, if ever added, is a front-only change
that does not touch the runtime contract.

### D. cstr / slice marshalling

Zap `str`/`bytes` are GC objects, not NUL-terminated, and may be non-ASCII:

- **`ffi.to_cstr(s) -> bytes`** COPIES the payload into a fresh NUL-terminated
  atomic-leaf buffer (a borrow is unsafe — C would read past `len`). An **embedded
  NUL raises `ValueError`** (a C string cannot carry one; the os-path NUL-check
  class). Empty string → a valid 1-byte `"\0"`. The result is pinned for the call
  with `with pin(...)`; its `p.ptr` is a `cptr[cvoid]`.
- **`ffi.from_cstr(p) -> str`** COPIES a C `const char*` (`strlen` + fresh GC
  `str`); a NULL pointer raises `ValueError` (distinct from `""`). Zap takes an
  independent copy; the C buffer's lifetime is C's concern.
- **`str`/`bytes`/`bytearray` → `(ptr, len)`** for an existing buffer is
  `with pin(buf)` — a BORROW, no copy. FFI-3 shipped `str`/`bytes`; FFI-4 extends
  it to `bytearray`, pinning its SEPARATE contiguous atomic `data` buffer (`p.ptr`/
  `p.len` are `data`/`len`). Numeric `array` is deferred (#2237, see below).
- **All raw C pointer types interconvert** at the boundary (`cptr[T]` ↔ `cstr` ↔
  `cptr[cvoid]`): C does no pointer-type checking, and this is what makes a pinned
  `to_cstr` result (`p.ptr : cptr[cvoid]`) usable with a `cstr` parameter. A Zap
  `str`/`bytes` is deliberately **not** assignable to `cstr` — that marshalling
  stays explicit via `ffi.to_cstr`.

**C-buffer lifetime rule.** A `cptr`/`cstr` returned FROM C points into C's heap;
Zap never GC-frees it. If C transfers ownership, wrap it in a struct whose
finalizer (capability C) frees it; otherwise copy out what you need (`from_cstr`)
and treat the C pointer as borrowed.

### E. Atomic-leaf buffer — explicit `with leaf(n) as b:`

A fresh buffer handed to C that holds no Zap pointers is the blessed with-head
intrinsic **`with leaf(n) as b:`** (mirror of `pin`): it allocates a zeroed,
pointer-free (`zap_desc_atomic`) buffer of `n` bytes, pins it for the block
(address stable across a C call), exposes `b.ptr`/`b.len`, and unpins + lets it be
reclaimed at block exit on the same cleanup/landing-pad machinery as `pin`.
`Leaf` is a prelude handle struct like `Pin`. Because the marker never scans an
atomic leaf, a pointer-shaped word C writes into it is never falsely retained.
Automatic no-pointer inference (the compiler proving a buffer is pointer-free) is
out of scope — a future optimization.

### F. Validation gate — CI only

Per the local-Docker/LLVM constraint, CI is the sole gate for the GC-safety core:
deterministic goldens under **both** collectors (gc-immix + gc-boehm; the ASan CI
lane was added later in FFI-9, #549), and
immix-only `gc.rs` self-tests for the timing-sensitive invariants (handle survives
GC, generation-tag ABA safety, atomic-leaf non-scan, finalizer-fires-once). No
golden asserts exact heap-byte counts. No interactive zap-ci box was needed (as in
FFI-3).

## Scope / what this does NOT do

- A `@c_free` decorator as finalizer sugar is **not in v1** — `ffi.on_finalize` is
  the accepted v1 surface (see §C); the decorator is a possible future follow-up.
- `bytearray` → `(ptr, len)` borrow **ships** here (`with pin(bytearray)` pins its
  separate contiguous atomic `data` buffer — the same proven shape as the bytes
  borrow). Numeric-`array` → `(ptr, len)` borrow is a tracked follow-up **#2237**
  under epic #539: `ZapArray` is strided/multi-dimensional (ndim/dims/strides/data),
  so handing it to C as `(ptr, len)` needs its own contiguity + element-layout /
  dtype→C design decision, and `with leaf(n)` already covers the fresh-buffer case.
  str/bytes `(ptr, len)` ships via `with pin`.
- No `cfn` callbacks (FFI-6 #546); no library link driver (FFI-7 #549).

## Validation

Host `cargo test` covers the front end: the `ffi.*` type checks and the ZAP5147 /
ZAP5148 diagnostics (`crates/sema/tests/ffi_mem_544.rs`), and the lowering shape of
`ffi.root`/`with leaf`/`ffi.to_cstr`/`ffi.from_cstr`/`ffi.on_finalize`
(`crates/ir/tests/ffi_mem_544.rs`). The GC-safety core — dynamic + generation-
tagged root table, atomic-leaf non-scan, finalizer-fires-once-with-correct-raw,
cstr round-trip — runs on CI under both collectors (and, from FFI-9 #549, ASan) via the
`tests/golden/ffi_mem` golden and the immix `gc.rs` self-tests (local LLVM down; CI
is the sole gate for those).
